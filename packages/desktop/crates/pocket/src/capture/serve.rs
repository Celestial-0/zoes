//! `--serve <socket>`: a capture run that keeps going on lines sent to a Unix socket, and `--ctl`, which sends them.

use super::{Done, Shot, exec, fail, script, step};
use crate::desktop::Desktop;
use gpui_kit::{AnyWindowHandle, AsyncApp, Entity};
use serde_json::json;
use std::path::Path;

/// Runs each line sent to `socket`, answering with one JSON line, until one is `quit`.
#[cfg(unix)]
pub(super) async fn serve(cx: &mut AsyncApp, window: AnyWindowHandle, desktop: &Entity<Desktop>, dir: &Path, socket: &Path) {
    use futures::StreamExt as _;
    use futures::channel::{mpsc, oneshot};
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixListener;

    use std::os::unix::fs::FileTypeExt as _;
    if std::fs::symlink_metadata(socket).is_ok_and(|m| m.file_type().is_socket()) {
        std::fs::remove_file(socket).ok();
    }
    let listener = UnixListener::bind(socket).unwrap_or_else(|e| fail(&format!("--serve {}: {e}", socket.display())));
    let (tx, mut lines) = mpsc::unbounded::<(String, oneshot::Sender<String>)>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let Ok(reader) = stream.try_clone() else { return };
                let mut stream = stream;
                for line in BufReader::new(reader).lines().map_while(Result::ok) {
                    let (answer, answered) = oneshot::channel();
                    if tx.unbounded_send((line, answer)).is_err() {
                        return;
                    }
                    let Ok(answer) = futures::executor::block_on(answered) else { return };
                    if writeln!(stream, "{answer}").is_err() {
                        return;
                    }
                }
            });
        }
    });
    let known = |name: &str| step(name).is_some();
    while let Some((line, answer)) = lines.next().await {
        let reply = match script::parse(&line, known) {
            Ok(None) if matches!(line.split_whitespace().next(), Some("fixture" | "env")) => Err("fixture and env lines only apply when the run starts".into()),
            Ok(None) => Ok(Done::Ran),
            Ok(Some(command)) => exec(cx, window, desktop, dir, &command).await,
            Err(e) => Err(e),
        };
        let quit = matches!(reply, Ok(Done::Quit));
        answer.send(served(reply).to_string()).ok();
        if quit {
            return cx.update(|cx| cx.quit());
        }
    }
}

#[cfg(not(unix))]
pub(super) async fn serve(_: &mut AsyncApp, _: AnyWindowHandle, _: &Entity<Desktop>, _: &Path, _: &Path) {
    fail("--serve needs a Unix socket")
}

fn served(reply: Result<Done, String>) -> serde_json::Value {
    match reply {
        Ok(Done::Shot(Shot { png: Ok(png), layout, .. })) => json!({ "ok": true, "png": png, "layout": layout }),
        Ok(Done::Shot(Shot { png: Err(e), layout, .. })) => json!({ "ok": true, "png_error": e, "layout": layout }),
        Ok(_) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// `pocket-desktop --ctl <socket> <line> …` sends each line to a `--capture … --serve <socket>` run and prints each
/// answer; it exits 1 at the first that isn't ok.
pub fn ctl() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (flag, rest) = args.split_first()?;
    (flag == "--ctl").then(|| send(rest))
}

#[cfg(unix)]
fn send(args: &[String]) -> i32 {
    use std::io::{BufRead as _, BufReader, Write as _};
    let Some((socket, lines)) = args.split_first() else {
        eprintln!("usage: --ctl <socket> <line> …");
        return 2;
    };
    let result = (|| -> std::io::Result<i32> {
        let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
        let mut answers = BufReader::new(stream.try_clone()?);
        for line in lines {
            writeln!(stream, "{line}")?;
            let mut answer = String::new();
            // The app may exit on `quit` before its answer is written.
            if answers.read_line(&mut answer)? == 0 && line.trim() == "quit" {
                return Ok(0);
            }
            #[expect(clippy::print_stdout, reason = "the answer is the command's output")]
            {
                print!("{answer}");
            }
            if serde_json::from_str::<serde_json::Value>(&answer).ok().and_then(|a| a["ok"].as_bool()) != Some(true) {
                return Ok(1);
            }
        }
        Ok(0)
    })();
    result.unwrap_or_else(|e| {
        eprintln!("--ctl {socket}: {e}");
        1
    })
}

#[cfg(not(unix))]
fn send(_: &[String]) -> i32 {
    eprintln!("--ctl needs a Unix socket");
    2
}
