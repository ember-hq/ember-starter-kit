//! Spike S0's checks (ADR-068), kept as tests: a script drives a node, the
//! sandbox holds, errors name file and line, a reload replaces the script,
//! and 1,000 callbacks fit the frame budget.

use ember_script::mlua::{AnyUserData, Table, UserData, UserDataFields};
use ember_script::{Script, ScriptVm};
use std::cell::RefCell;
use std::rc::Rc;

type World = Rc<RefCell<Vec<[f32; 2]>>>;

/// `self` for the tests: a node whose `position` lives in Rust.
struct Node {
    id: usize,
    world: World,
}

impl UserData for Node {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("position", |lua, this| {
            let p = this.world.borrow()[this.id];
            let t = lua.create_table_with_capacity(0, 2)?;
            t.raw_set("x", p[0])?;
            t.raw_set("y", p[1])?;
            Ok(t)
        });
        fields.add_field_method_set("position", |_, this, t: Table| {
            this.world.borrow_mut()[this.id] = [t.raw_get("x")?, t.raw_get("y")?];
            Ok(())
        });
    }
}

const PLAYER: &str = "\
local speed = 60
function process(self, dt)
  local p = self.position
  p.x += speed * input_axis() * dt
  self.position = p
end
";

struct Setup {
    vm: ScriptVm,
    world: World,
    nodes: Vec<AnyUserData>,
}

fn setup(count: usize) -> Setup {
    let vm = ScriptVm::new().unwrap();
    let axis = vm.lua().create_function(|_, ()| Ok(1.0f32)).unwrap();
    vm.set_global("input_axis", axis).unwrap();
    let world: World = Rc::new(RefCell::new(vec![[0.0, 0.0]; count]));
    let nodes = (0..count)
        .map(|id| {
            vm.lua()
                .create_userdata(Node {
                    id,
                    world: world.clone(),
                })
                .unwrap()
        })
        .collect();
    Setup { vm, world, nodes }
}

fn process_all(script: &Script, nodes: &[AnyUserData], dt: f32) {
    for n in nodes {
        assert!(script.call("process", (n, dt)).unwrap());
    }
}

#[test]
fn a_script_moves_its_node() {
    let mut s = setup(1);
    let script = s.vm.load("scripts/player.luau", PLAYER).unwrap();
    process_all(&script, &s.nodes, 0.5);
    assert_eq!(s.world.borrow()[0], [30.0, 0.0]);
}

#[test]
fn a_missing_callback_is_skipped() {
    let mut s = setup(1);
    let script = s.vm.load("scripts/empty.luau", "local x = 1").unwrap();
    assert!(!script.call("process", (&s.nodes[0], 0.1)).unwrap());
}

#[test]
fn the_sandbox_has_no_os_io_or_require() {
    let mut s = setup(0);
    s.vm.seal().unwrap();
    let absent: bool =
        s.vm.eval(
            "return os == nil and io == nil and debug == nil and require == nil \
             and loadstring == nil and getfenv == nil and setfenv == nil",
        )
        .unwrap();
    assert!(absent);
}

#[test]
fn libraries_and_engine_globals_are_read_only() {
    let mut s = setup(0);
    assert!(s.vm.load("scripts/a.luau", "math.floor = nil").is_err());
    let script =
        s.vm.load(
            "scripts/b.luau",
            "input_axis = 5\nfunction get() return input_axis end",
        )
        .unwrap();
    // The write landed in the script's own environment, not the engine's.
    let own: f64 = script.function("get").unwrap().call(()).unwrap();
    assert_eq!(own, 5.0);
    assert!(
        s.vm.set_global("late", 1).is_err(),
        "sealed after the first load"
    );
}

#[test]
fn scripts_do_not_see_each_other() {
    let mut s = setup(0);
    let a = s.vm.load("scripts/a.luau", "secret = 42").unwrap();
    let b =
        s.vm.load("scripts/b.luau", "function peek() return secret end")
            .unwrap();
    assert!(a.function("peek").is_none());
    let seen: Option<i32> = b.function("peek").unwrap().call(()).unwrap();
    assert_eq!(seen, None);
}

#[test]
fn errors_name_the_file_and_line_and_do_not_panic() {
    let mut s = setup(1);
    let script =
        s.vm.load(
            "scripts/player.luau",
            "function process(self, dt)\n  local p = self.position\n  p.x += nothing.speed\nend\n",
        )
        .unwrap();
    let err = script.call("process", (&s.nodes[0], 0.1)).unwrap_err();
    assert!(err.message.contains("scripts/player.luau:3:"), "{err}");

    let syntax = s.vm.load("scripts/broken.luau", "function (").unwrap_err();
    assert!(
        syntax.message.contains("scripts/broken.luau:1:"),
        "{syntax}"
    );
}

#[test]
fn loading_again_reloads_the_script() {
    let mut s = setup(1);
    let first = s.vm.load("scripts/player.luau", PLAYER).unwrap();
    process_all(&first, &s.nodes, 0.5);
    let reloaded =
        s.vm.load(
            "scripts/player.luau",
            &PLAYER.replace("speed = 60", "speed = -60"),
        )
        .unwrap();
    process_all(&reloaded, &s.nodes, 0.5);
    assert_eq!(s.world.borrow()[0], [0.0, 0.0]);
}

/// ADR-068's gate: 1,000 callbacks touching `self.position` in under 4 ms of
/// the 16.7 ms frame. Timed only in release (`cargo test --release`).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing needs --release")]
fn a_thousand_callbacks_fit_the_frame_budget() {
    let mut s = setup(1000);
    let script = s.vm.load("scripts/player.luau", PLAYER).unwrap();
    for _ in 0..10 {
        process_all(&script, &s.nodes, 1.0 / 60.0);
    }
    let frames = 100;
    let t = std::time::Instant::now();
    for _ in 0..frames {
        process_all(&script, &s.nodes, 1.0 / 60.0);
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    assert!(ms < 4.0, "{ms:.3} ms per frame of 1,000 callbacks");
}
