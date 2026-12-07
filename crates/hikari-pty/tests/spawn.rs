use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hikari_core::{Transport, TransportEvent};
use hikari_pty::{PtyTransport, ShellProfile};

fn echo_profile() -> ShellProfile {
    let (command, args) = if cfg!(windows) {
        (
            "cmd.exe",
            vec!["/c".to_string(), "echo hikari-ok".to_string()],
        )
    } else {
        ("sh", vec!["-c".to_string(), "echo hikari-ok".to_string()])
    };
    ShellProfile {
        id: "test".into(),
        name: "test".into(),
        command: command.into(),
        args,
        cwd: None,
        env: vec![],
        icon: None,
    }
}

#[test]
fn spawns_and_reads_output() {
    let (tx, rx) = mpsc::channel();
    let sink = Arc::new(move |ev: TransportEvent| {
        let _ = tx.send(ev);
    });
    let pty = PtyTransport::spawn(&echo_profile(), 80, 24, sink).expect("spawn");

    let mut out = Vec::new();
    let mut exited = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(TransportEvent::Data(d)) => {
                // ConPTY asks for the cursor position at startup and waits for
                // a reply; a real terminal (xterm.js) answers this itself.
                if d.windows(4).any(|w| w == b"\x1b[6n") {
                    pty.write(b"\x1b[1;1R").unwrap();
                }
                out.extend(d)
            }
            Ok(TransportEvent::Exit(code)) => exited = Some(code),
            Ok(TransportEvent::Error(e)) => panic!("error: {e}"),
            Err(_) if exited.is_some() => break,
            Err(_) => {}
        }
    }
    pty.close().unwrap();

    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("hikari-ok"), "output was: {text:?}");
    assert_eq!(exited, Some(Some(0)));
}
