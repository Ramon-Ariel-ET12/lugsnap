# 0013 — Cohesive workspace, performance overhaul, and persistent editor daemon

## Status

Accepted. Supersedes the crate granularity of [ADR 0001](0001-layered-rust-workspace.md) while preserving its layer direction and purity rules. Amends [ADR 0004](0004-slint-desktop-ui.md) renderer/fullscreen details and [ADR 0008](0008-native-wayland-capture.md) transport details.

## Context

The initial workspace split the code into 12 library crates, including several small adapter crates (`process` 343 lines, `platform-wayland` 152, clipboard/launcher about 200 each). This added manifest and import overhead without independent consumers. Measurements also showed avoidable runtime and build costs:

- Editor document rendering copied the entire canvas and replayed all annotation/privacy effects on every drag pointer event; rotated annotations cloned the whole canvas; box blur was `O(radius × area)`.
- Capture encoded a full PNG and the editor immediately decoded it again; `lugsnap open` validated by decoding and then the editor decoded again.
- Save/copy, OCR input rendering, and OCR text copy blocked the Slint UI thread.
- Slint compiled both FemtoVG and software renderers; `imageproc` was used only for three text calls.
- Each capture spawned a fresh `lugsnap-desktop` process, paying ~100 ms of release startup even when warm; capture-to-window latency measured ~161 ms on the 1920×1080 Hyprland host.
- `lugsnap open`/CLI JSON stderr could be polluted by inherited desktop stderr; external tools had no timeout and could hang forever.

## Decision

### Workspace

Consolidate into four cohesive libraries and two binaries:

- `crates/core` — pure domain + application/ports. No Slint, process, filesystem, Wayland, or serialization dependencies.
- `crates/io` — config, image codecs/inputs, export paths, and shell-free process runner.
- `crates/platform` — native Wayland capture, Wayland session checks, clipboard, Tesseract OCR, editor launcher, and Unix-socket IPC protocol.
- `crates/editor` — isolated document/raster/viewport engine (depends only on core + image/font libraries).
- `apps/cli` — presentation only; no Slint/editor dependency.
- `apps/desktop` — Slint composition root, controller, and daemon.

Domain/application/editor boundaries remain enforced by module structure and dependency direction, not crate count.

### Capture transport and limits

- Capture returns P6 PPM for the edit path (fast fast-path encode/decode without PNG round-trip); export/clipboard convert to PNG once. Clipboard/export still accept both PNG and PPM.
- Encoded input bound raised from 64 MiB to 256 MiB to accommodate raw PPM up to the 40 MP / 16,384 px image limits; capture validates dimensions/pixel count and layout bounds before allocation, returning `CaptureError::InvalidOutput` instead of producing images the editor rejects.
- Export to explicit paths writes a unique temporary file, syncs it, and renames atomically; failures clean up the temporary file and preserve the destination. Default export keeps exclusive `create_new` collision-safe naming.

### Persistent editor daemon

- `lugsnap-desktop --daemon [--socket PATH] [--idle-timeout SECONDS]` keeps one hidden Slint window/controller warm.
- Per-user socket at `$XDG_RUNTIME_DIR/lugsnap/editor.sock` (override `LUGSNAP_EDITOR_SOCKET`), parent mode `0700`, socket mode `0600`, lock file for single-instance, stale socket/lock recovery, and normal-exit cleanup.
- Versioned length-prefixed binary protocol (`platform::ipc`) with bounded fields and 256 MiB payload cap; requests carry name, output path, fullscreen, initial tool, format, and image bytes. One active session at a time; concurrent requests receive a clear busy error.
- Listener thread reads/decodes images off the UI thread and wakes the Slint event loop. The CLI blocks per request until the session closes, preserving print-helper/CLI semantics. The launcher falls back to direct spawn if daemon startup/communication fails.
- Idle timeout defaults to 300 seconds; `LUGSNAP_NO_DAEMON=1` disables daemon usage.
- No extra peer-credential dependency is added: access control relies on the per-user `0700` runtime directory and `0600` socket (root can connect regardless). Custom socket locations inherit their parent directory's security.

### Rendering and UI responsiveness

- Remove `imageproc`; render text directly with `ab_glyph` preserving layout/kern/alignment behavior and add deterministic font tests.
- Replace naive blur with an exact O(area) separable sliding-window box blur; compare pixel-exact against a naive reference in tests.
- Remove full-canvas clones in rotated annotation/privacy compositing; rotated privacy works on its bounded AABB region.
- Add an `EditorDocument` render cache for live drags: cache the composed base excluding the dragged annotation, draw only the live annotation per move, invalidate on commit/cancel/undo/crop/style changes; test cached vs uncached pixels.
- Move save/copy encoding/writing/clipboard, OCR input rendering/encoding/recognition, and OCR text copy onto worker threads; window hides immediately for save/copy and restores with an error if the worker fails.
- Capture an `OcrRenderSnapshot` (source + crop + privacy annotations) for off-thread OCR rendering.
- Cache Tesseract installed languages once per process; validate missing languages without silently falling back.
- Fullscreen is requested 50 ms after `show()` and retried at ~110 ms/~170 ms. Measured threshold: ≤30 ms was ignored when the surface had not mapped; 50 ms alone was flaky in release runs, while the retry schedule reached `fullscreen=2` in 8/8 release trials at ~95–104 ms on the test host.
- Keep `ab_glyph`/`fontdb`; keep Slint accessibility. Desktop features select `renderer-femtovg` by default; software-only is an explicit opt-in feature build (`--no-default-features --features renderer-software`) rather than shipping both renderers.
- Release profile adds `lto = "thin"` and `strip = "symbols"` while leaving Cargo's default parallel `codegen-units` (serial `codegen-units = 1` reduced binary size further but cost ~12 s more clean-build time on the test host).
- Shell-free process calls support optional timeouts (OCR recognize 120 s, language listing 15 s, `wl-copy` 10 s, `xdg-user-dir` 5 s); timed-out children are killed/reaped. Launcher captures desktop stderr into errors so JSON mode stays clean.

## Consequences

- Fewer manifests/crates (6 packages vs 14), no duplicate adapter wrappers, and simpler internal imports; CLI remains free of Slint and editor code.
- Warm capture-to-window latency drops substantially; cold fallback and direct mode still work. A daemon holds one decoded image/document in memory while hidden until the next session or idle exit.
- Rendering costs during drags are bounded by the dragged annotation and canvas copies rather than all effects; blur and text dependencies are leaner.
- Saves/copies and OCR no longer freeze the UI; failure paths restore/report state instead of leaving a hidden stuck window.
- Slint software fallback is not included in the default/package binary; users without working EGL/OpenGL need the documented source-build feature. This is the compatibility trade-off for a smaller dependency graph and faster GPU-default rendering.
- Persistent daemon adds a per-user socket/thread/process lifecycle surface; covered by protocol, socket-permission/recovery, idle-exit, and live Wayland save/cancel tests.
