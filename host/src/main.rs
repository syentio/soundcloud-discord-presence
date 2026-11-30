//! SoundCloud -> Discord Rich Presence, native messaging host.
//!
//! Double-click: installs itself to %LOCALAPPDATA%\SoundCloudRPC, registers with
//! Chrome, Edge and Brave (per user, no admin), unpacks the bundled extension and
//! walks the user through "Load unpacked", copying each thing to paste.
//! `--uninstall`: removes that again.
//! `--update-files`: install without the dialog; the previous version runs this after an
//! auto-update (see update.rs).
//! Started by the browser extension: reads player state from stdin and shows it on
//! Discord as "Listening to SoundCloud". Exits when the browser closes the port;
//! Discord then clears the status because the pipe closes.

// No console window: double-clicking shows a dialog, and the browser talks over pipes.
#![windows_subsystem = "windows"]

mod ui;
mod update;

use serde_json::{json, Value};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "1576987978440380456"; // Discord app named "SoundCloud"
// Art asset uploaded to the Discord app (Rich Presence > Art Assets), from assets/icon-512.png.
const LOGO_ASSET: &str = "soundcloud";
const HOST_NAME: &str = "com.soundcloud_rpc.host";
// Add the Chrome Web Store ID here once the extension is published there.
const ALLOWED_ORIGINS: &[&str] = &["chrome-extension://jiedhbajhfcpfdmimbhibecchmnfbkif/"];
const REG_KEYS: &[&str] = &[
    r"HKCU\Software\Google\Chrome\NativeMessagingHosts",
    r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts",
    r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts",
];
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(10); // tab closed but browser still open
const SEEK_TOLERANCE: f64 = 2.0; // seconds of drift before we count it as a seek and resend
const MAX_MESSAGE: usize = 32 * 1024;

/// Minimal Discord IPC client (Windows named pipe).
struct Discord {
    pipe: Option<File>,
}

impl Discord {
    fn connect(&mut self) -> Result<(), String> {
        let pipe = (0..10)
            .find_map(|i| {
                let path = format!(r"\\.\pipe\discord-ipc-{i}");
                OpenOptions::new().read(true).write(true).open(path).ok()
            })
            .ok_or("Discord desktop app is not running")?;
        self.pipe = Some(pipe);
        let reply = self.call(0, json!({ "v": 1, "client_id": CLIENT_ID }))?;
        if reply["evt"] != "READY" {
            self.pipe = None;
            return Err(format!("Discord handshake failed: {reply}"));
        }
        Ok(())
    }

    fn call(&mut self, op: u32, payload: Value) -> Result<Value, String> {
        let pipe = self.pipe.as_mut().ok_or("not connected")?;
        let result = (|| -> io::Result<Value> {
            let data = payload.to_string().into_bytes();
            let mut frame = Vec::with_capacity(8 + data.len());
            frame.extend(op.to_le_bytes());
            frame.extend((data.len() as u32).to_le_bytes());
            frame.extend(data);
            pipe.write_all(&frame)?;
            let mut header = [0u8; 8];
            pipe.read_exact(&mut header)?;
            let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
            let mut body = vec![0u8; len];
            pipe.read_exact(&mut body)?;
            Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
        })();
        result.map_err(|e| {
            self.pipe = None; // Discord restarted; reconnect on next call
            format!("Discord pipe: {e}")
        })
    }

    /// `None` clears the status.
    fn set_activity(&mut self, activity: Option<&Value>) -> Result<Value, String> {
        if self.pipe.is_none() {
            self.connect()?;
        }
        let mut args = json!({ "pid": std::process::id() });
        if let Some(a) = activity {
            args["activity"] = a.clone();
        }
        let nonce = now().to_string();
        self.call(1, json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce }))
    }
}

#[derive(Debug)]
struct Track {
    title: String,
    artist: String,
    url: String,
    artist_url: Option<String>,
    artwork: Option<String>,
    pos: f64,
    dur: f64,
    playing: bool,
}

/// Identifies what is on screen: track url + computed start time.
type Key = (String, f64);

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

/// Messages come from a web page via the extension, so check every field before using it.
fn validate(v: &Value) -> Option<Track> {
    let s = |k: &str| v.get(k)?.as_str().map(String::from);
    let n = |k: &str| v.get(k)?.as_f64().filter(|x| (0.0..86400.0).contains(x));
    // Optional fields: absent or null is fine, anything else must pass the check.
    let opt = |k: &str, prefix: &str| match v.get(k) {
        None | Some(Value::Null) => Some(None),
        Some(a) => Some(Some(a.as_str().filter(|a| a.starts_with(prefix) && a.len() <= 512)?.to_string())),
    };
    Some(Track {
        title: s("title")?,
        artist: s("artist")?,
        url: s("url").filter(|u| u.starts_with("https://soundcloud.com/") && u.len() <= 512)?,
        artist_url: opt("artistUrl", "https://soundcloud.com/")?,
        artwork: opt("artwork", "https://")?,
        pos: n("pos")?,
        dur: n("dur")?,
        playing: v.get("playing")?.as_bool()?,
    })
}

/// Discord wants 2..128 characters.
fn fit(text: &str) -> String {
    let mut s: String = text.trim().chars().take(128).collect();
    while s.chars().count() < 2 {
        s.push('\u{200b}');
    }
    s
}

fn build(t: &Track, now: f64) -> Option<(Key, Value)> {
    if !t.playing {
        return None;
    }
    let start = now - t.pos;
    let mut a = json!({
        "type": 2, // "Listening to"
        "details": fit(&t.title),
        "state": fit(&t.artist),
        // Cover only, no small overlay icon: same clean card as Spotify.
        "assets": {
            "large_image": LOGO_ASSET, // replaced by the cover below when there is one
            "large_text": fit(&t.title),
        },
        "timestamps": { "start": start as i64 },
        // With the extension, this link plays the track at the second we're at (join.js).
        // Without it, the hash is ignored and it just opens the track.
        "buttons": [{ "label": "Listen along", "url": format!("{}#listen-along={}", t.url, start as i64) }],
        // Newer field: the title is clickable. No status_display_type, so the member list
        // says "Listening to SoundCloud" like Spotify's does.
        "details_url": t.url,
    });
    if t.dur > 0.0 {
        a["timestamps"]["end"] = json!((start + t.dur) as i64);
    }
    if let Some(art) = &t.artwork {
        a["assets"]["large_image"] = json!(art);
    }
    if let Some(u) = &t.artist_url {
        a["state_url"] = json!(u);
        a["buttons"].as_array_mut().unwrap().push(json!({ "label": "View artist", "url": u }));
    }
    Some(((t.url.clone(), start), a))
}

/// The same status without the newer fields, for Discord clients that reject them.
fn plain(a: &Value) -> Value {
    let mut a = a.clone();
    if let Some(o) = a.as_object_mut() {
        for k in ["details_url", "state_url"] {
            o.remove(k);
        }
    }
    a
}

fn changed(old: &Option<Key>, new: &Option<Key>) -> bool {
    match (old, new) {
        (Some(o), Some(n)) => o.0 != n.0 || (o.1 - n.1).abs() > SEEK_TOLERANCE,
        (o, n) => o.is_some() != n.is_some(),
    }
}

/// Logs go to stderr: stdout is the native messaging channel.
struct Presence {
    discord: Discord,
    key: Option<Key>,
    last_seen: Instant,
    last_obs: Option<(String, f64, bool)>,
    obs_time: f64,
}

impl Presence {
    fn new() -> Self {
        Presence { discord: Discord { pipe: None }, key: None, last_seen: Instant::now(), last_obs: None, obs_time: 0.0 }
    }

    /// When the position was last seen to change. If the page stops updating it
    /// (e.g. a throttled background tab), the start time stays put instead of drifting.
    fn observed_at(&mut self, t: &Track, now: f64) -> f64 {
        let obs = (t.url.clone(), t.pos, t.playing);
        if self.last_obs.as_ref() != Some(&obs) {
            self.last_obs = Some(obs);
            self.obs_time = now;
        }
        self.obs_time
    }

    fn update(&mut self, t: &Track) {
        self.last_seen = Instant::now();
        let at = self.observed_at(t, now());
        let built = build(t, at);
        let key = built.as_ref().map(|b| b.0.clone());
        if changed(&self.key, &key) {
            self.push(key, built.map(|b| b.1));
        }
    }

    fn tick(&mut self) {
        if self.key.is_some() && self.last_seen.elapsed() > HEARTBEAT_TIMEOUT {
            self.push(None, None);
        }
    }

    fn push(&mut self, key: Option<Key>, activity: Option<Value>) {
        let mut result = self.discord.set_activity(activity.as_ref());
        let rejected = matches!(&result, Ok(r) if r["evt"] == "ERROR");
        if let (true, Some(a)) = (rejected, &activity) {
            eprintln!("Discord rejected the status, retrying without the newer fields");
            result = self.discord.set_activity(Some(&plain(a)));
        }
        let status = match result {
            Err(e) => {
                eprintln!("{e}");
                report(&json!({ "discord": "error", "error": e }));
                self.key = None; // retry on next message
                return;
            }
            Ok(r) if r["evt"] == "ERROR" => {
                let e = format!("Discord rejected the status: {}", r["data"]["message"].as_str().unwrap_or("unknown error"));
                eprintln!("{e}");
                json!({ "discord": "error", "error": e })
            }
            Ok(_) => {
                match &activity {
                    Some(a) => eprintln!("Now: {} - {}", a["details"].as_str().unwrap(), a["state"].as_str().unwrap()),
                    None => eprintln!("Cleared"),
                }
                json!({ "discord": "connected" })
            }
        };
        report(&status);
        self.key = key;
    }
}

/// Tells the extension (popup) how Discord is doing. Same framing as read_frame.
fn report(msg: &Value) {
    let body = msg.to_string().into_bytes();
    let mut out = io::stdout().lock();
    let _ = out
        .write_all(&(body.len() as u32).to_le_bytes())
        .and_then(|_| out.write_all(&body))
        .and_then(|_| out.flush());
}

/// Native messaging frame: u32 little-endian length, then JSON.
fn read_frame(r: &mut impl Read) -> Option<Value> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).ok()?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return None;
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).ok()?;
    Some(serde_json::from_slice(&buf).unwrap_or(Value::Null))
}

fn run_host() {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        while let Some(msg) = read_frame(&mut stdin) {
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    update::check_in_background();
    let mut presence = Presence::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(msg) => {
                if let Some(t) = validate(&msg) {
                    presence.update(&t);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return, // browser closed the port
        }
        presence.tick();
    }
}

fn install_dir() -> Result<PathBuf, String> {
    env::var("LOCALAPPDATA").map(|d| PathBuf::from(d).join("SoundCloudRPC")).map_err(|e| e.to_string())
}

/// Runs a helper program without flashing a console window (this exe has none).
fn hidden(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn reg(args: &[&str]) -> Result<(), String> {
    let out = hidden("reg").args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn install() -> Result<PathBuf, String> {
    let dir = install_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = dir.join("SoundCloudRPC.exe");
    let me = env::current_exe().map_err(|e| e.to_string())?;
    let same = exe.exists() && me.canonicalize().ok() == exe.canonicalize().ok();
    if !same {
        fs::copy(&me, &exe).map_err(|e| format!("{e}\nClose your browser and run this again."))?;
    }
    let manifest = dir.join(format!("{HOST_NAME}.json"));
    let content = json!({
        "name": HOST_NAME,
        "description": "SoundCloud Discord Presence",
        "path": exe.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": ALLOWED_ORIGINS,
    });
    fs::write(&manifest, serde_json::to_string_pretty(&content).unwrap()).map_err(|e| e.to_string())?;
    let manifest = manifest.to_string_lossy();
    for key in REG_KEYS {
        reg(&["add", &format!(r"{key}\{HOST_NAME}"), "/ve", "/t", "REG_SZ", "/d", &manifest, "/f"])?;
    }
    // Unpack the bundled extension, replacing an older version so a reload updates it.
    let ext = dir.join("extension");
    let _ = fs::remove_dir_all(&ext);
    for (name, bytes) in EXTENSION_FILES {
        let path = ext.join(name);
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(&path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

/// The browser extension, built into the exe so people download only one file.
const EXTENSION_FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../../extension/manifest.json")),
    ("background.js", include_bytes!("../../extension/background.js")),
    ("content.js", include_bytes!("../../extension/content.js")),
    ("join.js", include_bytes!("../../extension/join.js")),
    ("popup.html", include_bytes!("../../extension/popup.html")),
    ("popup.css", include_bytes!("../../extension/popup.css")),
    ("popup.js", include_bytes!("../../extension/popup.js")),
    ("icons/icon16.png", include_bytes!("../../extension/icons/icon16.png")),
    ("icons/icon32.png", include_bytes!("../../extension/icons/icon32.png")),
    ("icons/icon48.png", include_bytes!("../../extension/icons/icon48.png")),
    ("icons/icon128.png", include_bytes!("../../extension/icons/icon128.png")),
];

/// Extensions page of the first installed browser (Chrome if none is found).
/// Browsers refuse to open these pages for other programs, so the user pastes it.
fn extensions_page() -> (&'static str, &'static str) {
    const BROWSERS: &[(&str, &str, &str)] = &[
        ("Chrome", "chrome.exe", "chrome://extensions"),
        ("Edge", "msedge.exe", "edge://extensions"),
        ("Brave", "brave.exe", "brave://extensions"),
    ];
    let installed = |exe: &str| {
        ["HKCU", "HKLM"].iter().any(|hive| {
            let key = format!(r"{hive}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
            reg(&["query", &key, "/ve"]).is_ok()
        })
    };
    let (name, _, url) = BROWSERS.iter().find(|b| installed(b.1)).unwrap_or(&BROWSERS[0]);
    (name, url)
}

/// Retries because clipboard managers briefly lock the clipboard right after a change.
fn copy_to_clipboard(text: &str) -> bool {
    use std::process::Stdio;
    for _ in 0..10 {
        let Ok(mut clip) = hidden("clip").stdin(Stdio::piped()).stderr(Stdio::null()).spawn() else {
            return false;
        };
        let _ = clip.stdin.take().map(|mut s| s.write_all(text.as_bytes()));
        if clip.wait().map(|s| s.success()).unwrap_or(false) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn uninstall() -> Result<(), String> {
    for key in REG_KEYS {
        let _ = reg(&["delete", &format!(r"{key}\{HOST_NAME}"), "/f"]); // may not exist
    }
    let dir = install_dir()?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("{e}\nClose your browser and run this again."))?;
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a.starts_with("chrome-extension://")) {
        return run_host();
    }
    if args.iter().any(|a| a == "--update-files") {
        // Run by the previous version right after an auto-update: no dialog.
        std::process::exit(if install().is_ok() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--uninstall") {
        return match uninstall() {
            Ok(()) => ui::message(
                "SoundCloud RPC is uninstalled.\n\n\
                 Also remove \"SoundCloud Discord Presence\" from your browser's extensions page.",
                false,
            ),
            Err(e) => ui::message(&format!("Uninstall failed: {e}"), true),
        };
    }
    match install() {
        Ok(dir) => {
            let (browser, page) = extensions_page();
            ui::setup_guide(browser, page, &dir.join("extension").to_string_lossy());
        }
        Err(e) => ui::message(&format!("Install failed: {e}"), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Value {
        json!({ "title": "A", "artist": "B", "url": "https://soundcloud.com/a/b",
                "artwork": null, "pos": 10, "dur": 100, "playing": true })
    }

    fn key(v: Value, now: f64) -> Option<Key> {
        build(&validate(&v).unwrap(), now).map(|b| b.0)
    }

    #[test]
    fn bundles_every_extension_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../extension");
        let mut on_disk = vec![];
        for entry in fs::read_dir(&root).unwrap().chain(fs::read_dir(root.join("icons")).unwrap()) {
            let path = entry.unwrap().path();
            if path.is_file() {
                on_disk.push(path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
        let mut bundled: Vec<String> = EXTENSION_FILES.iter().map(|f| f.0.to_string()).collect();
        on_disk.sort();
        bundled.sort();
        assert_eq!(on_disk, bundled, "add new extension files to EXTENSION_FILES");
    }

    #[test]
    fn builds_listening_activity() {
        let (_, a) = build(&validate(&track()).unwrap(), 1000.0).unwrap();
        assert_eq!(a["type"], 2);
        assert_eq!(a["timestamps"], json!({ "start": 990, "end": 1090 }));
        assert_eq!(a["details"], "A\u{200b}"); // padded to Discord's 2-char minimum
        assert_eq!(a["assets"]["large_image"], LOGO_ASSET); // no cover: logo instead
        // Listen along: link carries the start second, same as the progress bar's
        assert_eq!(a["buttons"][0], json!({ "label": "Listen along", "url": "https://soundcloud.com/a/b#listen-along=990" }));
        assert_eq!(a["details_url"], "https://soundcloud.com/a/b"); // title link stays plain
        let mut t = track();
        t["artwork"] = json!("https://i1.sndcdn.com/x-t500x500.jpg");
        let (_, a) = build(&validate(&t).unwrap(), 1000.0).unwrap();
        assert_eq!(a["assets"]["large_image"], "https://i1.sndcdn.com/x-t500x500.jpg");
    }

    #[test]
    fn links_track_and_artist() {
        let (_, a) = build(&validate(&track()).unwrap(), 1000.0).unwrap();
        assert_eq!(a["details_url"], "https://soundcloud.com/a/b");
        assert!(a.get("state_url").is_none() && a["buttons"].as_array().unwrap().len() == 1); // no artist link sent
        let mut t = track();
        t["artistUrl"] = json!("https://soundcloud.com/a");
        let (_, a) = build(&validate(&t).unwrap(), 1000.0).unwrap();
        assert_eq!(a["state_url"], "https://soundcloud.com/a");
        assert_eq!(a["buttons"][1], json!({ "label": "View artist", "url": "https://soundcloud.com/a" }));
        let p = plain(&a);
        assert!(p.get("details_url").is_none() && p.get("state_url").is_none());
        assert!(a.get("status_display_type").is_none()); // member list keeps "Listening to SoundCloud"
        assert_eq!(p["buttons"], a["buttons"]); // buttons stay
        t["artistUrl"] = json!("https://evil.example/");
        assert!(validate(&t).is_none());
    }

    #[test]
    fn detects_track_change_seek_and_pause() {
        let k1 = key(track(), 1000.0);
        let mut t = track();
        t["pos"] = json!(11);
        assert!(!changed(&k1, &key(t.clone(), 1001.0))); // normal playback
        t["pos"] = json!(60);
        assert!(changed(&k1, &key(t, 1002.0))); // seek
        let mut t = track();
        t["url"] = json!("https://soundcloud.com/x/y");
        assert!(changed(&k1, &key(t, 1000.0))); // new track
        let mut t = track();
        t["playing"] = json!(false);
        assert_eq!(key(t, 1000.0), None); // paused
        assert!(changed(&k1, &None) && !changed(&None, &None));
    }

    #[test]
    fn rejects_bad_input() {
        let mut t = track();
        t["url"] = json!("https://evil.example/");
        assert!(validate(&t).is_none());
        let mut t = track();
        t["pos"] = json!("5");
        assert!(validate(&t).is_none());
    }

    #[test]
    fn frozen_position_is_not_a_seek() {
        let mut p = Presence::new();
        let t = |pos: i32, playing: bool| {
            let mut v = track();
            v["pos"] = json!(pos);
            v["playing"] = json!(playing);
            validate(&v).unwrap()
        };
        assert_eq!(p.observed_at(&t(10, true), 1000.0), 1000.0);
        assert_eq!(p.observed_at(&t(10, true), 1030.0), 1000.0); // page stopped updating: start unchanged
        assert_eq!(p.observed_at(&t(40, true), 1030.0), 1030.0); // caught up: start 990 both times
        assert_eq!(p.observed_at(&t(40, false), 1031.0), 1031.0); // pause resets the clock
        assert_eq!(p.observed_at(&t(40, true), 1300.0), 1300.0); // so resume after a long pause is right
    }

    #[test]
    fn reads_native_messaging_frames() {
        let body = br#"{"a":1}"#;
        let mut data = (body.len() as u32).to_le_bytes().to_vec();
        data.extend(body);
        let mut r = io::Cursor::new(data);
        assert_eq!(read_frame(&mut r), Some(json!({ "a": 1 })));
        assert_eq!(read_frame(&mut r), None); // EOF = browser closed the port
        let mut big = io::Cursor::new(((MAX_MESSAGE + 1) as u32).to_le_bytes().to_vec());
        assert_eq!(read_frame(&mut big), None);
    }
}
