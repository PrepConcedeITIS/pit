//! Localhost control endpoint for external controllers.
//!
//! A minimal line-delimited JSON protocol over a loopback TCP socket, so that
//! other programs on the same machine — most notably the `midi-mixer-thepit`
//! plugin — can drive playback and volume. Every command is applied to the
//! shared [`AppState`] through the exact same methods the tray menu, media keys
//! and webview use, so behaviour is identical no matter where a command comes
//! from.
//!
//! # Protocol
//!
//! One JSON object per line in, one JSON object per line out. A client keeps a
//! single connection open and may send any number of commands on it.
//!
//! ```text
//! in : {"cmd":"play"|"pause"|"toggle"|"stop"|"next"|"previous"
//!       |"volume"|"mute"|"status"|"ping", "value"?: number|bool}
//! out: {"ok":bool, "error"?:str, "playing"?:bool, "volume"?:number,
//!       "muted"?:bool, "title"?:str, "artist"?:str, "pong"?:bool}
//! ```
//!
//! `volume` expects `value` in the 0..1 range (clamped by `AppState`); `mute`
//! accepts `value` `true`/`false` to set explicitly, or omits it to toggle.
//!
//! # Configuration
//!
//! The port and the enabled flag live in the persisted app [`Settings`]
//! (`control_port` / `control_enabled`) and are editable from the Settings
//! screen. [`spawn`] watches a channel carrying [`ControlConfig`]; when the
//! user changes the port or toggles the endpoint, `AppState::update_settings`
//! pushes a new config and the server rebinds (or stops/starts) immediately —
//! no restart needed.
//!
//! # Security
//!
//! The listener binds to `127.0.0.1` only, so it is unreachable from the
//! network. There is no authentication beyond loopback isolation — any local
//! process can control playback, the same trust model as the tray and the
//! media keys.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::logging;
use crate::state::AppState;

/// Desired endpoint configuration, pushed through a watch channel so the
/// running server can rebind (port change) or stop/start (enable toggle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlConfig {
    pub enabled: bool,
    pub port: u16,
}

/// Live endpoint state, stored in `AppState` for the `control_status` command.
#[derive(Debug, Clone, Default)]
pub struct ControlRuntime {
    pub running: bool,
    pub error: Option<String>,
}

/// Serializable status returned to the webview (`enabled`/`port` come from
/// settings, `running`/`error` from the live endpoint).
#[derive(Debug, Clone, Serialize)]
pub struct ControlStatus {
    pub enabled: bool,
    pub port: u16,
    pub running: bool,
    pub error: Option<String>,
}

/// Spawn the control endpoint on Tauri's async runtime. Fail-soft: a bind
/// failure is logged (and surfaced via [`ControlRuntime`]) and retried, while
/// the app keeps running — the UI, tray and media keys are unaffected.
pub fn spawn(state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut rx = state.control_config_receiver();
        loop {
            let config = *rx.borrow_and_update();
            if !config.enabled {
                state.set_control_runtime(ControlRuntime {
                    running: false,
                    error: None,
                });
                logging::info("control", "disabled");
                // Wait until the configuration changes again; a dropped sender
                // means shutdown.
                if rx.changed().await.is_err() {
                    break;
                }
                continue;
            }

            let port = config.port;
            let listener = match TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => listener,
                Err(err) => {
                    logging::warn(
                        "control",
                        &format!("could not bind 127.0.0.1:{port}: {err}"),
                    );
                    state.set_control_runtime(ControlRuntime {
                        running: false,
                        error: Some(err.to_string()),
                    });
                    // Retry after a short delay, or immediately if the user
                    // changes the port / toggles the endpoint.
                    tokio::select! {
                        _ = rx.changed() => {}
                        _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                    }
                    continue;
                }
            };
            logging::info("control", &format!("listening on 127.0.0.1:{port}"));
            state.set_control_runtime(ControlRuntime {
                running: true,
                error: None,
            });

            // Serve connections until the configuration changes, then rebind
            // with the latest config (the old listener is dropped first, so
            // re-binding the same port succeeds).
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _peer)) => {
                                let state = state.clone();
                                tauri::async_runtime::spawn(async move {
                                    handle_connection(stream, state).await;
                                });
                            }
                            Err(err) => {
                                logging::warn("control", &format!("accept failed: {err}"));
                                // Brief pause so a persistent accept error
                                // cannot spin.
                                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                            }
                        }
                    }
                    _ = rx.changed() => break,
                }
            }
        }
    });
}

/// Serve one connection: read command lines until the peer disconnects,
/// replying to each with a single JSON line.
async fn handle_connection(stream: TcpStream, state: Arc<AppState>) {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Command>(trimmed) {
            Ok(command) => execute(&state, command).await,
            Err(err) => Response {
                ok: false,
                error: Some(format!("invalid command: {err}")),
                ..Default::default()
            },
        };
        let mut payload =
            serde_json::to_string(&response).unwrap_or_else(|_| "{\"ok\":false}".to_string());
        payload.push('\n');
        if writer.write_all(payload.as_bytes()).await.is_err() {
            break;
        }
    }
}

#[derive(Debug, Deserialize)]
struct Command {
    cmd: String,
    #[serde(default)]
    value: Option<serde_json::Value>,
}

#[derive(Debug, Default, Serialize)]
struct Response {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    muted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pong: Option<bool>,
}

async fn execute(state: &Arc<AppState>, command: Command) -> Response {
    let name = command.cmd.trim().to_ascii_lowercase();
    match name.as_str() {
        "ping" => Response {
            ok: true,
            pong: Some(true),
            ..Default::default()
        },
        "play" => {
            let _ = state.set_playing(true).await;
            status(state)
        }
        "pause" | "stop" => {
            let _ = state.set_playing(false).await;
            status(state)
        }
        "toggle" => {
            let playing = state.player_snapshot().is_playing;
            let _ = state.set_playing(!playing).await;
            status(state)
        }
        "next" => {
            let _ = state.skip().await;
            status(state)
        }
        "previous" => {
            let _ = state.previous().await;
            status(state)
        }
        "volume" => match command.value.as_ref().and_then(|value| value.as_f64()) {
            Some(level) => {
                let applied = state.set_volume(level).await;
                Response {
                    ok: true,
                    volume: Some(applied),
                    ..Default::default()
                }
            }
            None => Response {
                ok: false,
                error: Some("volume requires a numeric value".to_string()),
                ..Default::default()
            },
        },
        "mute" => {
            let muted = match command.value.as_ref() {
                Some(serde_json::Value::Bool(flag)) => Some(*flag),
                None | Some(serde_json::Value::Null) => None,
                Some(_) => {
                    return Response {
                        ok: false,
                        error: Some("mute requires a boolean value".to_string()),
                        ..Default::default()
                    };
                }
            };
            let applied = state.set_muted(muted).await;
            Response {
                ok: true,
                muted: Some(applied),
                ..Default::default()
            }
        }
        "status" => status(state),
        other => Response {
            ok: false,
            error: Some(format!("unknown command: {other}")),
            ..Default::default()
        },
    }
}

/// Snapshot the current player state into a response (used by transport
/// commands and by an explicit `status` query).
fn status(state: &Arc<AppState>) -> Response {
    let snapshot = state.player_snapshot();
    let (title, artist) = match snapshot.current.as_ref() {
        Some(track) => (
            track.title.clone().filter(|value| !value.is_empty()),
            track.artist.clone().filter(|value| !value.is_empty()),
        ),
        None => (None, None),
    };
    Response {
        ok: true,
        playing: Some(snapshot.is_playing),
        volume: Some(snapshot.volume),
        muted: Some(snapshot.muted),
        title,
        artist,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_command_with_value() {
        let command: Command = serde_json::from_str(r#"{"cmd":"volume","value":0.5}"#).unwrap();
        assert_eq!(command.cmd, "volume");
        assert_eq!(command.value.and_then(|value| value.as_f64()), Some(0.5));
    }

    #[test]
    fn parses_command_without_value() {
        let command: Command = serde_json::from_str(r#"{"cmd":"play"}"#).unwrap();
        assert_eq!(command.cmd, "play");
        assert!(command.value.is_none());
    }

    #[test]
    fn parses_mute_boolean() {
        let command: Command = serde_json::from_str(r#"{"cmd":"mute","value":true}"#).unwrap();
        assert_eq!(command.cmd, "mute");
        assert_eq!(command.value, Some(serde_json::Value::Bool(true)));
    }

    #[test]
    fn response_omits_empty_fields() {
        let response = Response {
            ok: true,
            pong: Some(true),
            ..Default::default()
        };
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(json, r#"{"ok":true,"pong":true}"#);
    }

    #[test]
    fn config_is_comparable() {
        let a = ControlConfig { enabled: true, port: 8791 };
        let b = ControlConfig { enabled: true, port: 8791 };
        assert_eq!(a, b);
    }
}