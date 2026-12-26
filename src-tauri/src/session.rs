//! Playback-session bookkeeping and pure rules shared by the player loop.
//! Mirrors the server contract in `docs/API.md` §Сессия and the mobile rules
//! (`PlaybackRules.kt`) so the desktop client behaves identically.

use crate::api::{EventReply, RadioAnchor, RadioRequest, SessionReply, Track};

/// Server-side fixed modes: their list is owned by the session (`tracks`) and
/// queue edits are rejected with 409 `fixed_list`.
pub fn is_fixed_mode(mode: &str) -> bool {
    matches!(mode, "playlist" | "later" | "daily" | "listen" | "favorites")
}

#[derive(Debug, Clone, Default)]
pub struct SessionMeta {
    pub session_id: Option<String>,
    pub mode: String,
    pub fixed: bool,
    pub name: Option<String>,
    pub index: Option<i64>,
    pub count: Option<i64>,
    pub anchor: Option<RadioAnchor>,
    pub maturity: Option<String>,
    pub tracks: Option<Vec<Track>>,
    pub queue: Vec<Track>,
}

impl SessionMeta {
    /// Apply a start / jump / back / queue reply that carries the session id.
    pub fn apply_session_reply(&mut self, reply: &SessionReply) {
        if let Some(id) = reply.session_id.clone().filter(|s| !s.is_empty()) {
            self.session_id = Some(id);
        }
        if let Some(mode) = reply.mode.clone().filter(|s| !s.is_empty()) {
            self.mode = mode;
        }
        if let Some(fixed) = reply.fixed {
            self.fixed = fixed;
        } else if !self.mode.is_empty() {
            self.fixed = is_fixed_mode(&self.mode);
        }
        if let Some(name) = reply.name.clone() {
            self.name = Some(name).filter(|s| !s.is_empty());
        }
        if let Some(index) = reply.index {
            self.index = Some(index);
        }
        if let Some(count) = reply.count {
            self.count = Some(count);
        }
        if let Some(maturity) = reply.maturity.clone().filter(|s| !s.is_empty()) {
            self.maturity = Some(maturity);
        }
        if self.mode == "radio" && !self.fixed {
            self.anchor = reply.anchor.clone();
        } else {
            self.anchor = None;
        }
        if let Some(tracks) = &reply.tracks {
            if self.fixed {
                self.tracks = Some(tracks.iter().cloned().map(Track::normalized).collect());
            }
        } else if !self.fixed {
            self.tracks = None;
        }
        self.queue = reply
            .queue
            .iter()
            .cloned()
            .map(Track::normalized)
            .collect();
    }

    /// Apply an event reply (track_end / skip / like / dislike / progress /
    /// track_start). `next` is handled separately by the caller.
    pub fn apply_event_reply(&mut self, reply: &EventReply) {
        if let Some(id) = reply.session_id.clone().filter(|s| !s.is_empty()) {
            self.session_id = Some(id);
        }
        if let Some(mode) = reply.mode.clone().filter(|s| !s.is_empty()) {
            self.mode = mode;
            self.fixed = is_fixed_mode(&self.mode);
        }
        if let Some(fixed) = reply.fixed {
            self.fixed = fixed;
        }
        if let Some(name) = reply.name.clone() {
            self.name = Some(name).filter(|s| !s.is_empty());
        }
        if let Some(index) = reply.index {
            self.index = Some(index);
        }
        if let Some(maturity) = reply.maturity.clone().filter(|s| !s.is_empty()) {
            self.maturity = Some(maturity);
        }
        if reply.anchor.is_some() {
            self.anchor = reply.anchor.clone();
        }
        if let Some(tracks) = &reply.tracks {
            if self.fixed || reply.fixed.unwrap_or(false) {
                self.tracks = Some(tracks.iter().cloned().map(Track::normalized).collect());
            }
        }
        self.queue = reply
            .queue
            .iter()
            .cloned()
            .map(Track::normalized)
            .collect();
    }

}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvanceAction {
    PlayNext,
    Stop,
    StartRadio,
    KeepCurrent,
}

fn same_impression(current: &Track, next: &Track) -> bool {
    if current.key() != next.key() {
        return false;
    }
    match (&current.impression_id, &next.impression_id) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => a == b,
        _ => true,
    }
}

/// Decide what to do after a `track_end` / `skip` reply, mirroring
/// `advanceAction` in the mobile client and the web UI.
pub fn advance_action(
    reply: &EventReply,
    was_fixed: bool,
    current: Option<&Track>,
) -> AdvanceAction {
    // Older servers omit `ignored` but still identify the same played
    // impression: a duplicate close must never seek/restart the current
    // track (mobile PlaybackRules branch 1 — checked before everything).
    let duplicate_impression = current
        .zip(reply.next.as_ref())
        .map(|(c, n)| {
            !reply.ended
                && c.key() == n.key()
                && c.impression_id.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
                && c.impression_id == n.impression_id
        })
        .unwrap_or(false);
    if duplicate_impression {
        return AdvanceAction::KeepCurrent;
    }
    if let Some(next) = &reply.next {
        let ignored_same = reply.ignored
            && current
                .map(|c| same_impression(c, next))
                .unwrap_or(false);
        if !ignored_same {
            return AdvanceAction::PlayNext;
        }
    }
    if reply.ignored && !reply.ended {
        return AdvanceAction::KeepCurrent;
    }
    if reply.ended || reply.fixed.unwrap_or(false) || was_fixed {
        return AdvanceAction::Stop;
    }
    AdvanceAction::StartRadio
}

/// Seed for the auto-radio handoff when a non-fixed queue runs out (album or
/// artist seed avoids replaying the just-finished track).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RadioHandoff {
    pub track_id: Option<i64>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

pub fn queue_radio_handoff(last: &Track) -> RadioHandoff {
    let album = last
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(album) = album {
        let artist = [
            last.album_artist.as_deref(),
            last.artist.as_deref(),
            last.artists.first().map(String::as_str),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string);
        return RadioHandoff {
            track_id: None,
            artist,
            album: Some(album.to_string()),
        };
    }
    let artist = last
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(artist) = artist {
        return RadioHandoff {
            track_id: None,
            artist: Some(artist.to_string()),
            album: None,
        };
    }
    RadioHandoff {
        track_id: (last.key() > 0).then(|| last.key()),
        artist: None,
        album: None,
    }
}

impl RadioHandoff {
    pub fn into_request(self, session_id: Option<String>, proximity: Option<String>) -> RadioRequest {
        RadioRequest {
            seed_track_id: self.track_id,
            seed_artist: self.artist,
            seed_album: self.album,
            session_id,
            proximity,
            station: None,
        }
    }
}

/// Clamp a position into `[0, duration]` (duration <= 0 means unknown).
pub fn clamp_position(pos: f64, duration: f64) -> f64 {
    if !pos.is_finite() || pos < 0.0 {
        return 0.0;
    }
    if duration.is_finite() && duration > 0.0 && pos > duration {
        duration
    } else {
        pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::*;

    fn track(id: i64, impression: Option<&str>) -> Track {
        Track {
            id,
            track_id: Some(id),
            artist: Some("Test Artist".into()),
            title: Some(format!("Track {id}")),
            album: Some("Test Album".into()),
            duration: Some(200.0),
            stream: Some(format!("/api/stream/{id}")),
            impression_id: impression.map(str::to_string),
            ready: Some(true),
            ..Default::default()
        }
    }

    #[test]
    fn fixed_modes_match_server() {
        for mode in ["playlist", "later", "daily", "listen", "favorites"] {
            assert!(is_fixed_mode(mode), "{mode}");
        }
        for mode in ["radio", "session", "share", ""] {
            assert!(!is_fixed_mode(mode), "{mode}");
        }
    }

    #[test]
    fn session_meta_applies_replies() {
        let mut meta = SessionMeta::default();
        let reply: SessionReply = serde_json::from_str(
            r#"{
              "session_id":"s1","mode":"radio","fixed":false,"name":"Radio",
              "queue":[{"track_id":5,"artist":"A","title":"T","duration":100,"impression_id":"imp-5"}],
              "anchor":{"kind":"track","track_id":1,"label":"Track 1"},
              "maturity":"discovery","tracks":null
            }"#,
        )
        .unwrap();
        meta.apply_session_reply(&reply);
        assert_eq!(meta.session_id.as_deref(), Some("s1"));
        assert_eq!(meta.mode, "radio");
        assert!(!meta.fixed);
        assert_eq!(meta.queue.len(), 1);
        assert_eq!(meta.queue[0].key(), 5);
        assert!(meta.anchor.is_some());
        assert!(meta.tracks.is_none());

        // Switching to a fixed session clears the radio anchor and keeps tracks.
        let reply: SessionReply = serde_json::from_str(
            r#"{
              "session_id":"s2","mode":"listen","fixed":true,"name":"Album",
              "tracks":[{"id":1,"artist":"A","title":"T1","position":0,"current":true},
                        {"id":2,"artist":"A","title":"T2","position":1,"current":false}],
              "queue":[{"track_id":2,"artist":"A","title":"T2"}]
            }"#,
        )
        .unwrap();
        meta.apply_session_reply(&reply);
        assert_eq!(meta.mode, "listen");
        assert!(meta.fixed);
        assert!(meta.anchor.is_none());
        assert_eq!(meta.tracks.as_ref().unwrap().len(), 2);
        assert_eq!(meta.queue.len(), 1);
    }

    #[test]
    fn event_reply_marks_fixed_and_tracks() {
        let mut meta = SessionMeta {
            mode: "listen".into(),
            fixed: true,
            ..Default::default()
        };
        let reply: EventReply = serde_json::from_str(
            r#"{
              "ok":true,"session_id":"s2","mode":"listen","fixed":true,"ended":true,
              "next":null,"queue":[],
              "tracks":[{"id":1,"title":"T1","position":0,"current":true}],
              "maturity":"settled"
            }"#,
        )
        .unwrap();
        meta.apply_event_reply(&reply);
        assert!(meta.fixed);
        assert_eq!(meta.maturity.as_deref(), Some("settled"));
        assert_eq!(meta.tracks.as_ref().unwrap().len(), 1);
        assert!(meta.queue.is_empty());
        let has = |id: i64| {
            meta.tracks
                .as_ref()
                .is_some_and(|list| list.iter().any(|t| t.key() == id))
        };
        assert!(has(1));
        assert!(!has(9));
    }

    #[test]
    fn advance_action_play_next_stop_keep() {
        let current = track(1, Some("imp-1"));
        let next = track(2, None);
        let reply = EventReply {
            next: Some(next.clone()),
            ..Default::default()
        };
        assert_eq!(
            advance_action(&reply, false, Some(&current)),
            AdvanceAction::PlayNext
        );
        // Duplicate close of the same impression must not restart the track.
        let same = track(1, Some("imp-1"));
        let reply = EventReply {
            next: Some(same),
            ..Default::default()
        };
        assert_eq!(
            advance_action(&reply, false, Some(&current)),
            AdvanceAction::KeepCurrent
        );
        // Fixed list ends -> stop (never fall into radio).
        let reply = EventReply {
            next: None,
            ended: true,
            fixed: Some(true),
            ..Default::default()
        };
        assert_eq!(
            advance_action(&reply, true, Some(&current)),
            AdvanceAction::Stop
        );
        // Queue ran out (fixed list or not): the rules say STOP — the server
        // sends ended:true for exhausted fixed lists too, and the controller
        // (state.rs Stop branch) hands off to a seeded radio, mirroring
        // mobile PlaybackController's STOP branch.
        let reply = EventReply {
            next: None,
            ended: true,
            ..Default::default()
        };
        assert_eq!(
            advance_action(&reply, false, Some(&current)),
            AdvanceAction::Stop
        );
        // Non-fixed reply without an end flag (older servers) -> bare radio.
        let reply = EventReply {
            next: None,
            ..Default::default()
        };
        assert_eq!(
            advance_action(&reply, false, Some(&current)),
            AdvanceAction::StartRadio
        );
        // Ignored non-end event keeps the track.
        let reply = EventReply {
            ignored: true,
            ..Default::default()
        };
        assert_eq!(
            advance_action(&reply, false, Some(&current)),
            AdvanceAction::KeepCurrent
        );
    }

    #[test]
    fn radio_handoff_prefers_album_then_artist_then_track() {
        let mut t = track(7, None);
        t.album = Some("Album X".into());
        t.album_artist = Some("Album Artist".into());
        let h = queue_radio_handoff(&t);
        assert_eq!(h.album.as_deref(), Some("Album X"));
        assert_eq!(h.artist.as_deref(), Some("Album Artist"));
        assert_eq!(h.track_id, None);

        t.album = None;
        let h = queue_radio_handoff(&t);
        assert_eq!(h.album, None);
        assert_eq!(h.artist.as_deref(), Some("Test Artist"));
        assert_eq!(h.track_id, None);

        t.artist = None;
        let h = queue_radio_handoff(&t);
        assert_eq!(h.track_id, Some(7));

        let req = queue_radio_handoff(&Track {
            id: 9,
            ..Default::default()
        })
        .into_request(Some("s".into()), Some("closer".into()));
        assert_eq!(req.seed_track_id, Some(9));
        assert_eq!(req.session_id.as_deref(), Some("s"));
        assert_eq!(req.proximity.as_deref(), Some("closer"));
    }

    #[test]
    fn clamp_position_rules() {
        assert_eq!(clamp_position(-5.0, 100.0), 0.0);
        assert_eq!(clamp_position(150.0, 100.0), 100.0);
        assert_eq!(clamp_position(50.0, 0.0), 50.0);
        assert_eq!(clamp_position(f64::NAN, 10.0), 0.0);
    }
}
