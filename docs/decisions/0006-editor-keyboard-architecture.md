# ADR 0006: Editor Keyboard Input and Action Architecture

- Status: Accepted (design contract; implementation pending)
- Date: 2026-12-17

## Context

lugsnap aims to be keyboard-first. If key handlers are scattered across individual Slint components, shortcuts become inconsistent, hard to make configurable, and conflict-prone. The initial viewer has no editor actions, so registering shortcuts now would create fake behavior. The project still needs a documented input architecture before editor features are designed.

## Decision

Design editor input as a central action/keymap system independent of UI components:

- **Action model**: semantic `ActionId`s with metadata, scope, and enabled predicate; shared by keys, future menus, and toolbars.
- **Key normalization**: map platform key events to canonical chords (modifiers + logical key).
- **Scopes**: ordered specificity `Modal → TextInput → Tool → EditorCanvas → Window → Application`; first matching binding wins.
- **Keymap**: defaults plus future user overrides; exact modifier matching; no duplicate chord within a scope; user conflicts are errors, not silent precedence; disabled actions consume nothing.
- **Dispatch**: one controller receives Slint key events, resolves the action, checks enabled state, and dispatches once to a handler that invokes application/editor logic.
- **Text input protection**: printable tool keys (`V`, `R`, `C`, `A`, `T`, `B`, `P`, `H`, `O`) insert text when a text field has focus; they do not switch tools. Explicit chords (`Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+S`, `Ctrl+Shift+S`, `Escape`) are routed through scope precedence.
- **Escape layering**: cancel topmost operation/modal first, then clear selection/tool, then consider closing.
- **Compositor shortcuts**: global Wayland compositor bindings remain outside lugsnap's control and are documented as external conflicts.

Proposed default shortcuts (documented in `docs/EDITOR_KEYBOARD.md`): Ctrl+Z undo, Ctrl+Shift+Z redo, Ctrl+S save, Ctrl+Shift+S save as, Escape cancel/close, V selection, R rectangle, C circle, A arrow, T text, B blur, P pixelate, H highlighter, O toggle OCR overlay.

## Consequences

Positive:

- Shortcuts can be tested with table-driven tests without UI.
- Future config support and conflict detection have a clear model.
- UI components stay declarative and do not hard-code key strings.
- No fake shortcuts are registered before actions exist.

Negative / trade-offs:

- Adds an abstraction layer that must be implemented with the first editor actions; until then this document is only a contract.
- Scope precedence and text-input handling require careful integration with Slint focus/key event delivery.
- User keymap configuration schema is deferred; current config rejects unknown sections.

## Related

- `docs/EDITOR_KEYBOARD.md`
- `docs/FEATURES.md` (P0/P2)
- `docs/ROADMAP.md` (M1)
- ADR 0001 (layered workspace)
