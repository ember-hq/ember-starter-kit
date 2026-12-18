//! The docks, headless (v0.4 D7.3): the splitters resize them, the
//! toolbar's toggles, the keys and the rails show and hide them, the
//! arrangement is saved per user in the editor's settings, a narrow
//! window never lets them overlap, and the zoom control stays in the
//! scene view, above the bottom dock.

mod nodes;

use ember_assets::storage::Storage;
use ember_core::MainLoop;
use ember_core::math::Rect;
use ember_editor::Document;
use ember_editor::app::docks::{self, BOTTOM_H, LEFT_MIN, LEFT_W, RAIL_W};
use ember_editor::app::{
    BottomTab, ConsolePanel, DockLayout, DockPlace, DockSide, Docks, EditorApp, EditorLayout,
    LeftTab, MIN_PREVIEW_W, MenuBar, OutputPanel, Toolbar, ZoomBar, build_app_tree, panel,
};
use ember_input::{Input, InputSink, Key};
use ember_scene::{NodeId, PackedScene, SceneLoop};
use ember_servers::{MockAudio, MockRenderer};
use ember_ui::prelude::*;
use glam::Vec2;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

type Editor = SceneLoop<MockRenderer, MockAudio>;

const SCENE: &str = r#"(
    format: 1,
    uid: "uid://docks_test",
    nodes: [
        (name: "Level", class: "Node2D"),
        (name: "Box", class: "Shape2D", parent: ".", properties: {
            "position": Vec2(100.0, 60.0), "size": Vec2(20.0, 20.0),
        }),
    ],
)"#;

/// A fresh settings folder for one test.
fn settings_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ember-editor-docks-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(window: Vec2, settings: Option<&PathBuf>) -> Editor {
    let doc =
        Document::from_scene(&PackedScene::from_ron(SCENE).unwrap(), nodes::classes()).unwrap();
    let mut app = EditorApp::new(doc).with_viewport(Some(Vec2::new(320.0, 180.0)));
    if let Some(dir) = settings {
        app = app.with_storage(Storage::in_dir("ember-editor", dir.clone()));
    }
    let mut e = SceneLoop::new(
        build_app_tree(app),
        MockRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, window.x, window.y),
    );
    assert!(e.init());
    idle(&mut e);
    idle(&mut e);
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

fn idle(e: &mut Editor) {
    step(e, Input::default());
}

fn app(e: &Editor) -> &EditorApp {
    let root = e.tree.root().unwrap();
    e.tree.get(root).unwrap().as_any().downcast_ref().unwrap()
}

fn layout(e: &Editor) -> EditorLayout {
    app(e).layout
}

fn docks_of(e: &Editor) -> DockLayout {
    *app(e).docks()
}

/// The platform's command key, as the editor reads it (Ctrl or Cmd).
const CMD: Key = Key::LeftSuper;

fn keys(e: &mut Editor, down: &[Key], pressed: Key) {
    let mut held = down.to_vec();
    held.push(pressed);
    step(
        e,
        Input {
            keys_down: held,
            keys_pressed: vec![pressed],
            ..Input::default()
        },
    );
    idle(e);
}

fn mouse(pos: Vec2, pressed: bool, down: bool, released: bool) -> Input {
    Input {
        mouse_pos: pos,
        mouse_left_pressed: pressed,
        mouse_left_down: down,
        mouse_left_released: released,
        ..Input::default()
    }
}

fn click(e: &mut Editor, at: Vec2) {
    step(e, mouse(at, true, true, false));
    step(e, mouse(at, false, false, true));
    idle(e);
}

fn centre(r: Rect) -> Vec2 {
    Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn rect_of<C: Control + 'static>(e: &Editor, id: NodeId) -> Rect {
    e.tree.get_as::<C>(id).unwrap().rect()
}

/// `id` and every parent up to the UI root are visible.
fn shown(e: &Editor, id: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(n) = at {
        let node = e.tree.get(n).unwrap();
        let any = node.as_any();
        let visible = any
            .downcast_ref::<Panel>()
            .map(|p| p.base().visible)
            .or_else(|| any.downcast_ref::<Button>().map(|b| b.base().visible))
            .unwrap_or(true);
        if !visible {
            return false;
        }
        at = e.tree.parent(n);
    }
    true
}

fn click_button(e: &mut Editor, id: NodeId) {
    let r = rect_of::<Button>(e, id);
    click(e, centre(r));
}

fn dock_nodes(e: &Editor) -> Docks {
    panel::<Docks>(&e.tree).unwrap().clone()
}

/// The rail or strip button that opens `place`.
fn rail_button(e: &Editor, place: DockPlace) -> NodeId {
    dock_nodes(e)
        .buttons
        .iter()
        .find(|(_, p)| *p == place)
        .map(|(b, _)| *b)
        .unwrap()
}

/// Nothing of the window's chrome overlaps: rails or docks, the scene
/// view and the bottom area side by side.
fn check_no_overlap(l: &EditorLayout) {
    let left = l.outline().x
        + l.outline_w()
            .max(if l.docks.left_shown { 0.0 } else { RAIL_W });
    let preview = l.preview();
    assert!(left <= preview.x + 0.01, "left {left} over {preview:?}");
    let right = if l.docks.right_shown {
        l.inspector().x
    } else {
        l.right_rail().x
    };
    assert!(
        preview.x + preview.w <= right + 0.01,
        "{preview:?} over {right}"
    );
    assert!(right + 0.01 >= preview.x, "right side over the left");
    assert!(preview.w >= MIN_PREVIEW_W - 0.01, "{preview:?}");
}

#[test]
fn the_docks_open_as_at_first_with_the_bottom_one_a_strip() {
    let e = editor();
    let d = docks_of(&e);
    assert!(d.left_shown && d.right_shown && !d.bottom_shown);
    let l = layout(&e);
    assert!((l.outline_w() - LEFT_W).abs() < 0.01);
    let nodes = dock_nodes(&e);
    assert!(shown(&e, nodes.bottom_strip), "the bottom strip shows");
    assert!(!shown(&e, nodes.left_rail) && !shown(&e, nodes.right_rail));
    let strip = rect_of::<Panel>(&e, nodes.bottom_strip);
    assert!((strip.h - docks::STRIP_H).abs() < 0.5, "{strip:?}");
    let preview = l.preview();
    assert!(
        strip.y >= preview.y + preview.h - 0.5,
        "the strip is under the view"
    );
    check_no_overlap(&l);
}

#[test]
fn cmd_b_hides_the_left_dock_behind_a_rail_and_back() {
    let mut e = editor();
    let wide = layout(&e).preview().w;
    let outline = app(&e).panels().unwrap().outline;
    keys(&mut e, &[CMD], Key::B);
    assert!(!docks_of(&e).left_shown);
    let nodes = dock_nodes(&e);
    assert!(shown(&e, nodes.left_rail));
    let rail = rect_of::<Panel>(&e, nodes.left_rail);
    assert!((rail.w - RAIL_W).abs() < 0.5, "{rail:?}");
    let o = panel::<ember_editor::app::Outline>(&e.tree)
        .unwrap()
        .clone();
    assert!(!shown(&e, o.panel), "the outline hides");
    let _ = outline;
    assert!(
        layout(&e).preview().w > wide + 100.0,
        "the view takes the room"
    );
    keys(&mut e, &[CMD], Key::B);
    assert!(docks_of(&e).left_shown);
    assert!(shown(&e, o.panel));
    assert!(!shown(&e, nodes.left_rail));
    assert!((layout(&e).preview().w - wide).abs() < 0.5);
}

#[test]
fn ctrl_works_as_cmd_and_opt_cmd_b_is_the_right_dock() {
    let mut e = editor();
    keys(&mut e, &[Key::LeftControl, Key::LeftAlt], Key::B);
    let d = docks_of(&e);
    assert!(!d.right_shown && d.left_shown, "{d:?}");
    assert!(shown(&e, dock_nodes(&e).right_rail));
    keys(&mut e, &[Key::RightControl, Key::RightAlt], Key::B);
    assert!(docks_of(&e).right_shown);
}

#[test]
fn cmd_j_shows_the_bottom_dock_and_the_view_ends_above_it() {
    let mut e = editor();
    let tall = layout(&e).preview().h;
    keys(&mut e, &[CMD], Key::J);
    let d = docks_of(&e);
    assert!(d.bottom_shown && d.bottom_tab == BottomTab::Output);
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    assert!(o.is_open(&e.tree));
    let l = layout(&e);
    let dock = l.bottom_dock();
    assert!((dock.h - BOTTOM_H).abs() < 0.5, "{dock:?}");
    assert_eq!(rect_of::<Panel>(&e, o.panel), dock);
    let preview = l.preview();
    assert!(preview.h < tall - 150.0);
    assert!(
        preview.y + preview.h <= dock.y + 0.5,
        "{preview:?} over {dock:?}"
    );
    assert!(!shown(&e, dock_nodes(&e).bottom_strip));
    keys(&mut e, &[CMD], Key::J);
    assert!(!docks_of(&e).bottom_shown);
    assert!(!panel::<OutputPanel>(&e.tree).unwrap().is_open(&e.tree));
}

#[test]
fn shift_cmd_f_shows_the_scene_alone_and_brings_the_docks_back() {
    let mut e = editor();
    keys(&mut e, &[CMD], Key::J);
    keys(&mut e, &[CMD, Key::LeftShift], Key::F);
    let d = docks_of(&e);
    assert!(!d.left_shown && !d.right_shown && !d.bottom_shown, "{d:?}");
    check_no_overlap(&layout(&e));
    keys(&mut e, &[CMD, Key::LeftShift], Key::F);
    let d = docks_of(&e);
    assert!(d.left_shown && d.right_shown && d.bottom_shown, "{d:?}");
}

#[test]
fn the_dock_keys_are_heard_while_playing() {
    let mut e = editor();
    keys(&mut e, &[], Key::F6);
    assert!(app(&e).play_session().is_some(), "{}", app(&e).status);
    keys(&mut e, &[CMD], Key::B);
    assert!(!docks_of(&e).left_shown);
    keys(&mut e, &[CMD], Key::J);
    assert!(docks_of(&e).bottom_shown);
}

#[test]
fn a_rail_icon_shows_its_dock_on_that_tab() {
    let mut e = editor();
    keys(&mut e, &[CMD], Key::B);
    let project = rail_button(&e, DockPlace::Left(LeftTab::Project));
    click_button(&mut e, project);
    let d = docks_of(&e);
    assert!(d.left_shown);
    assert_eq!(d.left_tab, LeftTab::Project);
    let o = panel::<ember_editor::app::Outline>(&e.tree)
        .unwrap()
        .clone();
    assert_eq!(o.tab, ember_editor::app::DockTab::Project);
}

#[test]
fn the_bottom_strip_opens_the_dock_on_the_tab_clicked() {
    let mut e = editor();
    let console = rail_button(&e, DockPlace::Bottom(BottomTab::Console));
    click_button(&mut e, console);
    let d = docks_of(&e);
    assert!(d.bottom_shown && d.bottom_tab == BottomTab::Console);
    assert!(app(&e).console_shown());
    let c = panel::<ConsolePanel>(&e.tree).unwrap().clone();
    assert!(shown(&e, c.panel));
    // Its chips move between the tabs.
    click_button(&mut e, c.tabs.output);
    assert_eq!(docks_of(&e).bottom_tab, BottomTab::Output);
    assert!(panel::<OutputPanel>(&e.tree).unwrap().is_open(&e.tree));
    assert!(!shown(&e, c.panel));
    // The head's close button hides the dock.
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    click_button(&mut e, o.hide);
    assert!(!docks_of(&e).bottom_shown);
}

#[test]
fn the_toolbar_toggles_show_and_hide_each_dock() {
    let mut e = editor();
    let t = panel::<Toolbar>(&e.tree).unwrap().clone();
    click_button(&mut e, t.dock_left);
    assert!(!docks_of(&e).left_shown);
    click_button(&mut e, t.dock_bottom);
    assert!(docks_of(&e).bottom_shown);
    click_button(&mut e, t.dock_right);
    assert!(!docks_of(&e).right_shown);
    // Lit for the docks shown: the icon in the accent (the words
    // selected without the icon sheet).
    let lit = |e: &Editor, id| {
        let b = e.tree.get_as::<Button>(id).unwrap();
        match b.icon {
            Some(icon) => icon.tint == Some(ember_editor::app::style::palette().accent),
            None => b.selected,
        }
    };
    assert!(!lit(&e, t.dock_left) && lit(&e, t.dock_bottom) && !lit(&e, t.dock_right));
}

#[test]
fn a_splitter_drags_its_dock_and_a_double_click_puts_it_back() {
    let mut e = editor();
    let split = dock_nodes(&e).left_split;
    let at = centre(rect_of::<Splitter>(&e, split));
    step(&mut e, mouse(at, true, true, false));
    for dx in [20.0, 50.0, 80.0] {
        step(&mut e, mouse(at + Vec2::new(dx, 0.0), false, true, false));
    }
    step(&mut e, mouse(at + Vec2::new(80.0, 0.0), false, false, true));
    idle(&mut e);
    assert!((docks_of(&e).left_w - (LEFT_W + 80.0)).abs() < 0.5);
    assert!((layout(&e).outline_w() - (LEFT_W + 80.0)).abs() < 0.5);
    let o = panel::<ember_editor::app::Outline>(&e.tree)
        .unwrap()
        .clone();
    assert!((rect_of::<Panel>(&e, o.panel).w - (LEFT_W + 80.0)).abs() < 0.5);
    // Dragged far: held at its minimum.
    let at = centre(rect_of::<Splitter>(&e, split));
    step(&mut e, mouse(at, true, true, false));
    step(
        &mut e,
        mouse(at - Vec2::new(500.0, 0.0), false, true, false),
    );
    step(
        &mut e,
        mouse(at - Vec2::new(500.0, 0.0), false, false, true),
    );
    idle(&mut e);
    assert!((docks_of(&e).left_w - LEFT_MIN).abs() < 0.5);
    // A double click: its first width.
    let at = centre(rect_of::<Splitter>(&e, split));
    click(&mut e, at);
    click(&mut e, at);
    assert!((docks_of(&e).left_w - LEFT_W).abs() < 0.5);
}

#[test]
fn the_bottom_splitter_drags_the_dock_taller() {
    let mut e = editor();
    keys(&mut e, &[CMD], Key::J);
    let split = dock_nodes(&e).bottom_split;
    let at = centre(rect_of::<Splitter>(&e, split));
    step(&mut e, mouse(at, true, true, false));
    step(&mut e, mouse(at - Vec2::new(0.0, 60.0), false, true, false));
    step(&mut e, mouse(at - Vec2::new(0.0, 60.0), false, false, true));
    idle(&mut e);
    assert!((docks_of(&e).bottom_h - (BOTTOM_H + 60.0)).abs() < 0.5);
    assert!((layout(&e).bottom_dock().h - (BOTTOM_H + 60.0)).abs() < 0.5);
}

#[test]
fn the_arrangement_is_saved_in_the_settings_and_read_back() {
    let dir = settings_dir();
    // Another section of the file stays as it was.
    std::fs::write(
        dir.join("settings.json"),
        r#"{ "play": { "button": "main" } }"#,
    )
    .unwrap();
    let mut e = open(Vec2::new(1100.0, 700.0), Some(&dir));
    keys(&mut e, &[CMD], Key::B);
    keys(&mut e, &[CMD], Key::J);
    let console = panel::<OutputPanel>(&e.tree).unwrap().tabs.console;
    click_button(&mut e, console);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved["play"]["button"], "main", "{saved}");
    assert_eq!(saved["layout"]["left_shown"], false, "{saved}");
    assert_eq!(saved["layout"]["bottom_shown"], true, "{saved}");
    assert_eq!(saved["layout"]["bottom_tab"], "console", "{saved}");

    let again = open(Vec2::new(1100.0, 700.0), Some(&dir));
    let d = docks_of(&again);
    assert!(!d.left_shown && d.right_shown && d.bottom_shown, "{d:?}");
    assert_eq!(d.bottom_tab, BottomTab::Console);
    assert!(shown(&again, dock_nodes(&again).left_rail));
    let c = panel::<ConsolePanel>(&again.tree).unwrap().clone();
    assert!(shown(&again, c.panel), "the console's tab is in front");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_broken_settings_file_opens_the_docks_as_at_first() {
    let dir = settings_dir();
    std::fs::write(dir.join("settings.json"), "{ not json").unwrap();
    let mut e = open(Vec2::new(1100.0, 700.0), Some(&dir));
    assert_eq!(docks_of(&e), DockLayout::default());
    // Wrong values: each one falls back alone.
    std::fs::write(
        dir.join("settings.json"),
        r#"{ "layout": { "left_width": "wide", "right_width": 5000, "bottom_tab": "nope", "right_shown": false } }"#,
    )
    .unwrap();
    let again = open(Vec2::new(1100.0, 700.0), Some(&dir));
    let d = docks_of(&again);
    assert!((d.left_w - LEFT_W).abs() < 0.01);
    assert!((d.right_w - docks::RIGHT_MAX).abs() < 0.01, "clamped");
    assert_eq!(d.bottom_tab, BottomTab::Output);
    assert!(!d.right_shown);
    // Still works, and saves over the broken file.
    keys(&mut e, &[CMD], Key::B);
    assert!(!docks_of(&e).left_shown);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn view_reset_layout_puts_the_docks_back() {
    let mut e = editor();
    keys(&mut e, &[CMD], Key::B);
    keys(&mut e, &[CMD], Key::J);
    app_request(
        &mut e,
        ember_editor::app::EditorCommand::ResizeDock(DockSide::Right, 500.0),
    );
    assert!((docks_of(&e).right_w - 500.0).abs() < 0.5);
    app_request(&mut e, ember_editor::app::EditorCommand::ResetLayout);
    let d = docks_of(&e);
    assert!(d.left_shown && d.right_shown && !d.bottom_shown);
    assert!((d.right_w - docks::RIGHT_W).abs() < 0.5);
}

fn app_request(e: &mut Editor, command: ember_editor::app::EditorCommand) {
    let root = e.tree.root().unwrap();
    e.tree
        .get_as_mut::<EditorApp>(root)
        .unwrap()
        .request(command);
    idle(e);
    idle(e);
}

#[test]
fn a_narrow_window_shrinks_the_docks_and_never_overlaps() {
    for w in [520.0, 640.0, 760.0, 900.0] {
        let mut e = open(Vec2::new(w, 520.0), None);
        let l = layout(&e);
        check_no_overlap(&l);
        let o = panel::<ember_editor::app::Outline>(&e.tree)
            .unwrap()
            .clone();
        let outline = rect_of::<Panel>(&e, o.panel);
        assert!(
            outline.x + outline.w <= l.preview().x + 0.5,
            "{w}: {outline:?}"
        );
        keys(&mut e, &[CMD], Key::J);
        check_no_overlap(&layout(&e));
        // The window grows: the docks go back towards their widths.
        e.set_viewport(Rect::new(0.0, 0.0, 1400.0, 800.0));
        idle(&mut e);
        idle(&mut e);
        let l = layout(&e);
        assert!(
            (l.outline_w() - LEFT_W).abs() < 0.5,
            "{w}: {}",
            l.outline_w()
        );
        check_no_overlap(&l);
    }
}

#[test]
fn the_zoom_control_stays_in_the_scene_view_above_the_bottom_dock() {
    let mut e = editor();
    let zoom = panel::<ZoomBar>(&e.tree).unwrap().clone();
    let inside = |e: &Editor| {
        let bar = rect_of::<Panel>(e, zoom.panel);
        let view = layout(e).preview();
        assert!(shown(e, zoom.panel));
        assert!(
            bar.x >= view.x && bar.x + bar.w <= view.x + view.w - 4.0,
            "{bar:?} {view:?}"
        );
        assert!(
            bar.y >= view.y && bar.y + bar.h <= view.y + view.h - 4.0,
            "{bar:?} {view:?}"
        );
        bar
    };
    let low = inside(&e);
    keys(&mut e, &[CMD], Key::J);
    let high = inside(&e);
    let dock = layout(&e).bottom_dock();
    assert!(high.y + high.h <= dock.y - 4.0, "{high:?} over {dock:?}");
    assert!(high.y < low.y - 100.0);
    keys(&mut e, &[CMD], Key::B);
    keys(&mut e, &[CMD, Key::LeftAlt], Key::B);
    inside(&e);
}

#[test]
fn a_menu_is_under_its_title_the_frame_it_opens() {
    let mut e = editor();
    let m = panel::<MenuBar>(&e.tree).unwrap().clone();
    let view = m.menus.iter().find(|m| m.title == "View").unwrap().clone();
    let title = rect_of::<Button>(&e, view.button);
    let at = centre(title);
    step(&mut e, mouse(at, true, true, false));
    step(&mut e, mouse(at, false, false, true));
    // Drawn this frame: already under its title.
    assert!(shown(&e, view.panel));
    let r = rect_of::<Panel>(&e, view.panel);
    assert!((r.x - title.x).abs() < 1.0, "{r:?} {title:?}");
    assert!(
        r.y >= title.y + title.h - 1.0 && r.y < title.y + title.h + 12.0,
        "{r:?}"
    );
    // It lists the dock commands.
    let names: Vec<String> = view
        .items
        .iter()
        .map(|(b, _)| e.tree.get_as::<Button>(*b).unwrap().text.clone())
        .collect();
    for name in [
        "Left Dock",
        "Right Dock",
        "Bottom Dock",
        "Scene Only",
        "Reset Layout",
    ] {
        assert!(names.iter().any(|n| n == name), "{names:?}");
    }
}

#[test]
fn play_and_stop_are_stamped_lines_of_the_output() {
    use ember_editor::play::OutputLine;
    let mut e = editor();
    keys(&mut e, &[CMD], Key::J);
    keys(&mut e, &[], Key::F6);
    assert!(app(&e).play_session().is_some());
    keys(&mut e, &[], Key::F5);
    assert!(app(&e).play_session().is_none());
    idle(&mut e);
    let out = app(&e).output.clone();
    assert!(
        matches!(&out[0], OutputLine::Divider(m) if m.starts_with("Playing the unsaved scene · ")),
        "{out:?}"
    );
    assert!(
        matches!(out.last(), Some(OutputLine::Info(m)) if m.contains("top")),
        "{out:?}"
    );
    let o = panel::<OutputPanel>(&e.tree).unwrap().clone();
    assert_eq!(o.stamps.len(), out.len());
    for s in &o.stamps {
        let b = s.as_bytes();
        assert!(s.len() == 8 && b[2] == b':' && b[5] == b':', "{s}");
    }
}

#[test]
fn a_splitter_shows_the_resize_arrows_over_the_scene_views_pointer() {
    use ember_core::{CursorIcon, PlatformRequest as R};
    let mut e = editor();
    let _ = e.take_requests();
    let hover = |at: Vec2| Input {
        mouse_pos: at,
        ..Input::default()
    };
    let left = centre(rect_of::<Splitter>(&e, dock_nodes(&e).left_split));
    step(&mut e, hover(left));
    idle_at(&mut e, left);
    assert_eq!(app(&e).cursor, CursorIcon::ResizeEw);
    let asked: Vec<_> = e
        .take_requests()
        .into_iter()
        .filter(|r| matches!(r, R::Cursor(_)))
        .collect();
    assert_eq!(asked, [R::Cursor(CursorIcon::ResizeEw)], "asked once");
    keys(&mut e, &[CMD], Key::J);
    let bottom = centre(rect_of::<Splitter>(&e, dock_nodes(&e).bottom_split));
    step(&mut e, hover(bottom));
    idle_at(&mut e, bottom);
    assert_eq!(app(&e).cursor, CursorIcon::ResizeNs);
    // Away from it, in the docks: the arrow.
    let away = centre(layout(&e).inspector());
    step(&mut e, hover(away));
    idle_at(&mut e, away);
    assert_eq!(app(&e).cursor, CursorIcon::Default);
}

/// A frame with the pointer resting at `at`.
fn idle_at(e: &mut Editor, at: Vec2) {
    step(
        e,
        Input {
            mouse_pos: at,
            ..Input::default()
        },
    );
}
