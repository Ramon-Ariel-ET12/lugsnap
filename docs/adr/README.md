# Architecture Decision Records

| ADR | Title | Status |
|---|---|---|
| [0001](0001-layered-rust-workspace.md) | Layered Rust workspace | Superseded for crate granularity by 0013; layer direction retained |
| [0002](0002-wayland-external-tools.md) | Wayland capture through grim/slurp and wl-copy | Superseded for capture by 0008; wl-copy remains |
| [0003](0003-ocr-abstraction-tesseract.md) | OCR abstraction and Tesseract 5 adapter | Accepted (amended) |
| [0004](0004-slint-desktop-ui.md) | Slint desktop editor UI | Accepted (amended; renderer/save/fullscreen details amended by 0013) |
| [0005](0005-cli-and-error-conventions.md) | CLI and error conventions | Accepted (amended) |
| [0006](0006-editor-keyboard-architecture.md) | Editor keyboard input and shortcut system | Accepted |
| [0007](0007-cli-ux-and-editor-workflow.md) | CLI UX, print helper, editor workflow | Accepted (amended) |
| [0008](0008-native-wayland-capture.md) | Native Wayland capture via wlr-capture | Accepted (transport/limits amended by 0013) |
| [0009](0009-editor-ux-popup-architecture.md) | Editor visual system, immediate crop, inline text, and popup state | Accepted (amended by 0010) |
| [0010](0010-ocr-interaction-files-polish.md) | OCR completion, reliable interactions, XDG file management, and UI polish | Accepted (amended; OCR interaction superseded by 0011) |
| [0011](0011-ocr-automatic-text-selection.md) | Automatic full-image OCR and read-only text selection | Accepted |
| [0012](0012-system-configuration-and-packaging.md) | System/user layered configuration, Arch packaging, and manual releases | Accepted |
| [0013](0013-cohesive-workspace-performance-and-editor-daemon.md) | Cohesive workspace, performance overhaul, and persistent editor daemon | Accepted |
