//! Windows SMTC backend.

use std::ffi::c_void;

use tauri::{AppHandle, Manager};
use windows::core::{factory, Interface, RuntimeName, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

use super::{MediaCallback, MediaCommand, MediaInfo};

/// Allows `windows::core::factory` to activate the WinRT runtime class.
struct SmtcRuntimeClass;
impl RuntimeName for SmtcRuntimeClass {
    const NAME: &'static str = "Windows.Media.SystemMediaTransportControls";
}

pub struct MediaControl {
    smtc: SystemMediaTransportControls,
}

fn raw_hwnd(app: &AppHandle) -> Option<*mut c_void> {
    let window = app.get_webview_window("main")?;
    let handle = window.hwnd().ok()?;
    // tauri re-exports a windows crate HWND; take the raw pointer so we can
    // convert across windows crate versions.
    let raw = handle.0 as *mut c_void;
    Some(raw)
}

fn ticks(seconds: f64) -> i64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * 10_000_000.0).round().min(i64::MAX as f64) as i64
}

impl MediaControl {
    pub fn init(app: &AppHandle, callback: MediaCallback) -> Option<Self> {
        let raw = raw_hwnd(app)?;
        let hwnd = HWND(raw);
        let interop: ISystemMediaTransportControlsInterop =
            factory::<SmtcRuntimeClass, ISystemMediaTransportControlsInterop>().ok()?;
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd) }.ok()?;

        let _ = smtc.SetIsEnabled(true);
        let _ = smtc.SetIsPlayEnabled(true);
        let _ = smtc.SetIsPauseEnabled(true);
        let _ = smtc.SetIsStopEnabled(true);
        let _ = smtc.SetIsNextEnabled(true);
        let _ = smtc.SetIsPreviousEnabled(true);

        let handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_sender, args| {
            if let Ok(args) = args.ok() {
                if let Ok(button) = args.Button() {
                    let cmd = match button {
                        SystemMediaTransportControlsButton::Play => Some(MediaCommand::Play),
                        SystemMediaTransportControlsButton::Pause => Some(MediaCommand::Pause),
                        SystemMediaTransportControlsButton::Stop => Some(MediaCommand::Stop),
                        SystemMediaTransportControlsButton::Next => Some(MediaCommand::Next),
                        SystemMediaTransportControlsButton::Previous => {
                            Some(MediaCommand::Previous)
                        }
                        _ => None,
                    };
                    if let Some(cmd) = cmd {
                        callback(cmd);
                    }
                }
            }
            Ok(())
        });
        let _ = smtc.ButtonPressed(&handler);
        Some(Self { smtc })
    }

    pub fn update(&self, info: &MediaInfo) {
        let status = if !info.available {
            MediaPlaybackStatus::Stopped
        } else if info.playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        };
        let _ = self.smtc.SetPlaybackStatus(status);
        if !info.available {
            if let Ok(updater) = self.smtc.DisplayUpdater() {
                let _ = updater.ClearAll();
                let _ = updater.Update();
            }
            return;
        }
        if let Ok(updater) = self.smtc.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Music);
            if let Ok(props) = updater.MusicProperties() {
                let _ = props.SetTitle(&HSTRING::from(info.title.as_str()));
                let _ = props.SetArtist(&HSTRING::from(info.artist.as_str()));
                let _ = props.SetAlbumTitle(&HSTRING::from(info.album.as_str()));
            }
            let _ = updater.Update();
        }
        if let Ok(timeline) = SystemMediaTransportControlsTimelineProperties::new() {
            let _ = timeline.SetStartTime(TimeSpan { Duration: 0 });
            let _ = timeline.SetEndTime(TimeSpan {
                Duration: ticks(info.duration),
            });
            let _ = timeline.SetPosition(TimeSpan {
                Duration: ticks(info.position),
            });
            let _ = self.smtc.UpdateTimelineProperties(&timeline);
        }
    }

    pub fn shutdown(&self) {
        let _ = self.smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.smtc.SetIsEnabled(false);
    }
}

#[allow(dead_code)]
fn _assert_send_sync() {
    fn check<T: Send + Sync>() {}
    // SystemMediaTransportControls is agile (WinRT) but windows-rs marks the
    // wrapper Send+Sync via its interface macro; this is a compile check only
    // when the wrapper is stored in AppState behind a mutex.
    let _ = std::any::type_name::<SystemMediaTransportControls>();
    let _ = check::<MediaCallback>;
}

#[allow(dead_code)]
fn _unused_interface_trait<T: Interface>() {}
