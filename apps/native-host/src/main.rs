//! Native messaging host. The browser starts it when the extension connects and talks to it
//! over stdin/stdout; it relays each message to the running Keycove app over the bridge pipe.
//! It holds no keys and keeps nothing: every frame is wiped once relayed.

use keycove_i18n::t;
use keycove_bridge::pipe::{self, APP_EXE};
use keycove_bridge::{ErrorCode, Reply, Response, encode, read_frame, write_frame};
use serde::Deserialize;
use std::fs::File;
use std::io::Write;

#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    id: u64,
    #[serde(rename = "type", default)]
    kind: String,
    /// `launch` only: show Keycove's window instead of starting it in the tray.
    #[serde(default)]
    show: bool,
}

fn reply(out: &mut impl Write, id: u64, response: Response) -> std::io::Result<()> {
    write_frame(out, &encode(&Reply { id, response }))
}

/// Sends one frame to the app and returns its answer, reconnecting once if the pipe broke
/// (for example because Keycove was restarted).
fn relay(pipe: &mut Option<File>, frame: &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    for _ in 0..2 {
        if pipe.is_none() {
            *pipe = pipe::connect().ok();
        }
        let connection = pipe.as_mut()?;
        let answer = write_frame(connection, frame).and_then(|()| read_frame(connection));
        match answer {
            Ok(Some(answer)) => return Some(answer),
            _ => *pipe = None,
        }
    }
    None
}

/// Starts Keycove in the tray, its window hidden: the extension asks for the master password
/// itself. (`--background` is what the Windows startup entry passes too.) With `show`, the
/// window opens, or comes forward when Keycove already runs.
fn launch_app(show: bool) -> bool {
    pipe::sibling(APP_EXE).is_some_and(|exe| {
        let mut command = std::process::Command::new(exe);
        if !show {
            command.arg("--background");
        }
        command.spawn().is_ok()
    })
}

fn main() -> std::io::Result<()> {
    keycove_i18n::set(keycove_i18n::Lang::system());
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut connection: Option<File> = None;
    while let Some(frame) = read_frame(&mut input)? {
        let Ok(head) = serde_json::from_slice::<Head>(&frame) else {
            reply(&mut output, 0, Response::error(ErrorCode::BadRequest, t("Couldn’t read message")))?;
            continue;
        };
        if head.kind == "launch" {
            let response = if launch_app(head.show) {
                Response::Ok
            } else {
                Response::error(ErrorCode::Failed, t("Couldn’t start Keycove"))
            };
            reply(&mut output, head.id, response)?;
            continue;
        }
        match relay(&mut connection, &frame) {
            Some(answer) => write_frame(&mut output, &answer)?,
            None => reply(
                &mut output,
                head.id,
                Response::error(ErrorCode::NotRunning, t("Keycove isn’t running")),
            )?,
        }
    }
    Ok(())
}
