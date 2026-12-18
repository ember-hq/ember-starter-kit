//! What one layout pass costs: each control is measured once, and a
//! hidden page of a collapsing box does not make every frame lay out
//! again.

mod common;
use common::*;
use ember_core::Object;
use ember_core::math::Rect;
use ember_scene::{Node, NodeId, NodeName, NodeTree};
use ember_servers::MockRenderer;
use ember_ui::layout::{layout_children, measure_node, needs_layout};
use ember_ui::prelude::*;
use glam::Vec2;
use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const SCREEN: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

/// A fixed-size control that counts its measures in `counter`.
struct Counted {
    name: String,
    base: ControlBase,
    counter: Arc<AtomicUsize>,
    uses_available: bool,
}

impl Object for Counted {
    fn class_name() -> &'static str {
        "Counted"
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl NodeName for Counted {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
}

impl Control for Counted {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn draw_control(&self, _ui: &mut UiDrawContext) {}
    fn measure(&self, available: Vec2, _m: &Measure) -> Vec2 {
        self.counter.fetch_add(1, Ordering::Relaxed);
        if self.uses_available {
            Vec2::new(available.x.min(100.0), 10.0)
        } else {
            Vec2::new(40.0, 10.0)
        }
    }
    fn measure_uses_available(&self) -> bool {
        self.uses_available
    }
}

control_node!(Counted);

fn tree() -> (NodeTree, NodeId) {
    let mut t = NodeTree::new();
    let root = t.insert(Plain {
        name: "Root".into(),
    });
    t.set_root(root);
    (t, root)
}

fn add(tree: &mut NodeTree, parent: NodeId, node: impl Node) -> NodeId {
    let id = tree.insert(node);
    tree.attach(id, parent).unwrap();
    id
}

fn registry() -> ControlRegistry {
    let mut r = ControlRegistry::with_builtins();
    r.register::<Counted>();
    r
}

fn layout(tree: &mut NodeTree, reg: &ControlRegistry, root: NodeId) {
    let render = MockRenderer::new();
    layout_children(tree, reg, &render, root, SCREEN, &Arc::new(Theme::dark()));
}

fn counted(counter: &Arc<AtomicUsize>, uses_available: bool) -> Counted {
    Counted {
        name: "Counted".into(),
        base: ControlBase::new(),
        counter: Arc::clone(counter),
        uses_available,
    }
}

/// `depth` boxes inside each other, the counted leaf at the bottom.
fn nested(t: &mut NodeTree, root: NodeId, depth: usize, leaf: Counted) -> NodeId {
    let mut parent = add(t, root, VBox::new().with_anchors(Anchors::FULL_RECT));
    for _ in 1..depth {
        parent = add(t, parent, VBox::new());
    }
    add(t, parent, leaf)
}

#[test]
fn a_deep_control_is_measured_once_per_pass() {
    let (mut t, root) = tree();
    let reg = registry();
    let counter = Arc::new(AtomicUsize::new(0));
    let leaf = nested(&mut t, root, 12, counted(&counter, false));
    layout(&mut t, &reg, root);
    assert_eq!(
        counter.load(Ordering::Relaxed),
        1,
        "not once per level above it"
    );
    let r = reg.cast(t.get(leaf).unwrap()).unwrap().rect();
    assert_eq!(r.h, 10.0, "the cached size is the one it measured");
}

#[test]
fn a_control_that_follows_the_space_is_measured_at_every_level() {
    let (mut t, root) = tree();
    let reg = registry();
    let counter = Arc::new(AtomicUsize::new(0));
    nested(&mut t, root, 4, counted(&counter, true));
    layout(&mut t, &reg, root);
    assert!(
        counter.load(Ordering::Relaxed) > 1,
        "its size can change with each level's space, so it is not reused"
    );
}

#[test]
fn measure_node_gives_the_same_size_with_the_cache() {
    let (mut t, root) = tree();
    let reg = registry();
    let counter = Arc::new(AtomicUsize::new(0));
    let col = add(&mut t, root, VBox::new().with_spacing(5.0));
    for _ in 0..3 {
        add(&mut t, col, counted(&counter, false));
    }
    let render = MockRenderer::new();
    let theme = Theme::dark();
    let m = Measure::new(&render, &theme);
    let size = measure_node(&t, &reg, &m, col, SCREEN.size()).unwrap();
    assert_eq!(size, Vec2::new(40.0, 40.0));
}

#[test]
fn a_hidden_page_of_a_collapsing_box_does_not_ask_for_layout_every_frame() {
    let (mut t, root) = tree();
    let reg = registry();
    let pages = add(
        &mut t,
        root,
        VBox::new()
            .collapsing_hidden()
            .with_anchors(Anchors::FULL_RECT),
    );
    let shown = add(&mut t, pages, VBox::new());
    add(
        &mut t,
        shown,
        Panel::new().with_min_size(Vec2::new(10.0, 10.0)),
    );
    let hidden = add(&mut t, pages, VBox::new());
    add(
        &mut t,
        hidden,
        Panel::new().with_min_size(Vec2::new(10.0, 10.0)),
    );
    reg.cast_mut(t.get_mut(hidden).unwrap())
        .unwrap()
        .base_mut()
        .visible = false;

    layout(&mut t, &reg, root);
    assert!(
        !needs_layout(&t, &reg, root),
        "what is inside the hidden page is never laid out, and does not count"
    );

    reg.cast_mut(t.get_mut(hidden).unwrap())
        .unwrap()
        .base_mut()
        .visible = true;
    assert!(
        needs_layout(&t, &reg, root),
        "showing the page asks for layout"
    );
    layout(&mut t, &reg, root);
    assert!(!needs_layout(&t, &reg, root));
}
