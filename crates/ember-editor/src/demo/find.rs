//! Finding a demo's target on screen (`docs/guides/demos.md`).
//!
//! A target names what a person sees: a text drawn on the screen (a
//! button's label, a list row, a tab), or a control's tooltip (an icon
//! button). The candidates are the texts the last frame drew that
//! nothing was drawn over ([`Seen`]) and the tooltips of the controls
//! the pointer can reach, so a closed dock, a scrolled-out row or a
//! panel under a dialog is never picked.
//!
//! Matches are ranked: exact text first, then the same words in another
//! case or without a trailing `…` or `:`, then a text that starts with
//! the words, then one that holds them. The best rank wins; two equally
//! good matches in different places are an error that lists them, so a
//! demo never clicks the wrong one by chance. When nothing matches, the
//! error names the closest texts on screen.

use super::tap::{Seen, TextRun};
use crate::app::EditorApp;
use crate::app::dev_parts::NodeSpot;
use ember_core::math::Rect;
use ember_scene::{NodeId, NodeTree};
use ember_script::demo::{Name, Target};
use ember_ui::prelude::*;
use glam::Vec2;

/// How a candidate was named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Tooltip,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Tooltip => "tooltip",
        }
    }
}

/// Something on screen a target may name.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub label: String,
    pub kind: Kind,
    pub rect: Rect,
    /// The smallest named region it is in (`"right dock"`).
    pub region: Option<String>,
}

impl Candidate {
    pub fn center(&self) -> Vec2 {
        center(self.rect)
    }

    /// `"Add Node" (tooltip, top bar)`.
    pub fn describe(&self) -> String {
        match &self.region {
            Some(r) => format!("{:?} ({}, {r})", self.label, self.kind.word()),
            None => format!("{:?} ({})", self.label, self.kind.word()),
        }
    }
}

fn center(r: Rect) -> Vec2 {
    Vec2::new(r.x + r.w * 0.5, r.y + r.h * 0.5)
}

/// A control the pointer can reach.
#[derive(Debug, Clone, Copy)]
struct Reachable {
    rect: Rect,
    interactive: bool,
    /// The focused control: the field being typed in.
    focused: bool,
}

/// What is on screen now, read once per lookup.
pub struct Screen {
    pub candidates: Vec<Candidate>,
    /// Named parts: the docks, bars, dialog, an open list.
    pub regions: Vec<(String, Rect)>,
    controls: Vec<Reachable>,
    /// Panels, for a region around a text no named part holds.
    panels: Vec<Rect>,
    pub viewport: Rect,
    /// The open scene's nodes where the scene view shows them, or why
    /// none can be pointed at (`node` targets).
    nodes: Result<Vec<NodeSpot>, String>,
}

/// Where a target was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Where to point.
    pub point: Vec2,
    pub rect: Rect,
    pub label: String,
    pub kind: Kind,
    pub region: Option<String>,
    /// How many matched equally well (when `index` picked one).
    pub count: usize,
}

/// Every `UiRoot` in the tree (the editor's, the start screen's).
fn ui_roots(tree: &NodeTree) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = tree.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        if tree
            .get(id)
            .is_some_and(|n| n.as_any().downcast_ref::<UiRoot>().is_some())
        {
            out.push(id);
        }
        stack.extend(tree.children(id).iter().rev().copied());
    }
    out
}

fn region_name(part: &str) -> String {
    part.replace('-', " ")
}

fn normal_region(s: &str) -> String {
    s.trim().to_lowercase().replace(['-', '_'], " ")
}

impl Screen {
    pub fn read(tree: &NodeTree, seen: &Seen) -> Self {
        let mut regions: Vec<(String, Rect)> = Vec::new();
        let mut nodes = Err("no scene is open".to_string());
        if let Some(app) = tree
            .root()
            .and_then(|r| tree.get(r))
            .and_then(|n| n.as_any().downcast_ref::<EditorApp>())
        {
            for (name, rect) in app.ui_parts(tree) {
                regions.push((region_name(name), rect));
            }
            nodes = app.nodes_on_screen();
        }
        let mut candidates = Vec::new();
        let mut controls = Vec::new();
        let mut panels = Vec::new();
        let mut tooltip_boxes = Vec::new();
        for root_id in ui_roots(tree) {
            let Some(root) = tree
                .get(root_id)
                .and_then(|n| n.as_any().downcast_ref::<UiRoot>())
            else {
                continue;
            };
            if let Some(t) = root.tooltip() {
                tooltip_boxes.push(t.rect);
            }
            let registry = root.registry();
            if let Some(list) = root.option_list()
                && let Some(c) = tree.get(list.panel).and_then(|n| registry.cast(n))
            {
                regions.push(("list".into(), c.rect()));
            }
            let focused = root.focused();
            let visible = ember_ui::collect_controls(tree, registry, root_id);
            let casts: Vec<(NodeId, &dyn Control, Option<Rect>)> = visible
                .iter()
                .filter_map(|&(id, clip)| {
                    Some((id, tree.get(id).and_then(|n| registry.cast(n))?, clip))
                })
                .collect();
            for (i, &(id, c, clip)) in casts.iter().enumerate() {
                let rect = c.rect();
                let shown = match clip {
                    Some(clip) => clip.intersect(&rect),
                    None => Some(rect),
                };
                let Some(shown) = shown.filter(|r| r.w > 1.0 && r.h > 1.0) else {
                    continue;
                };
                let mid = center(shown);
                // As routing does: the last control that blocks the
                // pointer under this point hides every control before it.
                let blocker = casts.iter().rposition(|&(_, b, bclip)| {
                    b.base().blocks_pointer
                        && b.hit_test(mid)
                        && bclip.is_none_or(|r| r.contains(mid))
                });
                if blocker.is_some_and(|b| i < b) {
                    continue;
                }
                if tree
                    .get(id)
                    .is_some_and(|n| n.as_any().downcast_ref::<Panel>().is_some())
                {
                    panels.push(shown);
                }
                controls.push(Reachable {
                    rect: shown,
                    interactive: c.focusable() || c.wants_mouse(),
                    focused: focused == Some(id),
                });
                let tip = c.base().tooltip.trim();
                if !tip.is_empty() {
                    candidates.push(Candidate {
                        label: tip.to_string(),
                        kind: Kind::Tooltip,
                        rect: shown,
                        region: None,
                    });
                }
            }
        }
        let shown: Vec<&TextRun> = seen
            .runs
            .iter()
            .filter(|run| {
                !seen.hidden(run) && !tooltip_boxes.iter().any(|t| t.contains(center(run.rect)))
            })
            .collect();
        // A text drawn in touching pieces (a match highlighted in a
        // list, a file's grey extension) is the whole text to a person.
        let (whole, pieces) = joined(&shown);
        for (i, run) in shown.iter().enumerate() {
            if !pieces.contains(&i) {
                candidates.push(text_candidate(run));
            }
        }
        candidates.extend(whole);
        let mut screen = Self {
            candidates,
            regions,
            controls,
            panels,
            viewport: seen.viewport,
            nodes,
        };
        for i in 0..screen.candidates.len() {
            let mid = screen.candidates[i].center();
            screen.candidates[i].region = screen.region_at(mid).map(|(n, _)| n.to_string());
        }
        screen
    }

    /// The named region holding `p`: the one on top (an open list, a
    /// dialog, a floating bar), else the smallest.
    pub fn region_at(&self, p: Vec2) -> Option<(&str, Rect)> {
        let layer = |name: &str| match name {
            "list" => 0,
            "dialog" => 1,
            "zoom bar" | "tool strip" => 2,
            _ => 3,
        };
        self.regions
            .iter()
            .filter(|(_, r)| r.contains(p))
            .min_by(|a, b| {
                layer(&a.0)
                    .cmp(&layer(&b.0))
                    .then((a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
            })
            .map(|(n, r)| (n.as_str(), *r))
    }

    /// The area `within` names: a region by name, else the region (or
    /// panel) around the text or tooltip it names.
    fn area(&self, within: &str) -> Result<Rect, String> {
        let want = normal_region(within);
        if let Some((_, r)) = self.regions.iter().find(|(n, _)| normal_region(n) == want) {
            return Ok(*r);
        }
        let anchor = Target::named(Name::Any(within.to_string()));
        let hit = self.best(&anchor, None).map_err(|e| {
            format!(
                "`within = {within:?}`: no region has that name ({}) and {e}",
                self.region_names()
            )
        })?;
        if let Some((_, r)) = self.region_at(hit.point) {
            return Ok(r);
        }
        let floor = hit.rect.w * hit.rect.h * 3.0;
        self.panels
            .iter()
            .filter(|r| r.contains(hit.point) && r.w * r.h >= floor)
            .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
            .copied()
            .ok_or_else(|| format!("`within = {within:?}`: no panel holds it"))
    }

    fn region_names(&self) -> String {
        let mut names: Vec<&str> = self.regions.iter().map(|(n, _)| n.as_str()).collect();
        names.dedup();
        if names.is_empty() {
            "none on this screen".into()
        } else {
            names.join(", ")
        }
    }

    /// Find `target`; an error says why not, clearly enough to fix the
    /// script in one go.
    pub fn find(&self, target: &Target) -> Result<Hit, String> {
        let area = match &target.within {
            Some(w) => Some(self.area(w)?),
            None => None,
        };
        let mut hit = match &target.name {
            Name::Region => {
                let rect = area.unwrap_or(self.viewport);
                Hit {
                    point: center(rect),
                    rect,
                    label: target.within.clone().unwrap_or_default(),
                    kind: Kind::Text,
                    region: target.within.clone(),
                    count: 1,
                }
            }
            Name::Row(_) if target.field.is_some() => {
                let label = self.best(target, area)?;
                self.field(&label, target)?
            }
            Name::Node(path) => self.node(path, target)?,
            _ => self.best(target, area)?,
        };
        if let Some((fx, fy)) = target.fraction {
            hit.point = Vec2::new(hit.rect.x + hit.rect.w * fx, hit.rect.y + hit.rect.h * fy);
        }
        hit.point += Vec2::new(target.offset.0, target.offset.1);
        Ok(hit)
    }

    /// A node of the open scene in the scene view: its move gizmo's
    /// square when it is selected, else its origin; or (with `fx`/`fy`,
    /// applied by the caller) a point of its box. Only where a
    /// person could reach it: inside the scene view, under no dialog,
    /// list or floating bar.
    fn node(&self, path: &str, target: &Target) -> Result<Hit, String> {
        let nodes = self
            .nodes
            .as_ref()
            .map_err(|why| format!("{target}: {why}"))?;
        let want: Vec<&str> = path.split('/').map(str::trim).collect();
        let found: Vec<&NodeSpot> = nodes
            .iter()
            .filter(|n| ends_with_names(&n.path, &want))
            .collect();
        let spot = match found[..] {
            [one] => one,
            [] => {
                let names: Vec<&str> = nodes
                    .iter()
                    .filter_map(|n| n.path.last().map(String::as_str))
                    .collect();
                return Err(format!(
                    "{target}: the scene has no node {path:?} (it has {})",
                    names.join(", ")
                ));
            }
            _ => {
                return Err(format!(
                    "{target}: {} nodes are named {path:?}; name a parent too \
                     (`node = \"Parent/{}\"`)",
                    found.len(),
                    want.last().copied().unwrap_or_default()
                ));
            }
        };
        let rect = spot
            .rect
            .unwrap_or_else(|| Rect::new(spot.origin.x - 4.0, spot.origin.y - 4.0, 8.0, 8.0));
        // Selected, the move gizmo's square: a drag from there moves the
        // node, where one from its origin may pick a child drawn on it.
        let point = if target.fraction.is_some() {
            center(rect)
        } else {
            spot.grab.unwrap_or(spot.origin)
        };
        let view = self.regions.iter().find(|(n, _)| n == "scene view");
        let in_view = view.is_some_and(|(_, r)| r.contains(point));
        let covered = self
            .region_at(point)
            .is_some_and(|(n, _)| n != "scene view");
        if !in_view || covered {
            return Err(format!(
                "{target}: {path:?} is not where a person could reach it in the scene view now \
                 (out of the view, or under a dialog or a bar)"
            ));
        }
        Ok(Hit {
            point,
            rect,
            label: path.to_string(),
            kind: Kind::Text,
            region: Some("scene view".into()),
            count: 1,
        })
    }

    /// The best match of `target`'s name inside `area`.
    fn best(&self, target: &Target, area: Option<Rect>) -> Result<Hit, String> {
        let (query, kinds): (&str, &[Kind]) = match &target.name {
            Name::Any(s) => (s, &[Kind::Text, Kind::Tooltip]),
            Name::Text(s) | Name::Tab(s) | Name::Row(s) => (s, &[Kind::Text]),
            Name::Tooltip(s) => (s, &[Kind::Tooltip]),
            Name::Region => return Err("a region is not a text".into()),
            Name::Node(_) => return Err("a node is not a text".into()),
        };
        let inside = |c: &Candidate| area.is_none_or(|a| a.contains(c.center()));
        let pool: Vec<&Candidate> = self
            .candidates
            .iter()
            .filter(|c| kinds.contains(&c.kind) && inside(c))
            .collect();
        // A row's label is matched closely: never by its first word.
        let loosest = match (&target.name, target.exact) {
            (_, true) => 0,
            (Name::Row(_), _) => 1,
            (Name::Text(_) | Name::Tab(_), _) => 3,
            _ => 4,
        };
        let mut scored: Vec<(u8, &Candidate)> = pool
            .iter()
            .filter_map(|c| {
                score(&c.label, query)
                    .filter(|s| *s <= loosest)
                    .map(|s| (s, *c))
            })
            .collect();
        if let Name::Tab(_) = &target.name {
            let tabs: Vec<(u8, &Candidate)> = scored
                .iter()
                .copied()
                .filter(|(_, c)| self.is_tab(c))
                .collect();
            if !tabs.is_empty() {
                scored = tabs;
            }
        }
        let Some(best) = scored.iter().map(|(s, _)| *s).min() else {
            return Err(self.missing(target, query, kinds, area, &pool));
        };
        let mut matches: Vec<&Candidate> = Vec::new();
        for (s, c) in scored {
            if s != best {
                continue;
            }
            // A button's label and its tooltip are one control.
            if matches
                .iter()
                .any(|m| m.rect.contains(c.center()) || c.rect.contains(m.center()))
            {
                continue;
            }
            matches.push(c);
        }
        // Of equal matches, the one a person would click: never the
        // words in the field being typed in (a search's own text), and a
        // text in a control much smaller than the others' in the same
        // region (a list's row over the title of the page beside it).
        if matches.len() > 1 {
            let keep: Vec<&Candidate> = matches
                .iter()
                .copied()
                .filter(|c| {
                    !self
                        .controls
                        .iter()
                        .any(|r| r.focused && r.rect.contains(c.center()))
                })
                .collect();
            if !keep.is_empty() {
                matches = keep;
            }
        }
        let one_region = matches.windows(2).all(|w| {
            self.region_at(w[0].center()).map(|r| r.0) == self.region_at(w[1].center()).map(|r| r.0)
        });
        if matches.len() > 1 && target.index.is_none() && one_region {
            let own = |c: &Candidate| {
                self.controls
                    .iter()
                    .filter(|r| r.rect.contains(c.center()))
                    .map(|r| r.rect.w * r.rect.h)
                    .fold(f32::INFINITY, f32::min)
            };
            let areas: Vec<f32> = matches.iter().map(|c| own(c)).collect();
            let least = areas.iter().copied().fold(f32::INFINITY, f32::min);
            let smallest: Vec<usize> = (0..areas.len()).filter(|&i| areas[i] == least).collect();
            if let [only] = smallest[..]
                && areas.iter().all(|&a| a == least || least * 2.0 <= a)
            {
                matches = vec![matches[only]];
            }
        }
        matches.sort_by(|a, b| {
            let row = |c: &Candidate| (c.rect.y / 6.0).round() as i64;
            row(a).cmp(&row(b)).then(a.rect.x.total_cmp(&b.rect.x))
        });
        let count = matches.len();
        let chosen = match target.index {
            Some(n) => *matches.get(n - 1).ok_or_else(|| {
                format!(
                    "{target}: `index = {n}`, but only {count} match{}: {}",
                    if count == 1 { "es" } else { "" },
                    list(&matches)
                )
            })?,
            None if count > 1 => {
                return Err(format!(
                    "{target} matches {count} places, in reading order: {}. Add `index = …` (its \
                     number here) or `within = \"…\"` (a region: {}) to pick one",
                    list(&matches),
                    self.region_names()
                ));
            }
            None => matches[0],
        };
        Ok(Hit {
            point: chosen.center(),
            rect: chosen.rect,
            label: chosen.label.clone(),
            kind: chosen.kind,
            region: chosen.region.clone(),
            count,
        })
    }

    /// A dock's tab: in the strip of closed docks, or in the head row
    /// at the top of its dock.
    fn is_tab(&self, c: &Candidate) -> bool {
        let mid = c.center();
        match self.region_at(mid) {
            Some(("bottom strip", _)) => true,
            Some((name, r)) if name.ends_with("dock") || name == "dialog" => mid.y - r.y < 40.0,
            _ => false,
        }
    }

    /// The `field`-th control right of a row's label, on its line.
    fn field(&self, label: &Hit, target: &Target) -> Result<Hit, String> {
        let n = target.field.unwrap_or(1);
        let line = label.point.y;
        let left = label.rect.x + label.rect.w - 1.0;
        let area = self
            .region_at(label.point)
            .map(|(_, r)| r)
            .unwrap_or(self.viewport);
        let on_row: Vec<Rect> = self
            .controls
            .iter()
            .filter(|c| {
                c.interactive
                    && c.rect.y <= line
                    && line <= c.rect.y + c.rect.h
                    && c.rect.x >= left
                    && c.rect.h < 80.0
                    && area.contains(center(c.rect))
            })
            .map(|c| c.rect)
            .collect();
        // The outermost: a field, not the drag tag inside it.
        let mut fields: Vec<Rect> = on_row
            .iter()
            .copied()
            .filter(|r| {
                !on_row
                    .iter()
                    .any(|o| o != r && o.contains(center(*r)) && o.w * o.h > r.w * r.h)
            })
            .collect();
        fields.sort_by(|a, b| a.x.total_cmp(&b.x));
        fields.dedup_by(|a, b| (a.x - b.x).abs() < 1.0 && (a.w - b.w).abs() < 1.0);
        let Some(rect) = fields.get(n - 1).copied() else {
            return Err(format!(
                "{target}: the row {:?} has {} field{}{}",
                label.label,
                fields.len(),
                if fields.len() == 1 { "" } else { "s" },
                if fields.is_empty() {
                    String::new()
                } else {
                    format!("; `field` goes from 1 to {}", fields.len())
                }
            ));
        };
        Ok(Hit {
            point: center(rect),
            rect,
            label: format!("{} field {n}", label.label),
            kind: Kind::Text,
            region: label.region.clone(),
            count: 1,
        })
    }

    /// Why `query` matched nothing: the closest texts, and what is on
    /// screen there.
    fn missing(
        &self,
        target: &Target,
        query: &str,
        kinds: &[Kind],
        area: Option<Rect>,
        pool: &[&Candidate],
    ) -> String {
        let what = match kinds {
            [Kind::Tooltip] => "tooltip",
            [Kind::Text] => "text",
            _ => "text or tooltip",
        };
        let place = match (&target.within, area) {
            (Some(w), Some(_)) => format!(" within {w:?}"),
            _ => String::new(),
        };
        let mut msg = format!("no control shows {query:?} ({what}){place} on screen now");
        let q = query.to_lowercase();
        let mut near: Vec<(usize, &Candidate)> = self
            .candidates
            .iter()
            .filter_map(|c| {
                let l = c.label.to_lowercase();
                let d = distance(&l, &q);
                if d <= (q.chars().count() / 3).max(2)
                    || (q.len() >= 3 && l.contains(&q))
                    || (l.len() >= 3 && q.contains(&l))
                {
                    return Some((d.min(q.len()), c));
                }
                words_close(&c.label, query).map(|w| (w + q.len(), c))
            })
            .collect();
        near.sort_by_key(|(d, _)| *d);
        let mut seen_labels: Vec<String> = Vec::new();
        let near: Vec<String> = near
            .into_iter()
            .filter(|(_, c)| {
                let key = c.describe();
                let fresh = !seen_labels.contains(&key);
                seen_labels.push(key);
                fresh
            })
            .take(6)
            .map(|(_, c)| c.describe())
            .collect();
        if !near.is_empty() {
            msg += &format!(". Closest: {}", near.join(", "));
        } else {
            let mut labels: Vec<String> = Vec::new();
            for c in pool {
                let d = format!("{:?}", c.label);
                if !labels.contains(&d) && c.label.chars().count() <= 40 {
                    labels.push(d);
                }
            }
            if !labels.is_empty() {
                let more = labels.len().saturating_sub(15);
                labels.truncate(15);
                msg += &format!(
                    ". On screen{place}: {}{}",
                    labels.join(", "),
                    if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    }
                );
            }
        }
        msg + " (demo.dump() lists every target)"
    }

    /// Every candidate, in reading order, inside `within` if given: what
    /// `demo.dump` prints.
    pub fn dump(&self, within: Option<&str>) -> Result<Vec<String>, String> {
        let area = within.map(|w| self.area(w)).transpose()?;
        let mut cands: Vec<&Candidate> = self
            .candidates
            .iter()
            .filter(|c| area.is_none_or(|a| a.contains(c.center())))
            .collect();
        cands.sort_by(|a, b| {
            let row = |c: &Candidate| (c.rect.y / 6.0).round() as i64;
            row(a).cmp(&row(b)).then(a.rect.x.total_cmp(&b.rect.x))
        });
        let mut out = vec![format!("regions: {}", self.region_names())];
        for c in cands {
            out.push(format!(
                "{} at {:.0},{:.0} ({:.0}×{:.0})",
                c.describe(),
                c.rect.x,
                c.rect.y,
                c.rect.w,
                c.rect.h
            ));
        }
        Ok(out)
    }
}

fn text_candidate(run: &TextRun) -> Candidate {
    Candidate {
        label: run.text.clone(),
        kind: Kind::Text,
        rect: run.rect,
        region: None,
    }
}

/// A node's names, from the root down, end with `want`'s.
fn ends_with_names(path: &[String], want: &[&str]) -> bool {
    path.len() >= want.len()
        && path[path.len() - want.len()..]
            .iter()
            .zip(want)
            .all(|(a, b)| a == b)
}

/// Texts drawn in pieces on one line, touching (a file's name and its
/// grey extension): each as one candidate (`main.escene`), and the
/// pieces' indices in `runs`.
fn joined(runs: &[&TextRun]) -> (Vec<Candidate>, Vec<usize>) {
    // The piece that follows `i` on its line, touching it.
    let next = |i: usize| -> Option<usize> {
        let r = runs[i].rect;
        let mid = r.y + r.h * 0.5;
        (0..runs.len()).find(|&j| {
            let o = runs[j].rect;
            let gap = o.x - (r.x + r.w);
            j != i
                && (-1.0..=2.5).contains(&gap)
                && (o.y + o.h * 0.5 - mid).abs() < 0.5 * r.h.max(o.h)
        })
    };
    let follows: Vec<Option<usize>> = (0..runs.len()).map(next).collect();
    let mut out = Vec::new();
    let mut pieces = Vec::new();
    for start in 0..runs.len() {
        // A line starts at a piece no other piece leads to.
        if follows[start].is_none() || follows.contains(&Some(start)) {
            continue;
        }
        let mut label = runs[start].text.clone();
        let mut rect = runs[start].rect;
        let mut chain = vec![start];
        let mut at = start;
        while let Some(j) = follows[at] {
            if chain.contains(&j) || chain.len() > 16 {
                break;
            }
            let o = runs[j].rect;
            // Syntax colours draw `function ` and `ready` apart: the
            // space between them is part of the label.
            if runs[at].space_after || runs[j].space_before {
                label.push(' ');
            }
            label.push_str(&runs[j].text);
            let top = rect.y.min(o.y);
            let bottom = (rect.y + rect.h).max(o.y + o.h);
            rect = Rect::new(rect.x, top, o.x + o.w - rect.x, bottom - top);
            chain.push(j);
            at = j;
        }
        pieces.extend(&chain);
        out.push(Candidate {
            label,
            kind: Kind::Text,
            rect,
            region: None,
        });
    }
    (out, pieces)
}

fn list(matches: &[&Candidate]) -> String {
    matches
        .iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{} {} at {:.0},{:.0}",
                i + 1,
                c.describe(),
                c.rect.x,
                c.rect.y
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `s` without a trailing `…`, `...` or `:`, nor a shortcut in
/// brackets at its end (`Save the scene (⌘S).`), its spaces made single.
fn plain(s: &str) -> String {
    let mut s = s.trim();
    if let Some(head) = s.strip_suffix('.').unwrap_or(s).strip_suffix(')')
        && let Some(open) = head.rfind(" (")
    {
        s = &head[..open];
    }
    let s = s
        .strip_suffix('…')
        .or_else(|| s.strip_suffix("..."))
        .or_else(|| s.strip_suffix(':'))
        .unwrap_or(s);
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well `label` matches `query`: 0 exact, 1 the same words (case,
/// a trailing `…`), 2 starts with them, 3 holds them, 4 holds each of
/// its words in order (`"Add Node"` in "Add a node under the selected
/// one"); `None` otherwise.
pub fn score(label: &str, query: &str) -> Option<u8> {
    if label.trim() == query.trim() {
        return Some(0);
    }
    let (l, q) = (plain(label).to_lowercase(), plain(query).to_lowercase());
    if q.is_empty() {
        return None;
    }
    if l == q {
        return Some(1);
    }
    let boundary = |rest: &str| rest.chars().next().is_none_or(|c| !c.is_alphanumeric());
    if let Some(rest) = l.strip_prefix(&q)
        && boundary(rest)
    {
        return Some(2);
    }
    if q.chars().count() >= 3 {
        let mut from = 0;
        while let Some(at) = l[from..].find(&q) {
            let start = from + at;
            let before_ok = l[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            if before_ok && boundary(&l[start + q.len()..]) {
                return Some(3);
            }
            from = start + q.len().max(1);
            if from >= l.len() {
                break;
            }
        }
    }
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (lw, qw) = (words(&l), words(&q));
    if qw.len() >= 2 {
        let mut at = lw.iter();
        if qw.iter().all(|w| at.any(|x| x == w)) {
            return Some(4);
        }
    }
    None
}

/// Each word of `query` is close to a word of `label` (a typo, a
/// plural): a near miss worth naming.
fn words_close(label: &str, query: &str) -> Option<usize> {
    let split = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (lw, qw) = (split(label), split(query));
    if qw.is_empty() {
        return None;
    }
    let mut total = 0;
    for w in &qw {
        let best = lw.iter().map(|x| distance(x, w)).min()?;
        if best > (w.chars().count() / 3).max(1) {
            return None;
        }
        total += best;
    }
    Some(total + lw.len().saturating_sub(qw.len()))
}

/// Edit distance between two short strings.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 12 {
        return usize::MAX / 2;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_beats_case_beats_prefix_beats_words() {
        assert_eq!(score("Add Node", "Add Node"), Some(0));
        assert_eq!(score("Add Node…", "add node"), Some(1));
        assert_eq!(score("Position:", "Position"), Some(1));
        assert_eq!(score("Sprite sheet", "Sprite"), Some(2));
        assert_eq!(score("Sprites", "Sprite"), None);
        assert_eq!(score("A new Sprite node", "sprite"), Some(3));
        assert_eq!(score("AnimatedSprite", "Sprite"), None);
        assert_eq!(score("Go", "go on"), None);
        assert_eq!(score("Save the scene (⌘S).", "save the scene"), Some(1));
        assert_eq!(score("Save the scene (⌘S).", "Save"), Some(2));
        assert_eq!(
            score("Add a node under the selected one (⌘A).", "Add Node"),
            Some(4)
        );
        assert_eq!(score("Add a node", "node add"), None);
        assert!(words_close("Add a node under the selected one", "Add Nod").is_some());
    }

    #[test]
    fn distance_counts_edits() {
        assert_eq!(distance("add nod", "add node"), 1);
        assert_eq!(distance("play", "pause"), 4);
    }

    fn run(text: &str, x: f32, w: f32) -> TextRun {
        TextRun {
            text: text.trim().to_string(),
            rect: Rect::new(x, 10.0, w, 12.0),
            order: (0.0, 0),
            space_before: text.starts_with(' '),
            space_after: text.ends_with(' '),
        }
    }

    #[test]
    fn touching_pieces_keep_the_space_drawn_between_them() {
        // `function ` (its width holds the space) then `ready(self)`.
        let (a, b) = (run("function ", 0.0, 64.0), run("ready(self)", 64.0, 88.0));
        let (whole, pieces) = joined(&[&a, &b]);
        assert_eq!(whole[0].label, "function ready(self)");
        assert_eq!(pieces, [0, 1]);
        // A file's name and its grey extension join with nothing between.
        let (a, b) = (run("main", 0.0, 32.0), run(".escene", 32.0, 50.0));
        assert_eq!(joined(&[&a, &b]).0[0].label, "main.escene");
    }
}
