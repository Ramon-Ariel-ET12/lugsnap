# Editor Keyboard Architecture

**Status:** Design contract for a future milestone. **No editor shortcuts or actions are registered in the current desktop viewer.** The viewer shell has no annotation, save, OCR overlay, or tool switching behavior, so it intentionally does not bind keys for those actions. This document defines how the input system should be structured when those actions exist.

## Goals

- Central, configurable shortcut management independent of individual UI components.
- Single action vocabulary shared by menus, keybindings, and future toolbar buttons.
- Deterministic conflict resolution and discoverable errors.
- Keyboard-first operation: every editor action has a keyboard path.
- No fake bindings: register a shortcut only when its action is implemented and connected to real behavior.

## Proposed default shortcuts

These are planned defaults for the editor milestone. They are not active today.

| Shortcut | Action | Scope |
|---|---|---|
| `Ctrl+Z` | Undo | Editor |
| `Ctrl+Shift+Z` | Redo | Editor |
| `Ctrl+S` | Save | Window / Editor |
| `Ctrl+Shift+S` | Save as | Window / Editor |
| `Escape` | Cancel current operation / close topmost overlay | Context-dependent |
| `V` | Selection tool | Editor canvas |
| `R` | Rectangle annotation tool | Editor canvas |
| `C` | Circle annotation tool | Editor canvas |
| `A` | Arrow annotation tool | Editor canvas |
| `T` | Text annotation tool | Editor canvas |
| `B` | Blur tool | Editor canvas |
| `P` | Pixelate tool | Editor canvas |
| `H` | Highlighter tool | Editor canvas |
| `O` | Toggle OCR overlay | Editor canvas |

Notes:

- On macOS the modifier naming would differ, but lugsnap targets Linux/Wayland; `Ctrl` maps to the Control modifier and `Shift` to Shift.
- `C` is assigned to Circle as a tool key, not copy; copy remains a modifier chord (`Ctrl+C`) if introduced later. Tool letter keys only apply on the editor canvas.
- `Ctrl+Shift+Z` is the primary Redo binding; `Ctrl+Y` may be offered as a user-configurable alias later, but is not a default here.

## Architecture

### Layers

1. **Action model** (`ActionId`, command metadata) — a closed set of semantic actions such as `editor.undo`, `tool.rectangle`, `ocr.toggle_overlay`, `file.save`. Actions are defined independently of Slint components.
2. **Key normalization** — converts platform key events into a canonical `KeyChord` (modifiers + logical key), independent of widget internals and keyboard layout quirks where possible.
3. **Keymap** — maps `(scope, KeyChord)` to `ActionId`, with defaults and optional user overrides loaded from validation-aware configuration.
4. **Resolution/dispatch** — determines the active scope stack for the current focus/state, resolves the chord to an action, checks whether the action is currently enabled, and dispatches once to a registered handler.
5. **Handlers** — application/editor controllers execute the action (undo stack, tool selection, save use case). UI components render enabled/disabled/active state from the same action model instead of defining their own keys.

Slint key events (once implemented) should be forwarded to one controller object; components should not each call `key-pressed` handlers that hard-code key strings. That keeps the keymap testable without instantiating UI widgets.

### Scopes

Key resolution uses a stack of scopes from most specific to least specific:

1. `Modal` / active popover or dialog.
2. `TextInput` (an active text annotation editor or future inline field).
3. `Tool` (an in-progress drag/creation operation, if it captures keys).
4. `EditorCanvas` (tool selection and document actions).
5. `Window` (save, close, global window actions).
6. `Application` (future global actions).

The first scope containing a matching binding wins. Handlers can mark a key as handled so it does not fall through to lower scopes or the system.

## Precedence and conflict resolution

1. **Text input first for plain keys.** When a text annotation/text field has focus, printable keys (including `V`, `R`, `C`, `A`, `T`, `B`, `P`, `H`, `O`) insert text and must not switch tools. Modified command chords that are explicitly bound in `TextInput` may edit text or route to window actions (`Ctrl+S`, `Escape`).
2. **Modal context wins.** While a dialog/popover is open, its bindings shadow editor bindings. `Escape` closes the topmost modal/operation first. A second `Escape` clears selection or exits the current tool before considering closing the window.
3. **More specific scope wins over less specific scope.** For example, an `EditorCanvas` binding to `R` overrides a `Window` binding to `R`; `Ctrl+S` in `Window` still fires from the canvas because the canvas has no conflicting binding.
4. **Exact modifier matching.** `Ctrl+Z` and `Ctrl+Shift+Z` are distinct chords. Key matching normalizes modifier order and ignores caps-lock/num-lock state where the platform event provides it. No implicit prefix matching.
5. **No duplicate bindings within the same scope.** When merging defaults and user overrides, two actions bound to the same chord in the same scope is a configuration error reported with both action names and the chord; the later duplicate is not silently applied. The same chord may intentionally appear in different scopes (subject to scope precedence above).
6. **User overrides replace defaults per action/chord.** If a user rebinds an action, the action's default chord is removed from that scope unless explicitly retained; if a user assigns a chord already used by another action in the same scope, validation reports a conflict unless the other action is rebound first. Loading a conflicting keymap must fail with a clear error rather than pick arbitrarily.
7. **Disabled actions consume nothing.** If the resolved action is disabled (for example Undo with an empty stack), the key is ignored and not passed to another action with the same chord.
8. **System/compositor shortcuts remain external.** The Wayland compositor may intercept chords before the application receives them (for example global workspace shortcuts). lugsnap cannot override compositor bindings and should document this; the keymap only governs events delivered to the window.

## Configuration (planned)

Future configuration should live alongside existing settings, for example:

```toml
[editor.keys]
"editor.undo" = "Ctrl+Z"
"editor.redo" = "Ctrl+Shift+Z"
"tool.rectangle" = "R"
```

A future parser must parse chord strings into canonical `KeyChord` values, accept only known action IDs, support at most one binding per action per scope initially (or a documented list form later), and validate duplicates on load. Since the schema does not exist yet, the current `lugsnap-config` rejects an `[editor]` section as an unknown field.

## Implementation checklist for the editor milestone

- [ ] Define action IDs and metadata (label, default chord, scope, enabled predicate) in a UI-independent crate/application module.
- [ ] Implement chord parsing/normalization and a keymap with deterministic conflict validation; add table-driven unit tests (precedence, text-input suppression, duplicate detection, override behavior).
- [ ] Wire Slint key events from the window into one controller, not per-widget hard-coded handlers.
- [ ] Register only actions that have handlers; add shortcuts incrementally as tools ship.
- [ ] Expose action state to the UI (enabled/active tool) so menus/indicators stay consistent with keys.
- [ ] Document the final shortcut table and config schema once implemented, and update this status note.
- [ ] Add integration/UI tests for Escape layering, typing vs tool keys, and undo/redo chords.

## Current state reminder

The desktop viewer currently supports only image display and window controls from the compositor. No keybinding registry exists; this document is a design contract, not a description of working features.
