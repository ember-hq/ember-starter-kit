//! `SceneLoop`: drives a `NodeTree` as a `MainLoop`.

use crate::{DrawContext, NodeTree, SceneError, SceneLibrary, Servers};
use ember_assets::project::CanvasFit;
use ember_assets::{AssetServer, Handle, Texture};
use ember_core::math::Rect;
use ember_core::{ClassDB, Color, MainLoop};
use ember_input::{ActionMap, ActionResolver, Input, InputSink, StepInput};
use ember_servers::{AudioServer, Camera2d, LinearPhysics, Picture, RenderingServer};
use glam::Vec2;
use std::sync::Arc;

/// A fixed canvas the game draws on, scaled to fit the window with its
/// aspect kept; the rest is `bars` (ADR-041).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualResolution {
    pub size: Vec2,
    pub bars: Color,
}

/// Owns a tree plus the backends it runs against. The runner updates
/// `input_mut()` once per frame before calling `process`.
pub struct SceneLoop<R: RenderingServer, A: AudioServer> {
    pub tree: NodeTree,
    rendering: R,
    audio: A,
    physics: LinearPhysics,
    input: Input,
    /// `input` as `physics_process` sees it (ADR-088).
    steps: StepInput,
    /// `input` changed since `steps` last took it in.
    input_changed: bool,
    viewport: Rect,
    quit: bool,
    virtual_resolution: Option<VirtualResolution>,
    fit: CanvasFit,
    /// The most `fit` grows the canvas to (v0.5).
    max_canvas: Option<Vec2>,
    /// Keys renamed by the letters they type (an app's shortcuts).
    key_layout: Option<ember_input::KeyLayout>,
    sharp_pixels: bool,
    backdrop: Option<String>,
    /// The backdrop, loaded in `init`.
    backdrop_texture: Option<Handle<Texture>>,
    /// Last size from `MainLoop::resize`; the viewport size until then.
    window: Vec2,
    /// Set by `with_viewport_following_window`.
    viewport_follows_window: bool,
    /// Fills `Input::actions` in `set_input` (ADR-052).
    actions: Option<ActionResolver>,
    /// What scene changes build with (ADR-054).
    classes: Option<Arc<ClassDB>>,
    assets: Option<Arc<AssetServer>>,
    /// Runs the scripts attached to nodes (ADR-068).
    scripts: Option<Box<dyn crate::script::ScriptHost>>,
    /// The last scene change that failed, until taken.
    scene_error: Option<SceneError>,
    /// The dev console over the game (v0.4 D2), when this run has one.
    dev_console: Option<crate::DevConsole>,
}

impl<R: RenderingServer, A: AudioServer> SceneLoop<R, A> {
    pub fn new(tree: NodeTree, rendering: R, audio: A, viewport: Rect) -> Self {
        Self {
            tree,
            rendering,
            audio,
            physics: LinearPhysics::new(),
            input: Input::default(),
            steps: StepInput::new(),
            input_changed: false,
            viewport,
            quit: false,
            virtual_resolution: None,
            fit: CanvasFit::Bars,
            max_canvas: None,
            key_layout: None,
            sharp_pixels: false,
            backdrop: None,
            backdrop_texture: None,
            window: Vec2::new(viewport.w, viewport.h),
            viewport_follows_window: false,
            actions: None,
            classes: None,
            assets: None,
            scripts: None,
            scene_error: None,
            dev_console: None,
        }
    }

    /// The `ClassDB` scene changes instance with (ADR-054). Needed for
    /// `ctx.change_scene(packed_scene)` and for a path.
    pub fn with_class_db(mut self, classes: impl Into<Arc<ClassDB>>) -> Self {
        self.classes = Some(classes.into());
        self
    }

    /// The `AssetServer` scene changes load with: `ctx.change_scene(
    /// "levels/2.escene")`, and `instance:` entries in a changed-to scene.
    pub fn with_assets(mut self, assets: impl Into<Arc<AssetServer>>) -> Self {
        self.assets = Some(assets.into());
        self
    }

    /// The host that runs scripts attached to nodes (ADR-068), such as
    /// `ember_script::LuaHost`. Without one, scripted nodes run as plain
    /// nodes.
    pub fn with_scripts(mut self, host: Box<dyn crate::script::ScriptHost>) -> Self {
        self.scripts = Some(host);
        self
    }

    /// The last scene change that failed, if any; taking it clears it.
    /// A failed change keeps the current scene.
    pub fn take_scene_error(&mut self) -> Option<SceneError> {
        self.scene_error.take()
    }

    /// Builder: a dev console over the game (v0.4 D2, ADR-098) when
    /// `on`: the key under Escape (or F1) opens it, and its lines run in
    /// the game's scripts ([`run_console`](Self::run_console)).
    pub fn with_dev_console(mut self, on: bool) -> Self {
        self.dev_console = on.then(crate::DevConsole::new);
        self
    }

    /// The dev console, if this run has one.
    pub fn dev_console(&self) -> Option<&crate::DevConsole> {
        self.dev_console.as_ref()
    }

    /// Draw the tree, and close the profiler's frame (v0.4 D3): the
    /// draw's time and requests, the node count.
    fn draw_tree(&mut self) {
        let profiling = self.tree.profiling();
        let start = if profiling {
            ember_core::perf::now()
        } else {
            None
        };
        let before = self.rendering.draw_count();
        self.tree.draw(&mut DrawContext::new(&mut self.rendering));
        if profiling {
            let secs = match (start, ember_core::perf::now()) {
                (Some(a), Some(b)) => b - a,
                _ => 0.0,
            };
            let calls = self.rendering.draw_count().saturating_sub(before);
            self.tree.end_profile_frame(secs, calls);
        }
    }

    /// Draw the dev console over the frame, if it is open.
    fn draw_dev_console(&mut self) {
        if let Some(console) = &self.dev_console
            && console.open
        {
            console.draw(&mut self.rendering, self.window);
        }
    }

    /// Run a console line in the game (D2, `NodeTree::run_console`),
    /// between frames. A scene change it asks for is applied now; one
    /// that fails is the reply's error, and the scene stays.
    pub fn run_console(&mut self, source: &str) -> crate::ConsoleReply {
        let mut servers = Servers {
            rendering: &mut self.rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets: self.assets.as_deref(),
            scripts: self.scripts.as_deref(),
        };
        let mut reply = self.tree.run_console(&mut servers, source);
        self.apply_scene_change();
        if let Some(e) = self.scene_error.take() {
            reply
                .error
                .get_or_insert(format!("{e}; keeping the current scene"));
        }
        reply
    }

    /// Apply a change the tree asked for (`NodeTree::apply_scene_change`).
    /// `init` and `process` call it at their end.
    fn apply_scene_change(&mut self) {
        if !self.tree.scene_change_pending() {
            return;
        }
        let mut servers = Servers {
            rendering: &mut self.rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets: self.assets.as_deref(),
            scripts: self.scripts.as_deref(),
        };
        let library = SceneLibrary::new(self.classes.as_deref(), self.assets.as_deref());
        if let Some(Err(e)) = self.tree.apply_scene_change(&mut servers, &library) {
            ember_core::log_warn!("warning: {e}; keeping the current scene");
            self.scene_error = Some(e);
        }
    }

    /// Resolve `map`'s named actions into every `Input` this loop is
    /// given, so nodes read `ctx.input().action_pressed("jump")`
    /// (ADR-052).
    pub fn with_action_map(mut self, map: ActionMap) -> Self {
        self.set_action_map(Some(map));
        self
    }

    /// Swap the action map at runtime (rebinding), or
    /// drop it with `None`. Held actions start over: one held across
    /// the swap reads as pressed again on the next frame.
    pub fn set_action_map(&mut self, map: Option<ActionMap>) {
        self.actions = map.map(ActionResolver::new);
    }

    pub fn action_map(&self) -> Option<&ActionMap> {
        self.actions.as_ref().map(ActionResolver::map)
    }

    /// Make the viewport track the window: each `resize` sets it to
    /// `(0, 0, width, height)`, so a game that lays itself out on the
    /// window size reads that size from `RenderingServer::viewport` (from
    /// the next frame on). Ignored while a virtual resolution is set,
    /// whose canvas stays the viewport.
    pub fn with_viewport_following_window(mut self) -> Self {
        self.viewport_follows_window = true;
        self
    }

    /// Draw on a fixed `width` × `height` canvas, letterboxed into the
    /// window with black bars (ADR-041). Nodes see that canvas as their
    /// viewport, and mouse and touch positions arrive in its coordinates.
    pub fn with_virtual_resolution(mut self, width: f32, height: f32) -> Self {
        self.set_virtual_resolution(Some(VirtualResolution {
            size: Vec2::new(width, height),
            bars: Color::BLACK,
        }));
        self
    }

    pub fn set_virtual_resolution(&mut self, virtual_resolution: Option<VirtualResolution>) {
        self.virtual_resolution = virtual_resolution;
        self.fit_canvas();
    }

    /// What a window of another shape shows (v0.4 H2): with `Taller` or
    /// `Wider` the viewport itself grows, and nodes read it as ever.
    /// Only with a virtual resolution.
    pub fn with_canvas_fit(mut self, fit: CanvasFit) -> Self {
        self.fit = fit;
        self.fit_canvas();
        self
    }

    /// Name keys by the letters they type on the player's keyboard, not
    /// by where they sit: an app's shortcuts (Cmd+Z is the key that types
    /// `z`, on AZERTY too). Games keep physical keys. The physical ones
    /// stay in `Input::physical` (v0.4.2).
    pub fn with_typed_keys(mut self) -> Self {
        self.key_layout = Some(ember_input::KeyLayout::new());
        self
    }

    /// The most `fit` grows the canvas to, `(width, height)`: past it
    /// the window shows bars, or the backdrop (v0.5). A side under the
    /// virtual resolution's counts as that side.
    pub fn with_max_canvas(mut self, max: Option<(f32, f32)>) -> Self {
        self.max_canvas = max.map(|(w, h)| Vec2::new(w, h));
        self.fit_canvas();
        self
    }

    /// Draw the canvas at one pixel per unit, then grow it with every
    /// pixel sharp: pixel art (v0.4 L1). Only with a virtual resolution;
    /// a backend without off-screen pictures draws as before.
    pub fn with_sharp_pixels(mut self, on: bool) -> Self {
        self.sharp_pixels = on;
        self
    }

    /// The picture behind the canvas, filling the window, loaded through
    /// the loop's `AssetServer`: what the bars show (v0.4 H2).
    pub fn with_backdrop(mut self, path: Option<&str>) -> Self {
        self.backdrop = path.map(str::to_string);
        self
    }

    /// The canvas drawn now: the virtual resolution, grown as `fit` says.
    fn canvas_size(&self) -> Option<Vec2> {
        let size = self.virtual_resolution?.size;
        let (w, h) = self.fit.canvas_within(
            (size.x, size.y),
            (self.window.x, self.window.y),
            self.max_canvas.map(|m| (m.x, m.y)),
        );
        Some(Vec2::new(w, h))
    }

    /// The viewport follows the canvas.
    fn fit_canvas(&mut self) {
        if let Some(size) = self.canvas_size() {
            self.viewport = Rect::new(0.0, 0.0, size.x, size.y);
        }
    }

    fn load_backdrop(&mut self) {
        let (Some(path), Some(assets)) = (&self.backdrop, &self.assets) else {
            return;
        };
        match assets.texture(path, &mut self.rendering) {
            Ok(t) => self.backdrop_texture = Some(t),
            Err(e) => ember_core::log_warn!("⚠️  backdrop {path}: {e}"),
        }
    }

    /// The backdrop, covering the window from its middle.
    fn draw_backdrop(&mut self) {
        let Some(t) = &self.backdrop_texture else {
            return;
        };
        let t = t.get();
        let size = Vec2::new(t.width as f32, t.height as f32);
        let scale = (self.window / size).max_element();
        let shown = size * scale;
        let at = (self.window - shown) / 2.0;
        self.rendering.draw_sprite(
            t.id,
            Rect::new(at.x, at.y, shown.x, shown.y),
            None,
            Color::WHITE,
        );
    }

    pub fn virtual_resolution(&self) -> Option<VirtualResolution> {
        self.virtual_resolution
    }

    pub fn window_size(&self) -> Vec2 {
        self.window
    }

    /// The camera that maps the canvas onto the window: the letterbox
    /// with a virtual resolution, else the identity.
    pub fn screen_camera(&self) -> Camera2d {
        match self.canvas_size() {
            Some(size) => Camera2d::letterbox(self.window, size),
            None => Camera2d::IDENTITY,
        }
    }

    pub fn input_mut(&mut self) -> &mut Input {
        self.input_changed = true;
        &mut self.input
    }

    /// Give `steps` this frame's input, once. Both passes call it, so a
    /// frame with no physics step is not lost.
    fn feed_steps(&mut self) {
        if std::mem::take(&mut self.input_changed) {
            self.steps.feed(&self.input);
        }
    }

    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = viewport;
    }

    pub fn rendering(&self) -> &R {
        &self.rendering
    }

    pub fn rendering_mut(&mut self) -> &mut R {
        &mut self.rendering
    }

    pub fn physics_mut(&mut self) -> &mut LinearPhysics {
        &mut self.physics
    }

    pub fn audio(&self) -> &A {
        &self.audio
    }

    /// Make the next `process` return `false`.
    pub fn request_quit(&mut self) {
        self.quit = true;
    }
}

impl<R: RenderingServer, A: AudioServer> MainLoop for SceneLoop<R, A> {
    fn init(&mut self) -> bool {
        self.load_backdrop();
        let mut servers = Servers {
            rendering: &mut self.rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets: self.assets.as_deref(),
            scripts: self.scripts.as_deref(),
        };
        self.tree.flush(&mut servers);
        self.apply_scene_change();
        true
    }

    fn process(&mut self, dt: f32) -> bool {
        self.feed_steps();
        let mut servers = Servers {
            rendering: &mut self.rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: &self.input,
            assets: self.assets.as_deref(),
            scripts: self.scripts.as_deref(),
        };
        self.tree.process(&mut servers, dt);
        // The frame boundary: the new scene is readied before `draw`.
        self.apply_scene_change();
        !(self.quit || self.tree.quit_requested())
    }

    /// The tree's script errors (`NodeTree::take_script_errors`).
    fn take_errors(&mut self) -> Vec<String> {
        self.tree.take_script_errors()
    }

    /// The tree's script warnings (`NodeTree::take_script_warnings`).
    fn take_warnings(&mut self) -> Vec<String> {
        self.tree.take_script_warnings()
    }

    /// The tree's window requests (`NodeTree::take_platform_requests`).
    fn take_requests(&mut self) -> Vec<ember_core::PlatformRequest> {
        self.tree.take_platform_requests()
    }

    /// Nodes read the input of [`StepInput`]: a press is seen by exactly
    /// one step, whatever the display's rate (ADR-088).
    fn physics_process(&mut self, fixed_dt: f32) {
        self.feed_steps();
        let mut servers = Servers {
            rendering: &mut self.rendering,
            audio: &mut self.audio,
            physics: &mut self.physics,
            input: self.steps.input(),
            assets: self.assets.as_deref(),
            scripts: self.scripts.as_deref(),
        };
        self.tree.physics_process(&mut servers, fixed_dt);
        self.steps.stepped();
    }

    fn draw(&mut self) {
        self.rendering.begin_frame(self.viewport);
        if let (Some(v), Some(size)) = (self.virtual_resolution, self.canvas_size()) {
            let rect = Camera2d::letterbox_rect(self.window, size);
            // Bars first; the canvas is drawn over them, clipped to it.
            self.rendering.set_clear_color(v.bars);
            self.draw_backdrop();
            let (w, h) = (size.x as u32, size.y as u32);
            if self.sharp_pixels && self.rendering.begin_picture(Picture::Canvas, w, h, v.bars) {
                self.draw_tree();
                self.rendering.end_picture();
                self.rendering.draw_picture(Picture::Canvas, rect);
                self.draw_dev_console();
                self.rendering.end_frame();
                self.audio.flush();
                return;
            }
            self.rendering.set_camera(self.screen_camera());
            self.rendering.push_clip_rect(rect);
            if self.backdrop_texture.is_some() {
                // The canvas hides it: a scene may leave gaps.
                let canvas = Rect::new(0.0, 0.0, size.x, size.y);
                self.rendering.draw_rect(canvas, v.bars);
            }
        }
        self.draw_tree();
        if self.virtual_resolution.is_some() {
            self.rendering.pop_clip_rect();
            self.rendering.set_camera(Camera2d::IDENTITY);
        }
        self.draw_dev_console();
        self.rendering.end_frame();
        self.audio.flush();
    }

    fn finalize(&mut self) {
        self.tree.clear();
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.window = Vec2::new(width, height);
        self.fit_canvas();
        if self.viewport_follows_window && self.virtual_resolution.is_none() {
            self.viewport = Rect::new(0.0, 0.0, width, height);
        }
    }
}

impl<R: RenderingServer, A: AudioServer> InputSink for SceneLoop<R, A> {
    /// With a virtual resolution, mouse and touch positions are mapped
    /// from window pixels to canvas coordinates. Then, with an action
    /// map, `input.actions` is filled (swipe distances are therefore in
    /// canvas units).
    fn set_input(&mut self, mut input: Input) {
        if let Some(layout) = &mut self.key_layout {
            layout.apply(&mut input);
        }
        // The dev console takes its keys first (D2): none reach the game.
        let lines = match self.dev_console.as_mut() {
            Some(console) => console.take_input(&mut input),
            None => Vec::new(),
        };
        if self.virtual_resolution.is_some() {
            let camera = self.screen_camera();
            input.mouse_pos = camera.screen_to_world(input.mouse_pos);
            for touch in &mut input.touch_points {
                touch.position = camera.screen_to_world(touch.position);
            }
        }
        if let Some(actions) = &mut self.actions {
            actions.resolve(&mut input);
        }
        self.input = input;
        self.input_changed = true;
        for line in lines {
            let reply = self.run_console(&line);
            if let Some(console) = self.dev_console.as_mut() {
                console.record(&line, &reply);
            }
        }
    }
}
