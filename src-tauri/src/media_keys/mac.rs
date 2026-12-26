//! macOS backend: `MPRemoteCommandCenter` (media keys / Control Center) and
//! `MPNowPlayingInfoCenter` (lock screen metadata). Fail-soft: any failure
//! leaves the app without OS media-key integration.

use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemPropertyAlbumTitle, MPMediaItemPropertyArtist,
    MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
    MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate,
    MPNowPlayingPlaybackState, MPRemoteCommandCenter, MPRemoteCommandEvent,
    MPRemoteCommandHandlerStatus, MPRemoteCommand,
};

use super::{MediaCallback, MediaCommand, MediaInfo, SharedInfo};

pub struct MediaControl {
    shared: Arc<SharedInfo>,
    // Opaque tokens returned by `addTargetWithHandler:`; kept alive so the
    // handlers stay registered for the lifetime of the app.
    targets: Mutex<Vec<Retained<AnyObject>>>,
}

// Objective-C objects used here (MPRemoteCommandCenter objects and our block
// targets) are retained for the app lifetime and accessed immutably; the
// shared info is guarded by a Mutex.
unsafe impl Send for MediaControl {}
unsafe impl Sync for MediaControl {}

fn command_status() -> MPRemoteCommandHandlerStatus {
    MPRemoteCommandHandlerStatus::Success
}

unsafe fn register(
    targets: &mut Vec<Retained<AnyObject>>,
    command: &MPRemoteCommand,
    callback: &MediaCallback,
    make_command: impl Fn() -> MediaCommand + Send + 'static,
) {
    command.setEnabled(true);
    let cb = callback.clone();
    let block = RcBlock::new(move |_event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
        cb(make_command());
        command_status()
    });
    let block: RcBlock<dyn Fn(NonNull<MPRemoteCommandEvent>) -> MPRemoteCommandHandlerStatus> = block;
    let target = command.addTargetWithHandler(&block);
    targets.push(target);
}

impl MediaControl {
    pub fn init(_app: &tauri::AppHandle, callback: MediaCallback) -> Option<Self> {
        let shared = Arc::new(SharedInfo::new());
        let center = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };
        let mut targets: Vec<Retained<AnyObject>> = Vec::new();
        unsafe {
            let play = center.playCommand();
            let cb = callback.clone();
            register(&mut targets, &play, &callback, move || MediaCommand::Play);
            drop(cb);

            let pause = center.pauseCommand();
            register(&mut targets, &pause, &callback, || MediaCommand::Pause);

            let toggle = center.togglePlayPauseCommand();
            register(&mut targets, &toggle, &callback, || MediaCommand::TogglePlayPause);

            let stop = center.stopCommand();
            register(&mut targets, &stop, &callback, || MediaCommand::Stop);

            let next = center.nextTrackCommand();
            register(&mut targets, &next, &callback, || MediaCommand::Next);

            let prev = center.previousTrackCommand();
            register(&mut targets, &prev, &callback, || MediaCommand::Previous);

            let seek = center.changePlaybackPositionCommand();
            seek.setEnabled(true);
            let cb = callback.clone();
            let block = RcBlock::new(
                move |event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
                    // This handler is registered only on changePlaybackPositionCommand,
                    // so the event is always MPChangePlaybackPositionCommandEvent.
                    // No inner `unsafe` needed: the whole block body is
                    // lexically inside the `unsafe` block of `init()` (Rust's
                    // unsafe checking is lexical, not dynamic), and nested
                    // blocks trip `unused_unsafe` (CI run 52025460421).
                    let event = &*event.as_ptr().cast::<MPChangePlaybackPositionCommandEvent>();
                    let position = event.positionTime();
                    cb(MediaCommand::SeekTo(position.max(0.0)));
                    command_status()
                },
            );
            let block: RcBlock<
                dyn Fn(NonNull<MPRemoteCommandEvent>) -> MPRemoteCommandHandlerStatus,
            > = block;
            targets.push(seek.addTargetWithHandler(&block));
        }
        // Encourage the compiler not to warn about the unused import when
        // building for macOS with different feature sets.
        let _ = std::mem::size_of::<MPRemoteCommand>();
        Some(Self {
            shared,
            targets: Mutex::new(targets),
        })
    }

    pub fn update(&self, info: &MediaInfo) {
        self.shared.set(info.clone());
        let center = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
        if !info.available {
            unsafe {
                center.setNowPlayingInfo(None);
                center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            }
            return;
        }
        let title = NSString::from_str(&info.title);
        let artist = NSString::from_str(&info.artist);
        let album = NSString::from_str(&info.album);
        let duration = NSNumber::new_f64(info.duration.max(0.0));
        let elapsed = NSNumber::new_f64(info.position.max(0.0));
        let rate = NSNumber::new_f64(if info.playing { 1.0 } else { 0.0 });
        let objects: Vec<Retained<AnyObject>> = vec![
            unsafe { Retained::cast_unchecked::<AnyObject>(title) },
            unsafe { Retained::cast_unchecked::<AnyObject>(artist) },
            unsafe { Retained::cast_unchecked::<AnyObject>(album) },
            unsafe { Retained::cast_unchecked::<AnyObject>(duration) },
            unsafe { Retained::cast_unchecked::<AnyObject>(elapsed) },
            unsafe { Retained::cast_unchecked::<AnyObject>(rate) },
        ];
        // `AnyObject` itself implements no `AsRef`, so the `Retained<T>: AsRef`
        // forwarding impl does not apply — go through `Deref` instead.
        let object_refs: Vec<&AnyObject> = objects.iter().map(|obj| &**obj).collect();
        // The MPMediaItemProperty* / MPNowPlayingInfoProperty* keys are
        // extern statics — reading them is unsafe outside an unsafe block
        // (E0133 on every macOS run before this).
        let keys: [&'static NSString; 6] = unsafe {
            [
                MPMediaItemPropertyTitle,
                MPMediaItemPropertyArtist,
                MPMediaItemPropertyAlbumTitle,
                MPMediaItemPropertyPlaybackDuration,
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                MPNowPlayingInfoPropertyPlaybackRate,
            ]
        };
        let dict = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &object_refs);
        unsafe {
            center.setNowPlayingInfo(Some(&dict));
            center.setPlaybackState(if info.playing {
                MPNowPlayingPlaybackState::Playing
            } else {
                MPNowPlayingPlaybackState::Paused
            });
        }
    }

    pub fn shutdown(&self) {
        self.shared.set(MediaInfo::default());
        let center = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
        unsafe {
            center.setNowPlayingInfo(None);
            center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
        }
        if let Ok(mut targets) = self.targets.lock() {
            targets.clear();
        }
    }
}
