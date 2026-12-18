# Manual Wayland verification

Use a real Wayland session with Tesseract + language data and `wl-clipboard` installed.

## Capture and window

1. `cargo build --release --workspace --locked`.
2. Run `lugsnap info --json`: verify session, protocol/output list, `tesseract`, `wl-copy`; `grim`/`slurp` absent.
3. Run `./scripts/print.sh` (or `--windowed` for development): capture must finish before the editor appears; editor must not capture itself.
4. Verify fullscreen behavior: app ID is `io.github.ramon-ariel-et12.lugsnap`. Real compositor fullscreen requires the compositor's fullscreen allowlist (for the author's Hyprland config, `APP_WHITELIST` in `arch-setup` `hypr/modules/fullscreen.lua`); without it the compositor may downgrade the request. Verify with `hyprctl clients` (`fullscreen: 2`) and a clean 1920×1080 capture.

## OCR read-only text selection

Use an image containing multiple paragraphs and punctuation.

1. Click the OCR toolbar button or press `O` **without drawing a region**. Loading feedback appears; the entire image is recognized automatically.
2. Confirm no word outline boxes, resize handles, or annotation border appear; OCR text is read-only.
3. Click between words: caret/selection clears appropriately. Drag across part of a sentence: native-looking selection highlight spans selected characters/words in reading order; status shows selected character count.
4. Drag from one line across to a later line/paragraph; Copy/Copy All and verify spaces/newlines/blank line/punctuation via `wl-paste` or paste into an external text editor.
5. Double-click a word: exactly that word is highlighted/copied. Triple-click a line: that line is highlighted/copied.
6. Press `Ctrl+A`: all recognized text is selected. Press `Ctrl+C`: clipboard contains OCR text, and the editor does **not** exit/copy the image. With no selection, Ctrl+C shows a status message without exiting.
7. Click elsewhere: selection clears (or caret moves); dragging never creates/moves/resizes an annotation.
8. Zoom in/out with wheel (cursor-anchored) and pan with middle drag and Fit; selection/caret highlight remains aligned with text. Repeat drag and double-click at zoomed scales.
9. Press Escape once with a selection: selection clears, recognized text remains. Press Escape again: exits OCR mode to Select (`OCR cancelled`). Escape during optional region drag cancels drag without running OCR; Escape during processing discards result when it returns.
10. Optional region OCR: click bottom `Select region`, drag a region; mask matches crop-style visual language (dim outside, clear inside), OCR runs only on that region, original image/crop unchanged. Top OCR button scans full image again.
11. Missing language test: configure an uninstalled language; error banner shows missing languages, available languages, install hints; Retry/Dismiss work.

## Editor checks

- Crop: immediate non-destructive crop on release; dim mask, border, handles, presets, Reset, tool switching, undo; Escape cancels unfinished drag or released crop change while still in Crop.
- Select: move/resize/rotate live pixel previews; one undo per gesture; Escape restores.
- Shapes: dropdown lists Rectangle, Ellipse, Arrow, Line, Freehand; bottom Fill checkbox/Fill color only when fillable/enabled; style changes preserve default fill.
- Text: inline click/type/outside commit/Escape cancel; bottom style controls live.
- Save/Copy: default `<XDG Pictures>/Screenshoots` exact spelling, chronological configured filenames, collision `-001`, explicit `-o` override.
- Shortcuts: verify physical `Ctrl+C`/`Ctrl+A` (virtual keyboard injection does not propagate Ctrl), tool keys, zoom keys, Fit, Save.

## Known environment limitations

- Virtual keyboard tools (`wtype`, compositor send_shortcut) do not propagate Ctrl modifiers into the Slint client; physical keyboard check is required for Ctrl-modified shortcuts. Unit tests cover shortcut resolution and OCR Ctrl+A/C priority.
- Headless CI has no live compositor, Tesseract, or `wl-copy`; those checks are manual/gated.
- Host desktop shell panels can overlay non-fullscreen 1920×1080 screenshots; use 1280×800/windowed or clean fullscreen captures for evidence.
- Physical multi-monitor capture remains mocked-test only unless hardware is available.
