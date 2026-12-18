//! Every basic control of the editor in each of its states, side by
//! side, in the editor's own theme and fonts: a developer's picture to
//! check the controls' look, not part of the editor.
//!
//! ```text
//! EMBER_SCREENSHOT=/tmp/controls.png EMBER_SCREENSHOT_FRAME=20 \
//!   cargo run -p ember-editor --example controls_gallery
//! ```
//!
//! `EMBER_GALLERY_LIGHT=1` draws Ember Light, `EMBER_GALLERY_ACCENT=#4FB6A0`
//! another accent. States are forced each frame (hover, press, focus),
//! so the pointer does nothing here.

use ember_core::Object;
use ember_core::math::Rect;
use ember_editor::app::style::{self, EditorTheme};
use ember_editor::app::{WINDOW_H, WINDOW_W};
use ember_render_macroquad::{MacroquadRenderer, WindowConfig, run_window_with};
use ember_scene::{Node, NodeContext, NodeId, NodeName, NodeTree, SceneLoop};
use ember_servers::MockAudio;
use ember_ui::prelude::*;
use glam::Vec2;
use std::any::Any;

/// What a forced control shows.
#[derive(Clone, Copy, PartialEq)]
enum State {
    Normal,
    Hover,
    Pressed,
    Focus,
    Disabled,
}

const STATES: [(State, &str); 5] = [
    (State::Normal, "Normal"),
    (State::Hover, "Hover"),
    (State::Pressed, "Pressed"),
    (State::Focus, "Focused"),
    (State::Disabled, "Disabled"),
];

/// Builds the gallery on its first frame (after the fonts are in), then
/// keeps each control in its state.
struct Gallery {
    name: String,
    ui_root: NodeId,
    built: bool,
    forced: Vec<(NodeId, State)>,
    /// The open list and the field it hangs from.
    list: Option<(NodeId, NodeId)>,
}

impl Object for Gallery {
    fn class_name() -> &'static str {
        "Gallery"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl NodeName for Gallery {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

fn add(tree: &mut NodeTree, parent: NodeId, node: impl Node) -> NodeId {
    let id = tree.insert(node);
    tree.attach(id, parent).expect("attach");
    id
}

/// A row: its caption at the left, then the controls.
fn row(tree: &mut NodeTree, parent: NodeId, caption: &str) -> NodeId {
    let r = add(
        tree,
        parent,
        HBox::new()
            .with_spacing(12.0)
            .with_min_size(Vec2::new(0.0, 36.0)),
    );
    add(
        tree,
        r,
        Label::new(caption)
            .with_role(TextRole::Caption)
            .with_min_size(Vec2::new(110.0, 28.0)),
    );
    r
}

impl Gallery {
    fn build(&mut self, tree: &mut NodeTree) {
        let p = style::palette();
        let page = add(
            tree,
            self.ui_root,
            Panel::new()
                .with_background(p.dialog)
                .with_border(0.0, None)
                .with_anchors(Anchors::FULL_RECT),
        );
        let col = add(
            tree,
            page,
            VBox::new()
                .with_spacing(10.0)
                .with_padding(Margins::all(24.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        // Type scale: the theme's text roles.
        let r = row(tree, col, "Type");
        for (text, role) in [
            ("Title", TextRole::Title),
            ("Heading", TextRole::Heading),
            ("Body text", TextRole::Body),
            ("Secondary text", TextRole::Secondary),
            ("Caption", TextRole::Caption),
            ("SECTION", TextRole::Section),
        ] {
            add(tree, r, Label::new(text).with_role(role));
        }

        // Buttons, one row a style.
        for (caption, style_) in [
            ("Secondary", ButtonStyle::Normal),
            ("Primary", ButtonStyle::Accent),
            ("Ghost", ButtonStyle::Flat),
        ] {
            let r = row(tree, col, caption);
            for (state, name) in STATES {
                let b = add(
                    tree,
                    r,
                    Button::new(name)
                        .with_style(style_)
                        .with_min_size(Vec2::new(96.0, 28.0)),
                );
                self.forced.push((b, state));
            }
        }

        // Dropdown fields.
        let r = row(tree, col, "Dropdown");
        for (state, name) in STATES {
            let b = add(
                tree,
                r,
                Button::new(name)
                    .dropdown()
                    .with_min_size(Vec2::new(120.0, 28.0)),
            );
            self.forced.push((b, state));
        }

        // Text fields.
        let r = row(tree, col, "Text field");
        for (state, text) in [
            (State::Normal, ""),
            (State::Normal, "Player"),
            (State::Hover, "Player"),
            (State::Focus, "Player"),
            (State::Pressed, "Player one"),
            (State::Disabled, "Player"),
        ] {
            let f = add(
                tree,
                r,
                TextInput::new()
                    .with_text(text)
                    .with_placeholder("Search nodes")
                    .with_min_size(Vec2::new(120.0, 28.0)),
            );
            self.forced.push((f, state));
        }

        // Switches.
        let r = row(tree, col, "Switch");
        for (state, on) in [
            (State::Normal, false),
            (State::Normal, true),
            (State::Hover, false),
            (State::Hover, true),
            (State::Focus, true),
            (State::Disabled, false),
            (State::Disabled, true),
        ] {
            let s = add(tree, r, Switch::new(on));
            self.forced.push((s, state));
        }

        // Segmented.
        let r = row(tree, col, "Segmented");
        let s = add(
            tree,
            r,
            Segmented::new(["In the editor", "In a window"], 0)
                .with_min_size(Vec2::new(260.0, 30.0)),
        );
        self.forced.push((s, State::Normal));
        let s = add(
            tree,
            r,
            Segmented::new(["Left", "Center", "Right"], 1).with_min_size(Vec2::new(220.0, 30.0)),
        );
        self.forced.push((s, State::Focus));

        // An open list, as a dropdown shows it.
        let r = row(tree, col, "Open list");
        let field = add(
            tree,
            r,
            Button::new("Center")
                .dropdown()
                .with_selected(true)
                .with_min_size(Vec2::new(160.0, 28.0)),
        );
        let list = add(
            tree,
            self.ui_root,
            style::popup()
                .with_anchors(Anchors::TOP_LEFT)
                .with_offset(Vec2::new(146.0, 0.0))
                .with_min_size(Vec2::new(160.0, 4.0 * 28.0 + 8.0)),
        );
        let items = add(
            tree,
            list,
            VBox::new()
                .with_padding(Margins::all(4.0))
                .with_anchors(Anchors::FULL_RECT),
        );
        for (i, name) in ["Left", "Center", "Right", "Fill"].iter().enumerate() {
            let b = add(
                tree,
                items,
                Button::new(*name)
                    .flat()
                    .with_indent(ember_ui::widgets::CHECK_INDENT)
                    .with_checked(i == 1)
                    .with_selected(i == 2)
                    .with_min_size(Vec2::new(0.0, 28.0)),
            );
            let _ = b;
        }
        self.list = Some((list, field));
    }
}

impl Gallery {
    /// Keep every forced control in its state (after the root routed
    /// the pointer, which is elsewhere).
    fn force(&self, tree: &mut NodeTree) {
        for &(id, state) in &self.forced {
            let Some(node) = tree.get_mut(id) else {
                continue;
            };
            let any = node.as_any_mut();
            let c: &mut dyn Control = if let Some(b) = any.downcast_mut::<Button>() {
                if state == State::Disabled && !b.is_disabled() {
                    b.set_disabled(true);
                }
                b
            } else if let Some(f) = any.downcast_mut::<TextInput>() {
                if state == State::Disabled && !f.is_disabled() {
                    f.set_disabled(true);
                }
                if state == State::Pressed {
                    // Focused, a word selected.
                    if f.selection().is_none() {
                        f.on_key(ember_input::Key::Home, KeyMods::default());
                        let shift = KeyMods {
                            shift: true,
                            ..KeyMods::default()
                        };
                        for _ in 0..6 {
                            f.on_key(ember_input::Key::Right, shift);
                        }
                    }
                    f.base_mut().focused = true;
                    continue;
                }
                f
            } else if let Some(s) = any.downcast_mut::<Switch>() {
                if state == State::Disabled {
                    s.set_disabled(true);
                }
                s
            } else if let Some(s) = any.downcast_mut::<Segmented>() {
                s
            } else {
                continue;
            };
            match state {
                State::Hover => {
                    c.base_mut().hovered = true;
                    c.on_mouse_enter();
                }
                State::Pressed => {
                    c.base_mut().hovered = true;
                    c.on_mouse_enter();
                    c.on_mouse_down(ember_input::MouseButton::Left, Vec2::ZERO);
                }
                State::Focus => {
                    c.base_mut().focused = true;
                    c.base_mut().focus_visible = true;
                }
                _ => {}
            }
        }
    }
}

impl Gallery {
    /// The open list under its field.
    fn place_list(&self, tree: &mut NodeTree) {
        let Some((list, field)) = self.list else {
            return;
        };
        let at = tree
            .get(field)
            .and_then(|n| n.as_any().downcast_ref::<Button>())
            .map(|b| b.rect());
        if let (Some(at), Some(p)) = (
            at,
            tree.get_mut(list)
                .and_then(|n| n.as_any_mut().downcast_mut::<Panel>()),
        ) {
            p.base_mut().offset = Vec2::new(at.x, at.y + at.h + 4.0);
            p.base_mut().min_size.x = at.w;
        }
    }
}

impl Node for Gallery {
    fn ready(&mut self, ctx: &mut NodeContext) {
        ember_editor::font::install_default_font(ctx.render());
        ember_editor::font::install_ui_fonts(ctx.render());
    }

    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        let tree = ctx.tree();
        if !self.built {
            self.built = true;
            if let Some(r) = tree
                .get_mut(self.ui_root)
                .and_then(|n| n.as_any_mut().downcast_mut::<UiRoot>())
            {
                r.set_theme(style::theme());
            }
            self.build(tree);
        }
        self.place_list(tree);
        self.force(tree);
    }
}

fn main() {
    let mut theme = if std::env::var_os("EMBER_GALLERY_LIGHT").is_some() {
        EditorTheme::ember_light()
    } else {
        EditorTheme::ember_dark()
    };
    if let Some(c) = std::env::var("EMBER_GALLERY_ACCENT")
        .ok()
        .and_then(|h| style::parse_hex(&h).ok())
    {
        theme = theme.with_accent(c);
    }
    style::set_palette(theme);
    let mut tree = NodeTree::new();
    let top = tree.insert(Panel::transparent());
    tree.set_root(top);
    let ui_root = add(&mut tree, top, UiRoot::new(style::theme()));
    add(
        &mut tree,
        top,
        Gallery {
            name: "Gallery".into(),
            ui_root,
            built: false,
            forced: Vec::new(),
            list: None,
        },
    );
    let gallery = SceneLoop::new(
        tree,
        MacroquadRenderer::new(),
        MockAudio::new(),
        Rect::new(0.0, 0.0, WINDOW_W, WINDOW_H),
    )
    .with_viewport_following_window();
    let window = WindowConfig::new("Controls", WINDOW_W as i32, WINDOW_H as i32).high_dpi(true);
    run_window_with(window, gallery);
}
