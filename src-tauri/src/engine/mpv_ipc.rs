//! mpv JSON IPC transport and line parser.
//!
//! mpv speaks newline-delimited JSON over a Unix socket or a Windows named
//! pipe. Commands carry a `request_id`; replies carry the same id, `error`
//! ("success" or an error string) and optional `data`. Events arrive
//! interleaved with replies and are queued for the engine to consume.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

#[derive(Debug, Clone, PartialEq)]
pub enum MpvMessage {
    Response {
        request_id: Option<u64>,
        error: String,
        data: Option<Value>,
    },
    PropertyChange {
        id: Option<u64>,
        name: Option<String>,
        data: Value,
    },
    EndFile {
        reason: Option<String>,
        error: Option<String>,
    },
    StartFile,
    FileLoaded,
    Event(String),
}

/// Parse one JSON IPC line. Returns `None` for empty lines and unparseable
/// noise (mpv should not emit any, but a stray log line must not crash us).
pub fn parse_line(line: &str) -> Option<MpvMessage> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    let obj = value.as_object()?;
    if let Some(event) = obj.get("event").and_then(Value::as_str) {
        return Some(match event {
            "property-change" => MpvMessage::PropertyChange {
                id: obj.get("id").and_then(Value::as_u64),
                name: obj.get("name").and_then(Value::as_str).map(str::to_string),
                data: obj.get("data").cloned().unwrap_or(Value::Null),
            },
            "end-file" => MpvMessage::EndFile {
                reason: obj.get("reason").and_then(Value::as_str).map(str::to_string),
                error: obj.get("error").and_then(Value::as_str).map(str::to_string),
            },
            "start-file" => MpvMessage::StartFile,
            "file-loaded" => MpvMessage::FileLoaded,
            other => MpvMessage::Event(other.to_string()),
        });
    }
    if obj.contains_key("error") || obj.contains_key("request_id") {
        let error = obj
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("success")
            .to_string();
        return Some(MpvMessage::Response {
            request_id: obj.get("request_id").and_then(Value::as_u64),
            error,
            data: obj.get("data").cloned(),
        });
    }
    Some(MpvMessage::Event("unknown".to_string()))
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Option<Value>, String>>>>>;

/// One connected mpv IPC channel: a writer half plus a background reader task.
pub struct IpcClient {
    writer: tokio::sync::Mutex<Box<dyn AsyncWrite + Unpin + Send>>,
    next_id: AtomicU64,
    pending: PendingMap,
    events: Arc<Mutex<VecDeque<MpvMessage>>>,
    closed: Arc<AtomicBool>,
    reader_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl IpcClient {
    pub fn from_io(
        reader: Box<dyn AsyncRead + Unpin + Send>,
        writer: Box<dyn AsyncWrite + Unpin + Send>,
    ) -> Self {
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let events = Arc::new(Mutex::new(VecDeque::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let pending_bg = Arc::clone(&pending);
        let events_bg = Arc::clone(&events);
        let closed_bg = Arc::clone(&closed);
        let reader = tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        if let Some(msg) = parse_line(&line) {
                            match msg {
                                MpvMessage::Response {
                                    request_id,
                                    error,
                                    data,
                                } => {
                                    if let Some(id) = request_id {
                                        let sender = pending_bg
                                            .lock()
                                            .ok()
                                            .and_then(|mut map| map.remove(&id));
                                        if let Some(tx) = sender {
                                            let _ = if error == "success" {
                                                tx.send(Ok(data))
                                            } else {
                                                tx.send(Err(error))
                                            };
                                        }
                                    }
                                }
                                other => {
                                    if let Ok(mut q) = events_bg.lock() {
                                        q.push_back(other);
                                    }
                                }
                            }
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            closed_bg.store(true, Ordering::SeqCst);
            if let Ok(mut map) = pending_bg.lock() {
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err("ipc_closed".to_string()));
                }
            }
        });
        Self {
            writer: tokio::sync::Mutex::new(writer),
            next_id: AtomicU64::new(1),
            pending,
            events,
            closed,
            reader_task: Mutex::new(Some(reader)),
        }
    }

    /// Stop the background reader task (used when tearing down mpv).
    pub fn abort_reader(&self) {
        if let Ok(mut slot) = self.reader_task.lock() {
            if let Some(handle) = slot.take() {
                handle.abort();
            }
        }
        self.closed.store(true, Ordering::SeqCst);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub async fn command(&self, command: Vec<Value>, timeout: Duration) -> Result<Option<Value>, String> {
        if self.is_closed() {
            return Err("ipc_closed".to_string());
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending.lock().map_err(|_| "ipc_lock".to_string())?;
            map.insert(id, tx);
        }
        let line = json!({ "command": command, "request_id": id }).to_string();
        {
            let mut writer = self.writer.lock().await;
            writer
                .write_all(line.as_bytes())
                .await
                .and_then(|_| Ok(()))
                .map_err(|e| format!("ipc_write: {e}"))?;
            writer
                .write_all(b"\n")
                .await
                .map_err(|e| format!("ipc_write: {e}"))?;
            writer
                .flush()
                .await
                .map_err(|e| format!("ipc_write: {e}"))?;
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("ipc_closed".to_string()),
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                Err("ipc_timeout".to_string())
            }
        }
    }

    /// Send a command line without waiting for its response (used for `quit`).
    pub async fn fire(&self, command: Vec<Value>) -> Result<(), String> {
        let line = json!({ "command": command }).to_string();
        let mut writer = self.writer.lock().await;
        writer
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("ipc_write: {e}"))?;
        writer
            .write_all(b"\n")
            .await
            .map_err(|e| format!("ipc_write: {e}"))?;
        writer
            .flush()
            .await
            .map_err(|e| format!("ipc_write: {e}"))?;
        Ok(())
    }

    pub fn take_event(&self) -> Option<MpvMessage> {
        self.events.lock().ok().and_then(|mut q| q.pop_front())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_responses_and_events() {
        let resp = parse_line(r#"{"request_id":7,"error":"success","data":null}"#).unwrap();
        assert_eq!(
            resp,
            MpvMessage::Response {
                request_id: Some(7),
                error: "success".into(),
                data: Some(Value::Null)
            }
        );
        let err = parse_line(r#"{"request_id":8,"error":"property unavailable"}"#).unwrap();
        assert!(matches!(err, MpvMessage::Response { error, .. } if error == "property unavailable"));

        let prop = parse_line(r#"{"event":"property-change","id":1,"name":"time-pos","data":12.5}"#).unwrap();
        assert_eq!(
            prop,
            MpvMessage::PropertyChange {
                id: Some(1),
                name: Some("time-pos".into()),
                data: json!(12.5)
            }
        );
        let prop_none = parse_line(r#"{"event":"property-change","id":2,"name":"duration"}"#).unwrap();
        assert!(matches!(prop_none, MpvMessage::PropertyChange { data: Value::Null, .. }));

        let end = parse_line(r#"{"event":"end-file","reason":"eof"}"#).unwrap();
        assert_eq!(
            end,
            MpvMessage::EndFile {
                reason: Some("eof".into()),
                error: None
            }
        );
        let end_err =
            parse_line(r#"{"event":"end-file","reason":"error","error":"loading failed"}"#)
                .unwrap();
        assert_eq!(
            end_err,
            MpvMessage::EndFile {
                reason: Some("error".into()),
                error: Some("loading failed".into())
            }
        );
        assert_eq!(parse_line(r#"{"event":"start-file"}"#).unwrap(), MpvMessage::StartFile);
        assert_eq!(
            parse_line(r#"{"event":"file-loaded"}"#).unwrap(),
            MpvMessage::FileLoaded
        );
        assert_eq!(
            parse_line(r#"{"event":"seek"}"#).unwrap(),
            MpvMessage::Event("seek".into())
        );
        assert!(parse_line("   ").is_none());
        assert!(parse_line("not json").is_none());
    }

    #[tokio::test]
    async fn command_and_events_over_duplex_stream() {
        let (client_side, server_side) = tokio::io::duplex(4096);
        let (cr, cw) = tokio::io::split(client_side);
        let ipc = IpcClient::from_io(Box::new(cr), Box::new(cw));

        // Fake mpv: read commands, answer them, emit a property event.
        tokio::spawn(async move {
            let (sr, mut sw) = tokio::io::split(server_side);
            let mut lines = BufReader::new(sr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let value: Value = serde_json::from_str(&line).unwrap();
                let id = value.get("request_id").and_then(Value::as_u64);
                let cmd = value.get("command").and_then(Value::as_array).cloned().unwrap_or_default();
                let first = cmd.first().and_then(Value::as_str).unwrap_or("");
                if first == "quit" {
                    let _ = sw
                        .write_all(format!("{{\"request_id\":{},\"error\":\"success\"}}\n", id.unwrap_or(0)).as_bytes())
                        .await;
                    break;
                }
                // property event before the reply
                let _ = sw
                    .write_all(b"{\"event\":\"property-change\",\"id\":1,\"name\":\"time-pos\",\"data\":42.5}\n")
                    .await;
                let reply = if first == "fail" {
                    format!("{{\"request_id\":{},\"error\":\"invalid parameter\"}}\n", id.unwrap_or(0))
                } else {
                    format!(
                        "{{\"request_id\":{},\"error\":\"success\",\"data\":null}}\n",
                        id.unwrap_or(0)
                    )
                };
                let _ = sw.write_all(reply.as_bytes()).await;
                let _ = sw.flush().await;
            }
        });

        let res = ipc
            .command(vec![json!("loadfile"), json!("http://example/stream.mp3")], Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(res, Some(Value::Null));
        // The property event is queued.
        let mut got = None;
        for _ in 0..10 {
            if let Some(ev) = ipc.take_event() {
                got = Some(ev);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            got,
            Some(MpvMessage::PropertyChange {
                id: Some(1),
                name: Some("time-pos".into()),
                data: json!(42.5)
            })
        );

        // mpv error string becomes Err.
        let err = ipc.command(vec![json!("fail")], Duration::from_secs(2)).await;
        assert_eq!(err, Err("invalid parameter".to_string()));

        // fire-and-forget quit closes the stream and pending state.
        ipc.fire(vec![json!("quit")]).await.unwrap();
        let mut closed = false;
        for _ in 0..20 {
            if ipc.is_closed() {
                closed = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(closed);
    }

    #[tokio::test]
    async fn command_times_out_when_mpv_never_answers() {
        let (client_side, _server_side) = tokio::io::duplex(1024);
        let (cr, cw) = tokio::io::split(client_side);
        let ipc = IpcClient::from_io(Box::new(cr), Box::new(cw));
        let err = ipc
            .command(vec![json!("get_property"), json!("time-pos")], Duration::from_millis(80))
            .await;
        assert_eq!(err, Err("ipc_timeout".to_string()));
    }
}
