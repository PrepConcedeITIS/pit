//! `POST /api/events` helpers: track_start, progress (every 4 s while
//! playing), track_end, skip, like, dislike. Every request carries a fresh
//! `event_id`, the persisted `client_id`, the current track's `impression_id`
//! (echoed verbatim per the API contract) and the listen accounting fields.

use crate::api::{EventRequest, Track};
use uuid::Uuid;

pub const DEVICE_ID: &str = "desktop";
pub const PROGRESS_INTERVAL_SECS: f64 = 4.0;

pub fn safe_secs(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        (value * 1000.0).round() / 1000.0
    } else {
        0.0
    }
}

pub fn new_event_id() -> String {
    Uuid::new_v4().simple().to_string()
}

/// Build a request. `impression_id` is taken from the track and only included
/// when present and non-empty (the server validates the impression identity).
#[allow(clippy::too_many_arguments)]
pub fn build_event(
    kind: &str,
    track: &Track,
    session_id: Option<&str>,
    client_id: &str,
    position_sec: f64,
    duration_sec: f64,
    listened_sec: f64,
    reason: Option<&str>,
) -> EventRequest {
    let impression_id = track
        .impression_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    EventRequest {
        kind: kind.to_string(),
        event_id: new_event_id(),
        impression_id,
        client_id: client_id.to_string(),
        device_id: DEVICE_ID.to_string(),
        track_id: track.key(),
        session_id: session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        position_sec: safe_secs(position_sec),
        duration_sec: safe_secs(duration_sec),
        listened_sec: safe_secs(listened_sec),
        reason: reason
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            id: 42,
            impression_id: Some("imp-abc".into()),
            ..Default::default()
        }
    }

    #[test]
    fn builds_event_with_impression_and_rounded_numbers() {
        let req = build_event(
            "progress",
            &track(),
            Some("sess-1"),
            "client-xyz",
            12.34567,
            f64::NAN,
            -3.0,
            None,
        );
        assert_eq!(req.kind, "progress");
        assert_eq!(req.track_id, 42);
        assert_eq!(req.impression_id.as_deref(), Some("imp-abc"));
        assert_eq!(req.session_id.as_deref(), Some("sess-1"));
        assert_eq!(req.client_id, "client-xyz");
        assert_eq!(req.device_id, "desktop");
        assert_eq!(req.position_sec, 12.346);
        assert_eq!(req.duration_sec, 0.0);
        assert_eq!(req.listened_sec, 0.0);
        assert_eq!(req.reason, None);
        assert!(!req.event_id.is_empty());

        let value = serde_json::to_value(&req).unwrap();
        assert_eq!(value["type"], "progress");
        assert!(value.get("reason").is_none());
        assert_eq!(value["impression_id"], "imp-abc");
    }

    #[test]
    fn blank_impression_and_session_are_omitted() {
        let mut t = track();
        t.impression_id = Some("  ".into());
        let req = build_event("skip", &t, Some(""), "c", 1.0, 2.0, 1.0, Some("skipped"));
        assert!(req.impression_id.is_none());
        assert!(req.session_id.is_none());
        assert_eq!(req.reason.as_deref(), Some("skipped"));
        let value = serde_json::to_value(&req).unwrap();
        assert!(value.get("impression_id").is_none());
        assert!(value.get("session_id").is_none());
        assert_eq!(value["type"], "skip");
        assert_eq!(value["reason"], "skipped");
    }

    #[test]
    fn event_ids_are_unique() {
        let a = new_event_id();
        let b = new_event_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 32);
    }

    #[test]
    fn progress_interval_is_four_seconds() {
        assert_eq!(PROGRESS_INTERVAL_SECS, 4.0);
    }
}
