//! What a game asks of its window (ADR-093): fullscreen, copying and
//! taking pasted text, saving a file and taking files in, the mouse
//! pointer's shape. Natively
//! through miniquad; on the web through the `ember_platform.js` plugin,
//! since browsers allow fullscreen, copying and the file picker only
//! just after a click or a key.

use ember_core::{CursorIcon, PlatformRequest};
use ember_input::OpenedFile;
use std::path::{Path, PathBuf};

/// The plugin's version: `web/ember_platform.js` declares the same number
/// (checked by a test).
pub const PLUGIN_VERSION: u32 = 3;

/// The JS plugin's source, for builds that write the web files themselves.
pub const PLUGIN_JS: &str = include_str!("../web/ember_platform.js");

/// Files bigger than this are left out (4 MiB): a game takes saves and
/// level texts, not anything a player might drop.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;

/// The window's side of ADR-093, for one run.
pub struct Platform {
    /// Natively, the mode last asked for: miniquad cannot read it back.
    fullscreen: bool,
    /// Fullscreen requests are carried out (not in the editor's Play).
    allow_fullscreen: bool,
    /// Where the last save went, for the next frame's input.
    exported: Option<Result<String, String>>,
    /// Natively, the dropped files already taken (their paths): miniquad
    /// keeps the last drop's list until the next drop.
    seen: Vec<Option<PathBuf>>,
    /// The pointer's shape now: a request for the same one is not sent
    /// to the window again.
    cursor: CursorIcon,
    /// The most frames a second asked for, if any.
    frame_cap: Option<u32>,
}

impl Platform {
    /// A window opened fullscreen or not.
    pub fn new(fullscreen: bool) -> Self {
        Self {
            fullscreen,
            allow_fullscreen: true,
            exported: None,
            seen: Vec::new(),
            cursor: CursorIcon::Default,
            frame_cap: None,
        }
    }

    /// Carry out fullscreen requests (`true`, the default) or drop them.
    pub fn allow_fullscreen(mut self, on: bool) -> Self {
        self.allow_fullscreen = on;
        self
    }

    /// Carry out `requests`, in order.
    pub fn apply(&mut self, requests: Vec<PlatformRequest>) {
        for request in requests {
            match request {
                PlatformRequest::Fullscreen(on) if self.allow_fullscreen => {
                    self.fullscreen = on;
                    sys::set_fullscreen(on);
                }
                PlatformRequest::Fullscreen(_) => {}
                PlatformRequest::CopyText(text) => sys::copy(&text),
                PlatformRequest::SaveFile { name, text } => {
                    self.exported = Some(sys::save(&safe_name(&name), &text));
                }
                PlatformRequest::PickFile { accept } => sys::pick(accept.as_deref()),
                PlatformRequest::Cursor(icon) => {
                    if icon != self.cursor {
                        self.cursor = icon;
                        sys::set_cursor(icon);
                    }
                }
                PlatformRequest::FrameCap(fps) => self.frame_cap = fps.filter(|&f| f > 0),
                PlatformRequest::Maximize => sys::maximize(),
            }
        }
    }

    /// The shortest time a frame may take, from the last
    /// [`PlatformRequest::FrameCap`]: `None` when frames are not capped.
    pub fn frame_floor(&self) -> Option<std::time::Duration> {
        self.frame_cap
            .map(|fps| std::time::Duration::from_secs_f64(1.0 / f64::from(fps)))
    }

    /// The pointer's shape last asked for.
    pub fn cursor(&self) -> CursorIcon {
        self.cursor
    }

    /// Whether the window is fullscreen: on the web, what the page is.
    pub fn fullscreen(&self) -> bool {
        sys::is_fullscreen().unwrap_or(self.fullscreen)
    }

    /// Text the player pasted this frame. Natively, the clipboard when
    /// Cmd+V (macOS) or Ctrl+V was pressed.
    pub fn pasted(&mut self) -> Option<String> {
        sys::pasted().filter(|t| !t.is_empty())
    }

    /// Where the last save went, once.
    pub fn take_exported(&mut self) -> Option<Result<String, String>> {
        self.exported.take()
    }

    /// The text files dropped (or picked, on the web) since the last call.
    pub fn files(&mut self) -> Vec<OpenedFile> {
        sys::files(&mut self.seen)
    }
}

/// miniquad's pointer shape for `icon` (the same set on every platform
/// and in browsers).
pub fn miniquad_cursor(icon: CursorIcon) -> macroquad::miniquad::CursorIcon {
    use macroquad::miniquad::CursorIcon as Mq;
    match icon {
        CursorIcon::Default => Mq::Default,
        CursorIcon::Pointer => Mq::Pointer,
        CursorIcon::Text => Mq::Text,
        CursorIcon::Crosshair => Mq::Crosshair,
        CursorIcon::Move => Mq::Move,
        CursorIcon::NotAllowed => Mq::NotAllowed,
        CursorIcon::ResizeEw => Mq::EWResize,
        CursorIcon::ResizeNs => Mq::NSResize,
        CursorIcon::ResizeNesw => Mq::NESWResize,
        CursorIcon::ResizeNwse => Mq::NWSEResize,
        CursorIcon::Wait => Mq::Wait,
        CursorIcon::Help => Mq::Help,
    }
}

/// `name` as a file name only: no folder, nothing a file system refuses.
/// An empty or hidden name becomes `save.txt`.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.').to_string();
    if clean.is_empty() || clean.starts_with('.') {
        "save.txt".into()
    } else {
        clean
    }
}

/// `dir/name`, or `dir/stem (2).ext` and so on if that is taken: a save
/// never writes over a file.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("some number is free")
}

/// The player's Downloads folder, or their home folder without one.
pub fn downloads_dir() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let home = var("HOME")
        .or_else(|| var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// A file's bytes as an [`OpenedFile`], or why it is left out.
pub fn as_text(name: &str, bytes: Vec<u8>) -> Result<OpenedFile, String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{name}: left out, over {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{name}: left out, not text"))?;
    Ok(OpenedFile {
        name: name.to_string(),
        text,
    })
}

#[cfg(not(target_arch = "wasm32"))]
mod sys {
    use super::{OpenedFile, as_text, downloads_dir, unique_path};
    use macroquad::input::{KeyCode, is_key_down, is_key_pressed, is_key_released};
    use macroquad::miniquad::window;
    use std::path::PathBuf;

    pub fn set_fullscreen(on: bool) {
        window::set_fullscreen(on);
    }

    pub fn set_cursor(icon: ember_core::CursorIcon) {
        window::set_mouse_cursor(super::miniquad_cursor(icon));
    }

    pub fn is_fullscreen() -> Option<bool> {
        None
    }

    /// The window over its screen's visible frame (below the menu bar,
    /// beside the Dock), through miniquad's own objc: miniquad has no
    /// way to read a screen's size.
    #[cfg(target_os = "macos")]
    pub fn maximize() {
        use macroquad::miniquad::native::apple::frameworks::{
            NSRect, ObjcId, YES, class, msg_send, nil, sel, sel_impl,
        };
        unsafe {
            let view = window::apple_view();
            if view == nil {
                return;
            }
            let win: ObjcId = msg_send![view, window];
            if win == nil {
                return;
            }
            let mut screen: ObjcId = msg_send![win, screen];
            if screen == nil {
                screen = msg_send![class!(NSScreen), mainScreen];
            }
            if screen == nil {
                return;
            }
            let frame: NSRect = msg_send![screen, visibleFrame];
            let () = msg_send![win, setFrame: frame display: YES];
        }
    }

    /// miniquad cannot read the screen's size here: the window keeps
    /// its own.
    #[cfg(not(target_os = "macos"))]
    pub fn maximize() {}

    pub fn copy(text: &str) {
        clipboard::set(text);
    }

    pub fn pasted() -> Option<String> {
        // A quick Cmd+V can press and let go of Command inside one frame,
        // so "held" is down, or pressed or released this frame.
        let touched = |k| is_key_down(k) || is_key_pressed(k) || is_key_released(k);
        let held = |a, b| touched(a) || touched(b);
        let command = if cfg!(target_os = "macos") {
            held(KeyCode::LeftSuper, KeyCode::RightSuper)
        } else {
            held(KeyCode::LeftControl, KeyCode::RightControl)
        };
        let shortcut = command && is_key_pressed(KeyCode::V);
        shortcut.then(clipboard::get).flatten()
    }

    /// miniquad 0.4.11's macOS clipboard is empty functions (its working
    /// code sits unused on the display), so on macOS the general
    /// pasteboard is reached here through miniquad's own objc.
    #[cfg(target_os = "macos")]
    mod clipboard {
        use macroquad::miniquad::native::apple::apple_util::{nsstring_to_string, str_to_nsstring};
        use macroquad::miniquad::native::apple::frameworks::{
            NSStringPboardType, ObjcId, class, msg_send, nil, sel, sel_impl,
        };

        pub fn set(text: &str) {
            unsafe {
                let string = str_to_nsstring(text);
                let board: ObjcId = msg_send![class!(NSPasteboard), generalPasteboard];
                let _: i64 = msg_send![board, clearContents];
                let list: ObjcId = msg_send![class!(NSArray), arrayWithObject: string];
                let _: bool = msg_send![board, writeObjects: list];
                let () = msg_send![string, release];
            }
        }

        pub fn get() -> Option<String> {
            unsafe {
                let board: ObjcId = msg_send![class!(NSPasteboard), generalPasteboard];
                let string: ObjcId = msg_send![board, stringForType: NSStringPboardType];
                if string == nil {
                    return None;
                }
                Some(nsstring_to_string(string)).filter(|s| !s.is_empty())
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    mod clipboard {
        use macroquad::miniquad::window;

        pub fn set(text: &str) {
            window::clipboard_set(text);
        }

        pub fn get() -> Option<String> {
            window::clipboard_get()
        }
    }

    pub fn save(name: &str, text: &str) -> Result<String, String> {
        let path = unique_path(&downloads_dir(), name);
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path.display().to_string())
    }

    /// Natively, files come in by drag and drop only (user, 2026-12-17).
    pub fn pick(_accept: Option<&str>) {}

    /// A drop is a change in miniquad's list: it keeps the last drop's
    /// files until the next one.
    pub fn files(seen: &mut Vec<Option<PathBuf>>) -> Vec<OpenedFile> {
        let count = window::dropped_file_count();
        let paths: Vec<Option<PathBuf>> = (0..count).map(window::dropped_file_path).collect();
        if paths == *seen {
            return Vec::new();
        }
        *seen = paths;
        (0..count)
            .filter_map(|i| {
                let path = window::dropped_file_path(i);
                let name = path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "dropped file".into());
                let bytes = window::dropped_file_bytes(i)?;
                as_text(&name, bytes)
                    .map_err(|e| ember_core::log_warn!("⚠️  {e}"))
                    .ok()
            })
            .collect()
    }
}

#[cfg(target_arch = "wasm32")]
mod sys {
    use super::{OpenedFile, as_text};
    use std::ffi::CString;
    use std::path::PathBuf;

    // Provided by `web/ember_platform.js`.
    unsafe extern "C" {
        fn ember_platform_set_fullscreen(on: i32);
        fn ember_platform_is_fullscreen() -> i32;
        fn ember_platform_copy(text: *const u8);
        fn ember_platform_paste_len() -> i32;
        fn ember_platform_take_paste(out: *mut u8, out_len: usize) -> i32;
        fn ember_platform_save(name: *const u8, text: *const u8);
        fn ember_platform_pick(accept: *const u8);
        fn ember_platform_file_len() -> i32;
        fn ember_platform_take_file(out: *mut u8, out_len: usize) -> i32;
    }

    /// `text` up to a NUL, which would end it on the way to JS anyway.
    fn c_text(text: &str) -> CString {
        let text = text.split('\0').next().unwrap_or_default();
        CString::new(text).unwrap_or_default()
    }

    /// What a `len` / `take` pair of imports gives, or `None`.
    fn taken(len: i32, take: impl FnOnce(*mut u8, usize) -> i32) -> Option<Vec<u8>> {
        if len < 0 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let got = take(buf.as_mut_ptr(), buf.len());
        if got < 0 {
            return None;
        }
        buf.truncate(got as usize);
        Some(buf)
    }

    pub fn set_fullscreen(on: bool) {
        unsafe { ember_platform_set_fullscreen(on as i32) }
    }

    /// A page is as big as the browser makes it.
    pub fn maximize() {}

    /// Through miniquad's own loader (`sapp_set_cursor`, in every
    /// `mq_js_bundle.js`): the plugin needs nothing new.
    pub fn set_cursor(icon: ember_core::CursorIcon) {
        macroquad::miniquad::window::set_mouse_cursor(super::miniquad_cursor(icon));
    }

    pub fn is_fullscreen() -> Option<bool> {
        Some(unsafe { ember_platform_is_fullscreen() } == 1)
    }

    pub fn copy(text: &str) {
        unsafe { ember_platform_copy(c_text(text).as_ptr().cast()) }
    }

    pub fn pasted() -> Option<String> {
        let len = unsafe { ember_platform_paste_len() };
        let bytes = taken(len, |out, n| unsafe { ember_platform_take_paste(out, n) })?;
        String::from_utf8(bytes).ok()
    }

    pub fn save(name: &str, text: &str) -> Result<String, String> {
        let (n, t) = (c_text(name), c_text(text));
        unsafe { ember_platform_save(n.as_ptr().cast(), t.as_ptr().cast()) }
        Ok(name.to_string())
    }

    pub fn pick(accept: Option<&str>) {
        let accept = c_text(accept.unwrap_or_default());
        unsafe { ember_platform_pick(accept.as_ptr().cast()) }
    }

    /// The plugin's queue: each file as `name`, a NUL, then its bytes.
    /// miniquad's own list of dropped files is not read on the web.
    pub fn files(_seen: &mut Vec<Option<PathBuf>>) -> Vec<OpenedFile> {
        let mut out = Vec::new();
        loop {
            let len = unsafe { ember_platform_file_len() };
            let Some(bytes) = taken(len, |o, n| unsafe { ember_platform_take_file(o, n) }) else {
                return out;
            };
            let Some(cut) = bytes.iter().position(|&b| b == 0) else {
                continue;
            };
            let name = String::from_utf8_lossy(&bytes[..cut]).into_owned();
            match as_text(&name, bytes[cut + 1..].to_vec()) {
                Ok(file) => out.push(file),
                Err(e) => {
                    macroquad::logging::warn!("⚠️  {}", e);
                }
            }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn ember_platform_crate_version() -> u32 {
        super::PLUGIN_VERSION
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugin_declares_this_version_and_every_import() {
        assert!(
            PLUGIN_JS.contains(&format!("version: {PLUGIN_VERSION},")),
            "web/ember_platform.js must declare `version: {PLUGIN_VERSION},`"
        );
        for name in [
            "ember_platform_set_fullscreen",
            "ember_platform_is_fullscreen",
            "ember_platform_copy",
            "ember_platform_paste_len",
            "ember_platform_take_paste",
            "ember_platform_save",
            "ember_platform_pick",
            "ember_platform_file_len",
            "ember_platform_take_file",
            "ember_platform_pads",
            "ember_platform_pad_names",
        ] {
            assert!(
                PLUGIN_JS.contains(&format!("importObject.env.{name} = {name};")),
                "web/ember_platform.js must provide {name}"
            );
        }
    }

    #[test]
    fn every_pointer_shape_has_its_own_miniquad_shape() {
        use CursorIcon as C;
        let all = [
            C::Default,
            C::Pointer,
            C::Text,
            C::Crosshair,
            C::Move,
            C::NotAllowed,
            C::ResizeEw,
            C::ResizeNs,
            C::ResizeNesw,
            C::ResizeNwse,
            C::Wait,
            C::Help,
        ];
        let shapes: Vec<_> = all.iter().map(|&c| miniquad_cursor(c)).collect();
        for (i, a) in shapes.iter().enumerate() {
            for b in &shapes[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(
            miniquad_cursor(C::default()),
            macroquad::miniquad::CursorIcon::Default
        );
        // A window starts with the arrow: asking for it sends nothing.
        let mut p = Platform::new(false);
        assert_eq!(p.cursor(), C::Default);
        p.apply(vec![PlatformRequest::Cursor(C::Default)]);
        assert_eq!(p.cursor(), C::Default);
    }

    #[test]
    fn a_frame_cap_holds_until_lifted_and_zero_means_none() {
        use std::time::Duration;
        let mut p = Platform::new(false);
        assert_eq!(p.frame_floor(), None, "uncapped at first");
        p.apply(vec![PlatformRequest::FrameCap(Some(20))]);
        assert_eq!(p.frame_floor(), Some(Duration::from_millis(50)));
        p.apply(vec![PlatformRequest::FrameCap(Some(0))]);
        assert_eq!(p.frame_floor(), None);
        p.apply(vec![
            PlatformRequest::FrameCap(Some(30)),
            PlatformRequest::FrameCap(None),
        ]);
        assert_eq!(p.frame_floor(), None, "the last request wins");
    }

    #[test]
    fn a_saved_name_has_no_folder_and_nothing_refused() {
        assert_eq!(safe_name("butterpaws-save.txt"), "butterpaws-save.txt");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("C:\\Users\\me\\a.txt"), "a.txt");
        assert_eq!(safe_name("a:b?.txt"), "a_b_.txt");
        assert_eq!(safe_name("trail. "), "trail");
        for empty in ["", "  ", "dir/", ".hidden", ".."] {
            assert_eq!(safe_name(empty), "save.txt", "{empty:?}");
        }
    }

    #[test]
    fn a_save_never_writes_over_a_file() {
        let dir = std::env::temp_dir().join(format!("ember-platform-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unique_path(&dir, "s.txt"), dir.join("s.txt"));
        std::fs::write(dir.join("s.txt"), "1").unwrap();
        assert_eq!(unique_path(&dir, "s.txt"), dir.join("s (2).txt"));
        std::fs::write(dir.join("s (2).txt"), "2").unwrap();
        assert_eq!(unique_path(&dir, "s.txt"), dir.join("s (3).txt"));
        std::fs::write(dir.join("code"), "3").unwrap();
        assert_eq!(unique_path(&dir, "code"), dir.join("code (2)"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_text_files_of_a_sane_size_come_in() {
        let ok = as_text("a.txt", b"SAVE-1234".to_vec()).unwrap();
        assert_eq!((ok.name.as_str(), ok.text.as_str()), ("a.txt", "SAVE-1234"));
        assert!(as_text("p.png", vec![0x89, 0x50, 0xff, 0xfe]).is_err());
        assert!(as_text("big.txt", vec![b'a'; MAX_FILE_BYTES + 1]).is_err());
    }
}
