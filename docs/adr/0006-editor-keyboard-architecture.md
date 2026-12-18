# ADR 0006: Editor Keyboard Input and Shortcut System

- Status: Accepted (implemented configurable shortcut map)
- Date: 2026-12-18

## Context

lugsnap is keyboard-first. Scattering key handlers across Slint components makes shortcuts inconsistent, hard to configure, and conflict-prone. Every user-adjustable binding must come from TOML; text entry must not trigger shortcuts; unimplemented tools must not have fake bindings.

## Decision

- **Single domain model:** `lugsnap_domain::shortcuts` defines:
  - `ShortcutAction` (20 actions: Select, Crop, DetectText, Text, Rectangle, Ellipse, Arrow, Line, Freehand, Blur, Pixelate, Undo, Redo, Save, Copy, Delete, Escape, ZoomIn, ZoomOut, Fit) with stable config keys and default chords.
  - `KeyChord` parser/normalizer (`Ctrl`/`Shift`/`Alt`, single keys, named keys, `+` symbol special case) and `matches_event` exact modifier matching (Shift ignored for symbol keys; C0 control codes from Ctrl+letter normalized).
  - `ShortcutMap::from_bindings` validates every chord and rejects duplicate assignments with both action names; `resolve` maps key events to actions; `chord_for` supplies labels.
- **Configuration:** `[editor.shortcuts]` has all 20 fields; `Config::validate` parses/validates map; `config.example.toml` validated by test. Missing/extra keys rejected by strict config schema.
- **Dispatch:** one Slint `FocusScope` forwards key events through `on_key_event` to `EditorController::handle_key`; controller resolves via config `ShortcutMap` and executes actions. Toolbar tooltips, Shapes menu labels, and More hints are set from `chord_for` so remapped keys are shown accurately.
- **Text-input focus awareness (amended by ADR 0009/0010):** the inline multiline text editor (`inline-editing`) and the More output-path field (`text-field-focused`) capture printable keys, Enter/newline, paste and editing shortcuts; the global key scope intercepts Escape to cancel/close and otherwise rejects. Inline editing ignores global tool shortcuts (typing `b` enters text, not Blur). Focus returns to the canvas key scope after inline editing ends or a popup closes.
- **Popup/menu keys:** when a popup is open, Slint routes Escape to dismiss, Up/Down to move context focus, and Enter to activate; outside pointer-down closes. No pointer-move handler closes popups.
- **Escape layering (amended by ADR 0010):** cancel unsaved modal → close popup/context menu → cancel/revert inline text edit → cancel active pointer gesture/pan/OCR marquee and restore prior committed state (never commit/apply; a release after cancel is a no-op; established crop preserved) → clear OCR selection → clear annotation selection → reset tool to Select (fit) → close/prompt per dirty state and `confirm_before_discarding`. Escape is handled before shortcut resolution so modified Escape also cancels.
- **Enter:** confirms unsaved dialog, activates focused context-menu item; crop commits on pointer release (no Enter-to-apply); older `EnterAction`/`EscapeAction` config remains removed.
- **No fake shortcuts:** only implemented actions/tools bound; OCR action O triggers real worker; no save-as/highlighter/etc.

## Consequences

Positive:

- Configurable, conflict-validated shortcuts with dynamic UI labels and testable parsing/matching without Slint.
- Text editing is protected; tool/menu/toolbar/pointer actions share one controller/action flow.
- Unsupported old Enter/Escape action config no longer misleads.

Negative / trade-offs:

- Named function keys (F1–F12) are not parsed by `KeyChord` yet; supported keys are single characters plus named Delete/Backspace/Escape/Enter/Tab/Space/arrows/Plus/Minus.
- Slint key event modifier delivery for synthetic virtual keyboards could not be live-verified (wtype did not propagate Ctrl); physical Ctrl shortcuts remain a manual checklist item. Configured plain-key Save, inline text/typing suppression, Escape cancel paths, and popup keyboard navigation (Down/Enter) were live-verified with wtype/virtual pointer. Wheel zoom direction/anchor was live-verified with synthetic pointer axis events.
