use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::approvals::{Answer, Request};
use crate::model::AgentState;

pub const IPC_ADDR: &str = "127.0.0.1:47831";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    Agent {
        action: AgentState,
        name: String,
        #[serde(default)]
        message: String,
        #[serde(default)]
        building: bool,
        #[serde(default)]
        session: String,
        #[serde(default)]
        project: String,
    },
    AgentEnd {
        name: String,
        #[serde(default)]
        session: String,
    },
    /// How much of each usage limit an AI tool says it has used.
    Usage {
        name: String,
        windows: Vec<crate::usage::UsageWindow>,
    },
    /// A hook is blocked and waits on this connection for an answer.
    Ask {
        request: Box<Request>,
    },
    /// What it asked about was settled in the agent's own window.
    Resolved {
        session: String,
        #[serde(default)]
        key: Option<String>,
    },
    FocusStart {
        minutes: u32,
        #[serde(default)]
        task: Option<String>,
    },
    FocusToggle,
    FocusStop,
    ToggleIsland,
    /// A short message from a connected AI tool.
    Notify {
        title: String,
        #[serde(default)]
        detail: String,
    },
    ShowCard {
        card: String,
    },
    Volume {
        percent: u8,
    },
    Media {
        action: String,
    },
    OpenDashboard,
    Status,
}

pub enum IpcRequest {
    Command(IpcCommand, std::sync::mpsc::Sender<String>),
    Ask(u64, Box<Request>, std::sync::mpsc::Sender<String>),
    /// The process waiting on this number has ended.
    AskGone(u64),
}

pub fn spawn_ipc_server(tx: Sender<IpcRequest>) {
    thread::Builder::new()
        .name("dayglass-ipc".into())
        .spawn(move || {
            let listener = match TcpListener::bind(IPC_ADDR) {
                Ok(l) => l,
                Err(_) => return,
            };
            for stream in listener.incoming().flatten() {
                let tx_clone = tx.clone();
                let _ = handle_client(stream, tx_clone);
            }
        })
        .ok();
}

fn handle_client(mut stream: TcpStream, tx: Sender<IpcRequest>) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let mut line = String::new();
    let mut reader = BufReader::new(std::io::Read::take(stream.try_clone()?, 1 << 18));
    if reader.read_line(&mut line)? == 0 {
        return Ok(());
    }

    let clean = line.trim_start_matches('\u{feff}').trim();
    let reply = match serde_json::from_str::<IpcCommand>(clean) {
        // Held open on its own thread, so other commands are not kept waiting.
        Ok(IpcCommand::Ask { request }) => {
            thread::Builder::new().name("dayglass-ask".into()).spawn(move || hold(stream, request, tx))?;
            return Ok(());
        }
        Ok(cmd) => {
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            if tx.send(IpcRequest::Command(cmd, reply_tx)).is_ok() {
                reply_rx
                    .recv_timeout(Duration::from_millis(800))
                    .unwrap_or_else(|_| r#"{"ok":false,"error":"timeout"}"#.to_string())
            } else {
                r#"{"ok":false,"error":"app closing"}"#.to_string()
            }
        }
        Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }).to_string(),
    };

    let _ = writeln!(stream, "{reply}");
    let _ = stream.flush();
    Ok(())
}

fn hold(mut stream: TcpStream, request: Box<Request>, tx: Sender<IpcRequest>) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    if stream.set_nonblocking(true).is_err() || tx.send(IpcRequest::Ask(id, request, reply_tx)).is_err() {
        return;
    }
    loop {
        match reply_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(reply) => {
                let _ = stream.set_nonblocking(false);
                let _ = writeln!(stream, "{reply}");
                return;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // A hook that was stopped closes its end; take the card down.
        let gone = match stream.peek(&mut [0u8; 1]) {
            Ok(0) => true,
            Ok(_) => false,
            Err(e) => e.kind() != std::io::ErrorKind::WouldBlock,
        };
        if gone {
            let _ = tx.send(IpcRequest::AskGone(id));
            return;
        }
    }
}

/// Puts a request on the island and waits for the answer. `None` if the app is not there.
pub fn ask(request: Box<Request>) -> Option<Answer> {
    let mut stream = TcpStream::connect_timeout(&IPC_ADDR.parse().ok()?, Duration::from_millis(500)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(590))).ok()?;
    writeln!(stream, "{}", serde_json::to_string(&IpcCommand::Ask { request }).ok()?).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(line.trim()).ok()
}

pub fn send_cli_command(cmd: &IpcCommand) -> Result<String, String> {
    let mut stream = TcpStream::connect_timeout(
        &IPC_ADDR.parse().map_err(|e| format!("bad addr: {e}"))?,
        Duration::from_millis(500),
    )
    .map_err(|_| "Sundive is not currently running.".to_string())?;

    let _ = stream.set_read_timeout(Some(Duration::from_millis(1200)));
    let payload = serde_json::to_string(cmd).map_err(|e| format!("encode error: {e}"))?;
    writeln!(stream, "{payload}").map_err(|e| format!("send error: {e}"))?;
    stream.flush().map_err(|e| format!("flush error: {e}"))?;

    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    reader
        .read_line(&mut line)
        .map_err(|e| format!("read error: {e}"))?;
    Ok(line.trim().to_string())
}
