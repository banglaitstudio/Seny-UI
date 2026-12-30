//! Weather from Open-Meteo, for a city the person typed in.

use crate::lyrics::get;
use crate::shared::*;
use crate::win::log;
use seny_core::data::Weather;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

pub enum Sky {
    Place(f64, f64, String),
    Find(String),
}

pub fn weather(sh: Arc<Shared>, rx: Receiver<Sky>) {
    let mut at: Option<(f64, f64, String)> = None;
    let mut wait = Duration::from_secs(1500);
    // A city we could not look up yet, for example without a connection.
    let mut later: Option<String> = None;
    loop {
        let got = match rx.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) if later.is_some() => Ok(Sky::Find(later.take().unwrap_or_default())),
            r => {
                later = None;
                r
            }
        };
        match got {
            Ok(Sky::Place(a, b, n)) => at = Some((a, b, n)),
            Ok(Sky::Find(q)) => {
                match get("https://geocoding-api.open-meteo.com/v1/search", &[("name", &q), ("count", "1"), ("language", "en")]) {
                    Ok(v) => match v.get("results").and_then(|r| r.get(0)) {
                        Some(r) => {
                            let f = |k: &str| r.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                            let n = r.get("name").and_then(|v| v.as_str()).unwrap_or(&q).to_string();
                            sh.send(Msg::City(n.clone(), f("latitude"), f("longitude")));
                            at = Some((f("latitude"), f("longitude"), n));
                        }
                        None => {
                            sh.send(Msg::NoCity(format!("No place called {q}")));
                            continue;
                        }
                    },
                    Err(e) => {
                        log(&format!("city: {e}"));
                        sh.send(Msg::NoCity("Could not reach Open-Meteo. Trying again in a minute".into()));
                        later = Some(q);
                        wait = Duration::from_secs(60);
                        continue;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        let Some((a, b, n)) = &at else { continue };
        if n.is_empty() {
            sh.edit(|l| l.weather = Weather::default());
            continue;
        }
        let q = [
            ("latitude", format!("{a:.4}")),
            ("longitude", format!("{b:.4}")),
            ("current", "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m".into()),
            ("daily", "temperature_2m_max,temperature_2m_min,sunrise,sunset".into()),
            ("timezone", "auto".into()),
            ("forecast_days", "1".into()),
        ];
        let q: Vec<(&str, &str)> = q.iter().map(|x| (x.0, x.1.as_str())).collect();
        match get("https://api.open-meteo.com/v1/forecast", &q) {
            Ok(v) => {
                let c = |k: &str| v.pointer(&format!("/current/{k}")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let d = |k: &str| v.pointer(&format!("/daily/{k}/0"));
                let mins = |k: &str| {
                    d(k).and_then(|x| x.as_str()).and_then(|s| s.split('T').nth(1)).and_then(|t| t.split_once(':')).map_or(0.0, |(h, m)| {
                        h.parse::<f64>().unwrap_or(0.0) * 60.0 + m.parse::<f64>().unwrap_or(0.0)
                    })
                };
                let w = Weather {
                    ok: true,
                    city: n.clone(),
                    temp: c("temperature_2m"),
                    feels: c("apparent_temperature"),
                    humidity: c("relative_humidity_2m"),
                    wind: c("wind_speed_10m"),
                    code: c("weather_code") as i32,
                    day: c("is_day") > 0.5,
                    hi: d("temperature_2m_max").and_then(|x| x.as_f64()).unwrap_or(0.0),
                    lo: d("temperature_2m_min").and_then(|x| x.as_f64()).unwrap_or(0.0),
                    sunrise: mins("sunrise"),
                    sunset: mins("sunset"),
                };
                sh.edit(|l| l.weather = w);
                wait = Duration::from_secs(1500);
            }
            Err(e) => {
                log(&format!("weather: {e}"));
                wait = Duration::from_secs(120);
            }
        }
    }
}


