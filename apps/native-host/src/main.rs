//! Native messaging host. The browser starts it when the extension connects and talks to it
//! over stdin/stdout; it relays each message to the running Keycove app over the bridge pipe (a Unix socket on macOS and Linux).
//! It holds no keys and keeps nothing: every frame is wiped once relayed.

use keycove_i18n::t;
use keycove_bridge::pipe::{self, APP_EXE};
use keycove_bridge::{ErrorCode, Reply, Response, encode, read_frame, write_frame};
use serde::Deserialize;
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
fn relay(pipe: &mut Option<pipe::Stream>, frame: &[u8]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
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
/// itself. (`--background` is what the Windows startup entry passes too.) In a macOS app
/// bundle the host sits beside `keycove` in `Contents/MacOS`, so the same sibling is started. With `show`, the
/// window opens, or comes forward when Keycove already runs.
fn launch_app(show: bool) -> bool {
    // macOS: the app is opened through the system (`open`), as a click would, so it is not the
    // browser's child and gets its Dock and menu-bar place. `-g` keeps it in the background.
    #[cfg(target_os = "macos")]
    if let Some(bundle) = app_bundle() {
        let mut command = std::process::Command::new("/usr/bin/open");
        if !show {
            command.arg("-g");
        }
        command.arg("-a").arg(bundle);
        if !show {
            command.args(["--args", "--background"]);
        }
        return command.status().is_ok_and(|status| status.success());
    }
    pipe::sibling(APP_EXE).is_some_and(|exe| {
        let mut command = std::process::Command::new(exe);
        if !show {
            command.arg("--background");
        }
        command.spawn().is_ok()
    })
}

/// The `Keycove.app` this host is inside (`Keycove.app/Contents/MacOS/keycove-host`).
#[cfg(target_os = "macos")]
fn app_bundle() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

fn main() -> std::io::Result<()> {
    keycove_i18n::set(keycove_i18n::Lang::system());
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut connection: Option<pipe::Stream> = None;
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
