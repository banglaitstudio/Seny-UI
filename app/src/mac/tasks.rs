//! Running apps with their names and icons. A Mac switches between apps, not
//! windows, so every app counts as one window here.

use crate::win::*;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_core_foundation::*;
use objc2_core_graphics::*;
use objc2_foundation::*;
use seny_core::tiny_skia::Pixmap;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Win {
    /// The process, which stands in for a window.
    pub h: isize,
    /// Path of the app.
    pub key: String,
    pub title: String,
}

#[derive(Default)]
pub struct Tasks {
    pub wins: Vec<Win>,
}

/// Safari lives on a sealed volume and reports that path. The Dock does not.
fn tidy(p: &str) -> String {
    if p.ends_with("/Safari.app") { "/Applications/Safari.app".into() } else { p.trim_end_matches('/').into() }
}

fn path_of(a: &NSRunningApplication) -> Option<String> {
    Some(tidy(&a.bundleURL()?.path()?.to_string()))
}

impl Tasks {
    /// Refreshes the list, front app first.
    pub fn scan(&mut self) {
        let f = foreground();
        self.wins = NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular && !a.isTerminated())
            .filter_map(|a| {
                let key = path_of(&a)?;
                let title = a.localizedName().map(|n| n.to_string()).unwrap_or_else(|| stem(&key));
                Some(Win { h: a.processIdentifier() as isize, key, title })
            })
            .collect();
        self.wins.sort_by_key(|w| w.h != f);
    }

    /// Displays hidden behind a full-size window. Apps in full screen have a
    /// Space of their own, so nothing of ours is in their way.
    pub fn cover(&self, mons: &[Mon], _front: isize) -> (Vec<bool>, Vec<bool>) {
        let mut cov = vec![false; mons.len()];
        let k = unit();
        for r in windows() {
            let (l, t, w, h) = (r.origin.x * k, r.origin.y * k, r.size.width * k, r.size.height * k);
            for (i, m) in mons.iter().enumerate() {
                let f = |v: i32| v as f64;
                // The Dock or a gap at the bottom may stay free.
                let room = 90.0 * k;
                cov[i] |= l <= f(m.r.left) + 2.0 && l + w >= f(m.r.right) - 2.0 && t <= f(m.r.top) + 4.0 * k && t + h >= f(m.r.bottom) - room;
            }
        }
        (cov, vec![false; mons.len()])
    }
}

/// Frames of the ordinary windows on screen, in points from the top left.
/// Needs no permission, unlike their titles and contents.
fn windows() -> Vec<CGRect> {
    let me = std::process::id() as i64;
    let opt = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(opt, 0) else { return vec![] };
    // SAFETY: the list holds one dictionary with string keys per window.
    let list = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(list) };
    let mut v = vec![];
    for d in list.iter() {
        // SAFETY: constant strings of the framework.
        let (layer, pid, bounds) = unsafe { (kCGWindowLayer, kCGWindowOwnerPID, kCGWindowBounds) };
        let num = |k: &CFString| d.get(k).and_then(|n| n.downcast::<CFNumber>().ok()).and_then(|n| n.as_i64());
        if num(layer) != Some(0) || num(pid) == Some(me) {
            continue;
        }
        let Some(b) = d.get(bounds).and_then(|b| b.downcast::<CFDictionary>().ok()) else { continue };
        let mut r = CGRect::ZERO;
        // SAFETY: writes one rectangle.
        if unsafe { CGRectMakeWithDictionaryRepresentation(Some(&b), &mut r) } {
            v.push(r);
        }
    }
    v
}

pub fn foreground() -> isize {
    NSWorkspace::sharedWorkspace().frontmostApplication().map_or(0, |a| a.processIdentifier() as isize)
}

fn app(h: isize) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(h as i32)
}

/// Asking Finder's launcher works from the background as well, and brings
/// back an app whose windows are closed, just like the Dock does.
pub fn activate(h: isize) {
    if let Some(p) = app(h).and_then(|a| path_of(&a)) {
        launch(&p);
    }
}

pub fn minimise(h: isize) {
    if let Some(a) = app(h) {
        a.hide();
    }
}

pub fn close(h: isize) {
    if let Some(a) = app(h) {
        a.terminate();
    }
}

pub fn launch(key: &str) {
    crate::shell::open(key);
}

fn stem(p: &str) -> String {
    Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The name an app shows, without the ending.
pub fn describe(p: &str) -> String {
    let n = NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str(p)).to_string();
    let n = n.strip_suffix(".app").unwrap_or(&n).to_string();
    if n.is_empty() { stem(p) } else { n }
}

/// Name and icon for an app. Slow, so it runs on the icon thread.
pub fn look_up(key: &str) -> (String, Option<Pixmap>) {
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(key));
    let mut r = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(128.0, 128.0));
    // SAFETY: the rectangle lives through the call; there are no hints.
    let img = unsafe { icon.CGImageForProposedRect_context_hints(&mut r, None, None) };
    (describe(key), img.and_then(|i| from_image(&i, 128, 128)).map(crop))
}

/// Mac icons leave a margin around the shape. In the bar that would make them
/// look smaller than they are.
fn crop(p: Pixmap) -> Pixmap {
    let (w, h) = (p.width() as i32, p.height() as i32);
    let solid = |x: i32, y: i32| p.pixel(x as u32, y as u32).is_some_and(|c| c.alpha() > 60);
    let clear = |n: i32| (0..w).all(|x| !solid(x, n) && !solid(x, h - 1 - n)) && (0..h).all(|y| !solid(n, y) && !solid(w - 1 - n, y));
    let n = (0..w / 6).take_while(|n| clear(*n)).count() as i32;
    seny_core::tiny_skia::IntRect::from_xywh(n, n, (w - 2 * n) as u32, (h - 2 * n) as u32).and_then(|r| p.clone_rect(r)).unwrap_or(p)
}

/// First frame of a picture or video, as Finder would show it.
pub fn thumbnail(p: &Path) -> Option<Pixmap> {
    let d = std::env::temp_dir().join(format!("seny-{:x}", seny_core::ui::id(&p.to_string_lossy())));
    std::fs::create_dir_all(&d).ok()?;
    let _ = Command::new("/usr/bin/qlmanage").args(["-t", "-s", "800", "-o"]).arg(&d).arg(p).output();
    let out = std::fs::read_dir(&d).ok()?.flatten().next().and_then(|e| std::fs::read(e.path()).ok()).and_then(|b| seny_core::gfx::decode(&b, 800));
    let _ = std::fs::remove_dir_all(&d);
    out
}

/// Apps kept in the Dock.
pub fn windows_pins() -> Vec<String> {
    let o = Command::new("/usr/bin/defaults").args(["export", "com.apple.dock", "-"]).output();
    let mut v = vec!["/System/Library/CoreServices/Finder.app".to_string()];
    if let Ok(o) = o {
        v.extend(dock_apps(&String::from_utf8_lossy(&o.stdout)).into_iter().map(|p| tidy(&p)).filter(|p| Path::new(p).exists()));
    }
    v
}

/// Reads the app paths out of the Dock's settings.
pub fn dock_apps(xml: &str) -> Vec<String> {
    let Some(i) = xml.find("<key>persistent-apps</key>") else { return vec![] };
    let part = &xml[i..];
    let part = &part[..part.find("<key>persistent-others</key>").unwrap_or(part.len())];
    let mut v: Vec<String> = vec![];
    for s in part.split("<key>_CFURLString</key>").skip(1) {
        let Some(u) = s.split_once("<string>").and_then(|(_, s)| s.split_once("</string>")).map(|(u, _)| u) else { continue };
        let u = u.replace("&amp;", "&");
        let p = unescape(u.strip_prefix("file://").unwrap_or(&u));
        let p = p.trim_end_matches('/').to_string();
        if p.ends_with(".app") && !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

/// "%20" back into a space.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let (mut o, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        o.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// Programs without a place in the Dock: process and path.
pub fn background() -> Vec<(u32, String)> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Accessory && a.processIdentifier() as u32 != std::process::id())
        .filter(|a| a.bundleIdentifier().is_some_and(|b| !b.to_string().starts_with("com.apple.")))
        .filter_map(|a| {
            let p = path_of(&a)?;
            // Helpers inside another app are not programs of their own.
            let inner = p.trim_end_matches(".app").contains(".app/");
            (!inner).then(|| (a.processIdentifier() as u32, p))
        })
        .collect()
}

pub fn quit(pid: u32) {
    close(pid as isize);
}

/// Unused on a Mac, but the shared code holds one.
pub struct Launcher;
impl Launcher {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_dock() {
        let x = "<key>persistent-apps</key><array><dict><key>file-data</key><dict><key>_CFURLString</key>\n<string>file:///System/Applications/System%20Settings.app/</string></dict></dict><dict><key>_CFURLString</key><string>file:///Applications/A&amp;B.app/</string></dict></array><key>persistent-others</key><key>_CFURLString</key><string>file:///Users/x/Downloads/</string>";
        assert_eq!(dock_apps(x), ["/System/Applications/System Settings.app", "/Applications/A&B.app"]);
        assert_eq!(unescape("100%"), "100%");
    }
}
