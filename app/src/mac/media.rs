//! Spotify and Apple Music, asked through the scripting every Mac player
//! supports. One small helper keeps asking; commands are sent one by one.

use crate::lyrics::{find_lyrics, get};
pub use crate::shared::Player as Cmd;
use crate::shared::{clock, Shared};
use crate::win::log;
use seny_core::data::Media;
use seny_core::gfx::decode;
use seny_core::tiny_skia::Pixmap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Prints one line of JSON a second. Never starts a player, and ends by
/// itself when we are gone.
const WATCH: &str = r#"
ObjC.import('Foundation');
ObjC.bindFunction('getppid', ['int', []]);
const first = $.getppid();
function app(n) { try { const a = Application(n); return a.running() ? a : null; } catch (e) { return null; } }
function spotify() {
  const a = app('Spotify'); if (!a) return null;
  const s = a.playerState(); if (s === 'stopped') return {app: 'Spotify', playing: false};
  const t = a.currentTrack;
  return {app: 'Spotify', playing: s === 'playing', title: t.name(), artist: t.artist(), album: t.album(), duration: t.duration() / 1000,
    position: a.playerPosition(), shuffle: a.shuffling(), repeat: a.repeating() ? 1 : 0, art: t.artworkUrl()};
}
function music() {
  const a = app('Music'); if (!a) return null;
  const s = a.playerState(); if (s === 'stopped') return {app: 'Music', playing: false};
  const t = a.currentTrack;
  return {app: 'Music', playing: s === 'playing', title: t.name(), artist: t.artist(), album: t.album(), duration: t.duration(),
    position: a.playerPosition(), shuffle: a.shuffleEnabled(), repeat: ({off: 0, all: 1, one: 2})[a.songRepeat()] || 0, art: ''};
}
function run() {
  const out = $.NSFileHandle.fileHandleWithStandardOutput;
  while ($.getppid() === first) {
    const v = [];
    for (const f of [spotify, music]) { try { const m = f(); if (m) v.push(m); } catch (e) { v.push({error: String(e)}); } }
    out.writeData($(JSON.stringify(v) + '\n').dataUsingEncoding(4));
    delay(v.length ? 1 : 3);
  }
}
"#;

struct Watch(Child, Arc<Mutex<Option<serde_json::Value>>>);

impl Watch {
    fn start(sh: &Arc<Shared>) -> Option<Self> {
        let mut c = Command::new("/usr/bin/osascript").args(["-l", "JavaScript", "-e", WATCH]).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).spawn().ok()?;
        let out = BufReader::new(c.stdout.take()?);
        let last = Arc::new(Mutex::new(None));
        let (l, _sh) = (last.clone(), sh.clone());
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if let (Ok(v), Ok(mut l)) = (serde_json::from_str(&line), l.lock()) {
                    *l = Some(v);
                }
            }
        });
        Some(Self(c, last))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The player to follow: whoever is playing, Spotify first.
pub fn choose(v: &serde_json::Value, only: bool) -> Option<&serde_json::Value> {
    let all: Vec<&serde_json::Value> = v.as_array()?.iter().filter(|m| m.get("title").is_some() && !(only && m["app"] != "Spotify")).collect();
    all.iter().find(|m| m["playing"] == true).or(all.first()).copied()
}

pub fn script(app: &str, c: &Cmd, m: &Media) -> Option<String> {
    let spotify = app == "Spotify";
    let line = match c {
        Cmd::PlayPause => "playpause".into(),
        Cmd::Next => "next track".into(),
        Cmd::Prev => "previous track".into(),
        Cmd::Seek(t) => format!("set player position to {:.2}", t.max(0.0)),
        Cmd::Shuffle if spotify => "set shuffling to not shuffling".into(),
        Cmd::Shuffle => "set shuffle enabled to not shuffle enabled".into(),
        Cmd::Repeat if spotify => "set repeating to not repeating".into(),
        Cmd::Repeat => format!("set song repeat to {}", ["all", "one", "off"][m.repeat.min(2) as usize]),
        Cmd::Setup(..) => return None,
    };
    // An unknown name would make macOS ask where the app is.
    matches!(app, "Spotify" | "Music").then(|| format!("tell application \"{app}\" to {line}"))
}

fn art(m: &serde_json::Value) -> Option<Pixmap> {
    let text = |k: &str| m[k].as_str().unwrap_or_default().to_string();
    let mut url = text("art");
    if url.is_empty() {
        // Apple Music does not hand out covers as links; its shop does.
        let q = format!("{} {}", text("artist"), text("album"));
        let r = get("https://itunes.apple.com/search", &[("term", &q), ("entity", "album"), ("limit", "1")]).ok()?;
        url = r["results"][0]["artworkUrl100"].as_str()?.replace("100x100", "600x600");
    }
    if !url.starts_with("https://") {
        return None;
    }
    decode(&crate::lyrics::bytes(&url).ok()?, 640)
}

pub fn run(sh: Arc<Shared>, rx: Receiver<Cmd>) {
    let mut watch = Watch::start(&sh);
    let (mut only, mut lyrics) = (false, true);
    let (mut song, mut asked) = (String::new(), String::new());
    let mut m = Media::default();
    let mut told = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Cmd::Setup(o, l)) => {
                only = o;
                if lyrics != l {
                    lyrics = l;
                    asked.clear();
                }
            }
            Ok(c) => {
                if let Some(s) = script(&m.app, &c, &m) {
                    let r = Command::new("/usr/bin/osascript").args(["-e", &s]).output();
                    if let Ok(o) = r {
                        if !o.status.success() {
                            log(&format!("{c:?}: {}", String::from_utf8_lossy(&o.stderr).trim()));
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if sh.quit.load(Ordering::Relaxed) {
            return;
        }
        if watch.as_mut().is_none_or(|w| w.0.try_wait().is_ok_and(|e| e.is_some())) {
            std::thread::sleep(Duration::from_secs(5));
            watch = Watch::start(&sh);
        }
        let Some(v) = watch.as_ref().and_then(|w| w.1.lock().ok().and_then(|mut l| l.take())) else { continue };
        if let (false, Some(e)) = (told, v.as_array().and_then(|a| a.iter().find_map(|x| x["error"].as_str()))) {
            // Most often the person said no when macOS asked.
            told = true;
            log(&format!("player: {e}"));
        }
        let old = (m.present, m.playing, m.position, m.stamp, m.shuffle, m.repeat);
        let mut fresh = false;
        match choose(&v, only) {
            Some(p) => {
                let text = |k: &str| p[k].as_str().unwrap_or_default().to_string();
                let (now, pos, dur) = (clock(), p["position"].as_f64().unwrap_or(0.0), p["duration"].as_f64().unwrap_or(0.0));
                let playing = p["playing"] == true;
                let key = format!("{}\n{}\n{}", text("title"), text("artist"), dur as i64);
                fresh = key != song;
                if fresh {
                    song = key;
                    m = Media { title: text("title"), artist: text("artist"), album: text("album"), duration: dur, ..Media::default() };
                }
                // Small disagreements are rounding. Following them would make lyrics twitch.
                if fresh || !m.present || playing != m.playing || (m.pos(now) - pos).abs() > 0.6 {
                    (m.position, m.stamp) = (pos.max(0.0), now);
                }
                m.app = text("app");
                (m.present, m.playing) = (true, playing);
                (m.shuffle, m.repeat) = (p["shuffle"] == true, p["repeat"].as_u64().unwrap_or(0) as _);
                if fresh {
                    // The cover comes from the web, so it may take a moment.
                    let (sh, p, key) = (sh.clone(), p.clone(), song.clone());
                    std::thread::spawn(move || {
                        if let Some(c) = art(&p) {
                            sh.edit(|l| {
                                if key == format!("{}\n{}\n{}", l.media.title, l.media.artist, l.media.duration as i64) {
                                    l.media.cover = Some(Arc::new(c));
                                }
                            });
                        }
                    });
                }
            }
            None => {
                if m.present {
                    fresh = true;
                }
                m = Media::default();
                song.clear();
            }
        }
        if fresh || (m.present, m.playing, m.position, m.stamp, m.shuffle, m.repeat) != old {
            sh.edit(|l| {
                let (ly, st, cv) = (l.media.lyrics.clone(), l.media.lyrics_state, l.media.cover.clone());
                l.media = m.clone();
                if !fresh {
                    (l.media.lyrics, l.media.lyrics_state, l.media.cover) = (ly, st, cv);
                }
            });
        }
        if m.present && asked != song {
            asked = song.clone();
            if lyrics && !m.title.is_empty() {
                let (sh, t, a, al, d) = (sh.clone(), m.title.clone(), m.artist.clone(), m.album.clone(), m.duration);
                sh.edit(|l| l.media.lyrics_state = "loading");
                std::thread::spawn(move || {
                    let v = find_lyrics(&t, &a, &al, d);
                    sh.edit(|l| {
                        // The song may have changed while we were asking.
                        if l.media.title == t && l.media.artist == a {
                            l.media.lyrics_state = if v.is_empty() { "none" } else { "synced" };
                            l.media.lyrics = Arc::new(v);
                        }
                    });
                });
            } else if !lyrics {
                sh.edit(|l| (l.media.lyrics, l.media.lyrics_state) = (Arc::default(), ""));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_whoever_plays() {
        let v = serde_json::json!([{"app":"Spotify","playing":false,"title":"a"},{"app":"Music","playing":true,"title":"b"}]);
        assert_eq!(choose(&v, false).unwrap()["app"], "Music");
        assert_eq!(choose(&v, true).unwrap()["app"], "Spotify");
        assert!(choose(&serde_json::json!([{"app":"Music","playing":false}]), false).is_none());
    }
    #[test]
    fn only_known_players_are_scripted() {
        let m = Media::default();
        assert_eq!(script("Music", &Cmd::Repeat, &m).unwrap(), "tell application \"Music\" to set song repeat to all");
        assert!(script("Evil\" to quit", &Cmd::Next, &m).is_none());
    }
}
