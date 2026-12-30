//! Timed lyrics, and the small web client they share with the weather.

use crate::win::{data_dir, log};
use seny_core::data::Lyric;
use std::time::Duration;

fn agent() -> &'static ureq::Agent {
    use std::sync::OnceLock;
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .user_agent(concat!("SenyUI/", env!("CARGO_PKG_VERSION")))
            .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into()
    })
}

pub fn get(url: &str, q: &[(&str, &str)]) -> std::result::Result<serde_json::Value, String> {
    let mut r = agent().get(url);
    for (k, v) in q {
        r = r.query(k, v);
    }
    let s = r.call().map_err(|e| e.to_string())?.body_mut().read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| e.to_string())
}

/// A picture from the web, up to 10 MB.
#[cfg(target_os = "macos")]
pub fn bytes(url: &str) -> std::result::Result<Vec<u8>, String> {
    agent().get(url).call().map_err(|e| e.to_string())?.body_mut().read_to_vec().map_err(|e| e.to_string())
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

pub fn find_lyrics(title: &str, artist: &str, album: &str, dur: f64) -> Vec<Lyric> {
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
