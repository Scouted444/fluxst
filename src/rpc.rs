//! Game activity ("rich presence").
//!
//! Many games and apps have Discord rich presence built in: they look for a local
//! `discord-ipc-N` socket (a named pipe on Windows) and send their activity there.
//! Fluxst listens on that socket too, so it picks up the same activity without the
//! game knowing the difference. (If Discord itself is running it usually owns the
//! first socket, and games talk to it instead.)
//!
//! Fluxer has no activity field, so the activity is shared as your custom status:
//! readable text like "Playing Minecraft · Survival" that every Fluxer app shows,
//! plus a few invisible characters carrying the game's app ID and start time.
//! Fluxst decodes those to show a proper card with the game icon and a live timer.

use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedSender;

// ---------------------------------------------------------------- activity model

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub app_id: String,
    pub kind: i64, // 0 playing, 2 listening, 3 watching, 5 competing
    pub name: Option<String>,
    pub details: Option<String>,
    pub state: Option<String>,
    /// Unix milliseconds
    pub start: Option<i64>,
}

impl Activity {
    pub fn from_rpc(app_id: &str, v: &Value) -> Activity {
        let text = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let start = v
            .get("timestamps")
            .and_then(|t| t.get("start"))
            .and_then(Value::as_i64)
            .map(|s| {
                // some games send seconds instead of milliseconds
                if s < 100_000_000_000 {
                    s * 1000
                } else {
                    s
                }
            });
        Activity {
            app_id: app_id.to_string(),
            kind: v.get("type").and_then(Value::as_i64).unwrap_or(0),
            name: text("name"),
            details: text("details"),
            state: text("state"),
            start,
        }
    }

    pub fn verb(kind: i64) -> &'static str {
        match kind {
            2 => "Listening to",
            3 => "Watching",
            5 => "Competing in",
            _ => "Playing",
        }
    }
}

pub enum RpcEvent {
    Set {
        socket: u64,
        activity: Option<Activity>,
    },
    Gone {
        socket: u64,
    },
    Listening(String),
    Failed(String),
}

// ---------------------------------------------------------------- hidden status data

/// Invisible characters that survive Fluxer's text cleanup (2 bits each).
const DIGITS: [char; 4] = ['\u{200B}', '\u{2061}', '\u{2062}', '\u{2064}'];
const MARK: char = '\u{2063}';
const STATUS_MAX: usize = 128;
const START_EPOCH: i64 = 1_600_000_000; // seconds

/// What Fluxst reads back out of someone's custom status.
#[derive(Clone, Debug, PartialEq)]
pub struct RichStatus {
    pub app_id: String,
    /// Unix milliseconds
    pub start: i64,
    pub text: String,
}

fn push_bits(out: &mut String, value: u64, bits: u32) {
    for i in (0..bits / 2).rev() {
        out.push(DIGITS[((value >> (i * 2)) & 3) as usize]);
    }
}

/// Build the custom status text: readable part + invisible app ID and start time.
pub fn encode_status(a: &Activity, fallback_name: &str, started_ms: i64) -> String {
    let name = a.name.clone().unwrap_or_else(|| fallback_name.to_string());
    let mut visible = format!("{} {}", Activity::verb(a.kind), name);
    for extra in [&a.details, &a.state].into_iter().flatten() {
        visible.push_str(" · ");
        visible.push_str(extra);
    }
    let mut hidden = String::new();
    if let Ok(id) = a.app_id.parse::<u64>() {
        let start =
            ((a.start.unwrap_or(started_ms) / 1000) - START_EPOCH).clamp(0, u32::MAX as i64) as u64;
        hidden.push(MARK);
        push_bits(&mut hidden, id, 64);
        push_bits(&mut hidden, start, 32);
    }
    let budget = STATUS_MAX.saturating_sub(hidden.encode_utf16().count());
    if visible.encode_utf16().count() > budget {
        let mut cut = String::new();
        for c in visible.chars() {
            if cut.encode_utf16().count() + c.len_utf16() + 1 > budget {
                break;
            }
            cut.push(c);
        }
        visible = format!("{}…", cut.trim_end());
    }
    visible + &hidden
}

/// Read a custom status: returns the rich data if it was written by Fluxst.
pub fn decode_status(text: &str) -> Option<RichStatus> {
    let (visible, hidden) = text.split_once(MARK)?;
    let digits: Vec<u64> = hidden
        .chars()
        .filter_map(|c| DIGITS.iter().position(|d| *d == c).map(|p| p as u64))
        .collect();
    if digits.len() < 48 {
        return None;
    }
    let read = |from: usize, n: usize| {
        digits[from..from + n]
            .iter()
            .fold(0u64, |acc, d| (acc << 2) | d)
    };
    let id = read(0, 32);
    let start = read(32, 16) as i64;
    Some(RichStatus {
        app_id: id.to_string(),
        start: (start + START_EPOCH) * 1000,
        text: visible.trim().to_string(),
    })
}

/// A custom status with any hidden data removed (for plain display).
pub fn visible_text(text: &str) -> &str {
    text.split(MARK).next().unwrap_or(text).trim()
}

// ---------------------------------------------------------------- IPC server

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

async fn write_frame<S: AsyncWrite + Unpin>(
    s: &mut S,
    op: u32,
    body: &Value,
) -> std::io::Result<()> {
    let data = body.to_string().into_bytes();
    let mut buf = Vec::with_capacity(8 + data.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
    buf.extend_from_slice(&data);
    s.write_all(&buf).await?;
    s.flush().await
}

/// Talk to one connected game until it disconnects.
async fn handle<S: AsyncRead + AsyncWrite + Unpin>(
    mut s: S,
    socket: u64,
    tx: UnboundedSender<RpcEvent>,
) {
    let mut client_id = String::new();
    loop {
        let mut head = [0u8; 8];
        if s.read_exact(&mut head).await.is_err() {
            break;
        }
        let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len > 64 * 1024 {
            break;
        }
        let mut body = vec![0u8; len];
        if s.read_exact(&mut body).await.is_err() {
            break;
        }
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        match op {
            OP_HANDSHAKE => {
                client_id = v
                    .get("client_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let ready = json!({
                    "cmd": "DISPATCH",
                    "evt": "READY",
                    "nonce": null,
                    "data": {
                        "v": 1,
                        "config": {
                            "cdn_host": "cdn.discordapp.com",
                            "api_endpoint": "//discord.com/api",
                            "environment": "production"
                        },
                        "user": {
                            "id": "1",
                            "username": "fluxst",
                            "discriminator": "0",
                            "global_name": "Fluxst",
                            "avatar": null,
                            "bot": false,
                            "flags": 0,
                            "premium_type": 0
                        }
                    }
                });
                if write_frame(&mut s, OP_FRAME, &ready).await.is_err() {
                    break;
                }
            }
            OP_FRAME => {
                let cmd = v
                    .get("cmd")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let nonce = v.get("nonce").cloned().unwrap_or(Value::Null);
                let mut data = Value::Null;
                if cmd == "SET_ACTIVITY" {
                    let raw = v
                        .get("args")
                        .and_then(|a| a.get("activity"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let activity = if raw.is_object() {
                        Some(Activity::from_rpc(&client_id, &raw))
                    } else {
                        None
                    };
                    let _ = tx.send(RpcEvent::Set { socket, activity });
                    data = raw;
                }
                let reply = json!({ "cmd": cmd, "data": data, "evt": null, "nonce": nonce });
                if write_frame(&mut s, OP_FRAME, &reply).await.is_err() {
                    break;
                }
            }
            OP_PING => {
                if write_frame(&mut s, OP_PONG, &v).await.is_err() {
                    break;
                }
            }
            OP_CLOSE => break,
            _ => {}
        }
    }
    let _ = tx.send(RpcEvent::Gone { socket });
}

/// Listen for games on the first free discord-ipc-N socket.
pub async fn serve(tx: UnboundedSender<RpcEvent>) {
    #[cfg(windows)]
    serve_windows(tx).await;
    #[cfg(unix)]
    serve_unix(tx).await;
}

#[cfg(windows)]
async fn serve_windows(tx: UnboundedSender<RpcEvent>) {
    use tokio::net::windows::named_pipe::ServerOptions;
    for i in 0..10 {
        let name = format!(r"\\.\pipe\discord-ipc-{i}");
        let Ok(mut server) = ServerOptions::new().first_pipe_instance(true).create(&name) else {
            continue; // taken (e.g. by Discord)
        };
        let _ = tx.send(RpcEvent::Listening(name.clone()));
        let mut next_id = 0u64;
        loop {
            if server.connect().await.is_err() {
                break;
            }
            let client = server;
            server = match ServerOptions::new().create(&name) {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(RpcEvent::Failed(e.to_string()));
                    return;
                }
            };
            next_id += 1;
            tokio::spawn(handle(client, next_id, tx.clone()));
        }
        return;
    }
    let _ = tx.send(RpcEvent::Failed("All discord-ipc pipes are in use".into()));
}

#[cfg(unix)]
async fn serve_unix(tx: UnboundedSender<RpcEvent>) {
    use tokio::net::{UnixListener, UnixStream};
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "/tmp".to_string());
    for i in 0..10 {
        let path = std::path::Path::new(&base).join(format!("discord-ipc-{i}"));
        if path.exists() {
            if UnixStream::connect(&path).await.is_ok() {
                continue; // something (e.g. Discord) is already listening
            }
            let _ = std::fs::remove_file(&path); // stale socket
        }
        let Ok(listener) = UnixListener::bind(&path) else {
            continue;
        };
        let _ = tx.send(RpcEvent::Listening(path.display().to_string()));
        let mut next_id = 0u64;
        while let Ok((stream, _)) = listener.accept().await {
            next_id += 1;
            tokio::spawn(handle(stream, next_id, tx.clone()));
        }
        return;
    }
    let _ = tx.send(RpcEvent::Failed(
        "All discord-ipc sockets are in use".into(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let a = Activity {
            app_id: "1234567890123456789".into(),
            kind: 0,
            name: Some("Minecraft".into()),
            details: Some("Survival".into()),
            state: None,
            start: Some(1_765_000_000_000),
        };
        let s = encode_status(&a, "Game", 0);
        assert!(s.encode_utf16().count() <= 128);
        assert_eq!(visible_text(&s), "Playing Minecraft · Survival");
        let r = decode_status(&s).unwrap();
        assert_eq!(r.app_id, "1234567890123456789");
        assert_eq!(r.start, 1_765_000_000_000);
    }
}
