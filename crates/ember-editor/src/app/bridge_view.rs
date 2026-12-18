//! The bridge in the editor window (D6, ADR-103): Run > Editor Bridge
//! (MCP) turns it on or off; once a frame the calls that came in are
//! answered on the editor's own thread; the menu bar's chip says it is
//! on, shows the session's token, and who is connected; every change a
//! client makes is one undo step and a line in Output.
//!
//! The wire and the listener are [`crate::bridge`]; the MCP front end a
//! client launches is [`crate::mcp`].

use super::{EditorApp, MenuBar, game_canvas, node_mut, set_button, set_visible};
use crate::bridge::{Bridge, Call, Event, PictureAsk, Reply, SessionAt};
use crate::play::OutputLine;
use ember_scene::{DrawContext, NodeContext, NodeId};
use ember_ui::prelude::*;
use serde_json::{Map, Value, json};

/// The chip's colour while a client is connected; the accent while
/// waiting.
const CONNECTED: ember_core::Color = ember_core::Color::new(0.49, 0.36, 0.88, 1.0);

/// The most Output lines `output` gives.
const OUTPUT_MAX: usize = 500;

impl EditorApp {
    /// Run > Editor Bridge (MCP), or the chip: on, or off.
    /// Help > a demo: a new editor window plays it; this one stays as
    /// it is.
    pub fn play_demo(&mut self, index: usize) {
        self.status = match crate::demo::launch_built_in(index) {
            Ok(()) => "A demo opens in a new window".into(),
            Err(e) => {
                self.output
                    .push(OutputLine::Error(format!("The demo cannot start: {e}")));
                format!("The demo cannot start: {e}")
            }
        };
    }

    pub fn toggle_bridge(&mut self) {
        if self.bridge.is_on() {
            self.bridge_off("Bridge off: no MCP client can reach this window now");
        } else if let Err(e) = self.bridge_on() {
            self.output
                .push(OutputLine::Error(format!("The bridge cannot start: {e}")));
            self.status = format!("The bridge cannot start: {e}");
        }
    }

    /// Start the bridge for this window: a port on this machine, a new
    /// token, the session file `ember-editor mcp` reads.
    pub fn bridge_on(&mut self) -> Result<(), String> {
        if self.bridge.is_on() {
            return Ok(());
        }
        let at = self.bridge.at.clone().unwrap_or(SessionAt::Default);
        let (dir, game) = match &self.project {
            Some((dir, name)) => (Some(dir.clone()), Some(name.clone())),
            None => (self.files_root(), None),
        };
        let bridge = Bridge::start(&at, dir, game)?;
        let token = bridge.token.clone();
        let program = std::env::current_exe()
            .ok()
            .map_or_else(|| "ember-editor".into(), |p| p.display().to_string());
        self.output.push(OutputLine::Info(format!(
            "Bridge on, token {token}. MCP clients on this machine can now work in this \
             window: each change they make is one undo step (Cmd+Z) and a line here. \
             Run > Editor Bridge (MCP) turns it off."
        )));
        self.output.push(OutputLine::Info(format!(
            "To connect Claude Code (once): claude mcp add ember -- \"{program}\" mcp"
        )));
        self.status = format!("Bridge on · token {token} · waiting for an MCP client");
        self.bridge.bridge = Some(bridge);
        Ok(())
    }

    /// Stop the bridge: clients are cut off and the session file goes.
    pub fn bridge_off(&mut self, why: &str) {
        if self.bridge.bridge.take().is_none() {
            return;
        }
        if let Ok(mut picture) = self.bridge.picture.lock()
            && let Some(ask) = picture.take()
        {
            let _ = ask.reply.send(Err("the bridge was turned off".into()));
        }
        self.output.push(OutputLine::Info(why.to_string()));
        self.status = why.to_string();
    }

    /// Once a frame, before the editor's own work: what happened on the
    /// wire goes to Output, the calls waiting are answered, the chip
    /// follows.
    pub(super) fn poll_bridge(&mut self, ctx: &mut NodeContext) {
        let (events, calls, locked) = match &self.bridge.bridge {
            Some(b) => (b.events(), b.calls(), b.locked()),
            None => (Vec::new(), Vec::new(), false),
        };
        if !events.is_empty() || !calls.is_empty() {
            self.pace.poke();
        }
        for event in events {
            match event {
                Event::Connected(who) => {
                    self.output.push(OutputLine::Info(format!(
                        "Bridge: {who} connected. Its changes show here, one undo step each"
                    )));
                    self.status = format!("{who} is connected through the bridge");
                }
                Event::Left(who) => {
                    self.output
                        .push(OutputLine::Info(format!("Bridge: {who} left")));
                }
                Event::Refused(what) => {
                    self.output
                        .push(OutputLine::Warning(format!("Bridge: refused {what}")));
                }
            }
        }
        for call in calls {
            if let Some(reply) = self.bridge_call(&call, ctx) {
                let _ = call.reply.send(reply);
            }
        }
        if locked {
            self.bridge_off(
                "Bridge off: five connections came with a wrong token. Turn it on again \
                 for a new token (Run > Editor Bridge (MCP))",
            );
        }
        self.sync_bridge_chip(ctx);
    }

    /// The chip in the menu bar and the menu item's mark.
    fn sync_bridge_chip(&mut self, ctx: &mut NodeContext) {
        let chip = self.bridge.bridge.as_ref().map(|b| {
            let clients = b.clients();
            match clients.as_slice() {
                [] => (format!("●  Bridge on · {}", b.token), false),
                [one] => (format!("●  {one} connected · {}", b.token), true),
                many => (
                    format!("●  {} clients connected · {}", many.len(), b.token),
                    true,
                ),
            }
        });
        let text = chip.as_ref().map(|(t, _)| t.clone());
        if text == self.bridge.chip {
            return;
        }
        let Some(panels) = self.panels else { return };
        let tree = ctx.tree();
        let Some(menu) = node_mut::<MenuBar>(tree, panels.menu).cloned() else {
            return;
        };
        set_visible(tree, menu.bridge, chip.is_some());
        if let Some((text, connected)) = &chip {
            set_button(tree, menu.bridge, text);
            if let Some(b) = node_mut::<Button>(tree, menu.bridge) {
                b.tint = Some(if *connected {
                    CONNECTED
                } else {
                    super::style::palette().accent
                });
            }
        }
        for (b, command) in menu.menus.iter().flat_map(|m| &m.items) {
            if *command == super::EditorCommand::ToggleBridge
                && let Some(button) = node_mut::<Button>(tree, *b)
            {
                button.set_selected(chip.is_some());
            }
        }
        self.bridge.chip = text;
    }

    /// One call, on the editor's thread. `None`: answered later (a
    /// picture, after the next draw).
    fn bridge_call(&mut self, call: &Call, ctx: &mut NodeContext) -> Option<Reply> {
        let who = call.client.as_str();
        let args = &call.args;
        let editing = || -> Result<(), String> {
            Err(
                "the game is playing: call stop_game first (game_console reaches the running game)"
                    .into(),
            )
        };
        Some(match call.op.as_str() {
            "status" => Ok(self.bridge_status()),
            "tree" => self.bridge_tree(args),
            "inspect" => self.bridge_inspect(args),
            "selection" => Ok(json!({ "selection": self.selection_paths() })),
            "select" => self.bridge_select(args, who),
            "run_luau" if self.play.is_some() => editing().map(|()| Value::Null),
            "run_luau" => self.bridge_luau(args, who, ctx),
            "console" => self.bridge_console(args, who, ctx),
            "picture" => {
                let max_side = args["max_side"].as_u64().unwrap_or(1024).clamp(64, 4096) as u32;
                let ask = PictureAsk {
                    reply: call.reply.clone(),
                    max_side,
                };
                match self.bridge.picture.lock() {
                    Ok(mut slot) => {
                        if let Some(old) = slot.replace(ask) {
                            let _ = old.reply.send(Err("another picture was asked".into()));
                        }
                        return None;
                    }
                    Err(_) => Err("the picture slot is broken".into()),
                }
            }
            "output" => {
                let last = args["last"]
                    .as_u64()
                    .unwrap_or(50)
                    .clamp(1, OUTPUT_MAX as u64) as usize;
                let from = self.output.len().saturating_sub(last);
                let lines: Vec<Value> = self.output[from..]
                    .iter()
                    .map(|l| {
                        let kind = match l {
                            OutputLine::Print(_) => "print",
                            OutputLine::Error(_) => "error",
                            OutputLine::Warning(_) => "warning",
                            OutputLine::Info(_) => "info",
                            OutputLine::Divider(_) => "play",
                        };
                        json!({ "kind": kind, "text": l.text() })
                    })
                    .collect();
                Ok(json!({
                    "lines": lines,
                    "total": self.output.len(),
                    "playing": self.play.is_some(),
                }))
            }
            "play" => {
                if self.play.is_some() {
                    return Some(Err("the game is already playing".into()));
                }
                let current = args["scene"].as_str() == Some("current");
                self.play_scene(ctx.render(), current);
                if self.play.is_some() {
                    let what = self
                        .playing_scene
                        .clone()
                        .unwrap_or_else(|| "the open scene".into());
                    self.output
                        .push(OutputLine::Info(format!("Bridge · {who}: Play ({what})")));
                    Ok(self.bridge_status())
                } else {
                    Err(self.status.clone())
                }
            }
            "stop" => {
                if self.play.is_none() {
                    return Some(Err("the game is not playing".into()));
                }
                self.stop(&format!("Stopped by {who} through the bridge"));
                self.output
                    .push(OutputLine::Info(format!("Bridge · {who}: Stop")));
                Ok(self.bridge_status())
            }
            "undo" | "redo" if self.play.is_some() => editing().map(|()| Value::Null),
            "undo" | "redo" => {
                let undo = call.op == "undo";
                let done = if undo {
                    self.doc.undo()
                } else {
                    self.doc.redo()
                };
                match done {
                    Ok(done) => {
                        if done {
                            self.after_bridge_edit();
                            let word = if undo { "Undo" } else { "Redo" };
                            self.output
                                .push(OutputLine::Info(format!("Bridge · {who}: {word}")));
                            self.status = format!("{word} by {who}");
                        }
                        Ok(json!({
                            "done": done,
                            "can_undo": self.doc.can_undo(),
                            "can_redo": self.doc.can_redo(),
                            "unsaved": self.doc.is_dirty(),
                        }))
                    }
                    Err(e) => Err(e.to_string()),
                }
            }
            other => Err(format!("unknown op `{other}`")),
        })
    }

    /// After a change from the bridge: the panels show it, and a node
    /// gone is no longer selected.
    fn after_bridge_edit(&mut self) {
        if self.selected.is_some_and(|s| !self.doc.is_live(s)) {
            self.selected = None;
        }
        self.also.retain(|&n| self.doc.is_live(n));
        self.outline_stale = true;
        self.inspector_stale = true;
    }

    fn scene_name(&self) -> Option<String> {
        let path = self.doc.path()?;
        let root = self.files_root();
        root.as_deref()
            .and_then(|r| crate::project::project_dir(r).or(Some(r.to_path_buf())))
            .and_then(|r| crate::scene_rel_path(&r, path))
            .or_else(|| Some(path.display().to_string()))
    }

    fn selection_paths(&self) -> Vec<String> {
        self.selection()
            .into_iter()
            .map(|id| self.node_path(id))
            .collect()
    }

    fn bridge_status(&self) -> Value {
        json!({
            "game": self.project.as_ref().map(|(_, n)| n.clone()),
            "scene": self.scene_name(),
            "unsaved": self.doc.is_dirty(),
            "playing": self.play.is_some(),
            "playing_scene": self.play.as_ref().map(|_| {
                self.playing_scene.clone().unwrap_or_else(|| "the open scene".into())
            }),
            "selection": self.selection_paths(),
            "nodes": self.doc.outline().len(),
            "can_undo": self.doc.can_undo(),
            "can_redo": self.doc.can_redo(),
            "game_screen": self.viewport.map(|v| [v.x, v.y]),
            "status_bar": self.status,
        })
    }

    /// The node at `path` (`.` or empty: the root; `Room/Shelves`).
    fn bridge_find(&self, path: &str) -> Result<NodeId, String> {
        let p = path.trim().trim_start_matches("./");
        let p = if p == "." { "" } else { p };
        self.doc
            .find(p)
            .filter(|&id| self.doc.is_live(id))
            .ok_or_else(|| {
                format!(
                    "no node at `{path}` (paths are from the root: `.`, `Player`, `Room/Shelves`)"
                )
            })
    }

    /// One node as the bridge shows it; `full` adds its properties,
    /// script values, groups and instance overrides.
    fn bridge_node(&self, id: NodeId, full: bool) -> Value {
        let doc = &self.doc;
        let mut node = Map::new();
        node.insert("path".into(), json!(self.node_path(id)));
        node.insert(
            "name".into(),
            json!(doc.tree().get(id).map(|n| n.name().to_string())),
        );
        node.insert("class".into(), json!(doc.class_of(id)));
        if let Some(script) = doc.script_of(id) {
            node.insert("script".into(), json!(script.path));
            if full && !script.overrides.is_empty() {
                let values: Map<String, Value> = script
                    .overrides
                    .iter()
                    .map(|(k, v)| (k.clone(), json!(ember_script::reference::literal(v))))
                    .collect();
                node.insert("script_values".into(), Value::Object(values));
            }
        }
        if let Some(scene) = doc.instance_of(id) {
            node.insert("instance".into(), json!(scene));
        }
        if doc.is_locked(id) {
            node.insert("locked".into(), json!(true));
        }
        if self.selection().contains(&id) {
            node.insert("selected".into(), json!(true));
        }
        let groups = doc.tree().groups_of(id);
        if !groups.is_empty() {
            node.insert("groups".into(), json!(groups));
        }
        if full {
            let properties: Map<String, Value> = doc
                .properties(id)
                .unwrap_or_default()
                .into_iter()
                .map(|(k, v)| (k.to_string(), json!(ember_script::reference::literal(&v))))
                .collect();
            node.insert("properties".into(), Value::Object(properties));
            let overrides: Vec<&str> = doc.overrides(id).into_iter().map(|(k, _)| k).collect();
            if !overrides.is_empty() {
                node.insert("instance_overrides".into(), json!(overrides));
            }
        }
        Value::Object(node)
    }

    fn bridge_tree(&self, args: &Value) -> Reply {
        let under = args["under"].as_str().unwrap_or(".");
        let top = self.bridge_find(under)?;
        let full = args["properties"].as_bool().unwrap_or(false);
        let mut inside = false;
        let mut top_depth = 0;
        let mut nodes = Vec::new();
        for row in self.doc.outline() {
            if row.id == top {
                inside = true;
                top_depth = row.depth;
            } else if inside && row.depth <= top_depth {
                break;
            }
            if inside {
                let mut node = self.bridge_node(row.id, full);
                node["depth"] = json!(row.depth - top_depth);
                nodes.push(node);
            }
        }
        Ok(json!({
            "scene": self.scene_name(),
            "unsaved": self.doc.is_dirty(),
            "playing": self.play.is_some(),
            "nodes": nodes,
        }))
    }

    fn bridge_inspect(&self, args: &Value) -> Reply {
        let path = args["path"].as_str().ok_or("`path` is missing")?;
        let id = self.bridge_find(path)?;
        let mut node = self.bridge_node(id, true);
        let connections: Vec<Value> = self
            .doc
            .connections()
            .iter()
            .filter(|c| c.from == id || c.to == id)
            .map(|c| {
                json!({
                    "from": self.node_path(c.from),
                    "signal": c.signal,
                    "to": self.node_path(c.to),
                    "method": c.method,
                })
            })
            .collect();
        node["connections"] = json!(connections);
        let children: Vec<String> = self
            .doc
            .tree()
            .children(id)
            .iter()
            .filter(|&&c| self.doc.is_live(c))
            .map(|&c| self.node_path(c))
            .collect();
        node["children"] = json!(children);
        Ok(node)
    }

    fn bridge_select(&mut self, args: &Value, who: &str) -> Reply {
        let paths: Vec<&str> = args["paths"]
            .as_array()
            .ok_or("`paths` is missing (a list; empty clears the selection)")?
            .iter()
            .map(|p| p.as_str().ok_or("`paths` holds strings"))
            .collect::<Result<_, _>>()?;
        let ids: Vec<NodeId> = paths
            .iter()
            .map(|p| self.bridge_find(p))
            .collect::<Result<_, _>>()?;
        self.select(ids.first().copied());
        for &id in ids.iter().skip(1) {
            if !self.selection().contains(&id) {
                self.toggle_selected(id);
            }
        }
        self.outline_stale = true;
        self.inspector_stale = true;
        let shown = self.selection_paths();
        self.output.push(OutputLine::Info(format!(
            "Bridge · {who}: selected {}",
            if shown.is_empty() {
                "nothing".to_string()
            } else {
                shown.join(", ")
            }
        )));
        Ok(json!({ "selection": shown }))
    }

    /// A Luau chunk on the open scene, with the `editor` table: all it
    /// changes is one undo step.
    fn bridge_luau(&mut self, args: &Value, who: &str, ctx: &mut NodeContext) -> Reply {
        let code = args["code"].as_str().ok_or("`code` is missing")?;
        if code.trim().is_empty() {
            return Err("`code` is empty".into());
        }
        let scene_before = self.doc.path().map(std::path::Path::to_path_buf);
        let mark = self.doc.history_mark();
        let reply = {
            let canvas = game_canvas(self.viewport, &self.layout);
            let mut rendering = ember_servers::Canvas::new(ctx.render(), canvas);
            self.run_console(code, &mut rendering)
        };
        let same_scene = self.doc.path() == scene_before.as_deref();
        if same_scene {
            self.doc.group_since(mark);
        }
        let changed = same_scene && self.doc.undo_stack().len() > mark;
        self.after_bridge_edit();
        let first = code.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        let more = if code.trim().lines().count() > 1 {
            " …"
        } else {
            ""
        };
        let what = match (&reply.error, changed) {
            (Some(_), _) => "failed",
            (None, true) => "one undo step",
            (None, false) => "no change",
        };
        let line = format!("Bridge · {who}: Luau `{}`{more} — {what}", clip(first, 60));
        self.output.push(if reply.error.is_some() {
            OutputLine::Warning(line)
        } else {
            OutputLine::Info(line)
        });
        if changed {
            self.status = format!("{who} changed the scene: Cmd+Z undoes it");
        }
        Ok(json!({
            "printed": reply.printed,
            "value": reply.value,
            "error": reply.error,
            "undo_step": changed,
            "scene": self.scene_name(),
            "opened_another_scene": !same_scene,
            "unsaved": self.doc.is_dirty(),
        }))
    }

    /// A line in the running game (D2's console).
    fn bridge_console(&mut self, args: &Value, who: &str, ctx: &mut NodeContext) -> Reply {
        if self.play.is_none() {
            return Err(
                "no game is playing: call play_game first (run_luau edits the scene)".into(),
            );
        }
        let code = args["code"].as_str().ok_or("`code` is missing")?;
        let before = self.output.len();
        let reply = {
            let canvas = game_canvas(self.viewport, &self.layout);
            let mut rendering = ember_servers::Canvas::new(ctx.render(), canvas);
            self.run_console(code, &mut rendering)
        };
        let errors: Vec<String> = self.output[before.min(self.output.len())..]
            .iter()
            .filter(|l| matches!(l, OutputLine::Error(_)))
            .map(|l| l.text().to_string())
            .collect();
        self.output.push(OutputLine::Info(format!(
            "Bridge · {who}: console `{}`",
            clip(code.lines().next().unwrap_or(""), 60)
        )));
        Ok(json!({
            "printed": reply.printed,
            "value": reply.value,
            "error": reply.error,
            "script_errors": errors,
        }))
    }

    /// After the preview is drawn: the picture a client asked for, of
    /// the viewport (the edit view, or the game while playing).
    pub(super) fn serve_picture(&self, ctx: &mut DrawContext) {
        let Ok(mut slot) = self.bridge.picture.lock() else {
            return;
        };
        let Some(ask) = slot.take() else { return };
        let area = self.layout.preview();
        let shows = match &self.play {
            Some(_) => format!(
                "the running game ({})",
                self.playing_scene
                    .clone()
                    .unwrap_or_else(|| "the open scene".into())
            ),
            None => format!(
                "the edit view of {}",
                self.scene_name().unwrap_or_else(|| "the open scene".into())
            ),
        };
        let reply = match ctx.render().read_back(area) {
            Some(image) => {
                let (w, h) = (image.width(), image.height());
                let image = crate::bridge::shrink(image, ask.max_side);
                crate::bridge::png_bytes(&image).map(|png| {
                    json!({
                        "png": crate::bridge::base64(&png),
                        "width": image.width(),
                        "height": image.height(),
                        "screen_pixels": [w, h],
                        "shows": shows,
                    })
                })
            }
            None => Err("this editor cannot read its pixels back".into()),
        };
        let _ = ask.reply.send(reply);
    }
}

/// `text` cut to `max` characters, with `…` when cut.
fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}
