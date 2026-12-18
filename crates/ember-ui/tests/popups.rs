//! A control shown or moved during a frame (a dropdown opened by a
//! click) is laid out again before that frame is drawn: it never shows
//! for a frame at its old place.

mod common;
use common::*;
use ember_core::math::Rect;
use ember_input::Input;
use ember_ui::prelude::*;
use glam::Vec2;

/// A menu title at (100, 0) and its hidden dropdown with one item; a
/// click on the title shows the dropdown under it.
fn menu() -> (Ui, NodeIdOf, NodeIdOf, NodeIdOf) {
    let mut ui = Ui::new();
    let title = ui.button("File", 100.0, 0.0);
    let dropdown = ui.add(Panel::new().with_min_size(Vec2::new(200.0, 0.0)).hidden());
    let column = ui.tree.insert(VBox::new());
    ui.tree.attach(column, dropdown).unwrap();
    let item = ui.tree.insert(Button::new("Save"));
    ui.tree.attach(item, column).unwrap();
    ui.tree.connect::<ButtonClicked>(ui.root, move |ctx, ev| {
        if ev.button != title {
            return;
        }
        let under = ctx
            .tree()
            .get_as_mut::<Button>(title)
            .map(|b| b.rect())
            .unwrap_or_default();
        if let Some(p) = ctx.tree().get_as_mut::<Panel>(dropdown) {
            p.base_mut().offset = Vec2::new(under.x, under.y + under.h);
            p.base_mut().visible = true;
        }
    });
    ui.frame(Input::default());
    (ui, title, dropdown, item)
}

type NodeIdOf = ember_scene::NodeId;

#[test]
fn a_dropdown_opened_by_a_click_is_under_its_title_the_frame_it_shows() {
    let (mut ui, title, dropdown, item) = menu();
    let t = ui.get::<Button>(title).rect();
    let at = Vec2::new(t.x + 5.0, t.y + 5.0);
    ui.mouse(at, true, false);
    ui.mouse(at, false, true);
    assert_eq!(ui.clicks(), vec![title]);
    // No frame in between: what is drawn now is what this frame left.
    let panel = ui.get::<Panel>(dropdown);
    assert!(panel.base().visible);
    assert_eq!(panel.rect().x, t.x);
    assert_eq!(panel.rect().y, t.y + t.h);
    let row = ui.get::<Button>(item).rect();
    assert!(Rect::new(t.x, t.y + t.h, 200.0, 400.0).contains(Vec2::new(row.x, row.y)));
}

/// Moves a panel in its own `process` (after the `UiRoot`'s).
struct Mover {
    name: String,
    panel: NodeIdOf,
}

impl ember_core::Object for Mover {
    fn class_name() -> &'static str {
        "Mover"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl ember_scene::NodeName for Mover {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

impl ember_scene::Node for Mover {
    fn process(&mut self, _dt: f32, ctx: &mut ember_scene::NodeContext) {
        if let Some(p) = ctx.tree().get_as_mut::<Panel>(self.panel) {
            p.base_mut().offset.x += 10.0;
        }
    }
}

#[test]
fn a_control_moved_by_a_later_node_is_laid_out_the_same_frame() {
    let mut ui = Ui::new();
    let panel = ui.add(Panel::new().with_min_size(Vec2::new(50.0, 50.0)));
    let mover = ui.tree.insert(Mover {
        name: "Mover".into(),
        panel,
    });
    // A sibling of the UiRoot's children, processed after the UiRoot.
    ui.tree.attach(mover, ui.root).unwrap();
    ui.frame(Input::default());
    assert_eq!(ui.get::<Panel>(panel).rect().x, 10.0);
    ui.frame(Input::default());
    assert_eq!(ui.get::<Panel>(panel).rect().x, 20.0);
}
