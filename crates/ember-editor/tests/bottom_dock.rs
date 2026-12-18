//! The bottom dock's panels, headless (v0.4 editor polish): nothing a
//! panel holds draws outside the dock (a short dock never spills under
//! the status bar), the close button stays inside a narrow dock, the
//! Profiler's page scrolls both ways, and the Output keeps its lines
//! from one Play to the next, each Play after a divider, unless Clear on
//! play is on.

use ember_assets::AssetServer;
use ember_assets::storage::Storage;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::docks::{BOTTOM_MIN, DockSide};
use ember_editor::app::shell_view::{ClipBox, dock_head_widths};
use ember_editor::app::{
    BottomTab, ConsolePanel, DockPlace, EditorApp, EditorCommand, EditorPage, EditorSettingsPanel,
    OutputPanel, ProfilerPanel, ShellPanel, build_app_tree, panel,
};
use ember_editor::play::OutputLine;
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, NodeTree, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const PROJECT: &str = r#"(format: 1, name: "Dock", slug: "dock", main_scene: "main.escene")"#;
const MAIN: &str = r#"(format: 1, uid: "uid://main", nodes: [
    (name: "Root", class: "Node2D", script: "scripts/main.luau"),
])"#;
const SCRIPT: &str = "function ready(self) print('ready') end\n\
function process(self, dt) self.n = (self.n or 0) + 1 end\n";

fn temp(what: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-bottom-{what}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The editor on a small game in a `window`, its settings in `settings`.
fn open(window: Vec2, settings: Option<&PathBuf>) -> Editor {
    let dir = temp("game");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("game.eproject"), PROJECT).unwrap();
    std::fs::write(dir.join("main.escene"), MAIN).unwrap();
    std::fs::write(dir.join("scripts/main.luau"), SCRIPT).unwrap();
    let doc = Document::open_with(
        dir.join("main.escene"),
        ember_scene::builtin_classes(),
        AssetServer::new(&dir).unwrap(),
    )
    .unwrap();
    let mut app = EditorApp::new(doc).with_project(dir, "Dock".into());
    if let Some(s) = settings {
        app = app.with_storage(Storage::in_dir("ember-editor", s.clone()));
    }
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, window.x, window.y),
    );
    assert!(e.init());
    frames(&mut e, 3);
    e
}

fn editor() -> Editor {
    open(Vec2::new(1100.0, 700.0), None)
}

fn step(e: &mut Editor, input: Input) {
    e.set_input(input);
    e.process(1.0 / 60.0);
    e.draw();
}

fn frames(e: &mut Editor, n: usize) {
    for _ in 0..n {
        step(e, Input::default());
    }
}

fn key(e: &mut Editor, k: Key) {
    step(
        e,
        Input {
            keys_pressed: vec![k],
            keys_down: vec![k],
            ..Input::default()
        },
    );
    frames(e, 3);
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn request(e: &mut Editor, command: EditorCommand) {
    let root = e.tree.root().unwrap();
    e.tree
        .get_as_mut::<EditorApp>(root)
        .unwrap()
        .request(command);
    frames(e, 3);
}

fn ui_root(tree: &NodeTree) -> NodeId {
    let root = tree.root().unwrap();
    *tree
        .children(root)
        .iter()
        .find(|&&id| tree.get_as::<UiRoot>(id).is_some())
        .unwrap()
}

fn inside(inner: Rect, outer: Rect) -> bool {
    const E: f32 = 0.01;
    inner.x >= outer.x - E
        && inner.y >= outer.y - E
        && inner.x + inner.w <= outer.x + outer.w + E
        && inner.y + inner.h <= outer.y + outer.h + E
}

/// Every control under `id` that shows, with what of it can show: its
/// rect cut by the clips of the controls above it, up to `id`'s.
fn shown_parts(tree: &NodeTree, id: NodeId) -> Vec<(NodeId, Option<Rect>)> {
    let ui = tree.get_as::<UiRoot>(ui_root(tree)).unwrap();
    let registry = ui.registry();
    fn walk(
        tree: &NodeTree,
        registry: &ControlRegistry,
        id: NodeId,
        clip: Option<Rect>,
        out: &mut Vec<(NodeId, Option<Rect>)>,
    ) {
        let Some(c) = tree.get(id).and_then(|n| registry.cast(n)) else {
            return;
        };
        if !c.base().visible {
            return;
        }
        let r = c.rect();
        let part = match clip {
            Some(clip) => clip.intersect(&r),
            None => Some(r),
        };
        out.push((id, part));
        let inner = match (clip, c.clip_children()) {
            (Some(outer), Some(own)) => Some(
                outer
                    .intersect(&own)
                    .unwrap_or(Rect::new(own.x, own.y, 0.0, 0.0)),
            ),
            (outer, own) => own.or(outer),
        };
        for &kid in tree.children(id) {
            walk(tree, registry, kid, inner, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, registry, id, None, &mut out);
    out
}

/// The panel of the bottom dock's `tab` (its surface).
fn dock_panel(e: &Editor, tab: BottomTab) -> NodeId {
    match tab {
        BottomTab::Output => panel::<OutputPanel>(&e.tree).unwrap().panel,
        BottomTab::Console => panel::<ConsolePanel>(&e.tree).unwrap().panel,
        BottomTab::Shell => panel::<ShellPanel>(&e.tree).unwrap().panel,
        BottomTab::Profiler => panel::<ProfilerPanel>(&e.tree).unwrap().panel,
    }
}

fn hide_button(e: &Editor, tab: BottomTab) -> NodeId {
    match tab {
        BottomTab::Output => panel::<OutputPanel>(&e.tree).unwrap().hide,
        BottomTab::Console => panel::<ConsolePanel>(&e.tree).unwrap().hide,
        BottomTab::Shell => panel::<ShellPanel>(&e.tree).unwrap().hide,
        BottomTab::Profiler => panel::<ProfilerPanel>(&e.tree).unwrap().hide,
    }
}

fn rect_of(e: &Editor, id: NodeId) -> Rect {
    let ui = e.tree.get_as::<UiRoot>(ui_root(&e.tree)).unwrap();
    ui.registry().cast(e.tree.get(id).unwrap()).unwrap().rect()
}

/// For each tab of the dock: everything its panel shows is inside the
/// dock, and its close button is whole and inside it.
fn check_every_tab_stays_inside(e: &mut Editor) {
    for tab in BottomTab::ALL {
        request(e, EditorCommand::OpenDock(DockPlace::Bottom(tab)));
        frames(e, 20);
        let dock = app(e).layout.bottom_dock();
        assert!(dock.h > 0.0 && dock.y + dock.h <= app(e).layout.status().y + 0.01);
        let id = dock_panel(e, tab);
        let r = rect_of(e, id);
        assert!(
            inside(r, dock) && inside(dock, r),
            "{tab:?}: {r:?} {dock:?}"
        );
        for (node, part) in shown_parts(&e.tree, id) {
            if let Some(part) = part {
                assert!(
                    inside(part, dock),
                    "{tab:?}: {node:?} shows {part:?} outside the dock {dock:?}"
                );
            }
        }
        let hide = rect_of(e, hide_button(e, tab));
        assert!(
            hide.w >= 20.0,
            "{tab:?}: the close button is whole: {hide:?}"
        );
        assert!(inside(hide, dock), "{tab:?}: {hide:?} outside {dock:?}");
    }
}

#[test]
fn nothing_in_a_short_bottom_dock_shows_under_the_status_bar() {
    let mut e = editor();
    key(&mut e, Key::F5);
    assert!(app(&e).is_playing(), "{}", app(&e).status);
    request(
        &mut e,
        EditorCommand::ResizeDock(DockSide::Bottom, BOTTOM_MIN),
    );
    check_every_tab_stays_inside(&mut e);
}

#[test]
fn a_narrow_dock_keeps_its_close_button_and_actions_inside() {
    let mut e = open(Vec2::new(760.0, 560.0), None);
    key(&mut e, Key::F5);
    check_every_tab_stays_inside(&mut e);
    // The Output's actions are whole at the right; the chips give way.
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Output)),
    );
    let dock = app(&e).layout.bottom_dock();
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    for id in [o.clear, o.clear_on_play, o.clear_on_play_label, o.hide] {
        let r = rect_of(&e, id);
        assert!(r.w > 0.0 && inside(r, dock), "{id:?} {r:?}");
    }
    let clear = rect_of(&e, o.clear);
    let hide = rect_of(&e, o.hide);
    assert!(clear.x < hide.x, "Clear before the close button");
}

#[test]
fn the_dock_head_cuts_its_chips_never_what_follows() {
    // Room for all: the chips at their width, the gap after them.
    let (w, gap) = dock_head_widths(500.0, 4.0, &[(300.0, false), (60.0, false), (26.0, false)]);
    assert_eq!(w, [300.0, 60.0, 26.0]);
    assert_eq!(gap, 500.0 - 300.0 - 60.0 - 26.0 - 8.0);
    // Too narrow: the chips are cut, the actions keep their width.
    let (w, gap) = dock_head_widths(200.0, 4.0, &[(300.0, false), (60.0, false), (26.0, false)]);
    assert_eq!(w, [200.0 - 8.0 - 86.0, 60.0, 26.0]);
    assert_eq!(gap, 0.0);
    // A note shares what the chips leave, and takes the gap.
    let (w, gap) = dock_head_widths(
        500.0,
        4.0,
        &[(300.0, false), (0.0, true), (60.0, false), (26.0, false)],
    );
    assert_eq!(w[1], 500.0 - 300.0 - 60.0 - 26.0 - 12.0);
    assert_eq!(gap, 0.0);
    let (w, _) = dock_head_widths(50.0, 4.0, &[(300.0, false), (60.0, false)]);
    assert_eq!(w[0], 0.0, "never below nothing");
}

/// The Profiler open on a playing game, in a short dock.
fn profiling(window: Vec2) -> Editor {
    let mut e = open(window, None);
    request(&mut e, EditorCommand::ToggleProfiler);
    key(&mut e, Key::F5);
    request(
        &mut e,
        EditorCommand::ResizeDock(DockSide::Bottom, BOTTOM_MIN),
    );
    frames(&mut e, 30);
    e
}

fn page(e: &Editor) -> &ScrollContainer {
    let id = panel::<ProfilerPanel>(&e.tree).unwrap().page;
    e.tree.get_as::<ScrollContainer>(id).unwrap()
}

/// The page's (max scroll, max sideways scroll, scroll, sideways scroll).
fn page_state(e: &Editor) -> (f32, f32, f32, f32) {
    let s = page(e);
    (s.max_scroll(), s.max_scroll_x(), s.scroll(), s.scroll_x())
}

fn wheel(e: &mut Editor, at: Vec2, points: Vec2, shift: bool) {
    let unit = ember_input::wheel_points(Vec2::ONE);
    step(
        e,
        Input {
            mouse_pos: at,
            mouse_wheel: points / unit,
            keys_down: if shift { vec![Key::LeftShift] } else { vec![] },
            ..Input::default()
        },
    );
    frames(e, 2);
}

#[test]
fn a_short_dock_scrolls_the_profiler_down() {
    let mut e = profiling(Vec2::new(1100.0, 700.0));
    assert!(page(&e).base().visible, "the page shows while playing");
    let (max, _, scroll, _) = page_state(&e);
    assert!(max > 0.0, "taller than a short dock: it scrolls");
    assert_eq!(scroll, 0.0);
    let r = page(&e).rect();
    wheel(
        &mut e,
        Vec2::new(r.x + 40.0, r.y + 20.0),
        Vec2::new(0.0, -40.0),
        false,
    );
    assert_eq!(page_state(&e).2, 40.0_f32.min(max));
}

#[test]
fn a_narrow_dock_scrolls_the_profiler_sideways() {
    let mut e = profiling(Vec2::new(760.0, 560.0));
    let r = page(&e).rect();
    assert!(r.w < ember_editor::app::profiler_view::PAGE_MIN_W);
    let (_, max_x, _, x) = page_state(&e);
    assert!(max_x > 0.0, "narrower than the page: it scrolls sideways");
    assert_eq!(x, 0.0);
    let at = Vec2::new(r.x + 40.0, r.y + 20.0);
    // A trackpad's swipe to the left.
    wheel(&mut e, at, Vec2::new(-30.0, 0.0), false);
    assert_eq!(page_state(&e).3, 30.0_f32.min(max_x));
    // Shift with the wheel.
    wheel(&mut e, at, Vec2::new(0.0, -40.0), true);
    let (_, _, y, x) = page_state(&e);
    assert_eq!(x, 70.0_f32.min(max_x));
    assert_eq!(y, 0.0, "Shift turns the wheel: no scroll down");
}

/// The Output's lines, by kind and text.
fn output(e: &Editor) -> Vec<OutputLine> {
    app(e).output.clone()
}

fn dividers(e: &Editor) -> usize {
    output(e)
        .iter()
        .filter(|l| matches!(l, OutputLine::Divider(_)))
        .count()
}

fn prints(e: &Editor) -> usize {
    output(e)
        .iter()
        .filter(|l| matches!(l, OutputLine::Print(_)))
        .count()
}

#[test]
fn the_output_keeps_each_play_after_a_divider() {
    let mut e = editor();
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Output)),
    );
    key(&mut e, Key::F5);
    key(&mut e, Key::F5);
    assert!(app(&e).play_session().is_none());
    assert_eq!((dividers(&e), prints(&e)), (1, 1));
    key(&mut e, Key::F5);
    frames(&mut e, 3);
    let out = output(&e);
    assert_eq!((dividers(&e), prints(&e)), (2, 2), "{out:?}");
    // The second Play starts after the first one's lines and its Stop.
    let second = out
        .iter()
        .rposition(|l| matches!(l, OutputLine::Divider(_)))
        .unwrap();
    assert!(matches!(&out[second - 1], OutputLine::Info(m) if m == "Stopped"));
    let OutputLine::Divider(text) = &out[second] else {
        unreachable!()
    };
    let b = text.as_bytes();
    assert!(text.starts_with("Playing main.escene · "), "{text}");
    assert!(b[b.len() - 3] == b':', "the time, HH:MM: {text}");
    // The panel shows the divider as a row of its own, not a stamped
    // line, and does not count it.
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    assert_eq!(o.labels.len(), out.len());
    let count = e.tree.get_as::<Label>(o.count).unwrap().text.clone();
    assert!(
        count.starts_with(&format!("{} lines", out.len() - 2)),
        "{count}"
    );
    assert!(!e.tree.get(o.empty).unwrap().visible());
    // Clear empties it, and the quiet page comes back.
    request(&mut e, EditorCommand::ClearOutput);
    assert!(output(&e).is_empty());
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    assert!(e.tree.get(o.empty).unwrap().visible());
}

#[test]
fn clear_on_play_wipes_the_output_and_is_remembered() {
    let settings = temp("settings");
    let mut e = open(Vec2::new(1100.0, 700.0), Some(&settings));
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Output)),
    );
    assert!(!app(&e).clears_output_on_play(), "off at first");
    key(&mut e, Key::F5);
    key(&mut e, Key::F5);
    // Flipped from the Output's head: its switch.
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    let r = rect_of(&e, o.clear_on_play);
    let at = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    step(
        &mut e,
        Input {
            mouse_pos: at,
            mouse_left_pressed: true,
            mouse_left_down: true,
            ..Input::default()
        },
    );
    step(
        &mut e,
        Input {
            mouse_pos: at,
            mouse_left_released: true,
            ..Input::default()
        },
    );
    frames(&mut e, 3);
    assert!(app(&e).clears_output_on_play());
    assert!(e.tree.get_as::<Switch>(o.clear_on_play).unwrap().is_on());
    let saved = ember_editor::prefs::EditorSettings::load(&settings);
    assert!(saved.clear_output_on_play(), "saved in the editor settings");
    key(&mut e, Key::F5);
    frames(&mut e, 2);
    let out = output(&e);
    assert!(
        matches!(&out[0], OutputLine::Divider(_)),
        "the Play before is gone: {out:?}"
    );
    assert_eq!((dividers(&e), prints(&e)), (1, 1));
    key(&mut e, Key::F5);
    // Its name turns it off again.
    request(&mut e, EditorCommand::ClearOutputOnPlay(false));
    assert!(!app(&e).clears_output_on_play());
    assert!(!ember_editor::prefs::EditorSettings::load(&settings).clear_output_on_play());
    let _ = std::fs::remove_dir_all(&settings);
}

#[test]
fn clear_on_play_is_also_an_editor_setting_kept_in_step() {
    let mut e = editor();
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Output)),
    );
    request(
        &mut e,
        EditorCommand::OpenEditorSettings {
            page: EditorPage::General,
        },
    );
    let s = panel::<EditorSettingsPanel>(&e.tree).unwrap().clone();
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    let is_on = |e: &Editor, id: NodeId| e.tree.get_as::<Switch>(id).unwrap().is_on();
    assert!(!is_on(&e, s.clear_output) && !is_on(&e, o.clear_on_play));
    // Flipped in Editor Settings: the Output's switch follows.
    let r = e
        .tree
        .get_as::<Switch>(s.clear_output)
        .unwrap()
        .track_rect();
    let at = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    for (pressed, down, released) in [(true, true, false), (false, false, true)] {
        step(
            &mut e,
            Input {
                mouse_pos: at,
                mouse_left_pressed: pressed,
                mouse_left_down: down,
                mouse_left_released: released,
                ..Input::default()
            },
        );
    }
    frames(&mut e, 3);
    assert!(app(&e).clears_output_on_play());
    assert!(is_on(&e, s.clear_output) && is_on(&e, o.clear_on_play));
    // Flipped from the Output: the setting's row follows.
    request(&mut e, EditorCommand::ClearOutputOnPlay(false));
    assert!(!is_on(&e, s.clear_output) && !is_on(&e, o.clear_on_play));
}

#[test]
fn a_shell_tab_never_makes_the_dock_head_taller() {
    let mut e = editor();
    let strip_of = |e: &Editor, tab: BottomTab| e.tree.children(dock_panel(e, tab))[0];
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Profiler)),
    );
    frames(&mut e, 10);
    let profiler = rect_of(&e, strip_of(&e, BottomTab::Profiler)).h;
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Shell)),
    );
    frames(&mut e, 10);
    let strip = strip_of(&e, BottomTab::Shell);
    let before = rect_of(&e, strip).h;
    assert_eq!(before, profiler, "every bottom tab has the same head");
    // A tall chip in the shells' row, as a shell's tab is.
    let row = panel::<ShellPanel>(&e.tree).unwrap().tab_row;
    let tall = e
        .tree
        .insert(Button::new("1 zsh").with_min_size(Vec2::new(60.0, 48.0)));
    e.tree.attach(tall, row).unwrap();
    frames(&mut e, 10);
    assert_eq!(rect_of(&e, strip).h, before, "the head keeps its height");
}

#[test]
fn many_shell_tabs_scroll_sideways_under_the_wheel() {
    let mut e = editor();
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Shell)),
    );
    frames(&mut e, 10);
    let row = panel::<ShellPanel>(&e.tree).unwrap().tab_row;
    let clip = e.tree.parent(e.tree.parent(row).unwrap()).unwrap();
    // More shells than the head holds.
    let mut last = None;
    for i in 0..30 {
        let tab = e
            .tree
            .insert(Button::new(format!("{i} zsh")).with_min_size(Vec2::new(80.0, 0.0)));
        e.tree.attach(tab, row).unwrap();
        last = Some(tab);
    }
    frames(&mut e, 5);
    let last = last.unwrap();
    let box_rect = rect_of(&e, clip);
    let scroll = |e: &Editor| e.tree.get_as::<ClipBox>(clip).unwrap().scroll();
    assert_eq!(scroll(&e), 0.0);
    assert!(
        rect_of(&e, last).x > box_rect.x + box_rect.w,
        "cut off at first"
    );
    let at = Vec2::new(box_rect.x + 40.0, box_rect.y + box_rect.h / 2.0);
    // A plain wheel turned down goes right…
    wheel(&mut e, at, Vec2::new(0.0, -120.0), false);
    let moved = scroll(&e);
    assert!(moved > 0.0, "the wheel scrolls the chips");
    // …and as far as the last shell, never past it.
    for _ in 0..200 {
        wheel(&mut e, at, Vec2::new(0.0, -120.0), false);
    }
    let r = rect_of(&e, last);
    assert!(
        r.x + r.w <= box_rect.x + box_rect.w + 0.5 && r.x >= box_rect.x,
        "the last shell shows: {r:?} in {box_rect:?}"
    );
    let end = scroll(&e);
    // A sideways swipe comes back.
    wheel(&mut e, at, Vec2::new(200.0, 0.0), false);
    assert!(scroll(&e) < end);
    for _ in 0..200 {
        wheel(&mut e, at, Vec2::new(0.0, 120.0), false);
    }
    assert_eq!(scroll(&e), 0.0, "back at the start");
}

#[test]
fn a_new_shell_scrolls_its_tab_into_view() {
    let mut e = open(Vec2::new(700.0, 600.0), None);
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Shell)),
    );
    frames(&mut e, 10);
    for _ in 0..12 {
        request(&mut e, EditorCommand::NewShell);
        frames(&mut e, 4);
    }
    frames(&mut e, 10);
    let p = panel::<ShellPanel>(&e.tree).unwrap().clone();
    assert!(p.shell_tabs.len() >= 12, "{} shells", p.shell_tabs.len());
    let row = p.tab_row;
    let clip = e.tree.parent(e.tree.parent(row).unwrap()).unwrap();
    let b = rect_of(&e, clip);
    let &(tab, close) = p.shell_tabs.last().unwrap();
    let (t, c) = (rect_of(&e, tab), rect_of(&e, close));
    assert!(e.tree.get_as::<ClipBox>(clip).unwrap().scroll() > 0.0);
    assert!(
        t.x >= b.x && c.x + c.w <= b.x + b.w + 0.5,
        "{t:?} {c:?} in {b:?}"
    );
    assert!(c.w <= 18.0 && c.h <= 18.0, "a small ×: {c:?}");
    for _ in 0..12 {
        request(&mut e, EditorCommand::CloseShell(0));
        frames(&mut e, 2);
    }
}

#[test]
fn the_shell_fills_the_pane_at_its_padding() {
    use ember_editor::app::shell_view::{BODY_PAD, TerminalView};
    let mut e = editor();
    request(
        &mut e,
        EditorCommand::OpenDock(DockPlace::Bottom(BottomTab::Shell)),
    );
    frames(&mut e, 10);
    let view = panel::<ShellPanel>(&e.tree).unwrap().view;
    let dock = app(&e).layout.bottom_dock();
    let r = rect_of(&e, view);
    // No box of its own: the pane's padding all round, as the other tabs.
    assert_eq!(r.x, dock.x + BODY_PAD.left, "{r:?} in {dock:?}");
    assert_eq!(r.x + r.w, dock.x + dock.w - BODY_PAD.right);
    assert_eq!(r.y, dock.y + BODY_PAD.top);
    assert_eq!(r.y + r.h, dock.y + dock.h - BODY_PAD.bottom);
    // The grid starts at its corner (once a font measured the cells).
    let m = e.tree.get_as::<TerminalView>(view).unwrap().metrics();
    if m.cell.x > 0.0 {
        assert_eq!(m.origin, Vec2::new(r.x, r.y));
        assert_eq!(m.area, Vec2::new(r.w, r.h));
    }
    request(&mut e, EditorCommand::CloseShell(0));
}
