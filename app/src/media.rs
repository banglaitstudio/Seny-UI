//! Spotify (or any player) through the Windows media session, and timed lyrics.

use crate::shared::{clock, Shared};
use crate::win::{data_dir, log};
use seny_core::data::{Lyric, Media};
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

#[derive(Debug)]
pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    Seek(f64),
    Shuffle,
    Repeat,
    /// Spotify only, look for lyrics
    Setup(bool, bool),
}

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

pub fn get(url: &str, q: &[(&str, &str)]) -> std::result::Result<serde_json::Value, String> {
    use std::sync::OnceLock;
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    let a = A.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .user_agent(concat!("SenyUI/", env!("CARGO_PKG_VERSION")))
            .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into()
    });
    let mut r = a.get(url);
    for (k, v) in q {
        r = r.query(k, v);
    }
    let s = r.call().map_err(|e| e.to_string())?.body_mut().read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| e.to_string())
}

/// "Song - Remastered 2011 (feat. X)" is filed under "Song".
fn plain(t: &str) -> String {
    let mut s = t.to_string();
    for (a, b) in [('(', ')'), ('[', ']')] {
        while let Some(i) = s.find(a) {
            match s[i..].find(b) {
                Some(j) => s.replace_range(i..i + j + 1, ""),
                None => break,
            }
        }
    }
    s.split(" - ").next().unwrap_or(&s).trim().to_string()
}

pub fn parse_lrc(s: &str) -> Vec<Lyric> {
    let mut v = vec![];
    let mut shift = 0.0;
    for l in s.lines() {
        let mut rest = l.trim();
        let mut at = vec![];
        while let Some(r) = rest.strip_prefix('[') {
            let Some((tag, tail)) = r.split_once(']') else { break };
            if let Some(o) = tag.strip_prefix("offset:") {
                shift = o.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            } else if let Some((m, s)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (m.trim().parse::<f64>(), s.trim().parse::<f64>()) {
                    at.push(m * 60.0 + s);
                }
            }
            rest = tail.trim_start();
        }
        v.extend(at.into_iter().map(|t| Lyric { at: t, text: rest.trim().to_string() }));
    }
    v.iter_mut().for_each(|l| l.at = (l.at - shift).max(0.0));
    v.sort_by(|a, b| a.at.total_cmp(&b.at));
    v
}

fn find_lyrics(title: &str, artist: &str, album: &str, dur: f64) -> Vec<Lyric> {
    let h = seny_core::ui::id(&format!("{title}|{artist}|{}", dur as i64));
    let f = data_dir().join("lyrics").join(format!("{h:016x}.lrc"));
    if let Ok(s) = std::fs::read_to_string(&f) {
        return parse_lrc(&s);
    }
    let synced = |v: &serde_json::Value| v.get("syncedLyrics").and_then(|s| s.as_str()).filter(|s| !s.trim().is_empty()).map(String::from);
    let d = format!("{}", dur.round() as i64);
    let mut offline = false;
    let first = artist.split([',', ';', '&']).next().unwrap_or(artist).trim().to_string();
    let mut hit = match get("https://lrclib.net/api/get", &[("track_name", title), ("artist_name", artist), ("album_name", album), ("duration", &d)]) {
        Ok(v) => synced(&v),
        Err(e) => {
            offline = !e.contains("404");
            None
        }
    };
    if hit.is_none() {
        match get("https://lrclib.net/api/search", &[("track_name", &plain(title)), ("artist_name", &first)]) {
            Ok(v) => {
                offline = false;
                hit = v.as_array().and_then(|a| {
                    a.iter()
                        .filter_map(|x| {
                            let off = (x.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0) - dur).abs();
                            // Another length means another recording, and the times would drift.
                            (dur < 1.0 || off < 4.0).then(|| synced(x).map(|s| (off, s))).flatten()
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|x| x.1)
                });
            }
            Err(e) => {
                offline = true;
                log(&format!("lyrics: {e}"));
            }
        }
    }
    if !offline {
        // Misses are stored too, so a song is only looked up once.
        let _ = std::fs::create_dir_all(data_dir().join("lyrics"));
        let _ = std::fs::write(&f, hit.as_deref().unwrap_or(""));
    }
    hit.map(|s| parse_lrc(&s)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lrc() {
        let v = parse_lrc("[ar:X]\n[offset:500]\n[00:10.50][01:02.00] twice\n[00:05.00]\nno time");
        assert_eq!(v.iter().map(|l| (l.at, l.text.as_str())).collect::<Vec<_>>(), [(4.5, ""), (10.0, "twice"), (61.5, "twice")]);
    }
    /// Needs a connection: cargo test -- --ignored
    #[test]
    #[ignore]
    fn https_works() {
        let u = std::env::var("SENY_TEST_URL").unwrap_or("https://lrclib.net/api/search?q=test".into());
        get(&u, &[]).unwrap();
    }
    #[test]
    fn titles() {
        assert_eq!(plain("Song - Remastered 2011"), "Song");
        assert_eq!(plain("Song (feat. A) [Live]"), "Song");
        assert_eq!(plain("Odd (title"), "Odd (title");
    }
}
