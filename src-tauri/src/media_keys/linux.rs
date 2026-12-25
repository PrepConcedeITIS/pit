//! Linux MPRIS backend (`org.mpris.MediaPlayer2.thepit` on the session bus).
//! Fail-soft: without a D-Bus session the integration is simply absent.

use std::collections::HashMap;
use std::sync::Arc;

use tauri::AppHandle;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{MediaCallback, MediaCommand, MediaInfo, SharedInfo};

pub struct MediaControl {
    shared: Arc<SharedInfo>,
    tx: tokio::sync::mpsc::UnboundedSender<()>,
}

impl MediaControl {
    pub fn init(_app: &AppHandle, callback: MediaCallback) -> Option<Self> {
        let shared = Arc::new(SharedInfo::new());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        let iface_shared = shared.clone();
        let iface_cb = callback.clone();
        tauri::async_runtime::spawn(async move {
            let _ = run(iface_shared, iface_cb, rx).await;
        });
        Some(Self { shared, tx })
    }

    pub fn update(&self, info: &MediaInfo) {
        self.shared.set(info.clone());
        let _ = self.tx.send(());
    }

    pub fn shutdown(&self) {
        self.shared.set(MediaInfo::default());
        let _ = self.tx.send(());
    }
}

fn owned(value: Value<'static>) -> OwnedValue {
    OwnedValue::try_from(&value).unwrap_or_else(|_| {
        OwnedValue::try_from(&Value::<'_>::from(String::new())).expect("empty string value")
    })
}

struct PlayerIface {
    shared: Arc<SharedInfo>,
    callback: MediaCallback,
}

impl PlayerIface {
    fn info(&self) -> MediaInfo {
        self.shared.get()
    }
    fn status_name(&self) -> String {
        let info = self.info();
        if !info.available {
            "Stopped".to_string()
        } else if info.playing {
            "Playing".to_string()
        } else {
            "Paused".to_string()
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerIface {
    fn next(&self) {
        (self.callback)(MediaCommand::Next);
    }

    fn previous(&self) {
        (self.callback)(MediaCommand::Previous);
    }

    fn pause(&self) {
        (self.callback)(MediaCommand::Pause);
    }

    fn play(&self) {
        (self.callback)(MediaCommand::Play);
    }

    fn play_pause(&self) {
        (self.callback)(MediaCommand::TogglePlayPause);
    }

    fn stop(&self) {
        (self.callback)(MediaCommand::Stop);
    }

    fn seek(&self, offset: i64) {
        let info = self.info();
        let target = (info.position * 1_000_000.0 + offset as f64).max(0.0) / 1_000_000.0;
        (self.callback)(MediaCommand::SeekTo(target));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status_name()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let info = self.info();
        let mut meta: HashMap<String, OwnedValue> = HashMap::new();
        meta.insert(
            "mpris:trackid".to_string(),
            owned(Value::from(ObjectPath::from_static_str_unchecked(
                "/org/thepit/MediaPlayer2/Track/0",
            ))),
        );
        meta.insert(
            "xesam:title".to_string(),
            owned(Value::from(info.title.clone())),
        );
        meta.insert(
            "xesam:artist".to_string(),
            owned(Value::from(vec![info.artist.clone()])),
        );
        meta.insert(
            "xesam:album".to_string(),
            owned(Value::from(info.album.clone())),
        );
        let length = (info.duration.max(0.0) * 1_000_000.0).round();
        let length = if length.is_finite() {
            length.min(i64::MAX as f64) as i64
        } else {
            0
        };
        meta.insert("mpris:length".to_string(), owned(Value::from(length)));
        meta
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        let info = self.info();
        let micros = (info.position.max(0.0) * 1_000_000.0).round();
        if micros.is_finite() {
            micros.min(i64::MAX as f64) as i64
        } else {
            0
        }
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
}

struct AppIface;

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl AppIface {
    fn raise(&self) {}
    fn quit(&self) {}

    #[zbus(property)]
    fn identity(&self) -> String {
        "The Pit".to_string()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "thepit".to_string()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["http".to_string(), "https".to_string()]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
}

async fn run(
    shared: Arc<SharedInfo>,
    callback: MediaCallback,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<()>,
) -> zbus::Result<()> {
    let player = PlayerIface {
        shared: shared.clone(),
        callback,
    };
    let connection = zbus::connection::Builder::session()?
        .name("org.mpris.MediaPlayer2.thepit")?
        .serve_at("/org/mpris/MediaPlayer2", player)?
        .serve_at("/org/mpris/MediaPlayer2", AppIface)?
        .build()
        .await?;

    // Emit PropertiesChanged whenever the Rust core pushes new state.
    while rx.recv().await.is_some() {
        // Coalesce bursts of ticks.
        while rx.try_recv().is_ok() {}
        let info = shared.get();
        let status = if !info.available {
            "Stopped"
        } else if info.playing {
            "Playing"
        } else {
            "Paused"
        };
        let mut changed: HashMap<&str, Value<'static>> = HashMap::new();
        changed.insert("PlaybackStatus", Value::from(status.to_string()));
        changed.insert("Metadata", Value::from(info.title.clone()));
        let _ = connection
            .emit_signal(
                None::<&str>,
                "/org/mpris/MediaPlayer2",
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(
                    "org.mpris.MediaPlayer2.Player",
                    changed,
                    Vec::<String>::new(),
                ),
            )
            .await;
    }
    Ok(())
}
