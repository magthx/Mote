//! What Windows says is playing (Spotify, browsers, ...). Asked on a short-lived thread so the UI never waits.

use std::sync::Mutex;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;

#[derive(Clone, Default)]
pub struct Track {
    pub title: String,
    pub artist: String,
}

/// (a request is running, answered at least once, what is playing)
static STATE: Mutex<(bool, bool, Option<Track>)> = Mutex::new((false, false, None));

/// Last answer and whether the first one is still pending. Starts a new request if none is running.
pub fn get() -> (Option<Track>, bool) {
    let Ok(mut state) = STATE.lock() else { return (None, false) };
    if !state.0 {
        state.0 = true;
        std::thread::spawn(|| {
            let track = current().ok();
            if let Ok(mut state) = STATE.lock() {
                *state = (false, true, track);
            }
        });
    }
    (state.2.clone(), !state.1)
}

/// Errors when no player has a session.
fn current() -> windows::core::Result<Track> {
    let session = Manager::RequestAsync()?.join()?.GetCurrentSession()?;
    let info = session.TryGetMediaPropertiesAsync()?.join()?;
    // One line each: a long name must not push the other out of the widget.
    let short = |s: String| match s.char_indices().nth(30) {
        Some((end, _)) => format!("{}…", &s[..end]),
        None => s,
    };
    Ok(Track { title: short(info.Title()?.to_string_lossy()), artist: short(info.Artist()?.to_string_lossy()) })
}
