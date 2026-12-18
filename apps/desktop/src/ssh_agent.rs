//! Keycove as an SSH agent. On Windows it serves `\\.\pipe\openssh-ssh-agent`, the pipe the
//! system's `ssh`, `git` and `scp` look for. On macOS and Linux it is a socket in Keycove's own
//! folder, which `IdentityAgent` in `~/.ssh/config` points `ssh` at.
//!
//! * The pipe or socket takes only this user (and SYSTEM on Windows), never a remote client.
//! * Listing keys and signing are answered on the UI thread: keys only while the vault (and
//!   the protected section, where SSH keys live) is open, and every signature only after the
//!   person allows it, seeing which program asked.
//! * Adding, removing and locking keys from the outside are refused.

use keycove_i18n::t;
use futures::channel::{mpsc, oneshot};
use keycove_bridge::pipe::Server;
use keycove_ssh::agent::{self, Request};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(windows)]
const PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// Where the agent listens: Windows' OpenSSH pipe, or a socket beside the browser's.
pub fn address() -> Option<String> {
    #[cfg(windows)]
    return Some(PIPE.to_owned());
    #[cfg(unix)]
    return keycove_bridge::pipe::socket_path()
        .ok()
        .and_then(|bridge| Some(bridge.parent()?.join("ssh-agent.sock").to_string_lossy().into_owned()));
}

/// A program connected to the agent.
#[derive(Clone, Debug)]
pub struct Client {
    pub path: PathBuf,
}

impl Client {
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(|| t("Unknown program").into(), |name| name.to_string_lossy().into_owned())
    }
}

pub enum Ask {
    List,
    Sign { key: Vec<u8>, data: Vec<u8>, flags: u32 },
}

/// A request handed to the UI thread; the answer is the framed reply.
pub struct Incoming {
    pub client: Client,
    pub ask: Ask,
    pub reply: oneshot::Sender<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Running,
    /// Another agent has the pipe, most likely Windows' "OpenSSH Authentication Agent" service.
    Taken,
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Off);
static SENDER: Mutex<Option<mpsc::UnboundedSender<Incoming>>> = Mutex::new(None);
/// Bumped to stop the running server: a server whose generation is gone leaves.
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn status() -> Status {
    STATUS.lock().map(|status| status.clone()).unwrap_or(Status::Off)
}

fn set_status(status: Status) {
    if let Ok(mut current) = STATUS.lock() {
        *current = status;
    }
}

/// Where requests go; set once by the root view.
pub fn connect(sender: mpsc::UnboundedSender<Incoming>) {
    if let Ok(mut slot) = SENDER.lock() {
        *slot = Some(sender);
    }
}

/// Starts or stops serving the pipe.
pub fn set_running(on: bool) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let was_running = status() == Status::Running;
    let Some(address) = address() else {
        set_status(Status::Failed(t("Couldn’t find the home folder").into()));
        return;
    };
    if was_running {
        // The server waits for a client: knock once so it sees it is no longer wanted.
        #[cfg(windows)]
        let _ = std::fs::OpenOptions::new().read(true).write(true).open(&address);
        #[cfg(unix)]
        let _ = std::os::unix::net::UnixStream::connect(&address);
    }
    if !on {
        set_status(Status::Off);
        return;
    }
    let Some(sender) = SENDER.lock().ok().and_then(|slot| slot.clone()) else {
        return;
    };
    std::thread::Builder::new()
        .name("keycove-ssh-agent".into())
        .spawn(move || serve(&address, generation, sender))
        .ok();
}

fn serve(name: &str, generation: u64, sender: mpsc::UnboundedSender<Incoming>) {
    let current = || GENERATION.load(Ordering::SeqCst) == generation;
    let mut server = match Server::named(name.into()) {
        Ok(server) => server,
        Err(error) => {
            set_status(Status::Failed(error.to_string()));
            return;
        }
    };
    // Running unless creating the pipe fails right away, which it does when the name is taken.
    set_status(Status::Running);
    let mut failures = 0u32;
    loop {
        let accepted = server.accept_any();
        if !current() {
            return;
        }
        match accepted {
            Ok((connection, path)) => {
                failures = 0;
                let sender = sender.clone();
                let client = Client { path };
                let _ = std::thread::Builder::new()
                    .name("keycove-ssh-client".into())
                    .spawn(move || answer(connection, client, sender));
            }
            Err(_) if !server.owns_name() => {
                // Waiting a little covers our own previous server letting go of the name.
                failures += 1;
                if failures > 10 {
                    set_status(Status::Taken);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(_) => {
                failures = failures.saturating_add(1);
                std::thread::sleep(std::time::Duration::from_millis(200.min(20 * u64::from(failures))));
            }
        }
    }
}

fn answer(mut connection: keycove_bridge::pipe::Stream, client: Client, sender: mpsc::UnboundedSender<Incoming>) {
    while let Some(message) = agent::read_message(&mut connection) {
        let ask = match agent::parse(&message) {
            Request::List => Some(Ask::List),
            Request::Sign { key, data, flags } => Some(Ask::Sign { key, data, flags }),
            Request::Other(_) => None,
        };
        let reply = match ask {
            Some(ask) => {
                let (reply, answer) = oneshot::channel();
                if sender.unbounded_send(Incoming { client: client.clone(), ask, reply }).is_err() {
                    return;
                }
                futures::executor::block_on(answer).unwrap_or_else(|_| agent::failure())
            }
            None => agent::failure(),
        };
        if connection.write_all(&reply).is_err() {
            return;
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use futures::StreamExt;
    use std::io::Read;

    /// Serves `name` with one made-up key, signing every request, as an allowed request would be.
    fn serve_test_key(name: &str) -> String {
        let (sender, mut receiver) = mpsc::unbounded::<Incoming>();
        let generation = GENERATION.load(Ordering::SeqCst);
        let pipe = name.to_owned();
        std::thread::spawn(move || serve(&pipe, generation, sender));
        let (private, info) = keycove_ssh::generate(keycove_ssh::NewKey::Ed25519, "test", None).unwrap();
        let blob = keycove_ssh::public_blob(&info.public_key).unwrap();
        // A post-quantum key listed first: clients older than OpenSSH 10.6 must skip it.
        let (hybrid, hybrid_info) = keycove_ssh::generate(keycove_ssh::NewKey::PostQuantum, "pq", None).unwrap();
        let hybrid_blob = keycove_ssh::public_blob(&hybrid_info.public_key).unwrap();
        std::thread::spawn(move || {
            futures::executor::block_on(async {
                while let Some(incoming) = receiver.next().await {
                    let answer = match incoming.ask {
                        Ask::List => agent::identities(&[(hybrid_blob.clone(), "Keycove PQ".into()), (blob.clone(), "Keycove test".into())]),
                        Ask::Sign { key, data, flags } => {
                            let private = if key == hybrid_blob { &hybrid } else { &private };
                            agent::sign(private, None, &data, flags).unwrap()
                        }
                    };
                    let _ = incoming.reply.send(answer);
                }
            })
        });
        info.public_key
    }

    fn open(name: &str) -> std::fs::File {
        for _ in 0..50 {
            if let Ok(file) = std::fs::OpenOptions::new().read(true).write(true).open(name) {
                return file;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let error = std::fs::OpenOptions::new().read(true).write(true).open(name).err();
    panic!("the pipe never came up: {:?} / {error:?}", status());
    }

    #[test]
    fn answers_over_the_pipe() {
        let name = format!(r"\\.\pipe\keycove-agent-test-{}", std::process::id());
        serve_test_key(&name);
        let mut pipe = open(&name);
        pipe.write_all(&[0, 0, 0, 1, 11]).unwrap();
        let list = agent::read_message(&mut pipe).unwrap();
        assert_eq!((list[0], &list[1..5]), (12, &2u32.to_be_bytes()[..]));
        // Something the agent does not do (adding a key) is refused, and the pipe stays usable.
        pipe.write_all(&[0, 0, 0, 1, 17]).unwrap();
        assert_eq!(agent::read_message(&mut pipe).unwrap(), vec![5]);
        // A malformed length ends the connection.
        pipe.write_all(&[0xff, 0xff, 0xff, 0xff]).unwrap();
        let mut rest = Vec::new();
        assert_eq!(pipe.read_to_end(&mut rest).map(|_| rest.len()).unwrap_or(0), 0);
    }

    /// With Windows' own OpenSSH: `ssh-add` lists the key and `ssh-keygen` signs through the
    /// agent. Run by hand: `cargo test -p keycove -- --ignored real_openssh`.
    #[test]
    #[ignore]
    fn real_openssh() {
        let tools = std::path::Path::new(r"C:\Windows\System32\OpenSSH");
        let name = format!(r"\\.\pipe\keycove-agent-openssh-{}", std::process::id());
        let public_key = serve_test_key(&name);
        open(&name);
        let listed = std::process::Command::new(tools.join("ssh-add.exe")).arg("-L").env("SSH_AUTH_SOCK", &name).output().unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout);
        let key = public_key.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        assert!(listed.contains(&key), "ssh-add listed: {listed}");

        let dir = std::env::temp_dir().join(format!("keycove-agent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let public_file = dir.join("key.pub");
        std::fs::write(&public_file, format!("{public_key}\n")).unwrap();
        let data = dir.join("data.txt");
        std::fs::write(&data, b"imzalanacak metin").unwrap();
        let signed = std::process::Command::new(tools.join("ssh-keygen.exe"))
            .args(["-Y", "sign", "-n", "file", "-f"])
            .arg(&public_file)
            .arg(&data)
            .env("SSH_AUTH_SOCK", &name)
            .output()
            .unwrap();
        assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
        let checked = std::process::Command::new(tools.join("ssh-keygen.exe"))
            .args(["-Y", "check-novalidate", "-n", "file", "-s"])
            .arg(dir.join("data.txt.sig"))
            .stdin(std::fs::File::open(&data).unwrap())
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stderr));
    }
}
