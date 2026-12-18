//! `OptionButton`: a field that shows the current one of a few choices
//! and opens a [`PopupList`] of them (v0.4 D7).
//!
//! ```text
//!   [ Medium          ▾ ]
//!   ┌───────────────────┐
//!   │   Easy            │
//!   │ ✓ Medium          │
//!   │   Hard            │
//!   └───────────────────┘
//! ```
//!
//! A click, or Enter or Space while focused, opens the list under it
//! (above it near the window's bottom): the current choice checked and
//! lit, the keys of [`PopupList`] while it is open. Picking another
//! choice shows it and emits [`OptionPicked`] (`option_picked` in a
//! script, with the index and the name); picking the same one, Escape,
//! Tab or a press outside closes the list and changes nothing.
//! [`set_selected`](OptionButton::set_selected) picks from outside,
//! with no signal.
//!
//! The list is its `UiRoot`'s: the root opens it, routes it and closes
//! it, so a scene's option button works with no code. A scene sets
//! `options` (the names, in order) and `selected` (from 0; -1 for
//! none).
//!
//! It is drawn as a [dropdown](Button::dropdown) [`Button`]: the field
//! colour and border, lighter under the pointer, the focus border while
//! open, a chevron at the right. Each choice can have a tooltip
//! ([`with_tips`](OptionButton::with_tips)).

use super::popup_list::{PopupItem, PopupList, PopupOpen};
use crate::{Button, Control, ControlBase, Measure, UiDrawContext};
use ember_core::math::Rect;
use ember_core::{CursorIcon, Variant};
use ember_input::{Input, Key, MouseButton};
use ember_scene::{NodeId, NodeTree, PropertyHint};
use ember_servers::RenderingServer;
use glam::Vec2;

/// The user picked choice `index` of an [`OptionButton`], another one
/// than it showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionPicked {
    pub control: NodeId,
    pub index: usize,
    /// The choice's name.
    pub text: String,
}

/// See the [module docs](self).
pub struct OptionButton {
    name: String,
    button: Button,
    options: Vec<String>,
    tips: Vec<String>,
    selected: Option<usize>,
    /// Ask for the width of its longest choice, so it keeps its size as
    /// the choice changes (`true`, the default); `false`: only for the
    /// one shown, as a button ([`shrinking`](Self::shrinking): none).
    pub fit_widest: bool,
}

impl OptionButton {
    /// `options` in order, `selected` showing (out of range: none).
    pub fn new<S: Into<String>>(
        options: impl IntoIterator<Item = S>,
        selected: Option<usize>,
    ) -> Self {
        let mut o = Self {
            name: "OptionButton".into(),
            button: Button::new("").dropdown(),
            options: options.into_iter().map(Into::into).collect(),
            tips: Vec::new(),
            selected: None,
            fit_widest: true,
        };
        o.set_selected(selected);
        o
    }

    /// A tooltip per choice, in the same order (missing ones: none).
    pub fn with_tips<S: Into<String>>(mut self, tips: impl IntoIterator<Item = S>) -> Self {
        self.tips = tips.into_iter().map(Into::into).collect();
        self
    }

    /// Ask only for the width of the choice shown, as a button
    /// ([`fit_widest`](Self::fit_widest) off).
    pub fn fitting(mut self) -> Self {
        self.fit_widest = false;
        self
    }

    /// Ask for no room for its text, which is cut with "…" where it is
    /// too narrow: a dropdown in a form's column, sized by its layout.
    pub fn shrinking(mut self) -> Self {
        self.fit_widest = false;
        self.button.ellipsis = true;
        self
    }

    /// The text's size (`None`: the theme's).
    pub fn with_size(mut self, size: f32) -> Self {
        self.button.size = Some(size);
        self
    }

    pub fn disabled(mut self) -> Self {
        self.button.set_disabled(true);
        self
    }

    pub fn options(&self) -> &[String] {
        &self.options
    }

    pub fn tips(&self) -> &[String] {
        &self.tips
    }

    /// New choices; the selected index stays if it is still one of them.
    pub fn set_options(&mut self, options: Vec<String>) {
        self.options = options;
        self.set_selected(self.selected);
    }

    pub fn set_tips(&mut self, tips: Vec<String>) {
        self.tips = tips;
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The choice shown, if any.
    pub fn selected_text(&self) -> Option<&str> {
        self.options.get(self.selected?).map(String::as_str)
    }

    /// Show choice `index` (out of range: none), without a signal.
    pub fn set_selected(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| i < self.options.len());
        let text = self.selected_text().unwrap_or("").to_string();
        if self.button.text != text {
            self.button.set_text(text);
        }
    }

    /// Its list is open.
    pub fn is_open(&self) -> bool {
        self.button.selected
    }

    pub fn is_disabled(&self) -> bool {
        self.button.is_disabled()
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.button.set_disabled(disabled);
    }

    /// The field it is drawn as.
    pub fn button(&self) -> &Button {
        &self.button
    }

    pub fn button_mut(&mut self) -> &mut Button {
        &mut self.button
    }

    /// The list's items: the choices, the selected one checked, each
    /// with its tooltip.
    pub fn items(&self) -> Vec<PopupItem> {
        self.options
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let tip = self.tips.get(i).cloned().unwrap_or_default();
                PopupItem::new(text.as_str())
                    .with_checked(Some(i) == self.selected)
                    .with_tooltip(tip)
            })
            .collect()
    }

    /// The field was clicked or activated: ask the root for the list.
    fn ask_for_list(&mut self) {
        // The field's own `ButtonClicked` is not the option button's.
        if !self.button.base_mut().take_signals().is_empty() {
            self.button.base_mut().popup_request = true;
        }
    }
}

impl Default for OptionButton {
    fn default() -> Self {
        Self::new(Vec::<String>::new(), None)
    }
}

impl ember_core::Object for OptionButton {
    fn class_name() -> &'static str {
        "OptionButton"
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl ember_scene::NodeName for OptionButton {
    fn name(&self) -> &str {
        &self.name
    }
    fn set_name(&mut self, name: String) {
        self.name = name;
    }
    fn property_list(&self) -> &'static [&'static str] {
        &[
            "options", "selected", "size", "disabled", "anchors", "offset", "min_size", "expand",
            "visible",
        ]
    }
    fn get_property(&self, key: &str) -> Option<Variant> {
        use crate::props::*;
        Some(match key {
            "options" => Variant::Array(
                self.options
                    .iter()
                    .map(|o| Variant::String(o.clone()))
                    .collect(),
            ),
            "selected" => Variant::Int(self.selected.map_or(-1, |i| i as i64)),
            "size" => opt_float(self.button.size),
            "disabled" => Variant::Bool(self.button.is_disabled()),
            _ => return get_base(self.button.base(), key),
        })
    }
    fn set_property(&mut self, key: &str, value: &Variant) -> bool {
        use crate::props::*;
        match key {
            "options" => {
                let Variant::Array(items) = value else {
                    return false;
                };
                let Some(names) = items
                    .iter()
                    .map(|v| v.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
                else {
                    return false;
                };
                self.set_options(names);
                true
            }
            "selected" => match value {
                Variant::Int(i) => {
                    self.set_selected(usize::try_from(*i).ok());
                    true
                }
                _ => false,
            },
            "size" => put_opt_float(&mut self.button.size, value),
            "disabled" => {
                let mut d = self.button.is_disabled();
                put_bool(&mut d, value) && {
                    self.button.set_disabled(d);
                    true
                }
            }
            _ => set_base(self.button.base_mut(), key, value),
        }
    }
    fn property_hint(&self, _key: &str) -> PropertyHint {
        PropertyHint::None
    }
    fn property_doc(&self, key: &str) -> &'static str {
        crate::props::property_doc("OptionButton", key)
    }
}

impl Control for OptionButton {
    fn base(&self) -> &ControlBase {
        self.button.base()
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        self.button.base_mut()
    }
    fn draw_control(&self, ui: &mut UiDrawContext) {
        self.button.draw_control(ui);
    }
    fn measure(&self, available: Vec2, m: &Measure) -> Vec2 {
        let own = self.button.measure(available, m);
        if !self.fit_widest {
            return own;
        }
        let theme = m.theme();
        let size = self.button.size.unwrap_or(theme.font_size);
        let font = theme.font(self.button.font);
        let width = |t: &str| m.text_in(t, size, font).x;
        let shown = width(&self.button.text);
        let widest = self.options.iter().map(|o| width(o)).fold(0.0, f32::max);
        Vec2::new(own.x + (widest - shown).max(0.0), own.y)
    }
    fn focusable(&self) -> bool {
        self.button.focusable()
    }
    fn on_mouse_enter(&mut self) {
        self.button.on_mouse_enter();
    }
    fn on_mouse_leave(&mut self) {
        self.button.on_mouse_leave();
    }
    fn on_mouse_down(&mut self, button: MouseButton, pos: Vec2) {
        self.button.on_mouse_down(button, pos);
    }
    fn on_mouse_up(&mut self, button: MouseButton, pos: Vec2) {
        self.button.on_mouse_up(button, pos);
        self.ask_for_list();
    }
    fn on_activate(&mut self) {
        self.button.on_activate();
        self.ask_for_list();
    }
    fn captures_keys(&self) -> bool {
        self.button.captures_keys()
    }
    fn animate(&mut self, dt: f32) {
        self.button.animate(dt);
    }
    fn on_key_press(&mut self, key: Key) {
        self.button.on_key_press(key);
    }
    fn on_text_input(&mut self, ch: char) {
        self.button.on_text_input(ch);
    }
    fn on_blur(&mut self) {
        self.button.on_blur();
    }
    fn cursor(&self) -> CursorIcon {
        self.button.cursor()
    }
}

crate::control_node!(OptionButton);

/// The list of a `UiRoot`'s option buttons: one open at a time, built
/// the first time one opens.
#[derive(Default)]
pub(crate) struct OptionLists {
    list: Option<PopupList>,
    /// The option button it is open for.
    owner: Option<NodeId>,
}

/// One frame of a root's option list ([`OptionLists::frame`]).
pub(crate) struct ListFrame<'a> {
    pub tree: &'a mut NodeTree,
    pub render: &'a dyn RenderingServer,
    pub theme: &'a crate::Theme,
    pub root: NodeId,
    pub window: Rect,
    pub input: &'a Input,
    /// Option buttons clicked this frame.
    pub asked: &'a [NodeId],
    /// The frame's signals: a click on a row is taken out, a pick goes
    /// in.
    pub signals: &'a mut Vec<(NodeId, crate::control::PendingSignal)>,
}

/// `id` and every node above it up to `root` (the root itself is
/// checked out while it runs) show.
fn shown(tree: &NodeTree, id: NodeId, root: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(n) = at.filter(|&n| n != root) {
        if !tree.get(n).is_some_and(|n| n.visible()) {
            return false;
        }
        at = tree.parent(n);
    }
    true
}

impl OptionLists {
    pub fn list(&self) -> Option<&PopupList> {
        self.list.as_ref().filter(|l| l.is_open())
    }

    pub fn owner(&self) -> Option<NodeId> {
        self.owner
    }

    pub fn close(&mut self, tree: &mut NodeTree) {
        if let Some(l) = self.list.as_mut() {
            l.close(tree);
        }
        self.owner = None;
    }

    fn open(&mut self, f: &mut ListFrame, owner: NodeId) {
        let Some((items, current, at)) = f.tree.get_as::<OptionButton>(owner).and_then(|o| {
            (!o.options.is_empty() && !o.is_disabled()).then(|| (o.items(), o.selected, o.rect()))
        }) else {
            return;
        };
        let list = self
            .list
            .get_or_insert_with(|| PopupList::build(f.tree, f.root));
        let m = Measure::new(f.render, f.theme);
        let how = PopupOpen::under(owner, at, current);
        list.open(f.tree, &m, f.root, f.window, &items, how);
        self.owner = Some(owner);
    }

    /// Open or close the list for the buttons clicked, follow the
    /// pointer and the keys, and turn a pick into [`OptionPicked`].
    pub fn frame(&mut self, mut f: ListFrame) {
        if self.owner.is_some_and(|o| !shown(f.tree, o, f.root)) {
            self.close(f.tree);
        }
        let mut pick = None;
        if let Some(list) = self.list.as_ref().filter(|_| self.owner.is_some()) {
            f.signals.retain(|(id, _)| match list.picked(*id) {
                Some(i) => {
                    pick = Some(i);
                    false
                }
                None => true,
            });
        }
        for &id in f.asked {
            let again = self.owner == Some(id);
            self.close(f.tree);
            pick = None;
            if !again {
                self.open(&mut f, id);
            }
        }
        let (Some(owner), Some(list)) = (self.owner, self.list.as_mut()) else {
            return;
        };
        if pick.is_none() {
            let pos = f.input.mouse_pos;
            let pressed = f.input.mouse_left_pressed || f.input.mouse_right_pressed;
            if pressed && list.press_outside(f.tree, pos) {
                self.close(f.tree);
                return;
            }
            let asked = list.frame(f.tree, pos);
            if asked.close {
                self.close(f.tree);
                return;
            }
            pick = asked.pick;
        }
        let Some(index) = pick else { return };
        self.close(f.tree);
        let Some(o) = f.tree.get_as_mut::<OptionButton>(owner) else {
            return;
        };
        if o.selected == Some(index) || index >= o.options.len() {
            return;
        }
        o.set_selected(Some(index));
        let text = o.options[index].clone();
        f.signals.push((
            owner,
            Box::new(move |ctx, control| {
                ctx.emit(OptionPicked {
                    control,
                    index,
                    text,
                })
            }),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ember_scene::NodeName;

    #[test]
    fn it_shows_the_selected_choice_and_keeps_it_in_range() {
        let mut o = OptionButton::new(["Easy", "Medium", "Hard"], Some(1));
        assert_eq!(o.button().text, "Medium");
        assert_eq!(o.selected_text(), Some("Medium"));
        o.set_selected(Some(7));
        assert_eq!(o.selected(), None);
        assert_eq!(o.button().text, "");
        o.set_selected(Some(2));
        o.set_options(vec!["A".into(), "B".into()]);
        assert_eq!(o.selected(), None, "out of the new range");
        let items = OptionButton::new(["a", "b"], Some(0))
            .with_tips(["first"])
            .items();
        assert!(items[0].checked && !items[1].checked);
        assert_eq!(items[0].tooltip, "first");
        assert_eq!(items[1].tooltip, "");
    }

    #[test]
    fn it_asks_for_its_longest_choice_or_none_when_shrinking() {
        let render = ember_servers::MockRenderer::new();
        let theme = crate::Theme::dark();
        let m = Measure::new(&render, &theme);
        let wide = OptionButton::new(["a", "a much longer choice"], Some(0));
        let narrow = OptionButton::new(["a", "a much longer choice"], Some(0)).fitting();
        let shrinking = OptionButton::new(["a", "a much longer choice"], Some(1)).shrinking();
        let w = |o: &OptionButton| o.measure(Vec2::ZERO, &m).x;
        assert!(w(&wide) > w(&narrow), "the longest choice's room");
        assert!(w(&shrinking) < w(&narrow), "no room for the text");
        assert!(shrinking.button().ellipsis);
    }

    #[test]
    fn a_click_asks_for_the_list_not_a_button_click() {
        let mut o = OptionButton::new(["a", "b"], Some(0));
        o.set_rect(Rect::new(0.0, 0.0, 100.0, 28.0));
        o.base_mut().pressed = true;
        o.on_mouse_up(MouseButton::Left, Vec2::new(10.0, 10.0));
        assert!(o.base().popup_request);
        assert_eq!(o.base().queued_signals(), 0);
        let mut o = OptionButton::new(["a"], None).disabled();
        o.on_activate();
        assert!(!o.base().popup_request, "disabled");
    }

    #[test]
    fn its_properties_read_and_write_as_scene_values() {
        let mut o = OptionButton::default();
        let names = Variant::Array(vec![
            Variant::String("Low".into()),
            Variant::String("High".into()),
        ]);
        assert!(o.set_property("options", &names));
        assert!(o.set_property("selected", &Variant::Int(1)));
        assert_eq!(o.get_property("options"), Some(names));
        assert_eq!(o.get_property("selected"), Some(Variant::Int(1)));
        assert_eq!(o.button().text, "High");
        assert!(o.set_property("selected", &Variant::Int(-1)));
        assert_eq!(o.get_property("selected"), Some(Variant::Int(-1)));
        assert!(!o.set_property("options", &Variant::Int(3)));
        assert!(!o.set_property("options", &Variant::Array(vec![Variant::Int(3)])));
        for key in o.property_list() {
            assert!(o.get_property(key).is_some(), "{key}");
            assert!(!o.property_doc(key).is_empty(), "{key}");
        }
    }
}
