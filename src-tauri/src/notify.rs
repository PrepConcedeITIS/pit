//! Track-change desktop notifications (text MVP) through
//! `tauri-plugin-notification`. Failures are ignored: a notification must never
//! disrupt playback.

use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::api::Track;

pub fn track_title(track: &Track, fallback: &str) -> String {
    track
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

pub fn track_body(track: &Track) -> String {
    let artist = track.artist_display();
    let album = track
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (artist.is_empty(), album) {
        (false, Some(album)) => format!("{artist} — {album}"),
        (false, None) => artist,
        (true, Some(album)) => album.to_string(),
        (true, None) => String::new(),
    }
}

pub fn notify_track(app: &AppHandle, enabled: bool, track: &Track, name: &str) {
    if !enabled {
        return;
    }
    let title = track_title(track, name);
    let body = track_body(track);
    let _ = app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_texts() {
        let t = Track {
            title: Some("Test Song".into()),
            artist: Some("Test Artist".into()),
            album: Some("Test Album".into()),
            ..Default::default()
        };
        assert_eq!(track_title(&t, "The Pit"), "Test Song");
        assert_eq!(track_body(&t), "Test Artist — Test Album");
        let t = Track {
            title: None,
            artist: Some("Only Artist".into()),
            ..Default::default()
        };
        assert_eq!(track_title(&t, "The Pit"), "The Pit");
        assert_eq!(track_body(&t), "Only Artist");
    }
}
