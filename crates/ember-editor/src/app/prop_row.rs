//! The property rows the inspector and the live inspector share (v0.4
//! D7.5): one row per value on a two-column grid, a label column
//! [`LABEL_W`] wide and a value column that fills the rest, then a
//! reserved reset column (D7.8).
//!
//! ```text
//!  Position   [X 120      ] [Y 64       ] ↺
//!  Rotation   [ 90                    ° ]
//!  Visible    [✓]
//!  Shape      [ Rect                  ▾ ]
//!  Modulate   [■] [ #CCC2DB             ]
//!  Texture    [ art/sky.png           ] 📂
//! ```
//!
//! - Every value column starts and ends at the same x: a vector's two
//!   fields split it, a single field spans it, so single and paired
//!   rows line up. Gaps come from [`style::space`].
//! - The label is the key made readable ([`humanise`]: `floor_max_angle`
//!   reads "Floor max angle"); its tooltip has the raw key and what the
//!   property does (ADR-108). Dragging a number's label (or a vector's X
//!   or Y tag, inside its field) scrubs it ([`Scrub`]): Shift for fine
//!   steps, Cmd or Ctrl for coarse ones. Both show the left–right
//!   pointer.
//! - Numbers show at most three decimals ([`number_text`]); a field left
//!   as shown sets nothing, so the stored value keeps its precision.
//!   `rotation` (radians) shows in degrees, other angles too, with the
//!   ° inside the field's right edge.
//! - A bool is a small checkbox, an enum is an [`OptionButton`] (its
//!   list is the `UiRoot`'s, so it looks and keys as every dropdown), a colour
//!   is a swatch (it opens the [`ColorPicker`]) and a hex field, a file is
//!   a field and a folder button.
//! - The reset button (↺, "Back to default: 16") shows on rows whose
//!   value differs from its default, in a column every row keeps, so
//!   nothing moves when it comes or goes.

use super::style::{self, CONTROL_H, ROW_H, space};
use super::{add, node_mut, place, set_field, set_label, set_visible};
use crate::icons::{Icon, IconSheet};
use crate::value;
use ember_core::CursorIcon;
use ember_core::math::Rect;
use ember_core::{Color, Variant};
use ember_scene::{NodeContext, NodeId, NodeTree, PropertyHint};
use ember_ui::prelude::*;
use ember_ui::widgets::PREFIX_W;
use glam::Vec2;

/// The label column.
pub const LABEL_W: f32 = 96.0;
/// The reset button's column (kept even without one, so fields line up).
pub const RESET_W: f32 = 20.0;
/// The checkbox's side.
const CHECK: f32 = 16.0;
/// Small icons in a row.
const ROW_ICON: f32 = space::ICON;

/// Words written in capitals in a readable name.
const ACRONYMS: &[&str] = &[
    "uv", "id", "fps", "ui", "hp", "x", "y", "rgb", "rgba", "hdr", "crt", "sfx", "url", "ms", "2d",
    "3d", "ai", "npc", "hud",
];

/// `floor_max_angle` → "Floor max angle"; `jumpHeight` → "Jump height";
/// `uv_scale` → "UV scale"; `offset_x` → "Offset X".
pub fn humanise(key: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for part in key.split(['_', '-', ' ', '/']).filter(|p| !p.is_empty()) {
        // camelCase: a word starts at each capital after a lower letter.
        let mut word = String::new();
        let mut prev_lower = false;
        for c in part.chars() {
            if c.is_uppercase() && prev_lower && !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            prev_lower = c.is_lowercase();
            word.push(c);
        }
        if !word.is_empty() {
            words.push(word);
        }
    }
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let lower = w.to_lowercase();
            if ACRONYMS.contains(&lower.as_str()) {
                lower.to_uppercase()
            } else if i == 0 {
                let mut c = lower.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            } else {
                lower
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A class name as a section title: `KinematicBody2D` → "Kinematic
/// body 2D", `TileMap` → "Tile map".
pub fn class_title(class: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let chars: Vec<char> = class.chars().collect();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1).copied();
        let boundary = match prev {
            None => false,
            Some(p) => {
                (c.is_uppercase() && (p.is_lowercase() || p.is_ascii_digit()))
                    || (c.is_ascii_digit() && p.is_alphabetic())
                    || (c.is_uppercase()
                        && p.is_uppercase()
                        && next.is_some_and(char::is_lowercase))
            }
        };
        if boundary && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    // "2" + "D" read as one word: "2D".
    let mut joined: Vec<String> = Vec::new();
    for w in words {
        match joined.last_mut() {
            Some(last) if last.chars().all(|c| c.is_ascii_digit()) && w.len() == 1 => {
                last.push_str(&w)
            }
            _ => joined.push(w),
        }
    }
    humanise(&joined.join("_"))
}

/// A number as a field shows it: at most three decimals, no trailing
/// zeros (`34.090668` → "34.091", `32.0` → "32").
pub fn number_text(v: f64) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// How an angle is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Angle {
    /// In radians (`rotation`): shown in degrees.
    Radians,
    /// In degrees already: shown with a °.
    Degrees,
}

/// Is `key` (described by `doc`) an angle, and in what unit?
pub fn angle_of(key: &str, doc: &str, v: &Variant) -> Option<Angle> {
    if !matches!(v, Variant::Float(_) | Variant::Int(_)) {
        return None;
    }
    let doc = doc.to_lowercase();
    if doc.contains("in radians") || (key == "rotation" && !doc.contains("degree")) {
        Some(Angle::Radians)
    } else if key.contains("angle") || key.ends_with("_degrees") || doc.contains("in degrees") {
        Some(Angle::Degrees)
    } else {
        None
    }
}

/// The texts a value's fields show (one per field).
pub fn shown_parts(v: &Variant, angle: Option<Angle>) -> Vec<String> {
    match v {
        Variant::Float(f) => vec![number_text(match angle {
            Some(Angle::Radians) => f.to_degrees(),
            _ => *f,
        })],
        Variant::Vec2(p) => vec![number_text(p.x.into()), number_text(p.y.into())],
        Variant::Color(c) => vec![style::hex_text(*c)],
        other => value::components(other),
    }
}

/// What a row's editor is.
#[derive(Clone, Debug, PartialEq)]
pub enum RowEditor {
    /// `bool`: a click flips it.
    Toggle(NodeId),
    /// An enum: an [`OptionButton`] of its names (its list is the
    /// `UiRoot`'s; a pick comes as [`OptionPicked`]).
    Cycle(NodeId, &'static [&'static str]),
    /// One field per part (a number, a text, a vector's x and y). Enter
    /// in field `i` sets part `i`.
    Fields {
        fields: Vec<NodeId>,
        swatch: Option<NodeId>,
    },
    /// A colour: the swatch (opens the picker) and its hex field.
    Color { swatch: NodeId, hex: NodeId },
}

/// The editor kind a value gets; rows are reused only when it matches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Toggle,
    Cycle,
    Fields(usize),
    Color,
}

pub fn kind_of(v: &Variant, hint: PropertyHint) -> Kind {
    match (v, hint) {
        (Variant::String(_), PropertyHint::Enum(_)) => Kind::Cycle,
        (Variant::Bool(_), _) => Kind::Toggle,
        (Variant::Color(_), _) => Kind::Color,
        (v, _) => Kind::Fields(value::components(v).len()),
    }
}

pub fn editor_kind(editor: &RowEditor) -> Kind {
    match editor {
        RowEditor::Toggle(_) => Kind::Toggle,
        RowEditor::Cycle(..) => Kind::Cycle,
        RowEditor::Fields { fields, .. } => Kind::Fields(fields.len()),
        RowEditor::Color { .. } => Kind::Color,
    }
}

/// How a row's label is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mark {
    #[default]
    Plain,
    /// Set here, unlike its default (a script export, a material
    /// parameter): brighter.
    Set,
    /// An instance's value that differs from its scene's: accent.
    Overridden,
    /// Changed while the game plays: the field has the `changed` border.
    Changed,
}

/// Which list a row belongs to: the same key can be a property and a
/// script export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Group {
    #[default]
    Property,
    Export,
    /// A material parameter.
    Param,
    /// A setting of the node that is not a property of its class (its
    /// process mode).
    Node,
}

/// What one row shows.
#[derive(Clone, Debug)]
pub struct RowSpec<'a> {
    pub group: Group,
    pub key: &'a str,
    pub value: &'a Variant,
    pub hint: PropertyHint,
    /// What it does (ADR-108), for the label's tooltip.
    pub doc: &'a str,
    pub mark: Mark,
    /// `false`: shown as text, not changed here.
    pub editable: bool,
    pub angle: Option<Angle>,
    /// It names a file: a folder button picks one.
    pub file: bool,
    /// It names one of a list the editor works out (what a `Tween`
    /// moves): a list button, with this tooltip, picks one.
    pub choose: Option<&'static str>,
    /// A reset button (on hover, or always with `reset_always`).
    pub reset: bool,
    pub reset_always: bool,
    /// The value the reset button puts back (the reset shows on hover
    /// when the value differs).
    pub default: Option<Variant>,
    /// Where a scrub keeps the value (a shader's range).
    pub range: Option<[f32; 2]>,
    pub icons: Option<IconSheet>,
    /// An enum's names as its list shows them, with a tooltip each, in
    /// the hint's order (`None`: the names themselves).
    pub labels: Option<&'static [(&'static str, &'static str)]>,
}

impl<'a> RowSpec<'a> {
    pub fn new(key: &'a str, value: &'a Variant) -> Self {
        Self {
            group: Group::Property,
            key,
            value,
            hint: PropertyHint::None,
            doc: "",
            mark: Mark::Plain,
            editable: true,
            angle: None,
            file: false,
            choose: None,
            reset: false,
            reset_always: false,
            default: None,
            range: None,
            icons: None,
            labels: None,
        }
    }
}

/// One row's widgets.
#[derive(Clone, Debug, PartialEq)]
pub struct PropRow {
    pub group: Group,
    pub key: String,
    /// The `HBox` holding the row.
    pub row: NodeId,
    pub label: NodeId,
    pub editor: Option<RowEditor>,
    /// The value's text when it is not editable.
    pub text: Option<NodeId>,
    /// A vector's X and Y letters (each scrubs its part).
    pub axes: Vec<NodeId>,
    pub reset: Option<NodeId>,
    /// The folder button of a file, or the list button of a choice.
    pub pick: Option<NodeId>,
    pub value: Variant,
    /// The texts the fields show (a field left as shown sets nothing).
    pub shown: Vec<String>,
    pub angle: Option<Angle>,
    pub reset_always: bool,
    pub mark: Mark,
    pub default: Option<Variant>,
    pub range: Option<[f32; 2]>,
}

/// A value as the reset button's tooltip names it: `16`, `0, 0`,
/// `90°`, `on`, `#FFFFFF`, `Rect`.
pub fn value_text(v: &Variant, angle: Option<Angle>) -> String {
    match v {
        Variant::Bool(b) => if *b { "on" } else { "off" }.into(),
        Variant::String(s) if s.is_empty() => "empty".into(),
        Variant::String(s) => s.clone(),
        _ => {
            let parts = shown_parts(v, angle).join(", ");
            if angle.is_some() {
                format!("{parts}°")
            } else {
                parts
            }
        }
    }
}

/// The reset button's tooltip: what it puts back.
pub fn reset_tooltip(spec: &RowSpec) -> String {
    match (&spec.default, spec.group) {
        (Some(d), _) => {
            let shown = match (spec.hint, spec.labels, d) {
                (PropertyHint::Enum(names), Some(labels), Variant::String(name)) => names
                    .iter()
                    .position(|n| n == name)
                    .and_then(|i| labels.get(i))
                    .map(|(label, _)| (*label).to_string()),
                _ => None,
            };
            let shown = shown.unwrap_or_else(|| value_text(d, spec.angle));
            format!("Back to default: {shown}")
        }
        (None, Group::Property) if spec.reset_always => "Back to the instance's scene".into(),
        (None, Group::Property) => "Back to default".into(),
        (None, Group::Export) => "Back to the script's default".into(),
        (None, Group::Param) => "Back to the shader's default".into(),
        (None, Group::Node) => "Back to default".into(),
    }
}

impl PropRow {
    /// The reset button has something to put back.
    pub fn differs(&self) -> bool {
        self.reset_always || self.default.as_ref().is_some_and(|d| *d != self.value)
    }

    /// The label (or axis letter `part`) scrubs a number here.
    pub fn scrubs(&self) -> bool {
        matches!(self.editor, Some(RowEditor::Fields { .. }))
            && matches!(
                self.value,
                Variant::Int(_) | Variant::Float(_) | Variant::Vec2(_)
            )
    }

    /// The label's tooltip.
    pub fn tooltip(key: &str, doc: &str) -> String {
        if doc.is_empty() {
            key.to_string()
        } else {
            format!("{key}: {doc}")
        }
    }

    /// The edit Enter in field `input` holding `text` asks for: `None`
    /// when it is not this row's field, `Some(None)` when it shows the
    /// value as it was (nothing to set).
    pub fn submit(&self, input: NodeId, text: &str) -> Option<Option<super::Edit>> {
        use super::Edit;
        match &self.editor {
            Some(RowEditor::Fields { fields, .. }) => {
                let index = fields.iter().position(|&f| f == input)?;
                if self.shown.get(index).map(String::as_str) == Some(text.trim()) {
                    return Some(None);
                }
                if self.angle == Some(Angle::Radians)
                    && let Ok(deg) = text.trim().parse::<f64>()
                {
                    return Some(Some(Edit::Set(Variant::Float(deg.to_radians()))));
                }
                Some(Some(Edit::Part {
                    index,
                    text: text.to_string(),
                }))
            }
            Some(RowEditor::Color { hex, .. }) if *hex == input => {
                if self.shown.first().map(String::as_str) == Some(text.trim()) {
                    return Some(None);
                }
                Some(
                    style::parse_hex(text)
                        .ok()
                        .map(|c| Edit::Set(Variant::Color(c))),
                )
            }
            _ => None,
        }
    }

    /// The edit a click on `button` asks for (a checkbox).
    pub fn click(&self, button: NodeId) -> Option<super::Edit> {
        match &self.editor {
            Some(RowEditor::Toggle(b)) if *b == button => Some(super::Edit::Set(Variant::Bool(
                !self.value.as_bool().unwrap_or(false),
            ))),
            _ => None,
        }
    }

    /// Every field of the row.
    pub fn fields(&self) -> Vec<NodeId> {
        match &self.editor {
            Some(RowEditor::Fields { fields, .. }) => fields.clone(),
            Some(RowEditor::Color { hex, .. }) => vec![*hex],
            _ => Vec::new(),
        }
    }

    /// The checkbox or the option button of an enum.
    pub fn button(&self) -> Option<NodeId> {
        match self.editor {
            Some(RowEditor::Toggle(b) | RowEditor::Cycle(b, _)) => Some(b),
            _ => None,
        }
    }

    /// The colour swatch.
    pub fn swatch(&self) -> Option<NodeId> {
        match &self.editor {
            Some(RowEditor::Color { swatch, .. }) => Some(*swatch),
            Some(RowEditor::Fields { swatch, .. }) => *swatch,
            _ => None,
        }
    }
}

/// Spawn one row under `list`: the label column, the value column
/// (fields, a checkbox, a list, a swatch) and the reset column.
pub fn spawn_row(ctx: &mut NodeContext, list: NodeId, spec: &RowSpec) -> PropRow {
    let p = style::palette();
    let theme = style::theme();
    let row = ctx.spawn_child(
        list,
        HBox::new()
            .with_spacing(space::LABEL_GAP)
            .with_min_size(Vec2::new(0.0, ROW_H)),
    );
    let label_colour = match spec.mark {
        Mark::Overridden => p.accent_fg,
        Mark::Set | Mark::Changed => p.text,
        Mark::Plain => p.text_secondary,
    };
    let kind = kind_of(spec.value, spec.hint);
    let scrubs = spec.editable
        && matches!(kind, Kind::Fields(_))
        && matches!(
            spec.value,
            Variant::Int(_) | Variant::Float(_) | Variant::Vec2(_)
        );
    let mut label = Label::new(humanise(spec.key))
        .with_ellipsis()
        .with_color(label_colour)
        .with_size(theme.font_size_small + 1.0)
        .with_min_size(Vec2::new(LABEL_W, ROW_H))
        .with_tooltip(PropRow::tooltip(spec.key, spec.doc));
    if scrubs {
        label = label.with_cursor(CursorIcon::ResizeEw);
    }
    let label = ctx.spawn_child(row, label);
    // The value column: every row's starts and ends at the same x.
    let values = ctx.spawn_child(
        row,
        HBox::new()
            .with_spacing(space::INLINE_GAP)
            .with_min_size(Vec2::new(0.0, ROW_H))
            .expanding(),
    );
    let border = (spec.mark == Mark::Changed).then_some(p.changed);
    let field = |text: String| {
        let mut f = TextInput::new()
            .with_text(text)
            .with_min_size(Vec2::new(24.0, CONTROL_H))
            .with_tooltip(spec.doc)
            .expanding();
        f.border_color = border;
        if spec.angle.is_some() {
            f.suffix = "°".into();
        }
        f
    };
    let shown = shown_parts(spec.value, spec.angle);
    let mut axes = Vec::new();
    let mut pick = None;
    let (editor, text) = if !spec.editable {
        let t = ctx.spawn_child(
            values,
            Label::new(value::format(spec.value))
                .with_ellipsis()
                .with_color(p.text_muted)
                .with_min_size(Vec2::new(24.0, ROW_H))
                .expanding(),
        );
        (None, Some(t))
    } else {
        let editor = match kind {
            Kind::Toggle => {
                let slot = ctx.spawn_child(
                    values,
                    Panel::transparent()
                        .with_min_size(Vec2::new(CHECK, ROW_H))
                        .expanding(),
                );
                let mut b = Button::new("")
                    .with_anchors(Anchors::new(0.0, 0.5, 0.0, 0.5))
                    .with_offset(Vec2::new(0.0, -CHECK / 2.0))
                    .with_min_size(Vec2::splat(CHECK))
                    .with_padding(Vec2::ZERO)
                    .with_size(theme.font_size_small)
                    .with_tooltip(spec.doc);
                paint_check(&mut b, spec.value.as_bool() == Some(true));
                RowEditor::Toggle(ctx.spawn_child(slot, b))
            }
            Kind::Cycle => {
                let names = match spec.hint {
                    PropertyHint::Enum(names) => names,
                    PropertyHint::None => &[],
                };
                let label = |i: usize, name: &'static str| {
                    spec.labels
                        .and_then(|l| l.get(i))
                        .map_or(name, |(label, _)| *label)
                };
                let shown = names.iter().enumerate().map(|(i, n)| label(i, n));
                let tips: Vec<&str> = spec
                    .labels
                    .map(|l| l.iter().map(|(_, tip)| *tip).collect())
                    .unwrap_or_default();
                let current = names.iter().position(|n| Some(*n) == spec.value.as_str());
                let o = OptionButton::new(shown, current)
                    .with_tips(tips)
                    .shrinking()
                    .with_min_size(Vec2::new(24.0, CONTROL_H))
                    .with_tooltip(spec.doc)
                    .expanding();
                RowEditor::Cycle(ctx.spawn_child(values, o), names)
            }
            Kind::Color => {
                let c = spec.value.as_color().unwrap_or(Color::WHITE);
                let swatch = ctx.spawn_child(
                    values,
                    Button::new("")
                        .with_style(ButtonStyle::Accent)
                        .with_tint(c)
                        .with_min_size(Vec2::new(CONTROL_H + space::SM, CONTROL_H))
                        .with_tooltip("Pick a colour"),
                );
                let hex = ctx.spawn_child(values, field(shown[0].clone()));
                RowEditor::Color { swatch, hex }
            }
            Kind::Fields(_) => {
                let vector = matches!(spec.value, Variant::Vec2(_));
                let mut fields = Vec::new();
                for (i, text) in shown.iter().enumerate() {
                    if !vector {
                        fields.push(ctx.spawn_child(values, field(text.clone())));
                        continue;
                    }
                    // The axis tag sits inside the field; a handle over
                    // it scrubs that part (and keeps the press from the
                    // text).
                    let (letter, colour) = if i == 0 {
                        ("X", p.axis_x)
                    } else {
                        ("Y", p.axis_y)
                    };
                    let cell = ctx.spawn_child(
                        values,
                        Panel::transparent()
                            .with_min_size(Vec2::new(24.0, CONTROL_H))
                            .expanding(),
                    );
                    let f = field(text.clone())
                        .with_prefix(letter, Some(colour))
                        .with_anchors(Anchors::FULL_RECT);
                    fields.push(ctx.spawn_child(cell, f));
                    axes.push(
                        ctx.spawn_child(
                            cell,
                            Panel::transparent()
                                .with_anchors(Anchors::new(0.0, 0.0, 0.0, 1.0))
                                .with_min_size(Vec2::new(PREFIX_W, 0.0))
                                .with_cursor(CursorIcon::ResizeEw)
                                .with_tooltip(format!("Drag to change {letter}"))
                                .blocking(),
                        ),
                    );
                }
                let picker = match spec.choose {
                    Some(tip) => Some((tip, Icon::More)),
                    None => spec.file.then_some(("Pick a file", Icon::FolderOpen)),
                };
                if let Some((tip, icon)) = picker {
                    let mut b = Button::new("…")
                        .flat()
                        .with_align(Alignment::Center)
                        .with_padding(Vec2::ZERO)
                        .with_min_size(Vec2::new(CONTROL_H, CONTROL_H))
                        .with_tooltip(tip);
                    if let Some(sheet) = spec.icons {
                        b.set_icon(Some(ButtonIcon {
                            size: ROW_ICON,
                            only: true,
                            tint: Some(p.text_secondary),
                            ..ButtonIcon::new(sheet.image(icon))
                        }));
                    }
                    pick = Some(ctx.spawn_child(values, b));
                }
                RowEditor::Fields {
                    fields,
                    swatch: None,
                }
            }
        };
        (Some(editor), None)
    };
    let differs = spec.reset_always || spec.default.as_ref().is_some_and(|d| d != spec.value);
    let reset = if spec.reset {
        let mut b = Button::new("Reset")
            .flat()
            .with_align(Alignment::Center)
            .with_padding(Vec2::ZERO)
            .with_min_size(Vec2::new(RESET_W, CONTROL_H))
            .with_tooltip(reset_tooltip(spec));
        paint_reset(&mut b, spec.icons, differs, false);
        Some(ctx.spawn_child(values, b))
    } else {
        ctx.spawn_child(
            values,
            Panel::transparent().with_min_size(Vec2::new(RESET_W, CONTROL_H)),
        );
        None
    };
    PropRow {
        group: spec.group,
        key: spec.key.to_string(),
        row,
        label,
        editor,
        text,
        axes,
        reset,
        pick,
        value: spec.value.clone(),
        shown,
        angle: spec.angle,
        reset_always: spec.reset_always,
        mark: spec.mark,
        default: spec.default.clone(),
        range: spec.range,
    }
}

/// The checkbox: an accent fill and a drawn check when on, an empty
/// box when off.
fn paint_check(b: &mut Button, on: bool) {
    let p = style::palette();
    let style = if on {
        ButtonStyle::Accent
    } else {
        ButtonStyle::Normal
    };
    if b.style != style {
        b.style = style;
    }
    if b.tint != Some(p.accent) {
        b.tint = Some(p.accent);
    }
    if !b.text.is_empty() {
        b.set_text("");
    }
    if b.checked != on {
        b.checked = on;
    }
    if b.selected != on {
        b.set_selected(on);
    }
}

/// The reset button: there only when the value differs from its
/// default (`shown`; its column stays either way), brighter while its
/// row is `hovered`. The icon is the curved back arrow.
pub fn paint_reset(b: &mut Button, icons: Option<IconSheet>, shown: bool, hovered: bool) {
    let p = style::palette();
    if b.base().visible != shown {
        b.base_mut().visible = shown;
    }
    let tint = if hovered { p.text } else { p.text_muted };
    match icons {
        Some(sheet) => {
            let want = ButtonIcon {
                size: ROW_ICON,
                only: true,
                tint: Some(tint),
                ..ButtonIcon::new(sheet.image(Icon::Undo))
            };
            if b.icon != Some(want) {
                b.set_icon(Some(want));
            }
        }
        None => {
            if b.text != "×" {
                b.set_text("×");
            }
            if b.text_color != Some(tint) {
                b.text_color = Some(tint);
            }
        }
    }
}

/// Show `row.value` in its widgets, all but the `focused` field.
pub fn refresh(tree: &mut NodeTree, row: &mut PropRow, focused: Option<NodeId>) {
    row.shown = shown_parts(&row.value, row.angle);
    if let Some(t) = row.text {
        set_label(tree, t, value::format(&row.value));
    }
    match &row.editor {
        None => {}
        Some(RowEditor::Toggle(b)) => {
            if let Some(b) = node_mut::<Button>(tree, *b) {
                paint_check(b, row.value.as_bool() == Some(true));
            }
        }
        Some(RowEditor::Cycle(b, names)) => {
            let current = names.iter().position(|n| Some(*n) == row.value.as_str());
            if let Some(o) = node_mut::<OptionButton>(tree, *b)
                && o.selected() != current
            {
                o.set_selected(current);
            }
        }
        Some(RowEditor::Fields { fields, .. }) => {
            for (&f, text) in fields.iter().zip(&row.shown) {
                if Some(f) != focused {
                    set_field(tree, f, text.clone());
                }
            }
        }
        Some(RowEditor::Color { swatch, hex }) => {
            if Some(*hex) != focused
                && let Some(text) = row.shown.first()
            {
                set_field(tree, *hex, text.clone());
            }
            if let (Some(b), Some(c)) = (node_mut::<Button>(tree, *swatch), row.value.as_color())
                && b.tint != Some(c)
            {
                b.tint = Some(c);
            }
        }
    }
}

/// The laid-out rect of control `id`.
pub fn rect_of(tree: &NodeTree, id: NodeId) -> Option<Rect> {
    let node = tree.get(id)?.as_any();
    node.downcast_ref::<Button>()
        .map(|b| b.rect())
        .or_else(|| node.downcast_ref::<OptionButton>().map(|o| o.rect()))
        .or_else(|| node.downcast_ref::<Panel>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<Label>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<HBox>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<TextInput>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<ProgressBar>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<ScrollContainer>().map(|p| p.rect()))
        .or_else(|| node.downcast_ref::<VBox>().map(|p| p.rect()))
}

/// The pointer at `pos` reaches control `id`: no dialog, menu or popup
/// drawn over it takes the pointer first ([`UiRoot::reaches`], found by
/// walking up to the `UiRoot` above `id`). For panels that read the raw
/// mouse (a tree's rows, the shell, a graph).
pub fn reaches(tree: &NodeTree, id: NodeId, pos: Vec2) -> bool {
    let mut at = id;
    while let Some(p) = tree.parent(at) {
        if let Some(root) = tree.get_as::<UiRoot>(p) {
            return root.reaches(tree, p, id, pos);
        }
        at = p;
    }
    true
}

/// The control is hovered.
pub fn hovered(tree: &NodeTree, id: NodeId) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let any = node.as_any();
    any.downcast_ref::<HBox>()
        .map(|c| c.base().hovered)
        .or_else(|| any.downcast_ref::<Button>().map(|c| c.base().hovered))
        .or_else(|| any.downcast_ref::<Panel>().map(|c| c.base().hovered))
        .unwrap_or(false)
}

/// Raise `popup` over every panel of `ui_root` (the last child draws last).
pub fn raise(tree: &mut NodeTree, popup: NodeId, ui_root: NodeId) {
    let _ = tree.detach(popup);
    let _ = tree.attach(popup, ui_root);
}

// --- Scrubbing --------------------------------------------------------

/// A drag on a number's label (or a vector's axis letter).
#[derive(Clone, Debug, PartialEq)]
pub struct Scrub {
    pub group: Group,
    /// The row's key.
    pub key: String,
    /// The part dragged (a vector's 0 or 1).
    pub part: usize,
    pub from: Vec2,
    /// The value at the press.
    pub start: Variant,
    pub angle: Option<Angle>,
    /// Where the value must stay, when known (a shader's range).
    pub range: Option<[f32; 2]>,
    /// It moved far enough to be a drag.
    pub active: bool,
    /// The value set last.
    pub last: Variant,
}

/// Pointer moves under this many points are a click, not a scrub.
const SCRUB_START: f32 = 3.0;

impl Scrub {
    pub fn new(row: &PropRow, part: usize, from: Vec2, range: Option<[f32; 2]>) -> Self {
        Self {
            group: row.group,
            key: row.key.clone(),
            part,
            from,
            start: row.value.clone(),
            angle: row.angle,
            range,
            active: false,
            last: row.value.clone(),
        }
    }

    /// The value with the pointer at `x` (`fine`: Shift, `coarse`: Cmd
    /// or Ctrl). `None` while the drag is too short or nothing changed.
    pub fn moved(&mut self, x: f32, fine: bool, coarse: bool) -> Option<Variant> {
        let dx = x - self.from.x;
        if !self.active && dx.abs() < SCRUB_START {
            return None;
        }
        self.active = true;
        let v = self.value_at(dx, fine, coarse);
        if v == self.last {
            return None;
        }
        self.last = v.clone();
        Some(v)
    }

    /// The value `dx` points from the press.
    pub fn value_at(&self, dx: f32, fine: bool, coarse: bool) -> Variant {
        let scale = if fine {
            0.1
        } else if coarse {
            10.0
        } else {
            1.0
        };
        let per_px = match (&self.start, self.range, self.angle) {
            (_, Some([lo, hi]), _) => f64::from((hi - lo).abs()) / 200.0,
            (_, _, Some(Angle::Radians)) => 1f64.to_radians(),
            (Variant::Int(_), _, _) => 0.2,
            _ => 0.1,
        } * scale;
        let delta = f64::from(dx) * per_px;
        let clamp = |v: f64| match self.range {
            Some([lo, hi]) => v.clamp(f64::from(lo.min(hi)), f64::from(hi.max(lo))),
            None => v,
        };
        match &self.start {
            Variant::Int(i) => Variant::Int(clamp(*i as f64 + delta).round() as i64),
            Variant::Float(f) => {
                // Steps of what one pixel moves, so values stay round.
                let step = per_px.max(1e-6);
                let v = ((f + delta) / step).round() * step;
                Variant::Float(clamp(v))
            }
            Variant::Vec2(p) => {
                let mut p = *p;
                let step = per_px.max(1e-6);
                let part = if self.part == 0 { &mut p.x } else { &mut p.y };
                *part = (((f64::from(*part) + delta) / step).round() * step) as f32;
                Variant::Vec2(p)
            }
            other => other.clone(),
        }
    }
}

// --- The colour picker ------------------------------------------------

/// A colour's hex field and its red, green, blue and alpha bars, under
/// the swatch that opened it.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorPicker {
    pub panel: NodeId,
    /// A large swatch of the colour.
    pub preview: NodeId,
    pub hex: NodeId,
    /// R, G, B, A: the bar and its value.
    pub bars: [NodeId; 4],
    pub values: [NodeId; 4],
    pub key: Option<String>,
    pub opener: Option<NodeId>,
    pub color: Color,
    /// The bar being dragged.
    pub dragging: Option<usize>,
}

/// The picker's size.
const PICKER: Vec2 = Vec2::new(236.0, 196.0);
/// The hex field's narrowest width (it grows into the rest of the row).
const HEX_W: f32 = 120.0;

impl ColorPicker {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        let p = style::palette();
        let theme = style::theme();
        let panel = add(
            tree,
            ui_root,
            style::popup()
                .with_anchors(Anchors::TOP_LEFT)
                .blocking()
                .hidden(),
        );
        let column = add(
            tree,
            panel,
            VBox::new()
                .with_spacing(space::SM)
                .with_padding(space::panel())
                .with_anchors(Anchors::FULL_RECT),
        );
        let head = add(tree, column, HBox::new().with_spacing(space::INLINE_GAP));
        let preview = add(
            tree,
            head,
            Panel::new()
                .with_background(Color::WHITE)
                .with_border(1.0, Some(p.raised_border))
                .with_min_size(Vec2::new(ROW_H + space::SM, ROW_H)),
        );
        let hex = add(
            tree,
            head,
            TextInput::new()
                .with_placeholder("#RRGGBB")
                // A width of its own, under the default field's 200: the
                // picker keeps its size, so it fits by the window's edge.
                .with_min_size(Vec2::new(HEX_W, ROW_H))
                .with_tooltip("Type a colour as #RRGGBB or #RRGGBBAA, then Enter")
                .expanding(),
        );
        let mut bars = [NodeId::default(); 4];
        let mut values = [NodeId::default(); 4];
        let fills = [
            Color::new(0.93, 0.33, 0.31, 1.0),
            Color::new(0.35, 0.78, 0.42, 1.0),
            Color::new(0.33, 0.55, 0.95, 1.0),
            p.text_secondary,
        ];
        for (i, name) in ["R", "G", "B", "A"].into_iter().enumerate() {
            let row = add(tree, column, HBox::new().with_spacing(space::INLINE_GAP));
            add(
                tree,
                row,
                Label::new(name)
                    .with_color(p.text_secondary)
                    .with_size(theme.font_size_small)
                    .with_min_size(Vec2::new(space::MD, space::XL)),
            );
            bars[i] = add(
                tree,
                row,
                ProgressBar::new(0.0, 1.0)
                    .with_fill(fills[i])
                    .with_background(p.field)
                    .with_min_size(Vec2::new(0.0, space::XL))
                    .with_tooltip("Drag to change it")
                    .expanding(),
            );
            values[i] = add(
                tree,
                row,
                Label::new("")
                    .with_color(p.text_secondary)
                    .with_size(theme.font_size_small)
                    .with_align(Alignment::Right)
                    .with_min_size(Vec2::new(space::XXL, space::XL)),
            );
        }
        Self {
            panel,
            preview,
            hex,
            bars,
            values,
            key: None,
            opener: None,
            color: Color::WHITE,
            dragging: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.key.is_some()
    }

    /// Open under `opener` (a swatch) for `key`, showing `color`.
    pub fn open(
        &mut self,
        ctx: &mut NodeContext,
        ui_root: NodeId,
        key: &str,
        opener: NodeId,
        color: Color,
    ) {
        let window = ctx.viewport();
        let tree = ctx.tree();
        let at = rect_of(tree, opener).unwrap_or_default();
        let below = at.y + at.h + 2.0;
        let y = if below + PICKER.y > window.h {
            (at.y - PICKER.y - 2.0).max(0.0)
        } else {
            below
        };
        let x = at.x.min((window.w - PICKER.x).max(0.0));
        place::<Panel>(tree, self.panel, Vec2::new(x, y), PICKER);
        raise(tree, self.panel, ui_root);
        set_visible(tree, self.panel, true);
        self.key = Some(key.to_string());
        self.opener = Some(opener);
        self.dragging = None;
        self.show(tree, color, true);
    }

    pub fn close(&mut self, tree: &mut NodeTree) {
        self.key = None;
        self.opener = None;
        self.dragging = None;
        set_visible(tree, self.panel, false);
    }

    /// Show `color` (and in the hex field unless it is being typed in).
    pub fn show(&mut self, tree: &mut NodeTree, color: Color, hex: bool) {
        self.color = color;
        if let Some(pn) = node_mut::<Panel>(tree, self.preview) {
            pn.background = Some(color);
        }
        if hex {
            set_field(tree, self.hex, style::hex_text(color));
        }
        let parts = [color.r, color.g, color.b, color.a];
        for i in 0..4 {
            if let Some(b) = node_mut::<ProgressBar>(tree, self.bars[i]) {
                b.set_value(parts[i]);
            }
            set_label(
                tree,
                self.values[i],
                format!("{}", (parts[i] * 255.0).round()),
            );
        }
    }

    /// A press, a drag or a release this frame: the colour to set, and
    /// whether the drag ended. A press outside closes it (`None`).
    pub fn frame(
        &mut self,
        tree: &mut NodeTree,
        input: &ember_input::Input,
    ) -> Option<(Color, bool)> {
        if !self.is_open() {
            return None;
        }
        let pos = input.mouse_pos;
        if input.mouse_left_pressed {
            self.dragging = self
                .bars
                .iter()
                .position(|&b| rect_of(tree, b).is_some_and(|r| r.contains(pos)));
            let inside = rect_of(tree, self.panel).is_some_and(|r| r.contains(pos));
            let on_opener = self
                .opener
                .and_then(|o| rect_of(tree, o))
                .is_some_and(|r| r.contains(pos));
            if !inside && !on_opener {
                self.close(tree);
                return None;
            }
        }
        let i = self.dragging?;
        let r = rect_of(tree, self.bars[i])?;
        let t = ((pos.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        let t = (t * 255.0).round() / 255.0;
        let mut c = self.color;
        match i {
            0 => c.r = t,
            1 => c.g = t,
            2 => c.b = t,
            _ => c.a = t,
        }
        let done = !input.mouse_left_down;
        if done {
            self.dragging = None;
        }
        let changed = c != self.color;
        self.show(tree, c, true);
        (changed || done).then_some((c, done))
    }

    /// The picker covers `pos`.
    pub fn covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.is_open() && rect_of(tree, self.panel).is_some_and(|r| r.contains(pos))
    }
}

// --- The rows' controller -----------------------------------------------

/// What a row asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum RowAct {
    /// A value typed in, picked from a list or toggled: one undo step.
    Edit {
        group: Group,
        key: String,
        edit: super::Edit,
    },
    /// A value while a label is scrubbed or a picker bar dragged;
    /// `done` at the release closes the undo step.
    Drag {
        group: Group,
        key: String,
        value: Variant,
        done: bool,
    },
    /// The reset button.
    Reset { group: Group, key: String },
    /// The folder button of a file.
    Pick { group: Group, key: String },
}

/// The colour picker, the scrub and the hover the property rows share,
/// for the inspector and the live inspector. An enum's list is the
/// `UiRoot`'s ([`OptionButton`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RowsUi {
    pub ui_root: NodeId,
    pub color: ColorPicker,
    /// The colour picker's row.
    pub color_row: Option<(Group, String)>,
    pub scrub: Option<Scrub>,
    /// The row under the pointer: its reset button shows.
    pub hovered: Option<(Group, String)>,
}

impl RowsUi {
    pub fn build(tree: &mut NodeTree, ui_root: NodeId) -> Self {
        Self {
            ui_root,
            color: ColorPicker::build(tree, ui_root),
            color_row: None,
            scrub: None,
            hovered: None,
        }
    }

    /// The open option list, if one is.
    pub fn list<'a>(&self, tree: &'a NodeTree) -> Option<&'a PopupList> {
        tree.get_as::<UiRoot>(self.ui_root)?.option_list()
    }

    /// A popup is open or a label is being scrubbed: Escape is ours.
    pub fn busy(&self, tree: &NodeTree) -> bool {
        self.list(tree).is_some()
            || self.color.is_open()
            || self.scrub.as_ref().is_some_and(|s| s.active)
    }

    /// A popup covers `pos`.
    pub fn covers(&self, tree: &NodeTree, pos: Vec2) -> bool {
        self.color.covers(tree, pos) || self.list(tree).is_some_and(|l| l.covers(tree, pos))
    }

    /// Close the popups (the rows were rebuilt, the node changed).
    pub fn close(&mut self, ctx: &mut NodeContext) {
        UiRoot::close_option_list(ctx.tree(), self.ui_root);
        if self.color.is_open() {
            self.color.close(ctx.tree());
        }
        self.color_row = None;
        self.scrub = None;
    }

    /// A pick from an enum's list: the edit it asks for, when the
    /// option button is one of `rows`'.
    pub fn picked(&self, rows: &[&PropRow], ev: &OptionPicked) -> Option<RowAct> {
        rows.iter().find_map(|row| match &row.editor {
            Some(RowEditor::Cycle(b, names)) if *b == ev.control => Some(RowAct::Edit {
                group: row.group,
                key: row.key.clone(),
                edit: super::Edit::Set(Variant::String((*names.get(ev.index)?).to_string())),
            }),
            _ => None,
        })
    }

    /// A click on `button`: `Some(what it asks)` when it is a row's.
    pub fn click(
        &mut self,
        ctx: &mut NodeContext,
        ui_root: NodeId,
        rows: &[&PropRow],
        button: NodeId,
    ) -> Option<Option<RowAct>> {
        for row in rows {
            let (group, key) = (row.group, row.key.clone());
            if let Some(edit) = row.click(button) {
                return Some(Some(RowAct::Edit { group, key, edit }));
            }
            if row.swatch() == Some(button) {
                let open = self.color.opener == Some(button);
                self.color.close(ctx.tree());
                self.color_row = None;
                if !open {
                    let c = row.value.as_color().unwrap_or(Color::WHITE);
                    self.color.open(ctx, ui_root, &key, button, c);
                    self.color_row = Some((group, key));
                }
                return Some(None);
            }
            if row.reset == Some(button) {
                return Some(row.differs().then_some(RowAct::Reset { group, key }));
            }
            if row.pick == Some(button) {
                return Some(Some(RowAct::Pick { group, key }));
            }
        }
        None
    }

    /// Enter in `input` holding `text`: `Some(what it asks)` when the
    /// field is a row's (or the picker's hex field).
    pub fn submit(
        &mut self,
        tree: &mut NodeTree,
        rows: &[&PropRow],
        input: NodeId,
        text: &str,
    ) -> Option<Option<RowAct>> {
        if input == self.color.hex {
            let (group, key) = self.color_row.clone()?;
            let Ok(c) = style::parse_hex(text) else {
                return Some(None);
            };
            self.color.show(tree, c, false);
            return Some(Some(RowAct::Edit {
                group,
                key,
                edit: super::Edit::Set(Variant::Color(c)),
            }));
        }
        rows.iter().find_map(|row| {
            let asked = row.submit(input, text)?;
            Some(asked.map(|edit| RowAct::Edit {
                group: row.group,
                key: row.key.clone(),
                edit,
            }))
        })
    }

    /// One frame of pointer work over the rows: the popups (a press
    /// outside or Escape closes them; the picker's bars drag), a scrub
    /// on a label and the hovered row's reset button. `area` is where
    /// the rows show (the scroll view).
    pub fn frame(
        &mut self,
        ctx: &mut NodeContext,
        rows: &[&PropRow],
        area: Rect,
        icons: Option<IconSheet>,
    ) -> Vec<RowAct> {
        let input = ctx.input().clone();
        let pos = input.mouse_pos;
        let mut out = Vec::new();
        let escape = input.is_key_pressed(ember_input::Key::Escape);
        if self.color.is_open() && escape {
            self.color.close(ctx.tree());
            self.color_row = None;
        }
        let over_popup = self.covers(ctx.tree(), pos);
        if let Some((c, done)) = self.color.frame(ctx.tree(), &input)
            && let Some((group, key)) = self.color_row.clone()
        {
            out.push(RowAct::Drag {
                group,
                key,
                value: Variant::Color(c),
                done,
            });
        }
        if !self.color.is_open() {
            self.color_row = None;
        }
        let tree = ctx.tree();
        // A scrub starts on a number's label or a vector's axis letter.
        if input.mouse_left_pressed && !over_popup && area.contains(pos) {
            self.scrub = rows.iter().filter(|r| r.scrubs()).find_map(|r| {
                let on = |id: NodeId| rect_of(tree, id).is_some_and(|b| b.contains(pos));
                let part = if on(r.label) {
                    0
                } else {
                    r.axes.iter().position(|&a| on(a))?
                };
                Some(Scrub::new(r, part, pos, r.range))
            });
        }
        if let Some(scrub) = self.scrub.as_mut() {
            let down = |keys: &[ember_input::Key]| keys.iter().any(|&k| input.is_key_down(k));
            use ember_input::Key as K;
            let fine = down(&[K::LeftShift, K::RightShift]);
            let coarse = down(&[K::LeftControl, K::RightControl, K::LeftSuper, K::RightSuper]);
            if input.mouse_left_down {
                if let Some(value) = scrub.moved(pos.x, fine, coarse) {
                    out.push(RowAct::Drag {
                        group: scrub.group,
                        key: scrub.key.clone(),
                        value,
                        done: false,
                    });
                }
            } else {
                if scrub.active {
                    out.push(RowAct::Drag {
                        group: scrub.group,
                        key: scrub.key.clone(),
                        value: scrub.last.clone(),
                        done: true,
                    });
                }
                self.scrub = None;
            }
        }
        // The hovered row shows its reset button.
        let hovered = (area.contains(pos) && !over_popup)
            .then(|| {
                rows.iter()
                    .find(|r| rect_of(tree, r.row).is_some_and(|b| b.contains(pos)))
                    .map(|r| (r.group, r.key.clone()))
            })
            .flatten();
        self.hovered = hovered;
        for r in rows {
            let Some(b) = r.reset else { continue };
            let on = self.hovered.as_ref() == Some(&(r.group, r.key.clone()));
            if let Some(b) = node_mut::<Button>(tree, b) {
                paint_reset(b, icons, r.differs(), on);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_as_words() {
        for (key, shown) in [
            ("floor_max_angle", "Floor max angle"),
            ("position", "Position"),
            ("uv_scale", "UV scale"),
            ("offset_x", "Offset X"),
            ("max_hp", "Max HP"),
            ("fps", "FPS"),
            ("node_id", "Node ID"),
            ("jumpHeight", "Jump height"),
            ("z", "Z"),
            ("casts_shadow", "Casts shadow"),
            ("edge_color", "Edge color"),
            ("material_params/progress", "Material params progress"),
            ("", ""),
        ] {
            assert_eq!(humanise(key), shown, "{key}");
        }
    }

    #[test]
    fn class_names_read_as_titles() {
        for (class, title) in [
            ("KinematicBody2D", "Kinematic body 2D"),
            ("TileMap", "Tile map"),
            ("Sprite", "Sprite"),
            ("CollisionShape2D", "Collision shape 2D"),
            ("UiRoot", "UI root"),
            ("Node", "Node"),
        ] {
            assert_eq!(class_title(class), title, "{class}");
        }
    }

    #[test]
    fn numbers_show_three_decimals_at_most() {
        assert_eq!(number_text(34.090668), "34.091");
        assert_eq!(number_text(34.09), "34.09");
        assert_eq!(number_text(32.0), "32");
        assert_eq!(number_text(-0.0001), "0");
        assert_eq!(number_text(0.5), "0.5");
        assert_eq!(
            shown_parts(
                &Variant::Float(std::f64::consts::FRAC_PI_2),
                Some(Angle::Radians)
            ),
            ["90"]
        );
        assert_eq!(
            shown_parts(&Variant::Vec2(Vec2::new(1.25, -3.0)), None),
            ["1.25", "-3"]
        );
        assert_eq!(
            shown_parts(&Variant::Color(Color::new(0.8, 0.76, 0.86, 1.0)), None),
            ["#CCC2DB"]
        );
    }

    #[test]
    fn angles_are_found_by_key_and_description() {
        let f = Variant::Float(0.0);
        assert_eq!(
            angle_of("rotation", "How far, in radians.", &f),
            Some(Angle::Radians)
        );
        assert_eq!(angle_of("floor_max_angle", "", &f), Some(Angle::Degrees));
        assert_eq!(angle_of("speed", "", &f), None);
        assert_eq!(angle_of("angle", "", &Variant::Bool(true)), None);
    }

    #[test]
    fn a_scrub_steps_by_kind_with_shift_and_ctrl_and_keeps_to_a_range() {
        let row = |v: Variant| PropRow {
            group: Group::Property,
            key: "k".into(),
            row: NodeId::default(),
            label: NodeId::default(),
            editor: None,
            text: None,
            axes: Vec::new(),
            reset: None,
            pick: None,
            value: v,
            shown: Vec::new(),
            angle: None,
            reset_always: false,
            mark: Mark::Plain,
            default: None,
            range: None,
        };
        let s = Scrub::new(&row(Variant::Int(10)), 0, Vec2::ZERO, None);
        assert_eq!(s.value_at(10.0, false, false), Variant::Int(12));
        assert_eq!(s.value_at(10.0, false, true), Variant::Int(30));
        let s = Scrub::new(&row(Variant::Float(1.0)), 0, Vec2::ZERO, None);
        assert_eq!(s.value_at(10.0, false, false), Variant::Float(2.0));
        let Variant::Float(fine) = s.value_at(10.0, true, false) else {
            panic!()
        };
        assert!((fine - 1.1).abs() < 1e-9);
        let s = Scrub::new(&row(Variant::Float(0.5)), 0, Vec2::ZERO, Some([0.0, 1.0]));
        assert_eq!(s.value_at(1000.0, false, false), Variant::Float(1.0));
        assert_eq!(s.value_at(-1000.0, false, false), Variant::Float(0.0));
        let s = Scrub::new(
            &row(Variant::Vec2(Vec2::new(1.0, 2.0))),
            1,
            Vec2::ZERO,
            None,
        );
        assert_eq!(
            s.value_at(-10.0, false, false),
            Variant::Vec2(Vec2::new(1.0, 1.0))
        );
        let mut s = Scrub::new(&row(Variant::Int(0)), 0, Vec2::ZERO, None);
        assert_eq!(s.moved(2.0, false, false), None, "a click is not a scrub");
        assert_eq!(s.moved(10.0, false, false), Some(Variant::Int(2)));
    }
}
