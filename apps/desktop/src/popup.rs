//! Centralized popup and context-menu state for the desktop editor.
//!
//! This module is pure Rust and deliberately does not import Slint types.
//! The controller owns one [`PopupState`], mirrors it into the UI, and routes
//! explicit input events into the methods below. Pointer movement, focus
//! changes, and state reads never mutate the open popup; only explicit calls
//! (toggle, outside pointer-down, Escape, item activation) close or replace it.

/// Margin, in logical pixels, kept between a popup and the window edges.
pub const MENU_MARGIN: f32 = 8.0;
/// Width of a menu or color popover in logical pixels.
pub const MENU_WIDTH: f32 = 208.0;
/// Height of one context menu row in logical pixels.
pub const CONTEXT_ITEM_HEIGHT: f32 = 32.0;
/// Vertical padding inside a context menu in logical pixels.
pub const MENU_PADDING: f32 = 6.0;

/// The currently open popup surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PopupKind {
    /// Shape-tool dropdown in the header toolbar.
    Shapes,
    /// "More actions" dropdown in the header toolbar.
    More,
    /// Text color palette opened from the bottom options toolbar.
    TextColor,
    /// Shape border/outline color palette opened from the bottom toolbar.
    BorderColor,
    /// Shape fill color palette opened from the bottom toolbar.
    FillColor,
    /// Canvas right-click context menu.
    ContextMenu,
}

impl PopupKind {
    /// Stable integer used to mirror the popup kind into Slint.
    ///
    /// `0` is reserved for "no popup open".
    pub const fn as_i32(self) -> i32 {
        match self {
            Self::Shapes => 1,
            Self::More => 2,
            Self::TextColor => 3,
            Self::BorderColor => 4,
            Self::FillColor => 5,
            Self::ContextMenu => 6,
        }
    }

    /// Parses the integer form produced by [`PopupKind::as_i32`].
    #[cfg(test)]
    pub const fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Shapes),
            2 => Some(Self::More),
            3 => Some(Self::TextColor),
            4 => Some(Self::BorderColor),
            5 => Some(Self::FillColor),
            6 => Some(Self::ContextMenu),
            _ => None,
        }
    }
}

/// What the canvas right-click landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextTarget {
    /// Empty canvas: no annotation was hit.
    None,
    /// A non-text annotation was hit.
    Annotation,
    /// A text annotation was hit.
    Text,
}

/// Stable action identities for context-menu items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextAction {
    /// Begin editing the targeted text annotation.
    EditText,
    /// Delete the targeted annotation.
    Delete,
    /// Clear the current selection.
    Deselect,
    /// Fit the image to the canvas.
    FitImage,
    /// Reset a crop that is not the full image.
    ResetCrop,
    /// Copy the rendered image.
    CopyImage,
    /// Save the image and exit.
    SaveAndExit,
}

impl ContextAction {
    /// Stable string id passed across the UI boundary.
    pub const fn as_id(self) -> &'static str {
        match self {
            Self::EditText => "edit-text",
            Self::Delete => "delete",
            Self::Deselect => "deselect",
            Self::FitImage => "fit-image",
            Self::ResetCrop => "reset-crop",
            Self::CopyImage => "copy-image",
            Self::SaveAndExit => "save-and-exit",
        }
    }

    /// Parses an action id produced by [`ContextAction::as_id`].
    #[cfg(test)]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "edit-text" => Some(Self::EditText),
            "delete" => Some(Self::Delete),
            "deselect" => Some(Self::Deselect),
            "fit-image" => Some(Self::FitImage),
            "reset-crop" => Some(Self::ResetCrop),
            "copy-image" => Some(Self::CopyImage),
            "save-and-exit" => Some(Self::SaveAndExit),
            _ => None,
        }
    }
}

/// One rendered context-menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    /// Typed action identity.
    pub action: ContextAction,
    /// Visible label.
    pub label: String,
    /// Whether the item can be activated.
    pub enabled: bool,
    /// Whether the action is destructive (styled as danger).
    pub destructive: bool,
}

impl ContextItem {
    /// Creates an enabled, non-destructive item.
    pub fn new(action: ContextAction, label: impl Into<String>) -> Self {
        Self {
            action,
            label: label.into(),
            enabled: true,
            destructive: false,
        }
    }

    /// Marks the item as destructive.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Sets whether the item can be activated.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Builds the canvas context menu for a right-click target.
///
/// `crop_active` must be `true` when the document is cropped to something
/// smaller than the full source; when false the "Reset crop" item is omitted.
/// `can_deselect` controls whether "Deselect" is enabled on an annotation
/// target.
pub fn build_context_menu(
    target: ContextTarget,
    crop_active: bool,
    can_deselect: bool,
) -> Vec<ContextItem> {
    match target {
        ContextTarget::Annotation => vec![
            ContextItem::new(ContextAction::Delete, "Delete").destructive(),
            ContextItem::new(ContextAction::Deselect, "Deselect").with_enabled(can_deselect),
        ],
        ContextTarget::Text => vec![
            ContextItem::new(ContextAction::EditText, "Edit text"),
            ContextItem::new(ContextAction::Delete, "Delete").destructive(),
            ContextItem::new(ContextAction::Deselect, "Deselect").with_enabled(can_deselect),
        ],
        ContextTarget::None => {
            let mut items = vec![ContextItem::new(ContextAction::FitImage, "Fit image")];
            if crop_active {
                items.push(ContextItem::new(ContextAction::ResetCrop, "Reset crop"));
            }
            items.push(ContextItem::new(ContextAction::CopyImage, "Copy image"));
            items.push(ContextItem::new(ContextAction::SaveAndExit, "Save & exit"));
            items
        }
    }
}

/// Preferred height of a context menu with `item_count` rows.
pub fn context_menu_height(item_count: usize) -> f32 {
    MENU_PADDING * 2.0 + CONTEXT_ITEM_HEIGHT * item_count.max(1) as f32
}

/// Clamps a desired popup top-left position inside the window.
pub fn place_menu(
    pointer_x: f32,
    pointer_y: f32,
    window_width: f32,
    window_height: f32,
    menu_width: f32,
    menu_height: f32,
) -> (f32, f32) {
    place_menu_with_margin(
        pointer_x,
        pointer_y,
        window_width,
        window_height,
        menu_width,
        menu_height,
        MENU_MARGIN,
    )
}

/// Clamps a desired popup top-left position inside the window with a custom
/// margin.
///
/// Invalid or negative dimensions are sanitized to zero (except a negative or
/// non-finite margin, which falls back to [`MENU_MARGIN`]). NaN pointer
/// coordinates fall back to the margin; infinite coordinates clamp to the
/// valid range.
pub fn place_menu_with_margin(
    pointer_x: f32,
    pointer_y: f32,
    window_width: f32,
    window_height: f32,
    menu_width: f32,
    menu_height: f32,
    margin: f32,
) -> (f32, f32) {
    let margin = sanitize_dimension(margin, MENU_MARGIN);
    let window_width = sanitize_dimension(window_width, 0.0);
    let window_height = sanitize_dimension(window_height, 0.0);
    let menu_width = sanitize_dimension(menu_width, 0.0);
    let menu_height = sanitize_dimension(menu_height, 0.0);
    (
        clamp_axis(pointer_x, window_width, menu_width, margin),
        clamp_axis(pointer_y, window_height, menu_height, margin),
    )
}

fn sanitize_dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        fallback
    }
}

fn clamp_axis(desired: f32, window: f32, size: f32, margin: f32) -> f32 {
    let max = (window - size - margin).max(margin);
    if desired.is_nan() {
        margin
    } else {
        desired.clamp(margin, max)
    }
}

/// Single source of truth for which popup is open and its keyboard focus.
#[derive(Debug, Clone, PartialEq)]
pub struct PopupState {
    open: Option<PopupKind>,
    items: Vec<ContextItem>,
    focus: Option<usize>,
    origin: (f32, f32),
}

impl Default for PopupState {
    fn default() -> Self {
        Self::new()
    }
}

impl PopupState {
    /// Creates closed popup state.
    pub const fn new() -> Self {
        Self {
            open: None,
            items: Vec::new(),
            focus: None,
            origin: (0.0, 0.0),
        }
    }

    /// Kind of the currently open popup, if any.
    pub fn open_kind(&self) -> Option<PopupKind> {
        self.open
    }

    /// Whether any popup is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether a specific popup kind is open.
    #[cfg(test)]
    pub fn is_kind_open(&self, kind: PopupKind) -> bool {
        self.open == Some(kind)
    }

    /// Requested popup origin in window coordinates, set by placement.
    pub fn origin(&self) -> (f32, f32) {
        self.origin
    }

    /// Sets the rendered popup origin in window coordinates.
    pub fn set_origin(&mut self, x: f32, y: f32) {
        self.origin = (x, y);
    }

    /// Opens a popup, closing any other popup.
    ///
    /// Clears context items; use [`PopupState::open_context_menu`] for a
    /// populated context menu.
    pub fn open(&mut self, kind: PopupKind) {
        self.open = Some(kind);
        self.items.clear();
        self.focus = None;
    }

    /// Toggle-trigger behavior: closes if the same popup is open, otherwise
    /// opens it and closes any other popup.
    pub fn toggle(&mut self, kind: PopupKind) {
        if self.open == Some(kind) {
            self.close();
        } else {
            self.open(kind);
        }
    }

    /// Closes any open popup and clears context items/focus.
    ///
    /// Returns whether a popup was open.
    pub fn close(&mut self) -> bool {
        let was_open = self.open.take().is_some();
        self.items.clear();
        self.focus = None;
        was_open
    }

    /// Opens the canvas context menu for `target`, replacing any open popup.
    pub fn open_context_menu(
        &mut self,
        target: ContextTarget,
        crop_active: bool,
        can_deselect: bool,
    ) {
        let items = build_context_menu(target, crop_active, can_deselect);
        self.open_context_menu_with_items(items);
    }

    /// Opens a context menu from an explicit item list, replacing any popup.
    pub fn open_context_menu_with_items(&mut self, items: Vec<ContextItem>) {
        self.open = Some(PopupKind::ContextMenu);
        self.items = items;
        self.focus = None;
    }

    /// Explicit pointer-down outside any popup: closes it.
    ///
    /// Call only for a real pointer-down outside; never for hover/move/up.
    /// Returns whether a popup was open.
    pub fn handle_outside_click(&mut self) -> bool {
        self.close()
    }

    /// Escape key: closes any open popup.
    ///
    /// Returns whether a popup was open so the controller can consume the key.
    pub fn handle_escape(&mut self) -> bool {
        self.close()
    }

    /// Items of the open context menu (empty when closed or for Shapes/More).
    pub fn items(&self) -> &[ContextItem] {
        &self.items
    }

    /// Index of the focused context-menu item, if any.
    pub fn focus_index(&self) -> Option<usize> {
        self.focus
    }

    /// Pointer hover over an item: focuses an enabled item without closing.
    ///
    /// Returns whether the hover changed/held a valid enabled focus.
    pub fn hover_item(&mut self, index: usize) -> bool {
        if self.open != Some(PopupKind::ContextMenu) {
            return false;
        }
        match self.items.get(index) {
            Some(item) if item.enabled => {
                self.focus = Some(index);
                true
            }
            _ => false,
        }
    }

    /// Moves focus to the next enabled item, wrapping around.
    pub fn move_next(&mut self) -> Option<usize> {
        if self.open != Some(PopupKind::ContextMenu) {
            return None;
        }
        let len = self.items.len();
        if len == 0 {
            self.focus = None;
            return None;
        }
        let start = match self.focus {
            Some(index) if index < len => (index + 1) % len,
            _ => 0,
        };
        for offset in 0..len {
            let index = (start + offset) % len;
            if self.items[index].enabled {
                self.focus = Some(index);
                return Some(index);
            }
        }
        self.focus = None;
        None
    }

    /// Moves focus to the previous enabled item, wrapping around.
    pub fn move_previous(&mut self) -> Option<usize> {
        if self.open != Some(PopupKind::ContextMenu) {
            return None;
        }
        let len = self.items.len();
        if len == 0 {
            self.focus = None;
            return None;
        }
        let start = match self.focus {
            Some(index) if index < len => (index + len - 1) % len,
            _ => len - 1,
        };
        for offset in 0..len {
            let index = (start + len - offset) % len;
            if self.items[index].enabled {
                self.focus = Some(index);
                return Some(index);
            }
        }
        self.focus = None;
        None
    }

    /// Activates the focused item, closing the menu and returning its action.
    pub fn activate_focused(&mut self) -> Option<ContextAction> {
        if self.open != Some(PopupKind::ContextMenu) {
            return None;
        }
        let index = self.focus?;
        let item = self.items.get(index)?;
        if !item.enabled {
            return None;
        }
        let action = item.action;
        self.close();
        Some(action)
    }

    /// Activates a clicked item, closing the menu and returning its action.
    ///
    /// Returns `None` when closed, out of bounds, or the item is disabled;
    /// a disabled click leaves the menu open.
    pub fn click_item(&mut self, index: usize) -> Option<ContextAction> {
        if self.open != Some(PopupKind::ContextMenu) {
            return None;
        }
        let item = self.items.get(index)?;
        if !item.enabled {
            return None;
        }
        let action = item.action;
        self.close();
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[ContextItem]) -> Vec<&str> {
        items.iter().map(|item| item.label.as_str()).collect()
    }

    fn test_item(action: ContextAction, label: &str, enabled: bool) -> ContextItem {
        ContextItem::new(action, label).with_enabled(enabled)
    }

    #[test]
    fn pointer_hover_and_focus_changes_do_not_close_the_popup() {
        let mut state = PopupState::new();
        state.toggle(PopupKind::Shapes);
        assert!(state.is_open());
        assert_eq!(state.open_kind(), Some(PopupKind::Shapes));
        assert!(state.items().is_empty());

        state.open_context_menu(ContextTarget::Text, false, true);
        assert!(state.hover_item(1));
        assert_eq!(state.focus_index(), Some(1));
        assert_eq!(state.move_next(), Some(2));
        assert_eq!(state.move_previous(), Some(1));
        assert!(state.is_kind_open(PopupKind::ContextMenu));
    }

    #[test]
    fn toggle_trigger_opens_and_closes() {
        let mut state = PopupState::new();
        state.toggle(PopupKind::Shapes);
        assert!(state.is_kind_open(PopupKind::Shapes));
        state.toggle(PopupKind::Shapes);
        assert!(!state.is_open());
        state.toggle(PopupKind::More);
        state.toggle(PopupKind::Shapes);
        assert_eq!(state.open_kind(), Some(PopupKind::Shapes));
    }

    #[test]
    fn only_one_popup_can_be_open() {
        let mut state = PopupState::new();
        state.open(PopupKind::Shapes);
        state.open(PopupKind::More);
        assert!(!state.is_kind_open(PopupKind::Shapes));
        assert!(state.is_kind_open(PopupKind::More));
        state.open_context_menu(ContextTarget::None, false, false);
        assert_eq!(state.open_kind(), Some(PopupKind::ContextMenu));
        assert!(!state.is_kind_open(PopupKind::More));
        state.toggle(PopupKind::Shapes);
        assert!(state.is_kind_open(PopupKind::Shapes));
        assert!(state.items().is_empty());
        assert_eq!(state.focus_index(), None);
        state.open(PopupKind::TextColor);
        assert!(matches!(
            state.open_kind(),
            Some(PopupKind::TextColor | PopupKind::BorderColor | PopupKind::FillColor)
        ));
        state.open(PopupKind::BorderColor);
        assert!(state.is_kind_open(PopupKind::BorderColor));
        state.open(PopupKind::FillColor);
        assert!(state.is_kind_open(PopupKind::FillColor));
    }

    #[test]
    fn outside_click_closes_open_popups() {
        let mut state = PopupState::new();
        assert!(!state.handle_outside_click());
        state.open(PopupKind::More);
        assert!(state.handle_outside_click());
        assert_eq!(state.open_kind(), None);
        state.open_context_menu(ContextTarget::Annotation, false, true);
        assert!(state.handle_outside_click());
        assert!(state.items().is_empty());
    }

    #[test]
    fn escape_closes_open_popups() {
        let mut state = PopupState::new();
        assert!(!state.handle_escape());
        state.open(PopupKind::Shapes);
        assert!(state.handle_escape());
        assert!(!state.is_open());
    }

    #[test]
    fn context_menu_for_text_target() {
        let items = build_context_menu(ContextTarget::Text, false, true);
        assert_eq!(labels(&items), vec!["Edit text", "Delete", "Deselect"]);
        assert!(items.iter().all(|item| item.enabled));
        assert_eq!(items[0].action, ContextAction::EditText);
        assert!(!items[0].destructive);
        assert_eq!(items[1].action, ContextAction::Delete);
        assert!(items[1].destructive);
        assert_eq!(items[2].action, ContextAction::Deselect);
        assert!(!items[2].destructive);
    }

    #[test]
    fn context_menu_for_annotation_target() {
        let items = build_context_menu(ContextTarget::Annotation, true, false);
        assert_eq!(labels(&items), vec!["Delete", "Deselect"]);
        assert!(items[0].enabled);
        assert!(items[0].destructive);
        assert_eq!(items[0].action, ContextAction::Delete);
        assert_eq!(items[1].action, ContextAction::Deselect);
        assert!(!items[1].enabled);
    }

    #[test]
    fn context_menu_for_empty_canvas_without_crop() {
        let items = build_context_menu(ContextTarget::None, false, true);
        assert_eq!(
            labels(&items),
            vec!["Fit image", "Copy image", "Save & exit"]
        );
        assert!(items.iter().all(|item| item.enabled && !item.destructive));
        assert_eq!(items[0].action, ContextAction::FitImage);
        assert_eq!(items[1].action, ContextAction::CopyImage);
        assert_eq!(items[2].action, ContextAction::SaveAndExit);
    }

    #[test]
    fn context_menu_for_empty_canvas_with_crop() {
        let items = build_context_menu(ContextTarget::None, true, false);
        assert_eq!(
            labels(&items),
            vec!["Fit image", "Reset crop", "Copy image", "Save & exit"]
        );
        assert_eq!(items[1].action, ContextAction::ResetCrop);
    }

    #[test]
    fn action_ids_round_trip() {
        let all = [
            ContextAction::EditText,
            ContextAction::Delete,
            ContextAction::Deselect,
            ContextAction::FitImage,
            ContextAction::ResetCrop,
            ContextAction::CopyImage,
            ContextAction::SaveAndExit,
        ];
        for action in all {
            assert_eq!(ContextAction::from_id(action.as_id()), Some(action));
        }
        assert_eq!(ContextAction::from_id("unknown"), None);
        for kind in [
            PopupKind::Shapes,
            PopupKind::More,
            PopupKind::TextColor,
            PopupKind::BorderColor,
            PopupKind::FillColor,
            PopupKind::ContextMenu,
        ] {
            assert_eq!(PopupKind::from_i32(kind.as_i32()), Some(kind));
        }
        assert_eq!(PopupKind::from_i32(0), None);
        assert_eq!(PopupKind::from_i32(99), None);
    }

    #[test]
    fn keyboard_navigation_wraps_and_skips_disabled() {
        let mut state = PopupState::new();
        state.open_context_menu_with_items(vec![
            test_item(ContextAction::EditText, "A", true),
            test_item(ContextAction::Delete, "B", false),
            test_item(ContextAction::Deselect, "C", true),
            test_item(ContextAction::FitImage, "D", false),
        ]);
        assert_eq!(state.focus_index(), None);
        assert_eq!(state.move_next(), Some(0));
        assert_eq!(state.focus_index(), Some(0));
        assert_eq!(state.move_next(), Some(2));
        assert_eq!(state.move_next(), Some(0));
        assert_eq!(state.move_previous(), Some(2));
        assert_eq!(state.move_previous(), Some(0));
        assert!(state.is_kind_open(PopupKind::ContextMenu));
    }

    #[test]
    fn keyboard_navigation_handles_all_disabled() {
        let mut state = PopupState::new();
        state.open_context_menu_with_items(vec![
            test_item(ContextAction::Delete, "A", false),
            test_item(ContextAction::Deselect, "B", false),
        ]);
        assert_eq!(state.move_next(), None);
        assert_eq!(state.move_previous(), None);
        assert_eq!(state.focus_index(), None);
    }

    #[test]
    fn hover_ignores_disabled_items_and_keeps_menu_open() {
        let mut state = PopupState::new();
        state.open_context_menu(ContextTarget::Annotation, false, false);
        assert!(!state.hover_item(1));
        assert_eq!(state.focus_index(), None);
        assert!(state.hover_item(0));
        assert_eq!(state.focus_index(), Some(0));
        assert!(!state.hover_item(99));
        assert!(state.is_kind_open(PopupKind::ContextMenu));
    }

    #[test]
    fn activate_focused_returns_action_and_closes() {
        let mut state = PopupState::new();
        state.open_context_menu(ContextTarget::Text, false, true);
        assert_eq!(state.activate_focused(), None);
        assert!(state.is_open());
        assert_eq!(state.move_next(), Some(0));
        assert_eq!(state.activate_focused(), Some(ContextAction::EditText));
        assert!(!state.is_open());
    }

    #[test]
    fn click_item_returns_action_and_closes_only_for_enabled_items() {
        let mut state = PopupState::new();
        state.open_context_menu(ContextTarget::Annotation, false, false);
        assert_eq!(state.click_item(99), None);
        assert_eq!(state.click_item(1), None);
        assert!(state.is_open());
        assert_eq!(state.click_item(0), Some(ContextAction::Delete));
        assert!(!state.is_open());
    }

    #[test]
    fn place_menu_keeps_popup_inside_window_on_all_boundaries() {
        assert_eq!(
            place_menu(100.0, 120.0, 1000.0, 800.0, 200.0, 300.0),
            (100.0, 120.0)
        );
        assert_eq!(
            place_menu(950.0, 120.0, 1000.0, 800.0, 200.0, 300.0),
            (792.0, 120.0)
        );
        assert_eq!(
            place_menu(100.0, 750.0, 1000.0, 800.0, 200.0, 300.0),
            (100.0, 492.0)
        );
        assert_eq!(
            place_menu(950.0, 750.0, 1000.0, 800.0, 200.0, 300.0),
            (792.0, 492.0)
        );
    }

    #[test]
    fn place_menu_never_returns_negative_coordinates() {
        assert_eq!(
            place_menu(-50.0, -10.0, 1000.0, 800.0, 200.0, 300.0),
            (8.0, 8.0)
        );
        assert_eq!(place_menu(100.0, 100.0, 0.0, 0.0, 200.0, 300.0), (8.0, 8.0));
        assert_eq!(
            place_menu(100.0, 100.0, -10.0, -20.0, 200.0, 300.0),
            (8.0, 8.0)
        );
    }

    #[test]
    fn place_menu_clamps_to_margin_when_window_is_smaller_than_menu() {
        assert_eq!(
            place_menu(100.0, 100.0, 150.0, 100.0, 200.0, 300.0),
            (8.0, 8.0)
        );
        assert_eq!(
            place_menu(100.0, 100.0, 216.0, 316.0, 200.0, 300.0),
            (8.0, 8.0)
        );
    }

    #[test]
    fn place_menu_supports_custom_margins_and_non_finite_input() {
        assert_eq!(
            place_menu_with_margin(950.0, 750.0, 1000.0, 800.0, 200.0, 300.0, 20.0),
            (780.0, 480.0)
        );
        assert_eq!(
            place_menu_with_margin(100.0, 100.0, 150.0, 100.0, 200.0, 300.0, 20.0),
            (20.0, 20.0)
        );
        assert_eq!(
            place_menu_with_margin(-50.0, -50.0, 1000.0, 800.0, 200.0, 300.0, -5.0),
            (8.0, 8.0)
        );
        assert_eq!(
            place_menu(f32::NAN, f32::INFINITY, 1000.0, 800.0, 200.0, 300.0),
            (8.0, 492.0)
        );
    }

    #[test]
    fn context_menu_placement_is_clamped_at_right_and_bottom_edges() {
        let height = context_menu_height(4);
        let (x, y) = place_menu(1270.0, 790.0, 1280.0, 800.0, MENU_WIDTH, height);
        assert_eq!(x, 1280.0 - MENU_WIDTH - 8.0);
        assert_eq!(y, 800.0 - height - 8.0);
        assert_eq!(context_menu_height(0), context_menu_height(1));
    }
}
