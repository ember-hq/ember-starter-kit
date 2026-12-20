//! The runner: drives a `MainLoop` on macroquad.
//!
//! The frame algorithm itself lives in `ember_core::main_loop::FrameStepper`
//! (tested headlessly there); this file only adds the window, the input
//! snapshot and the frame pacing.

use crate::input::poll_input;
use crate::platform::Platform;
use ember_core::{FrameStepper, Image, MainLoop};
use ember_input::InputSink;
use macroquad::Window;
use macroquad::input::{is_quit_requested, prevent_quit};
use macroquad::miniquad::conf::Icon;
use macroquad::texture::get_screen_data;
use macroquad::time::get_frame_time;
use macroquad::window::{Conf, next_frame, screen_height, screen_width};

/// Dev aid: with `EMBER_SCREENSHOT=out.png` set, the runner saves frame
/// `EMBER_SCREENSHOT_FRAME` (default 30) to that PNG and stops, so a
/// window's look can be checked from a script.
struct Screenshot {
    path: String,
    frame: u32,
}

impl Screenshot {
    fn from_env() -> Option<Self> {
        let path = std::env::var("EMBER_SCREENSHOT").ok()?;
        let frame = std::env::var("EMBER_SCREENSHOT_FRAME")
            .ok()
            .and_then(|f| f.parse().ok())
            .unwrap_or(30);
        Some(Self { path, frame })
    }
}

/// Dev aid: with `EMBER_FRAME_STATS` set, the runner prints every two
/// seconds how many frames it drew and how long the game's own work
/// took (input, `process`, `draw`; not the wait for the display), to
/// measure the editor's frame cost (v0.5).
#[cfg(not(target_arch = "wasm32"))]
struct FrameStats {
    since: std::time::Instant,
    frames: u32,
    work: std::time::Duration,
    worst: std::time::Duration,
}

#[cfg(not(target_arch = "wasm32"))]
impl FrameStats {
    fn from_env() -> Option<Self> {
        std::env::var_os("EMBER_FRAME_STATS")?;
        Some(Self {
            since: std::time::Instant::now(),
            frames: 0,
            work: std::time::Duration::ZERO,
            worst: std::time::Duration::ZERO,
        })
    }

    fn add(&mut self, work: std::time::Duration) {
        self.frames += 1;
        self.work += work;
        self.worst = self.worst.max(work);
        let span = self.since.elapsed();
        if span.as_secs_f32() >= 2.0 {
            let n = self.frames.max(1);
            eprintln!(
                "frame stats: {:.1} fps, work {:.2} ms a frame (worst {:.2} ms)",
                self.frames as f32 / span.as_secs_f32(),
                self.work.as_secs_f64() * 1000.0 / f64::from(n),
                self.worst.as_secs_f64() * 1000.0,
            );
            *self = Self {
                since: std::time::Instant::now(),
                frames: 0,
                work: std::time::Duration::ZERO,
                worst: std::time::Duration::ZERO,
            };
        }
    }
}

/// Run `game` inside an already-open macroquad context.
pub async fn run<L: MainLoop + InputSink>(game: L) {
    run_inner(game, false, Platform::new(false)).await;
}

async fn run_inner<L: MainLoop + InputSink>(
    mut game: L,
    confirm_close: bool,
    mut platform: Platform,
) {
    if confirm_close {
        prevent_quit();
    }
    if !game.init() {
        return;
    }
    let mut stepper = FrameStepper::new();
    let mut window = (0.0, 0.0);
    let screenshot = Screenshot::from_env();
    let mut frames = 0u32;
    let mut pads = crate::gamepad::Gamepads::new();
    #[cfg(not(target_arch = "wasm32"))]
    let mut stats = FrameStats::from_env();
    loop {
        #[cfg(not(target_arch = "wasm32"))]
        let started = std::time::Instant::now();
        let size = (screen_width(), screen_height());
        if size != window {
            window = size;
            game.resize(size.0, size.1);
        }
        let dt = get_frame_time();
        let mut input = poll_input();
        pads.fill(&mut input);
        input.close_requested = confirm_close && is_quit_requested();
        input.fullscreen = platform.fullscreen();
        input.pasted = platform.pasted();
        input.files = platform.files();
        input.exported = platform.take_exported();
        game.set_input(input);
        let going = stepper.frame(&mut game, dt);
        platform.apply(game.take_requests());
        if !going {
            break;
        }
        frames += 1;
        if let Some(shot) = screenshot.as_ref().filter(|s| frames >= s.frame) {
            get_screen_data().export_png(&shot.path);
            eprintln!("screenshot: {}", shot.path);
            break;
        }
        // A capped frame rate (the editor at rest): wait out the rest of
        // the frame before handing it to the display.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(stats) = stats.as_mut() {
            stats.add(started.elapsed());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(floor) = platform.frame_floor() {
            let spent = started.elapsed();
            if spent < floor {
                std::thread::sleep(floor - spent);
            }
        }
        next_frame().await;
    }
    game.finalize();
}

/// Open a window and run `game` until `process` returns `false`.
pub fn run_window<L: MainLoop + InputSink + 'static>(
    title: &str,
    width: i32,
    height: i32,
    game: L,
) {
    run_window_with(WindowConfig::new(title, width, height), game);
}

/// The window's icon at the three sizes the platforms ask for: 16, 32
/// and 64 pixels square, RGBA.
#[derive(Debug, Clone)]
pub struct WindowIcon {
    pub small: Image,
    pub medium: Image,
    pub big: Image,
}

/// How `run_window_with` opens the window.
#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    pub width: i32,
    pub height: i32,
    /// Defaults to `true`, as macroquad's own default.
    pub resizable: bool,
    /// Draw at the screen's full pixel density (Retina). Sizes, the
    /// viewport and the mouse stay in logical pixels either way.
    pub high_dpi: bool,
    pub icon: Option<WindowIcon>,
    /// Keep the window open when its close button is pressed and report
    /// it as `Input::close_requested`; the game quits itself (ADR-045).
    pub confirm_close: bool,
    /// Open fullscreen (ADR-093). Desktop only: a web page goes
    /// fullscreen when the game asks, after a click.
    pub fullscreen: bool,
}

impl WindowConfig {
    pub fn new(title: &str, width: i32, height: i32) -> Self {
        Self {
            title: title.to_owned(),
            width,
            height,
            resizable: true,
            high_dpi: false,
            icon: None,
            confirm_close: false,
            fullscreen: false,
        }
    }

    pub fn fullscreen(mut self, on: bool) -> Self {
        self.fullscreen = on;
        self
    }

    pub fn confirm_close(mut self, on: bool) -> Self {
        self.confirm_close = on;
        self
    }

    pub fn high_dpi(mut self, on: bool) -> Self {
        self.high_dpi = on;
        self
    }

    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }

    pub fn with_icon(mut self, icon: WindowIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The macroquad configuration. An icon whose images are not 16, 32
    /// and 64 pixels square is left out, with a warning.
    pub fn to_conf(&self) -> Conf {
        Conf {
            window_title: self.title.clone(),
            window_width: self.width,
            window_height: self.height,
            window_resizable: self.resizable,
            high_dpi: self.high_dpi,
            fullscreen: self.fullscreen,
            icon: self.icon.as_ref().and_then(|icon| {
                let converted = to_icon(icon);
                if converted.is_none() {
                    eprintln!("⚠️  window icon ignored: images must be 16, 32 and 64 px square");
                }
                converted
            }),
            ..Conf::default()
        }
    }
}

fn to_icon(icon: &WindowIcon) -> Option<Icon> {
    fn copy<const N: usize>(image: &Image, side: u32, out: &mut [u8; N]) -> Option<()> {
        (image.width() == side && image.height() == side).then_some(())?;
        out.copy_from_slice(image.as_bytes());
        Some(())
    }
    let mut out = Icon {
        small: [0; 16 * 16 * 4],
        medium: [0; 32 * 32 * 4],
        big: [0; 64 * 64 * 4],
    };
    copy(&icon.small, 16, &mut out.small)?;
    copy(&icon.medium, 32, &mut out.medium)?;
    copy(&icon.big, 64, &mut out.big)?;
    Some(out)
}

/// `run_window` with a full `WindowConfig` (icon, high DPI, resizing).
pub fn run_window_with<L: MainLoop + InputSink + 'static>(config: WindowConfig, game: L) {
    install_page_hooks();
    let confirm = config.confirm_close;
    let platform = Platform::new(config.fullscreen);
    Window::from_config(config.to_conf(), run_inner(game, confirm, platform));
}

/// Call `frame` again and again inside a window nobody sees, until it
/// returns `false` (D5, ADR-100): for pictures made with no window, by
/// a game drawn on a [`MacroquadRenderer::offscreen`] renderer, which
/// the first call builds (the GL context exists only from then on).
///
/// - **macOS:** the app may never be activated (its policy is held at
///   *prohibited* from before miniquad starts: no Dock icon, the focus
///   stays where it was), and the window is ordered out on the first
///   frame, before the window server shows it.
/// - **Elsewhere:** a small window shows for the run (miniquad has no
///   way to hide it there).
///
/// Frames are not paced by the display: what each call drew is flushed
/// after it, and the system gets the window back every 20 ms or so.
///
/// [`MacroquadRenderer::offscreen`]: crate::MacroquadRenderer::offscreen
#[cfg(not(target_arch = "wasm32"))]
pub fn run_hidden(title: &str, mut frame: impl FnMut() -> bool + 'static) {
    use std::time::{Duration, Instant};
    let conf = Conf {
        window_title: title.to_owned(),
        window_width: 64,
        window_height: 64,
        window_resizable: false,
        ..Conf::default()
    };
    quiet_app();
    Window::from_config(conf, async move {
        hide_window();
        let mut since = Instant::now();
        loop {
            let going = frame();
            // SAFETY: as in the renderer: main thread, between draws, the
            // reference is not kept. The flush runs this call's draws.
            let mut gl = unsafe { macroquad::window::get_internal_gl() };
            gl.flush();
            gl.quad_gl.reset();
            if !going {
                break;
            }
            if since.elapsed() >= Duration::from_millis(20) {
                next_frame().await;
                since = Instant::now();
            }
        }
    });
}

/// macOS: make the shared application one whose activation policy stays
/// *prohibited*, before miniquad asks for it. miniquad sets *regular*
/// (a Dock icon) and activates the app over the others on its first
/// update; neither can happen then.
#[cfg(target_os = "macos")]
fn quiet_app() {
    use macroquad::miniquad::native::apple::frameworks::{
        BOOL, ClassDecl, ObjcId, Object, Sel, class, msg_send, sel, sel_impl,
    };
    /// NSApplicationActivationPolicyProhibited.
    const PROHIBITED: i64 = 2;
    extern "C" fn set_activation_policy(this: &mut Object, _: Sel, _asked: i64) -> BOOL {
        // SAFETY: NSApplication's own method, on its own subclass.
        unsafe { msg_send![super(this, class!(NSApplication)), setActivationPolicy: PROHIBITED] }
    }
    // SAFETY: the class is declared once (a second run in the process
    // finds it), on the main thread, before AppKit makes its shared
    // application; its one method calls NSApplication's.
    unsafe {
        let class = match ClassDecl::new("EmberHiddenApplication", class!(NSApplication)) {
            Some(mut decl) => {
                decl.add_method(
                    sel!(setActivationPolicy:),
                    set_activation_policy as extern "C" fn(&mut Object, Sel, i64) -> BOOL,
                );
                decl.register()
            }
            None => class!(EmberHiddenApplication),
        };
        let app: ObjcId = msg_send![class, sharedApplication];
        let _: BOOL = msg_send![app, setActivationPolicy: PROHIBITED];
    }
}

/// macOS: take the window off the screen before it is ever shown.
#[cfg(target_os = "macos")]
fn hide_window() {
    use macroquad::miniquad::native::apple::frameworks::{
        ObjcId, class, msg_send, nil, sel, sel_impl,
    };
    // SAFETY: plain AppKit calls on the main thread, where miniquad runs
    // the game, on objects AppKit owns.
    unsafe {
        let app: ObjcId = msg_send![class!(NSApplication), sharedApplication];
        let windows: ObjcId = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        for i in 0..count {
            let window: ObjcId = msg_send![windows, objectAtIndex: i];
            let () = msg_send![window, setAlphaValue: 0.0f64];
            let () = msg_send![window, orderOut: nil];
        }
    }
}

#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn quiet_app() {}

#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn hide_window() {}

/// What the web needs from the page, which `std` does not give there:
/// - the profiler's clock (v0.4 D3, ADR-099): `Instant` panics, so
///   `ember_core::perf` reads the page's (`Date.now()`, to the millisecond);
/// - the console for `ember_core::log` (a script's `print`, warnings,
///   errors): `println!` and `eprintln!` write nowhere.
///
/// Natively nothing is installed: `Instant`, stdout and stderr are used.
fn install_page_hooks() {
    #[cfg(target_arch = "wasm32")]
    {
        ember_core::perf::set_clock(macroquad::miniquad::date::now);
        ember_core::log::set_sink(to_console);
    }
}

/// A line to the page's console, at its level.
#[cfg(target_arch = "wasm32")]
fn to_console(level: ember_core::log::Level, line: &str) {
    use ember_core::log::Level;
    use macroquad::logging::{error, info, warn};
    // miniquad hands the line over as a C string: a NUL would panic.
    let clean;
    let line = if line.contains('\0') {
        clean = line.replace('\0', "\u{FFFD}");
        clean.as_str()
    } else {
        line
    };
    match level {
        Level::Info => {
            info!("{}", line);
        }
        Level::Warn => {
            warn!("{}", line);
        }
        Level::Error => {
            error!("{}", line);
        }
    }
}

/// The files fetched so far: path → bytes, or why the fetch failed.
pub type Fetched = std::collections::HashMap<String, Result<Vec<u8>, String>>;

/// What [`run_window_fetching`]'s step asks for next.
pub enum FetchStep<L> {
    /// Fetch these paths (relative to the page on the web, to the
    /// working folder natively), then call the step again.
    Files(Vec<String>),
    /// Everything is here: play this game.
    Run(L),
    /// Stop and show this message in the window.
    Fail(String),
}

/// Open the window, then fetch files until `step` has what it needs and
/// returns the game (ADR-067: the web player reads its project this way,
/// since the web has no filesystem). Each call sees every file fetched
/// so far. A `Fail` stays on screen until the window closes.
pub fn run_window_fetching<L, F>(config: WindowConfig, mut step: F)
where
    L: MainLoop + InputSink + 'static,
    F: FnMut(&Fetched) -> FetchStep<L> + 'static,
{
    install_page_hooks();
    let confirm = config.confirm_close;
    let platform = Platform::new(config.fullscreen);
    Window::from_config(config.to_conf(), async move {
        let mut fetched = Fetched::new();
        loop {
            match step(&fetched) {
                FetchStep::Files(paths) => {
                    for path in paths {
                        let got = macroquad::file::load_file(&path).await.map_err(|e| {
                            ember_core::log_warn!("fetch {path}: {e}");
                            e.to_string()
                        });
                        fetched.insert(path, got);
                    }
                }
                FetchStep::Run(game) => {
                    run_inner(game, confirm, platform).await;
                    return;
                }
                FetchStep::Fail(message) => {
                    ember_core::log_error!("{message}");
                    show_message(&message).await;
                    return;
                }
            }
        }
    });
}

/// Draw `message` until the window closes.
async fn show_message(message: &str) {
    use macroquad::color::{BLACK, WHITE};
    use macroquad::text::draw_text;
    use macroquad::window::clear_background;
    loop {
        clear_background(BLACK);
        for (i, line) in message.lines().enumerate() {
            draw_text(line, 24.0, 48.0 + 32.0 * i as f32, 28.0, WHITE);
        }
        if is_quit_requested() {
            return;
        }
        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(side: u32) -> Image {
        Image::new(side, side)
    }

    #[test]
    fn the_defaults_match_the_old_run_window() {
        let conf = WindowConfig::new("T", 800, 600).to_conf();
        assert_eq!(conf.window_title, "T");
        assert_eq!((conf.window_width, conf.window_height), (800, 600));
        assert!(conf.window_resizable);
        assert!(!conf.high_dpi);
        assert!(!conf.fullscreen);
        assert!(conf.icon.is_none());
    }

    #[test]
    fn options_reach_the_conf() {
        let mut small = square(16);
        small.set_pixel(0, 0, ember_core::Color::WHITE);
        let icon = WindowIcon {
            small,
            medium: square(32),
            big: square(64),
        };
        let conf = WindowConfig::new("T", 1, 1)
            .high_dpi(true)
            .resizable(false)
            .fullscreen(true)
            .with_icon(icon)
            .to_conf();
        assert!(conf.high_dpi && conf.fullscreen);
        assert!(!conf.window_resizable);
        let icon = conf.icon.expect("icon kept");
        assert_eq!(&icon.small[..4], &[255, 255, 255, 255]);
    }

    #[test]
    fn a_wrongly_sized_icon_is_left_out() {
        let icon = WindowIcon {
            small: square(16),
            medium: square(16),
            big: square(64),
        };
        let conf = WindowConfig::new("T", 1, 1).with_icon(icon).to_conf();
        assert!(conf.icon.is_none());
    }
}
