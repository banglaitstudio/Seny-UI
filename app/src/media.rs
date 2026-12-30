//! Spotify (or any player) through the Windows media session, and timed lyrics.

use crate::lyrics::find_lyrics;
use crate::shared::{clock, Shared};
pub use crate::shared::Player as Cmd;
use crate::win::log;
use seny_core::data::Media;
use seny_core::gfx::decode;
use seny_core::tiny_skia::Pixmap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;
use windows::core::{Result, HSTRING};
use windows::Media::Control::*;
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

fn is_spotify(id: &str) -> bool {
    id.to_lowercase().contains("spotify")
}

fn choose(m: &GlobalSystemMediaTransportControlsSessionManager, only: bool) -> Option<(GlobalSystemMediaTransportControlsSession, String)> {
    let id = |s: &GlobalSystemMediaTransportControlsSession| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
    let all: Vec<_> = m.GetSessions().ok()?.into_iter().collect();
    let playing = |s: &GlobalSystemMediaTransportControlsSession| {
        s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
    };
    let spot = all.iter().find(|s| is_spotify(&id(s))).cloned();
    if only {
        return spot.map(|s| (s, "Spotify".into()));
    }
    // Whoever is actually playing wins, Spotify first.
    let s = spot
        .clone()
        .filter(playing)
        .or_else(|| all.iter().find(|s| playing(s)).cloned())
        .or(spot)
        .or_else(|| m.GetCurrentSession().ok())?;
    let n = id(&s);
    Some((s, if is_spotify(&n) { "Spotify".into() } else { n }))
}

fn cover(r: IRandomAccessStreamReference, spotify: bool) -> Result<Option<Pixmap>> {
    let s = r.OpenReadAsync()?.join()?;
    let n = s.Size()? as u32;
    if n == 0 || n > 20_000_000 {
        return Ok(None);
    }
    let rd = DataReader::CreateDataReader(&s)?;
    rd.LoadAsync(n)?.join()?;
    let mut v = vec![0u8; n as usize];
    rd.ReadBytes(&mut v)?;
    Ok(decode(&v, 640).map(|p| if spotify { trim(p) } else { p }))
}

/// Spotify pads its 300 px covers and prints its name below them. Cut that away.
fn trim(p: Pixmap) -> Pixmap {
    let at = |x: u32, y: u32| p.pixel(x, y).map_or(255, |c| c.alpha());
    if p.width() == 300 && p.height() == 300 && at(8, 150) < 10 && at(292, 150) < 10 {
        if let Some(q) = seny_core::tiny_skia::IntRect::from_xywh(33, 0, 234, 234).and_then(|r| p.clone_rect(r)) {
            return q;
        }
    }
    p
}

pub fn run(sh: Arc<Shared>, rx: Receiver<Cmd>) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let mut told = false;
    let mgr = loop {
        match GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|o| o.join()) {
            Ok(m) => break m,
            Err(e) => {
                if !std::mem::replace(&mut told, true) {
                    log(&format!("media session: {e}"));
                }
                // Keep the queue empty while Windows is not ready.
                std::thread::sleep(Duration::from_secs(20));
                while rx.try_recv().is_ok() {}
                if sh.quit.load(Ordering::Relaxed) {
                    return;
                }
            }
        }
    };
    let (mut only, mut lyrics) = (false, true);
    let mut song = String::new();
    let mut art_tries = 0;
    let mut m = Media::default();
    let mut asked = String::new();
    loop {
        let sess = choose(&mgr, only);
        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok(c) => {
                if let Cmd::Setup(o, l) = c {
                    only = o;
                    if lyrics != l {
                        lyrics = l;
                        asked.clear();
                    }
                } else if let Some((s, _)) = &sess {
                    let r = act(s, &c, &m);
                    if let Err(e) = r {
                        log(&format!("{c:?}: {e}"));
                    }
                }
                // Give the player a moment to react before reading it again.
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let old = (m.present, m.playing, m.position, m.stamp, m.shuffle, m.repeat, song.clone(), m.cover.is_some());
        match sess {
            Some((s, app)) => {
                let spot = app == "Spotify";
                if let Err(e) = read(&s, &mut m, &mut song, &mut art_tries, spot) {
                    // The player may close between two calls.
                    m.present = false;
                    if song != "error" {
                        song = "error".into();
                        log(&format!("player: {e}"));
                    }
                }
                m.app = app;
            }
            None => {
                m = Media::default();
                song.clear();
            }
        }
        let new = (m.present, m.playing, m.position, m.stamp, m.shuffle, m.repeat, song.clone(), m.cover.is_some());
        if new != old {
            let fresh = song != old.6;
            sh.edit(|l| {
                let (ly, st) = (l.media.lyrics.clone(), l.media.lyrics_state);
                l.media = m.clone();
                if !fresh {
                    l.media.lyrics = ly;
                    l.media.lyrics_state = st;
                }
            });
        }
        if m.present && asked != song {
            asked = song.clone();
            if lyrics && !m.title.is_empty() {
                let (sh, key, t, a, al, d) = (sh.clone(), song.clone(), m.title.clone(), m.artist.clone(), m.album.clone(), m.duration);
                sh.edit(|l| l.media.lyrics_state = "loading");
                std::thread::spawn(move || {
                    let v = find_lyrics(&t, &a, &al, d);
                    sh.edit(|l| {
                        // The song may have changed while we were asking.
                        if key == format!("{}\n{}\n{}", l.media.title, l.media.artist, l.media.duration as i64) || (l.media.title == t && l.media.artist == a) {
                            l.media.lyrics_state = if v.is_empty() { "none" } else { "synced" };
                            l.media.lyrics = Arc::new(v);
                        }
                    });
                });
            } else if !lyrics {
                sh.edit(|l| {
                    l.media.lyrics = Arc::default();
                    l.media.lyrics_state = "";
                });
            }
        }
    }
}

fn act(s: &GlobalSystemMediaTransportControlsSession, c: &Cmd, m: &Media) -> Result<()> {
    match c {
        Cmd::PlayPause => s.TryTogglePlayPauseAsync()?.join()?,
        Cmd::Next => s.TrySkipNextAsync()?.join()?,
        Cmd::Prev => s.TrySkipPreviousAsync()?.join()?,
        Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t.max(0.0) * 1e7) as i64)?.join()?,
        Cmd::Shuffle => s.TryChangeShuffleActiveAsync(!m.shuffle)?.join()?,
        Cmd::Repeat => {
            let n = [MediaPlaybackAutoRepeatMode::List, MediaPlaybackAutoRepeatMode::Track, MediaPlaybackAutoRepeatMode::None][m.repeat.min(2) as usize];
            s.TryChangeAutoRepeatModeAsync(n)?.join()?
        }
        Cmd::Setup(..) => true,
    };
    Ok(())
}

fn read(s: &GlobalSystemMediaTransportControlsSession, m: &mut Media, song: &mut String, tries: &mut u32, spotify: bool) -> Result<()> {
    let i = s.GetPlaybackInfo()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    m.shuffle = i.IsShuffleActive().and_then(|v| v.Value()).unwrap_or(false);
    m.repeat = match i.AutoRepeatMode().and_then(|v| v.Value()) {
        Ok(MediaPlaybackAutoRepeatMode::List) => 1,
        Ok(MediaPlaybackAutoRepeatMode::Track) => 2,
        _ => 0,
    };
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let g = |h: Result<HSTRING>| h.map(|h| h.to_string()).unwrap_or_default();
    let (title, artist, album) = (g(p.Title()), g(p.Artist()), g(p.AlbumTitle()));
    let t = s.GetTimelineProperties()?;
    let dur = (t.EndTime()?.Duration - t.StartTime()?.Duration) as f64 / 1e7;
    let mut pos = t.Position()?.Duration as f64 / 1e7;
    let now = clock();
    if playing {
        // The player reports now and then; count on from its last report.
        let ago = (chrono::Utc::now().timestamp_micros() * 10 + 116_444_736_000_000_000 - t.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if (0.0..36_000.0).contains(&ago) {
            pos += ago;
        }
    }
    let key = format!("{title}\n{artist}\n{}", dur as i64);
    let changed = key != *song;
    if changed {
        *song = key;
        *tries = 0;
        m.cover = None;
        m.lyrics = Arc::default();
        m.lyrics_state = "";
    }
    if m.cover.is_none() && *tries < 8 {
        // Covers often arrive a moment after the title.
        *tries += 1;
        if let Ok(r) = p.Thumbnail() {
            m.cover = cover(r, spotify).unwrap_or(None).map(Arc::new);
        }
    }
    // Small disagreements are rounding. Following them would make lyrics twitch.
    if changed || !m.present || playing != m.playing || (m.pos(now) - pos).abs() > 0.4 {
        m.position = pos.max(0.0);
        m.stamp = now;
    }
    m.present = !title.is_empty() || !artist.is_empty();
    m.playing = playing;
    (m.title, m.artist, m.album, m.duration) = (title, artist, album, dur.max(0.0));
    Ok(())
}
