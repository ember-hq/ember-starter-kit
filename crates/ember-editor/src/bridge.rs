//! The editor bridge (D6, ADR-103): an MCP client (Claude, or any other)
//! works in the editor the user has open.
//!
//! ```text
//! MCP client ──stdio── ember-editor mcp ──TCP 127.0.0.1── the editor window
//!            JSON-RPC   (crate::mcp)      lines of JSON    (this file, and
//!                                                           app/bridge_view.rs)
//! ```
//!
//! - **Off by default.** Run > Editor Bridge (MCP) turns it on for this
//!   window and this game; closing the game, quitting or the same item
//!   turns it off.
//! - **This machine only.** The listener is bound to `127.0.0.1` on a
//!   port the system picks, and a connection from any other address is
//!   dropped.
//! - **A token per session.** 100 random bits from the system, shown on
//!   screen (the menu bar's chip and Output) and written to a session
//!   file only the user can read ([`sessions_dir`]), where
//!   `ember-editor mcp` finds it. The first line of a connection must
//!   carry it; five wrong ones turn the bridge off.
//! - **Calls run on the editor's thread, between frames.** Each
//!   connection's thread sends [`Call`]s through a channel that the
//!   editor polls once a frame (the app is single-threaded macroquad),
//!   and waits for the answer.
//!
//! The wire, after the greeting, is one JSON object a line each way:
//! `{"id":1,"op":"tree","args":{}}` → `{"id":1,"ok":true,"result":…}` or
//! `{"id":1,"ok":false,"error":"…"}`. The ops are [`OPS`]; none reaches a
//! shell, a file outside the project, or a script a file names.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The greeting's protocol name.
pub const PROTOCOL: &str = "ember-bridge/1";
/// The longest message either side takes (a Luau chunk, a picture).
pub const MAX_LINE: usize = 32 << 20;
/// Clients connected at once.
pub const MAX_CLIENTS: usize = 4;
/// Connections open at once, greeted or not: more are dropped unread.
pub const MAX_OPEN: usize = 16;
/// Wrong greetings before the bridge turns itself off.
pub const MAX_FAILURES: u32 = 5;
/// How long a connection has to greet.
pub const HELLO_TIME: Duration = Duration::from_secs(5);
/// How long a call waits for the editor (a Luau line may run 10 s).
pub const REPLY_TIME: Duration = Duration::from_secs(60);

/// What the editor answers for one op.
pub type Reply = Result<Value, String>;

/// Every op a client may ask for. Anything else is refused.
pub const OPS: &[&str] = &[
    "status",
    "tree",
    "inspect",
    "selection",
    "select",
    "run_luau",
    "console",
    "picture",
    "output",
    "play",
    "stop",
    "undo",
    "redo",
];

/// A running bridge's session file: what `ember-editor mcp` reads to
/// connect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionFile {
    pub protocol: String,
    pub port: u16,
    pub token: String,
    pub pid: u32,
    /// The game folder open in that editor.
    pub project: Option<PathBuf>,
    /// The game's name.
    pub game: Option<String>,
    /// Seconds since the Unix epoch.
    pub started: u64,
}

/// Where session files go: `bridge/` in the editor's config folder.
pub fn sessions_dir() -> PathBuf {
    crate::recent::config_dir().join("bridge")
}

/// The alphabet of tokens: no `I`, `L`, `O` or `U`, read aloud or copied
/// without doubt.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A new token: 20 characters of 5 random bits (100 bits), from the
/// system, in four groups (`K7QF2-M2XAB-…`).
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 20];
    getrandom::fill(&mut bytes).map_err(|e| format!("no randomness from the system: {e}"))?;
    let mut out = String::with_capacity(23);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && i % 5 == 0 {
            out.push('-');
        }
        out.push(ALPHABET[usize::from(b & 31)] as char);
    }
    Ok(out)
}

/// The token as compared: no dashes or spaces, upper case.
fn bare(token: &str) -> Vec<u8> {
    token
        .bytes()
        .filter(|b| !matches!(b, b'-' | b' '))
        .map(|b| b.to_ascii_uppercase())
        .collect()
}

/// `given` is `token` (dashes, spaces and case aside), compared in a time
/// that does not depend on where they differ.
pub fn same_token(token: &str, given: &str) -> bool {
    let (a, b) = (bare(token), bare(given));
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    a.iter().zip(&b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// One call from a client, for the editor's frame.
pub struct Call {
    pub op: String,
    pub args: Value,
    /// The client's name, from its greeting.
    pub client: String,
    pub reply: Sender<Reply>,
}

/// What happened on the wire, for Output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Connected(String),
    Left(String),
    /// A connection that could not greet: wrong token, not a bridge
    /// client, too many clients.
    Refused(String),
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    failures: AtomicU32,
    open: std::sync::atomic::AtomicUsize,
    next_client: AtomicU64,
    clients: Mutex<Vec<(u64, String)>>,
    events: Mutex<Vec<Event>>,
}

impl Shared {
    fn event(&self, e: Event) {
        if let Ok(mut events) = self.events.lock() {
            events.push(e);
        }
    }
}

/// A listening bridge. Dropping it stops it and removes its session
/// file.
pub struct Bridge {
    pub token: String,
    pub port: u16,
    /// Where it listens: always `127.0.0.1`.
    pub addr: SocketAddr,
    file: Option<PathBuf>,
    calls: Mutex<Receiver<Call>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// Where a bridge writes its session file.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionAt {
    /// [`sessions_dir`].
    Default,
    In(PathBuf),
    /// None: the client is given the port and token by hand.
    Nowhere,
}

impl Bridge {
    /// Listen on `127.0.0.1` (a port the system picks) with a new token,
    /// and write the session file for `project`.
    pub fn start(
        at: &SessionAt,
        project: Option<PathBuf>,
        game: Option<String>,
    ) -> Result<Self, String> {
        let token = new_token()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("cannot listen on this machine: {e}"))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let port = addr.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let shared = Arc::new(Shared::default());
        let (send, calls) = mpsc::channel();
        let file = match at {
            SessionAt::Default => Some(sessions_dir()),
            SessionAt::In(dir) => Some(dir.clone()),
            SessionAt::Nowhere => None,
        }
        .map(|dir| {
            let session = SessionFile {
                protocol: PROTOCOL.into(),
                port,
                token: token.clone(),
                pid: std::process::id(),
                project: project.clone(),
                game: game.clone(),
                started: crate::recent::now(),
            };
            write_session(&dir, &session)
        })
        .transpose()?;
        let thread = {
            let shared = shared.clone();
            let token = token.clone();
            let about = json!({
                "ok": true,
                "editor": format!("Ember Editor {}", env!("CARGO_PKG_VERSION")),
                "game": game,
            });
            std::thread::Builder::new()
                .name("ember-bridge".into())
                .spawn(move || listen(listener, shared, token, send, about))
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            token,
            port,
            addr,
            file,
            calls: Mutex::new(calls),
            shared,
            thread: Some(thread),
        })
    }

    /// The calls waiting, oldest first.
    pub fn calls(&self) -> Vec<Call> {
        let Ok(calls) = self.calls.lock() else {
            return Vec::new();
        };
        std::iter::from_fn(|| calls.try_recv().ok()).collect()
    }

    /// What happened on the wire since the last look.
    pub fn events(&self) -> Vec<Event> {
        self.shared
            .events
            .lock()
            .map(|mut e| std::mem::take(&mut *e))
            .unwrap_or_default()
    }

    /// The clients connected now, by name.
    pub fn clients(&self) -> Vec<String> {
        self.shared
            .clients
            .lock()
            .map(|c| c.iter().map(|(_, n)| n.clone()).collect())
            .unwrap_or_default()
    }

    /// Too many wrong greetings: the bridge should go off.
    pub fn locked(&self) -> bool {
        self.shared.failures.load(Ordering::Relaxed) >= MAX_FAILURES
    }

    pub fn session_file(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(file) = &self.file {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Write `session` as `<pid>.json` in `dir`, readable by the user only.
fn write_session(dir: &Path, session: &SessionFile) -> Result<PathBuf, String> {
    let fail = |e: std::io::Error| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(fail)?;
    }
    let path = dir.join(format!("{}.json", session.pid));
    let text = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(text.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// The session files in `dir`, newest first (unreadable ones skipped).
pub fn read_sessions(dir: &Path) -> Vec<(PathBuf, SessionFile)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, SessionFile)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            let s: SessionFile = serde_json::from_str(&text).ok()?;
            (s.protocol == PROTOCOL).then_some((p, s))
        })
        .collect();
    out.sort_by_key(|(_, s)| std::cmp::Reverse(s.started));
    out
}

/// The accept loop, until the bridge is dropped.
fn listen(
    listener: TcpListener,
    shared: Arc<Shared>,
    token: String,
    send: Sender<Call>,
    about: Value,
) {
    while !shared.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, from)) => {
                if !from.ip().is_loopback() {
                    // Bound to 127.0.0.1, so this cannot come; dropped
                    // all the same.
                    shared.event(Event::Refused(format!("a connection from {from}")));
                    continue;
                }
                if shared.open.fetch_add(1, Ordering::Relaxed) >= MAX_OPEN {
                    shared.open.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let (mine, token, send, about) =
                    (shared.clone(), token.clone(), send.clone(), about.clone());
                let spawned = std::thread::Builder::new()
                    .name("ember-bridge-client".into())
                    .spawn(move || {
                        serve(stream, from, &mine, &token, &send, &about);
                        mine.open.fetch_sub(1, Ordering::Relaxed);
                    });
                if spawned.is_err() {
                    shared.open.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// One connection: the greeting, then calls until it closes or the
/// bridge stops.
fn serve(
    stream: TcpStream,
    _from: SocketAddr,
    shared: &Shared,
    token: &str,
    send: &Sender<Call>,
    about: &Value,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
    let _ = stream.set_nodelay(true);
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    let mut lines = Lines::new(stream);
    let refuse = |out: &mut TcpStream, why: &str| {
        let _ = writeln!(out, "{}", json!({ "ok": false, "error": why }));
    };
    let hello = lines.next(&shared.stop, Some(Instant::now() + HELLO_TIME));
    let hello: Option<Value> = hello
        .ok()
        .flatten()
        .and_then(|l| serde_json::from_str(&l).ok());
    let Some(hello) = hello.filter(|h| h["bridge"] == PROTOCOL) else {
        shared.failures.fetch_add(1, Ordering::Relaxed);
        shared.event(Event::Refused(
            "a connection that is not a bridge client".into(),
        ));
        refuse(&mut out, "not an Ember bridge greeting");
        return;
    };
    if !same_token(token, hello["token"].as_str().unwrap_or("")) {
        shared.failures.fetch_add(1, Ordering::Relaxed);
        shared.event(Event::Refused("a client with a wrong token".into()));
        refuse(
            &mut out,
            "wrong token: the editor shows the right one in its menu bar",
        );
        return;
    }
    let client = client_name(hello["client"].as_str().unwrap_or(""));
    let id = shared.next_client.fetch_add(1, Ordering::Relaxed);
    {
        let Ok(mut clients) = shared.clients.lock() else {
            return;
        };
        if clients.len() >= MAX_CLIENTS {
            drop(clients);
            shared.event(Event::Refused(format!("{client}: too many clients")));
            refuse(&mut out, "too many clients are connected");
            return;
        }
        clients.push((id, client.clone()));
    }
    shared.event(Event::Connected(client.clone()));
    if writeln!(out, "{about}").is_ok() {
        while let Ok(Some(line)) = lines.next(&shared.stop, None) {
            if line.trim().is_empty() {
                continue;
            }
            let answer = answer(&line, &client, send);
            if writeln!(out, "{answer}").is_err() {
                break;
            }
        }
    }
    if let Ok(mut clients) = shared.clients.lock() {
        clients.retain(|(c, _)| *c != id);
    }
    shared.event(Event::Left(client));
}

/// A client's name as the editor shows it: printable, at most 40
/// characters.
fn client_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    let name = name.trim();
    if name.is_empty() {
        "an MCP client".into()
    } else {
        name.into()
    }
}

/// The answer to one request line.
fn answer(line: &str, client: &str, send: &Sender<Call>) -> Value {
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return json!({ "id": null, "ok": false, "error": "not JSON" });
    };
    let id = request["id"].clone();
    let op = request["op"].as_str().unwrap_or("");
    if !OPS.contains(&op) {
        return json!({ "id": id, "ok": false, "error": format!("unknown op `{op}`") });
    }
    let (reply, wait) = mpsc::channel();
    let call = Call {
        op: op.into(),
        args: request.get("args").cloned().unwrap_or_else(|| json!({})),
        client: client.into(),
        reply,
    };
    if send.send(call).is_err() {
        return json!({ "id": id, "ok": false, "error": "the editor is closing" });
    }
    match wait.recv_timeout(REPLY_TIME) {
        Ok(Ok(result)) => json!({ "id": id, "ok": true, "result": result }),
        Ok(Err(e)) => json!({ "id": id, "ok": false, "error": e }),
        Err(mpsc::RecvTimeoutError::Timeout) => json!({
            "id": id, "ok": false,
            "error": format!("the editor did not answer in {} s (busy, or a dialog is open?)", REPLY_TIME.as_secs())
        }),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            json!({ "id": id, "ok": false, "error": "the editor closed or turned the bridge off" })
        }
    }
}

/// Lines from a stream with a read timeout, at most [`MAX_LINE`] long.
pub(crate) struct Lines {
    stream: TcpStream,
    buf: Vec<u8>,
}

impl Lines {
    pub(crate) fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            buf: Vec::new(),
        }
    }

    /// The next line without its end; `None` when the stream ends. An
    /// error for a line too long, not UTF-8, `stop`, or `deadline` gone.
    pub(crate) fn next(
        &mut self,
        stop: &AtomicBool,
        deadline: Option<Instant>,
    ) -> Result<Option<String>, String> {
        let mut chunk = [0u8; 16 * 1024];
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                let line = String::from_utf8(line).map_err(|_| "not UTF-8".to_string())?;
                return Ok(Some(line.trim_end_matches(['\n', '\r']).to_string()));
            }
            if self.buf.len() > MAX_LINE {
                return Err("message too long".into());
            }
            if stop.load(Ordering::Relaxed) {
                return Err("stopped".into());
            }
            if deadline.is_some_and(|d| Instant::now() >= d) {
                return Err("timed out".into());
            }
            match self.stream.read(&mut chunk) {
                Ok(0) => return Ok(None),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

/// `bytes` in standard base64 (MCP's image content).
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `image` as PNG bytes.
pub fn png_bytes(image: &ember_core::Image) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(image.as_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// `image` shrunk by a whole factor (each pixel the mean of a square)
/// until neither side is over `max_side`.
pub fn shrink(image: ember_core::Image, max_side: u32) -> ember_core::Image {
    let (w, h) = (image.width(), image.height());
    let factor = w.max(h).div_ceil(max_side.max(1)).max(1);
    if factor == 1 {
        return image;
    }
    let (nw, nh) = ((w / factor).max(1), (h / factor).max(1));
    let src = image.as_bytes();
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for sy in y * factor..((y + 1) * factor).min(h) {
                for sx in x * factor..((x + 1) * factor).min(w) {
                    let i = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(src[i + c]);
                    }
                    n += 1;
                }
            }
            out.extend(sum.iter().map(|s| (s / n.max(1)) as u8));
        }
    }
    ember_core::Image::from_rgba8(nw, nh, out).unwrap_or(image)
}

/// A picture of the viewport asked for, served after the next draw of
/// the preview.
pub struct PictureAsk {
    pub reply: Sender<Reply>,
    pub max_side: u32,
}

/// The editor's side of the bridge: off (`bridge: None`) by default.
#[derive(Default)]
pub struct BridgeSlot {
    pub bridge: Option<Bridge>,
    /// Where the session file goes ([`SessionAt::Default`] unless a test
    /// says otherwise).
    pub at: Option<SessionAt>,
    /// The picture waiting for the next draw.
    pub picture: Mutex<Option<PictureAsk>>,
    /// The text last shown on the menu bar's chip (`None`: hidden).
    pub chip: Option<String>,
}

impl BridgeSlot {
    pub fn is_on(&self) -> bool {
        self.bridge.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_100_random_bits_in_four_groups() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 23);
        assert_eq!(a.split('-').count(), 4);
        assert!(a.bytes().all(|c| c == b'-' || ALPHABET.contains(&c)));
    }

    #[test]
    fn a_token_matches_with_dashes_spaces_and_case_aside() {
        let t = "K7QF2-M2XAB-9TZDH-3PW0Q";
        assert!(same_token(t, t));
        assert!(same_token(t, "k7qf2m2xab9tzdh3pw0q"));
        assert!(same_token(t, " K7QF2 M2XAB 9TZDH 3PW0Q"));
        assert!(!same_token(t, "K7QF2-M2XAB-9TZDH-3PW0R"));
        assert!(!same_token(t, "K7QF2"));
        assert!(!same_token(t, ""));
        assert!(!same_token("", ""));
    }

    #[test]
    fn base64_is_the_standard_one() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe]), "//4=");
    }

    #[test]
    fn a_big_picture_shrinks_by_a_whole_factor() {
        let image = ember_core::Image::new(2200, 1400);
        let small = shrink(image, 1024);
        assert_eq!((small.width(), small.height()), (733, 466));
        let image = ember_core::Image::new(300, 200);
        assert_eq!(shrink(image.clone(), 1024), image);
    }
}
