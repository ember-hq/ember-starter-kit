//! `ctx.wire` and `ctx.relay` (ADR-107): a root connects a signal
//! emitted anywhere in the tree to a method of one of its children.

mod common;

use common::Harness;
use ember_macros::Node;
use ember_scene::prelude::*;

/// Emitted by the ball when it leaves the court.
struct PointScored {
    left: bool,
}

/// What the match tells the others after a point.
#[derive(Debug, Clone, PartialEq)]
enum Orders {
    Serve,
    Stop,
}

/// Emitted by the paddle when it obeys: proves the answer went on.
struct Obeyed;

#[derive(Node, Default)]
#[class_name = "Ball"]
struct Ball {
    name: String,
    /// Scores a point on each frame where this is set, then clears it.
    score: Option<bool>,
    orders: Vec<Orders>,
}

impl Ball {
    fn obey(&mut self, orders: &Orders) {
        self.orders.push(orders.clone());
    }
}

impl Node for Ball {
    fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
        // Deferred: the ball is out of the tree while this runs, and
        // must be back in it to hear the orders that answer its point.
        if let Some(left) = self.score.take() {
            ctx.emit_deferred(PointScored { left });
        }
    }
}

#[derive(Node, Default)]
#[class_name = "Hud"]
struct Hud {
    name: String,
    left: u32,
    right: u32,
}

impl Hud {
    /// Counts the point; the third ends the match.
    fn point_scored(&mut self, p: &PointScored) -> Option<Orders> {
        if p.left {
            self.left += 1;
        } else {
            self.right += 1;
        }
        Some(if self.left + self.right >= 3 {
            Orders::Stop
        } else {
            Orders::Serve
        })
    }

    /// Answers nothing: a relay that stays quiet.
    fn obeyed(&mut self, _: &Obeyed) -> Option<Orders> {
        None
    }
}

#[derive(Node, Default)]
#[class_name = "Paddle"]
struct Paddle {
    name: String,
    orders: Vec<Orders>,
}

impl Node for Hud {}
impl Node for Paddle {}

impl Paddle {
    fn obey(&mut self, orders: &Orders) -> Option<Obeyed> {
        self.orders.push(orders.clone());
        Some(Obeyed)
    }
}

/// The root only wires, in `ready`.
#[derive(Node, Default)]
#[class_name = "Court"]
struct Court {
    name: String,
    wired: Vec<Option<NodeId>>,
}

impl Node for Court {
    fn ready(&mut self, ctx: &mut NodeContext) {
        self.wired = vec![
            ctx.relay(Hud::point_scored),
            ctx.relay(Paddle::obey),
            ctx.wire(Ball::obey),
            ctx.relay(Hud::obeyed),
        ];
    }
}

struct Game {
    tree: NodeTree,
    h: Harness,
    ball: NodeId,
    hud: NodeId,
    paddle: NodeId,
}

impl Game {
    fn new() -> Self {
        let mut tree = NodeTree::with_root(Court::default());
        let root = tree.root().unwrap();
        let mut add = |node: Box<dyn Node>| {
            let id = tree.insert_boxed(node);
            tree.attach(id, root).unwrap();
            id
        };
        let ball = add(Box::<Ball>::default());
        let hud = add(Box::<Hud>::default());
        let paddle = add(Box::<Paddle>::default());
        let mut g = Self {
            tree,
            h: Harness::new(),
            ball,
            hud,
            paddle,
        };
        g.tree.flush(&mut g.h.servers());
        g
    }

    fn score(&mut self, left: bool) {
        self.tree.get_as_mut::<Ball>(self.ball).unwrap().score = Some(left);
        self.tree.process(&mut self.h.servers(), 1.0 / 60.0);
    }

    fn hud(&self) -> &Hud {
        self.tree.get_as::<Hud>(self.hud).unwrap()
    }
}

#[test]
fn a_signal_reaches_the_childs_method_and_its_answer_goes_on() {
    let mut g = Game::new();
    let court = g.tree.get_as::<Court>(g.tree.root().unwrap()).unwrap();
    assert_eq!(
        court.wired,
        [Some(g.hud), Some(g.paddle), Some(g.ball), Some(g.hud)]
    );
    g.score(true);
    g.score(false);
    assert_eq!((g.hud().left, g.hud().right), (1, 1));
    let paddle = g.tree.get_as::<Paddle>(g.paddle).unwrap();
    assert_eq!(paddle.orders, [Orders::Serve, Orders::Serve]);
    g.score(true);
    let ball = g.tree.get_as::<Ball>(g.ball).unwrap();
    assert_eq!(ball.orders, [Orders::Serve, Orders::Serve, Orders::Stop]);
}

#[test]
fn the_child_does_not_hear_what_it_emits_itself() {
    // An `Echo` emits `Orders` and hears them: it is out of the tree
    // while its own `process` runs, so its handler finds no node.
    #[derive(Node, Default)]
    #[class_name = "Echo"]
    struct Echo {
        name: String,
        heard: u32,
    }
    impl Node for Echo {
        fn ready(&mut self, ctx: &mut NodeContext) {
            ctx.wire(|e: &mut Echo, _: &Orders| e.heard += 1);
        }
        fn process(&mut self, _dt: f32, ctx: &mut NodeContext) {
            ctx.emit(Orders::Serve);
        }
    }
    let mut tree = NodeTree::with_root(Node2D::new());
    let root = tree.root().unwrap();
    let echo = tree.insert(Echo::default());
    tree.attach(echo, root).unwrap();
    let inner = tree.insert(Echo::default());
    tree.attach(inner, echo).unwrap();
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    tree.process(&mut h.servers(), 1.0 / 60.0);
    // The outer one wired its child, which hears the outer one's
    // emit but not its own.
    assert_eq!(tree.get_as::<Echo>(inner).unwrap().heard, 1);
    assert_eq!(tree.get_as::<Echo>(echo).unwrap().heard, 0);
}

#[test]
fn without_such_a_child_nothing_is_connected() {
    let mut tree = NodeTree::with_root(Court::default());
    let root = tree.root().unwrap();
    let ball = tree.insert(Ball::default());
    tree.attach(ball, root).unwrap();
    let mut h = Harness::new();
    tree.flush(&mut h.servers());
    let court = tree.get_as::<Court>(root).unwrap();
    assert_eq!(court.wired, [None, None, Some(ball), None]);
    assert_eq!(tree.signals().len(), 1);
}

#[test]
fn a_freed_child_is_disconnected() {
    let mut g = Game::new();
    g.tree.remove(g.hud);
    g.score(true);
    g.tree.process(&mut g.h.servers(), 1.0 / 60.0);
    let paddle = g.tree.get_as::<Paddle>(g.paddle).unwrap();
    assert!(paddle.orders.is_empty(), "no hud, no orders");
    assert_eq!(g.tree.signals().len(), 2, "the paddle and the ball stay");
}
