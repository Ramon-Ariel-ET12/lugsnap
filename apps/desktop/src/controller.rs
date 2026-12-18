//! Bridges Slint input/state with the editor document, OCR worker, popups,
//! inline text editing, and output services.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use lugsnap_core::application::{EditorOpenOptions, EditorOutputService, OcrService};
use lugsnap_core::domain::{
    EditorTool, EncodedImage, ImageFormat, OcrOptions, RasterImage, Rect, ShortcutAction,
    TextAlign, ThemePreference,
};
use lugsnap_editor::{
    Bounds, EditorDocument, Point, PreviewShape, ViewportState, scroll_zoom_factor,
};
use lugsnap_io::export::{ExportOptions, FileExporter};
use lugsnap_platform::clipboard::WlCopyClipboard;
use lugsnap_platform::ocr::TesseractEngine;
use slint::{
    CloseRequestResponse, Color, ComponentHandle, Image as SlintImage, ModelRc, SharedPixelBuffer,
    VecModel,
};

use crate::ocr_cache::OcrCache;
use crate::ocr_payload::{decode_document, encode_document};
use crate::ocr_region::{
    OcrPhase, OcrRegionDrag, OcrTarget, canvas_to_region_point, crop_raster_region,
    should_accept_ocr_result,
};
use crate::ocr_selection::{OcrOrigin, OcrSelection, OcrTextLayout};
use crate::popup::{
    ContextAction, ContextTarget, MENU_WIDTH, PopupKind, PopupState, context_menu_height,
    place_menu,
};
use crate::preview::{
    CanvasMapping, crop_mask_path, handles_path, oriented_handles_path, oriented_rectangle_path,
    preview_path, rectangle_path, rotation_handle_path, selection_stem_path,
};
use crate::settings::DesktopSettings;
use crate::text_editing::{
    CanvasProjection, TextCommit, TextEditOutcome, TextEditTarget, TextEditingState,
    inline_text_overlay,
};
use crate::{AppWindow, DesktopError, PopupMenuItem, Theme};

const APP_TITLE: &str = "lugsnap";
/// Stable Wayland/X11 application ID used by window rules and fullscreen policy.
const APP_ID: &str = "io.github.ramon-ariel-et12.lugsnap";
const BOTTOM_CHROME_HEIGHT: f32 = 72.0;

const COLOR_PRESETS: [[u8; 4]; 7] = [
    [255, 59, 48, 255],
    [255, 149, 0, 255],
    [255, 204, 0, 255],
    [52, 199, 89, 255],
    [10, 132, 255, 255],
    [255, 255, 255, 255],
    [0, 0, 0, 255],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextCommitPolicy {
    OutsideClick,
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ContextMenuRequest {
    x: f32,
    y: f32,
    abs_x: f32,
    abs_y: f32,
    window_width: f32,
    window_height: f32,
}

/// Transient OCR text drag-selection gesture state (insertion boundaries).
#[derive(Debug, Clone)]
struct OcrDrag {
    anchor: usize,
    current: usize,
    start_canvas: (f32, f32),
    moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyShortcutAction {
    CopyImageAndExit,
    CopyOcrText,
    NoOcrTextSelected,
    OcrProcessing,
    OcrSelectingRegion,
    OcrError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OcrEditorShortcut {
    SelectAll,
    Copy,
}

fn ocr_editor_shortcut(
    key: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> Option<OcrEditorShortcut> {
    if !control || alt || shift {
        return None;
    }
    if key.eq_ignore_ascii_case("a") {
        Some(OcrEditorShortcut::SelectAll)
    } else if key.eq_ignore_ascii_case("c") {
        Some(OcrEditorShortcut::Copy)
    } else {
        None
    }
}

fn copy_shortcut_action(phase: OcrPhase, has_ocr_text: bool) -> CopyShortcutAction {
    match phase {
        OcrPhase::Idle => CopyShortcutAction::CopyImageAndExit,
        OcrPhase::Processing => CopyShortcutAction::OcrProcessing,
        OcrPhase::SelectingRegion => CopyShortcutAction::OcrSelectingRegion,
        OcrPhase::Error => CopyShortcutAction::OcrError,
        OcrPhase::Ready | OcrPhase::SelectingText if has_ocr_text => {
            CopyShortcutAction::CopyOcrText
        }
        OcrPhase::Ready | OcrPhase::SelectingText => CopyShortcutAction::NoOcrTextSelected,
    }
}

/// Why an editor session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionOutcome {
    /// Closed, cancelled, or discarded without saving.
    Closed,
    /// Image was saved to disk.
    Saved,
    /// Image was copied to the clipboard.
    Copied,
}

/// Resolved editor presentation state and event handlers.
pub struct EditorController {
    document: EditorDocument,
    name: String,
    settings: DesktopSettings,
    viewport: ViewportState,
    canvas_width: f32,
    canvas_height: f32,
    pan_last: Option<(f32, f32)>,
    ocr_phase: OcrPhase,
    ocr_layout: Option<OcrTextLayout>,
    ocr_cache: OcrCache,
    ocr_selection: Option<OcrSelection>,
    ocr_drag: Option<OcrDrag>,
    ocr_error: Option<String>,
    ocr_target: Option<OcrTarget>,
    ocr_region_drag: Option<OcrRegionDrag>,
    ocr_operation: u64,
    ocr_pending_revision: Option<u64>,
    ocr_result_revision: Option<u64>,
    last_ocr_click: Option<(std::time::Instant, (f32, f32), u8)>,
    popup: PopupState,
    text_editing: Option<TextEditingState>,
    text_focus_tick: u32,
    crop_session_baseline: Option<Bounds>,
    fullscreen: bool,
    output_busy: bool,
    session_end: Option<Box<dyn FnOnce(SessionOutcome)>>,
}

impl EditorController {
    pub(crate) fn new(
        raster: RasterImage,
        name: String,
        options: &EditorOpenOptions,
        settings: DesktopSettings,
    ) -> Self {
        let mut document = EditorDocument::new(raster);
        document.set_tool(options.initial_tool);
        let crop_session_baseline =
            (options.initial_tool == EditorTool::Crop).then(|| document.crop_bounds());
        let viewport = ViewportState::new(settings.fit_image_on_open);
        Self {
            document,
            name,
            settings,
            viewport,
            canvas_width: 0.0,
            canvas_height: 0.0,
            pan_last: None,
            ocr_phase: OcrPhase::Idle,
            ocr_layout: None,
            ocr_cache: OcrCache::new(),
            ocr_selection: None,
            ocr_drag: None,
            ocr_error: None,
            ocr_target: None,
            ocr_region_drag: None,
            ocr_operation: 0,
            ocr_pending_revision: None,
            ocr_result_revision: None,
            last_ocr_click: None,
            popup: PopupState::new(),
            text_editing: None,
            text_focus_tick: 0,
            crop_session_baseline,
            fullscreen: options.fullscreen,
            output_busy: false,
            session_end: None,
        }
    }

    /// Replaces this controller with a fresh session and configures the UI.
    pub(crate) fn begin_session(
        &mut self,
        ui: &AppWindow,
        raster: RasterImage,
        name: String,
        options: EditorOpenOptions,
        settings: DesktopSettings,
        session_end: Box<dyn FnOnce(SessionOutcome)>,
    ) {
        let fullscreen = options.fullscreen;
        let output = options.output.clone();
        let settings_for_ui = settings.clone();
        *self = Self::new(raster, name.clone(), &options, settings);
        self.fullscreen = fullscreen;
        self.session_end = Some(session_end);
        configure_editor_ui(ui, &name, output.as_deref(), &settings_for_ui);
        self.render_and_update(ui, Some("Ready".to_owned()));
    }

    /// Registers a one-shot session-end callback.
    pub(crate) fn set_session_end(&mut self, callback: Box<dyn FnOnce(SessionOutcome)>) {
        self.session_end = Some(callback);
    }

    pub(crate) fn finish_session(&mut self, ui: &AppWindow, outcome: SessionOutcome) {
        self.output_busy = false;
        hide_window(ui);
        if let Some(callback) = self.session_end.take() {
            callback(outcome);
        }
    }

    fn restore_window(&self, ui: &AppWindow) {
        if let Err(error) = show_editor_window(ui, self.fullscreen) {
            eprintln!("error: failed to restore editor window: {error}");
        }
    }

    fn view_width(&self) -> u32 {
        self.document.view_width()
    }

    fn view_height(&self) -> u32 {
        self.document.view_height()
    }

    fn mapping(&self) -> CanvasMapping {
        CanvasMapping::from_viewport(
            &self.viewport,
            self.view_width(),
            self.view_height(),
            self.canvas_width,
            self.canvas_height,
        )
    }

    fn default_status(&self) -> String {
        let tool = self.document.tool().label();
        let count = self.document.annotation_count();
        let annotation_label = if count == 1 {
            "annotation"
        } else {
            "annotations"
        };
        let dirty = if self.document.is_dirty() {
            "unsaved"
        } else {
            "saved"
        };
        format!("{tool} · {count} {annotation_label} · {dirty}")
    }

    fn set_status(&self, ui: &AppWindow, message: impl Into<String>, error: bool) {
        ui.set_status_text(message.into().into());
        ui.set_status_error(error);
    }

    fn report_error(&self, ui: &AppWindow, error: impl std::fmt::Display) {
        self.set_status(ui, format!("Error: {error}"), true);
    }

    fn update_chrome(&self, ui: &AppWindow) {
        let marker = if self.document.is_dirty() { "*" } else { "" };
        let title = format!("{marker}{} — {APP_TITLE}", self.name);
        ui.set_window_title(title.into());
        ui.set_active_tool(self.document.tool().as_str().into());
        ui.set_can_undo(self.document.can_undo());
        ui.set_can_redo(self.document.can_redo());
        ui.set_crop_is_full(self.document.crop_is_full());
        ui.set_ocr_enabled(self.settings.ocr_enabled);
        ui.set_ocr_busy(self.ocr_phase == OcrPhase::Processing);
        ui.set_ocr_phase(self.ocr_phase.as_str().into());
        ui.set_ocr_language_label(self.settings.ocr_language.to_string().into());
        ui.set_ocr_error(self.ocr_error.clone().unwrap_or_default().into());
        ui.set_crop_aspect_active(self.crop_aspect_label().into());
        self.sync_popup(ui);
    }

    fn crop_aspect_label(&self) -> &'static str {
        match self.document.crop_aspect() {
            Some(ratio) if (ratio - 16.0 / 9.0).abs() < 0.001 => "16:9",
            Some(ratio) if (ratio - 4.0 / 3.0).abs() < 0.001 => "4:3",
            Some(ratio) if (ratio - 1.0).abs() < 0.001 => "1:1",
            _ => "free",
        }
    }

    fn update_viewport_props(&self, ui: &AppWindow) {
        let transform = self.viewport.transform(
            self.view_width(),
            self.view_height(),
            self.canvas_width,
            self.canvas_height,
        );
        ui.set_image_x(transform.offset_x);
        ui.set_image_y(transform.offset_y);
        ui.set_image_width((self.view_width() as f32 * transform.scale).max(0.0));
        ui.set_image_height((self.view_height() as f32 * transform.scale).max(0.0));
        ui.set_image_pixel_width(self.view_width() as i32);
        ui.set_image_pixel_height(self.view_height() as i32);
        ui.set_zoom_label(format!("{:.0}%", transform.scale * 100.0).into());
    }

    fn ocr_active(&self) -> bool {
        self.ocr_phase.is_active()
    }

    fn invalidate_stale_ocr(&mut self) {
        let revision = self.document.source_revision();
        self.ocr_cache.clear_if_stale(revision);
        if self
            .ocr_result_revision
            .is_some_and(|result_revision| result_revision != revision)
        {
            self.ocr_layout = None;
            self.ocr_selection = None;
            self.ocr_drag = None;
            self.ocr_result_revision = None;
            self.last_ocr_click = None;
            if matches!(self.ocr_phase, OcrPhase::Ready | OcrPhase::SelectingText) {
                self.ocr_phase = OcrPhase::Idle;
                self.ocr_target = None;
                self.ocr_error = None;
            }
        }
        if self.ocr_phase == OcrPhase::Processing
            && self
                .ocr_pending_revision
                .is_some_and(|pending| pending != revision)
        {
            self.ocr_operation = self.ocr_operation.wrapping_add(1);
            self.ocr_pending_revision = None;
            self.ocr_phase = OcrPhase::Error;
            self.ocr_error =
                Some("Image changed while detecting text; press OCR to scan again".to_owned());
            self.ocr_target = None;
            self.ocr_layout = None;
            self.ocr_selection = None;
            self.ocr_drag = None;
            self.last_ocr_click = None;
        }
    }

    fn ocr_selected_text(&self) -> Option<String> {
        let layout = self.ocr_layout.as_ref()?;
        let selection = self.ocr_selection.as_ref()?;
        selection.text(layout).filter(|text| !text.is_empty())
    }

    fn ocr_origin(&self) -> OcrOrigin {
        let (x, y) = self.ocr_target.map_or((0, 0), OcrTarget::origin);
        OcrOrigin { x, y }
    }

    fn exit_ocr_mode(&mut self) {
        self.ocr_operation = self.ocr_operation.wrapping_add(1);
        self.ocr_phase = OcrPhase::Idle;
        self.ocr_target = None;
        self.ocr_region_drag = None;
        self.ocr_layout = None;
        self.ocr_selection = None;
        self.ocr_drag = None;
        self.ocr_error = None;
        self.ocr_pending_revision = None;
        self.ocr_result_revision = None;
        self.last_ocr_click = None;
    }

    fn sync_inline_text(&self, ui: &AppWindow) {
        let Some(state) = self.text_editing.as_ref() else {
            ui.set_inline_editing(false);
            return;
        };
        let mapping = self.mapping();
        let projection = CanvasProjection::new(mapping.scale, mapping.offset_x, mapping.offset_y);
        let overlay = inline_text_overlay(
            state.position(),
            state.style(),
            state.text(),
            projection,
            None,
        );
        ui.set_inline_editing(true);
        ui.set_inline_x(overlay.x);
        ui.set_inline_y(overlay.y);
        ui.set_inline_width(overlay.width);
        ui.set_inline_height(overlay.height);
        ui.set_inline_font_size(overlay.font_size);
        ui.set_inline_color(slint_color(overlay.color));
        ui.set_inline_align(overlay.align.as_str().into());
        ui.set_inline_bold(state.style().font_bold);
        ui.set_inline_italic(state.style().font_italic);
    }

    fn sync_popup(&self, ui: &AppWindow) {
        let kind = self
            .popup
            .open_kind()
            .map_or(0, crate::popup::PopupKind::as_i32);
        ui.set_popup_kind(kind);
        ui.set_popup_focus(self.popup.focus_index().map_or(-1, |index| index as i32));
        let (x, y) = self.popup.origin();
        ui.set_popup_x(x);
        ui.set_popup_y(y);
        let items: Vec<PopupMenuItem> = self
            .popup
            .items()
            .iter()
            .enumerate()
            .map(|(index, item)| PopupMenuItem {
                label: item.label.clone().into(),
                action: item.action.as_id().into(),
                enabled: item.enabled,
                destructive: item.destructive,
                index: index as i32,
            })
            .collect();
        ui.set_context_items(ModelRc::new(VecModel::from(items)));
    }

    fn sync_overlays(&self, ui: &AppWindow) {
        let mapping = self.mapping();
        let style = self.effective_style();

        // Crop dim mask, border, and handles (Crop tool only).
        if let Some(crop) = self.document.crop_overlay() {
            ui.set_crop_mask_commands(
                crop_mask_path(self.view_width(), self.view_height(), crop, mapping).into(),
            );
            ui.set_crop_border_commands(rectangle_path(crop, mapping).into());
            ui.set_crop_handles_commands(handles_path(crop, mapping).into());
            ui.set_crop_visible(true);
        } else {
            ui.set_crop_visible(false);
            ui.set_crop_mask_commands("".into());
            ui.set_crop_border_commands("".into());
            ui.set_crop_handles_commands("".into());
        }

        // Active drawing preview.
        let selection_bounds = self.document.selection_bounds();
        match self.document.preview_shape() {
            Some(PreviewShape::Crop { .. }) => {
                ui.set_preview_visible(false);
                ui.set_preview_commands("".into());
                ui.set_preview_fill_visible(false);
            }
            Some(preview) => {
                let is_selection_preview = matches!(&preview, PreviewShape::Rectangle { bounds } if selection_bounds == Some(*bounds));
                if is_selection_preview {
                    ui.set_preview_visible(false);
                    ui.set_preview_commands("".into());
                    ui.set_preview_fill_visible(false);
                } else {
                    let path = preview_path(&preview, mapping);
                    let is_fillable = matches!(
                        preview,
                        PreviewShape::Rectangle { .. } | PreviewShape::Ellipse { .. }
                    );
                    let is_privacy = matches!(
                        preview,
                        PreviewShape::Blur { .. } | PreviewShape::Pixelate { .. }
                    );
                    let preview_color = if is_privacy {
                        Color::from_rgb_u8(255, 184, 77)
                    } else {
                        slint_color(style.color)
                    };
                    ui.set_preview_commands(path.into());
                    ui.set_preview_color(preview_color);
                    ui.set_preview_fill_visible(is_fillable && style.fill_enabled);
                    ui.set_preview_fill_color(slint_color([
                        style.fill_color[0],
                        style.fill_color[1],
                        style.fill_color[2],
                        (f32::from(style.fill_color[3]) * style.opacity)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                    ]));
                    ui.set_preview_visible(!ui.get_preview_commands().is_empty());
                }
            }
            None => {
                ui.set_preview_visible(false);
                ui.set_preview_commands("".into());
                ui.set_preview_fill_visible(false);
            }
        }

        // Selection outline, rotated resize handles, and rotation handle.
        let editing_text = self.text_editing.is_some();
        let selection_suppressed = self.document.tool() == EditorTool::Crop || self.ocr_active();
        match selection_bounds {
            Some(bounds) if !selection_suppressed => {
                let rotation = self.document.selected_rotation();
                let mut selection_path = oriented_rectangle_path(bounds, rotation, mapping);
                selection_path.push(' ');
                selection_path.push_str(&selection_stem_path(bounds, rotation, mapping));
                ui.set_selection_commands(selection_path.into());
                ui.set_selection_visible(true);
                if editing_text {
                    ui.set_selection_handles_visible(false);
                    ui.set_selection_handles_commands("".into());
                    ui.set_selection_rotation_visible(false);
                    ui.set_selection_rotation_commands("".into());
                } else {
                    ui.set_selection_handles_commands(
                        oriented_handles_path(bounds, rotation, mapping).into(),
                    );
                    ui.set_selection_handles_visible(true);
                    ui.set_selection_rotation_commands(
                        rotation_handle_path(bounds, rotation, mapping).into(),
                    );
                    ui.set_selection_rotation_visible(true);
                }
            }
            _ => {
                ui.set_selection_visible(false);
                ui.set_selection_commands("".into());
                ui.set_selection_handles_visible(false);
                ui.set_selection_handles_commands("".into());
                ui.set_selection_rotation_visible(false);
                ui.set_selection_rotation_commands("".into());
            }
        }

        // OCR region mask/border: same crop-style visual language, independent state.
        let region_bounds = if let Some(drag) = self.ocr_region_drag {
            drag.bounds(self.view_width(), self.view_height())
        } else if matches!(
            self.ocr_phase,
            OcrPhase::Processing | OcrPhase::Ready | OcrPhase::SelectingText | OcrPhase::Error
        ) {
            match self.ocr_target {
                Some(OcrTarget::Region(rect)) => Some(rect_to_bounds(rect)),
                _ => None,
            }
        } else {
            None
        };
        if let Some(bounds) = region_bounds {
            ui.set_ocr_region_mask_commands(
                crop_mask_path(self.view_width(), self.view_height(), bounds, mapping).into(),
            );
            ui.set_ocr_region_mask_visible(true);
            ui.set_ocr_region_border_commands(rectangle_path(bounds, mapping).into());
            ui.set_ocr_region_border_visible(true);
        } else {
            ui.set_ocr_region_mask_visible(false);
            ui.set_ocr_region_mask_commands("".into());
            ui.set_ocr_region_border_visible(false);
            ui.set_ocr_region_border_commands("".into());
        }

        // OCR scanned-text highlight, text-editor selection highlight, and caret.
        if let Some(layout) = self.ocr_layout.as_ref() {
            let origin = self.ocr_origin();
            let mut scan_commands = String::new();
            for rect in layout.word_rects() {
                scan_commands.push_str(&rectangle_path(origin.to_view_bounds(rect), mapping));
                scan_commands.push(' ');
            }
            ui.set_ocr_scan_commands(scan_commands.clone().into());
            ui.set_ocr_scan_visible(!scan_commands.is_empty());
            let mut selection_commands = String::new();
            let mut caret_commands = String::new();
            let mut has_selection = false;
            if let Some(selection) = self.ocr_selection {
                for rect in selection.highlight_rects(layout) {
                    selection_commands
                        .push_str(&rectangle_path(origin.to_view_bounds(rect), mapping));
                    selection_commands.push(' ');
                }
                has_selection = selection.text(layout).is_some();
                if selection.is_empty()
                    && let Some(rect) = layout.caret_rect(selection.focus())
                {
                    caret_commands = rectangle_path(origin.to_view_bounds(rect), mapping);
                }
            }
            ui.set_ocr_selection_commands(selection_commands.clone().into());
            ui.set_ocr_selection_visible(!selection_commands.is_empty());
            ui.set_ocr_caret_commands(caret_commands.clone().into());
            ui.set_ocr_caret_visible(!caret_commands.is_empty());
            let preview = truncate_chars(layout.text(), 500);
            ui.set_ocr_preview(preview.into());
            ui.set_ocr_has_selection(has_selection);
        } else {
            ui.set_ocr_scan_visible(false);
            ui.set_ocr_scan_commands("".into());
            ui.set_ocr_selection_visible(false);
            ui.set_ocr_selection_commands("".into());
            ui.set_ocr_caret_visible(false);
            ui.set_ocr_caret_commands("".into());
            ui.set_ocr_preview("".into());
            ui.set_ocr_has_selection(false);
        }

        self.sync_inline_text(ui);
    }

    fn effective_style(&self) -> lugsnap_editor::AnnotationStyle {
        if let Some(state) = self.text_editing.as_ref() {
            return state.style();
        }
        self.document
            .selected_style()
            .unwrap_or_else(|| self.document.style())
    }

    fn update_context_props(&self, ui: &AppWindow) {
        let style = self.effective_style();
        let selected_kind = self.document.selected_kind();
        let selected_is_shape = selected_kind.is_some_and(EditorTool::is_shape);
        let context = bottom_context(self.document.tool(), selected_kind, self.ocr_active());

        ui.set_style_color(color_index(style.color));
        ui.set_style_fill_color(color_index(style.fill_color));
        ui.set_style_fill_enabled(style.fill_enabled);
        ui.set_style_stroke(style.stroke_width);
        ui.set_style_font_size(style.font_size);
        ui.set_style_font_bold(style.font_bold);
        ui.set_style_font_italic(style.font_italic);
        ui.set_style_opacity((style.opacity * 100.0).round());
        ui.set_style_strength(style.effect_strength);
        ui.set_style_align(style.text_align.as_str().into());

        ui.set_selected_kind(selected_kind.map(EditorTool::as_str).unwrap_or("").into());
        ui.set_bottom_context(context.as_str().into());
        ui.set_shape_fillable(
            context == BottomContext::Shape && shape_fillable(self.document.tool(), selected_kind),
        );

        if selected_is_shape && let Some((width, height)) = self.document.selected_dimensions() {
            ui.set_has_selected_size(true);
            ui.set_selected_width_label(format!("{:.0}px", width.max(1.0)).into());
            ui.set_selected_height_label(format!("{:.0}px", height.max(1.0)).into());
        } else {
            ui.set_has_selected_size(false);
            ui.set_selected_width_label("".into());
            ui.set_selected_height_label("".into());
        }

        let crop = self
            .document
            .crop_overlay()
            .unwrap_or_else(|| self.document.crop_bounds());
        ui.set_crop_dimensions(
            format!(
                "{}×{}",
                crop.width.round().max(1.0) as u32,
                crop.height.round().max(1.0) as u32
            )
            .into(),
        );
        ui.set_context_label(context.label(self.document.tool(), selected_kind).into());
    }

    fn refresh(&mut self, ui: &AppWindow, status: Option<String>) {
        self.update_chrome(ui);
        self.sync_overlays(ui);
        self.update_context_props(ui);
        self.set_status(ui, status.unwrap_or_else(|| self.default_status()), false);
    }

    fn render_and_update(&mut self, ui: &AppWindow, status: Option<String>) {
        self.invalidate_stale_ocr();
        let skip = self
            .text_editing
            .as_ref()
            .and_then(TextEditingState::annotation_index);
        match self.document.render_view(skip) {
            Ok(raster) => {
                ui.set_screenshot(raster_to_slint(&raster));
                ui.set_has_image(true);
                self.update_viewport_props(ui);
                self.refresh(ui, status);
            }
            Err(error) => {
                self.update_chrome(ui);
                self.update_context_props(ui);
                self.sync_popup(ui);
                self.set_status(ui, format!("Render error: {error}"), true);
            }
        }
    }

    /// Re-renders the image for a live drag preview without changing status/chrome.
    fn rerender_live(&mut self, ui: &AppWindow) {
        let skip = self
            .text_editing
            .as_ref()
            .and_then(TextEditingState::annotation_index);
        if let Ok(raster) = self.document.render_view(skip) {
            ui.set_screenshot(raster_to_slint(&raster));
            ui.set_has_image(true);
            self.sync_overlays(ui);
            self.update_context_props(ui);
        }
    }

    fn status_after_change(&mut self, ui: &AppWindow, message: Option<String>) {
        self.update_chrome(ui);
        self.sync_overlays(ui);
        self.update_context_props(ui);
        self.set_status(ui, message.unwrap_or_else(|| self.default_status()), false);
    }

    fn close_popup(&mut self, ui: &AppWindow) {
        if self.popup.close() {
            self.sync_popup(ui);
        }
    }

    fn canvas_to_view(&self, x: f32, y: f32, clamp_edge: bool) -> Option<lugsnap_editor::Point> {
        let transform = self.viewport.transform(
            self.view_width(),
            self.view_height(),
            self.canvas_width,
            self.canvas_height,
        );
        if transform.scale <= f32::EPSILON {
            return None;
        }
        let image_left = transform.offset_x;
        let image_top = transform.offset_y;
        let image_right = image_left + self.view_width() as f32 * transform.scale;
        let image_bottom = image_top + self.view_height() as f32 * transform.scale;
        let margin = 40.0;
        if !clamp_edge
            && (x < image_left - margin
                || x > image_right + margin
                || y < image_top - margin
                || y > image_bottom + margin)
        {
            return None;
        }
        let raw = lugsnap_editor::Point {
            x: (x - transform.offset_x) / transform.scale,
            y: (y - transform.offset_y) / transform.scale,
        };
        if !clamp_edge {
            return Some(raw);
        }
        let is_crop = self.document.tool() == EditorTool::Crop;
        let max_x = if is_crop {
            self.view_width() as f32
        } else {
            self.view_width().saturating_sub(1) as f32
        };
        let max_y = if is_crop {
            self.view_height() as f32
        } else {
            self.view_height().saturating_sub(1) as f32
        };
        Some(lugsnap_editor::Point {
            x: raw.x.clamp(0.0, max_x),
            y: raw.y.clamp(0.0, max_y),
        })
    }

    fn begin_text_existing(&mut self, ui: &AppWindow, index: usize) {
        self.document.select_annotation(Some(index));
        let Some(bounds) = self.document.selection_bounds() else {
            return;
        };
        let Some(style) = self.document.selected_style() else {
            return;
        };
        let Some(text) = self.document.selected_text().map(str::to_owned) else {
            return;
        };
        let state = TextEditingState::begin_existing(index, bounds.x, bounds.y, text, style);
        ui.set_inline_text(state.text().into());
        self.text_editing = Some(state);
        self.bump_text_focus(ui);
        self.render_and_update(ui, Some("Editing text — Esc cancels".to_owned()));
    }

    fn begin_text_new(&mut self, ui: &AppWindow, x: f32, y: f32) {
        let state = TextEditingState::begin_new(x, y, self.document.style());
        ui.set_inline_text("".into());
        self.text_editing = Some(state);
        self.bump_text_focus(ui);
        self.status_after_change(
            ui,
            Some("Type text; click outside to commit, Esc cancels".to_owned()),
        );
    }

    fn bump_text_focus(&mut self, ui: &AppWindow) {
        self.text_focus_tick = self.text_focus_tick.wrapping_add(1);
        ui.set_inline_focus_tick(self.text_focus_tick as i32);
    }

    fn handle_inline_text_edited(&mut self, ui: &AppWindow, text: &str) {
        let Some(state) = self.text_editing.as_mut() else {
            return;
        };
        state.update_text(text);
        self.sync_inline_text(ui);
    }

    fn commit_text_editing(&mut self, ui: &AppWindow, policy: TextCommitPolicy) -> bool {
        let Some(state) = self.text_editing.take() else {
            return false;
        };
        let existing_index = state.annotation_index();
        let outcome = match policy {
            TextCommitPolicy::OutsideClick => state.on_outside_click(),
            TextCommitPolicy::Escape => state.on_escape(),
        };
        ui.set_inline_editing(false);
        ui.set_inline_text("".into());
        let mut commit_error: Option<String> = None;
        let mut message = "Text cancelled".to_owned();
        match outcome {
            TextEditOutcome::Commit(TextCommit {
                target,
                text,
                style,
            }) => {
                message = "Text updated".to_owned();
                match target {
                    TextEditTarget::New { position } => {
                        self.document.set_default_style(style);
                        match self
                            .document
                            .add_text_with_style(position.x, position.y, &text, style)
                        {
                            Ok(true) => {}
                            Ok(false) => {
                                message = "Text not committed".to_owned();
                            }
                            Err(error) => commit_error = Some(error.to_string()),
                        }
                    }
                    TextEditTarget::Existing { index } => {
                        self.document.select_annotation(Some(index));
                        match self.document.update_selected_text_with_style(&text, style) {
                            Ok(true) => {}
                            Ok(false) => {
                                message = "Text unchanged".to_owned();
                            }
                            Err(error) => commit_error = Some(error.to_string()),
                        }
                    }
                }
            }
            TextEditOutcome::Cancelled { existing_unchanged } => {
                if existing_unchanged {
                    self.document.select_annotation(existing_index);
                } else {
                    self.document.select_annotation(None);
                }
            }
        }
        if let Some(error) = commit_error {
            self.render_and_update(ui, None);
            self.report_error(ui, error);
        } else {
            self.render_and_update(ui, Some(message));
        }
        true
    }

    fn commit_pending_text(&mut self, ui: &AppWindow) {
        if self.text_editing.is_some() {
            self.commit_text_editing(ui, TextCommitPolicy::OutsideClick);
        }
    }

    fn update_text_draft_style(
        &mut self,
        ui: &AppWindow,
        change: impl FnOnce(&mut TextEditingState),
    ) -> bool {
        let Some(state) = self.text_editing.as_mut() else {
            return false;
        };
        change(state);
        self.sync_inline_text(ui);
        self.update_context_props(ui);
        self.bump_text_focus(ui);
        true
    }

    /// Cancels any active pointer gesture, restoring committed state and
    /// transient OCR selection. Returns whether anything was active.
    fn cancel_gesture(&mut self) -> bool {
        let mut cancelled = false;
        if self.ocr_region_drag.take().is_some() {
            cancelled = true;
        }
        if self.ocr_drag.take().is_some() {
            self.ocr_selection = None;
            if self.ocr_phase == OcrPhase::SelectingText {
                self.ocr_phase = OcrPhase::Ready;
            }
            cancelled = true;
        }
        if self.document.is_dragging() {
            self.document.cancel_drag();
            cancelled = true;
        }
        if self.pan_last.take().is_some() {
            cancelled = true;
        }
        cancelled
    }

    fn ocr_pointer_point(&self, x: f32, y: f32, clamp: bool) -> Option<Point> {
        self.canvas_to_view(x, y, clamp)
            .map(|point| self.ocr_origin().to_document_point(point))
    }

    fn ocr_status(&self) -> String {
        match (self.ocr_layout.as_ref(), self.ocr_selection) {
            (Some(layout), _) if layout.is_empty() => "No text detected".to_owned(),
            (Some(layout), Some(selection)) if !selection.is_empty() => {
                if selection.text(layout).is_some() {
                    selection.summary(layout)
                } else {
                    "Selection contains no characters".to_owned()
                }
            }
            _ => "OCR ready — drag to select text; Ctrl+A selects all".to_owned(),
        }
    }

    fn handle_ocr_pointer(&mut self, ui: &AppWindow, kind: &str, x: f32, y: f32) {
        match self.ocr_phase {
            OcrPhase::Idle => {}
            OcrPhase::SelectingRegion => {
                let point = canvas_to_region_point(
                    &self.viewport,
                    self.view_width(),
                    self.view_height(),
                    self.canvas_width,
                    self.canvas_height,
                    x,
                    y,
                );
                match kind {
                    "down" => {
                        let Some(point) = point else {
                            return;
                        };
                        self.ocr_region_drag = Some(OcrRegionDrag::new(point));
                        self.refresh(
                            ui,
                            Some("Drag to choose an OCR region; release to recognize".to_owned()),
                        );
                    }
                    "move" => {
                        if let (Some(drag), Some(point)) = (self.ocr_region_drag.as_mut(), point) {
                            drag.current = point;
                            self.sync_overlays(ui);
                            self.update_context_props(ui);
                        }
                    }
                    "up" => {
                        let Some(drag) = self.ocr_region_drag.take() else {
                            self.refresh(ui, None);
                            return;
                        };
                        let Some(rect) = drag.pixel_rect(self.view_width(), self.view_height())
                        else {
                            self.refresh(
                                ui,
                                Some("OCR region too small — drag a larger area".to_owned()),
                            );
                            return;
                        };
                        self.start_ocr_target(ui, OcrTarget::Region(rect));
                    }
                    "cancel" if self.ocr_region_drag.take().is_some() => {
                        self.refresh(ui, Some("OCR region selection cancelled".to_owned()));
                    }
                    _ => {}
                }
            }
            OcrPhase::Processing | OcrPhase::Error => {
                if kind == "cancel" && self.ocr_phase == OcrPhase::Processing {
                    self.exit_ocr_mode();
                    self.refresh(ui, Some("OCR cancelled".to_owned()));
                }
            }
            OcrPhase::Ready | OcrPhase::SelectingText => {
                if kind == "cancel" {
                    self.ocr_drag = None;
                    self.ocr_selection = None;
                    self.ocr_phase = OcrPhase::Ready;
                    self.refresh(ui, Some("OCR selection cleared".to_owned()));
                    return;
                }
                let clamp = matches!(kind, "move" | "up");
                let Some(document_point) = self.ocr_pointer_point(x, y, clamp) else {
                    if kind == "down" {
                        self.ocr_drag = None;
                        self.ocr_selection = None;
                        self.ocr_phase = OcrPhase::Ready;
                        self.refresh(ui, Some("OCR selection cleared".to_owned()));
                    } else if kind == "up" {
                        self.ocr_drag = None;
                        self.ocr_phase = OcrPhase::Ready;
                        self.refresh(ui, Some(self.ocr_status()));
                    }
                    return;
                };
                match kind {
                    "down" => {
                        self.document.select_annotation(None);
                        let Some(layout) = self.ocr_layout.as_ref() else {
                            return;
                        };
                        let now = std::time::Instant::now();
                        let click_count = match self.last_ocr_click {
                            Some((time, (last_x, last_y), count))
                                if now.duration_since(time)
                                    <= std::time::Duration::from_millis(450)
                                    && (x - last_x).hypot(y - last_y) <= 6.0 =>
                            {
                                (count + 1).min(3)
                            }
                            _ => 1,
                        };
                        self.last_ocr_click = Some((now, (x, y), click_count));
                        if click_count == 2 {
                            let range = layout.word_range_at(document_point);
                            self.ocr_selection =
                                range.map(|(start, end)| OcrSelection::range(start, end));
                            self.ocr_drag = None;
                            self.ocr_phase = OcrPhase::Ready;
                            let status = range
                                .zip(self.ocr_selection.as_ref())
                                .map(|(_, selection)| selection.summary(layout))
                                .unwrap_or_else(|| "OCR selection cleared".to_owned());
                            self.refresh(ui, Some(status));
                            return;
                        }
                        if click_count == 3 {
                            let range = layout.line_range_at(document_point);
                            self.ocr_selection =
                                range.map(|(start, end)| OcrSelection::range(start, end));
                            self.ocr_drag = None;
                            self.ocr_phase = OcrPhase::Ready;
                            let status = range
                                .zip(self.ocr_selection.as_ref())
                                .map(|(_, selection)| selection.summary(layout))
                                .unwrap_or_else(|| "OCR selection cleared".to_owned());
                            self.refresh(ui, Some(status));
                            return;
                        }
                        let Some(boundary) = layout.boundary_at(document_point) else {
                            self.ocr_drag = None;
                            self.ocr_selection = None;
                            self.ocr_phase = OcrPhase::Ready;
                            self.refresh(ui, Some("OCR selection cleared".to_owned()));
                            return;
                        };
                        self.ocr_selection = Some(OcrSelection::caret(boundary));
                        self.ocr_drag = Some(OcrDrag {
                            anchor: boundary,
                            current: boundary,
                            start_canvas: (x, y),
                            moved: false,
                        });
                        self.ocr_phase = OcrPhase::SelectingText;
                        self.refresh(ui, Some("Drag to select text".to_owned()));
                    }
                    "move" => {
                        let boundary = self
                            .ocr_layout
                            .as_ref()
                            .and_then(|layout| layout.boundary_at(document_point));
                        let moved = if let Some(drag) = self.ocr_drag.as_mut() {
                            if let Some(boundary) = boundary {
                                drag.current = boundary;
                            }
                            let dx = x - drag.start_canvas.0;
                            let dy = y - drag.start_canvas.1;
                            if dx.hypot(dy) >= 3.0 {
                                drag.moved = true;
                            }
                            drag.moved
                        } else {
                            false
                        };
                        if moved && let Some(drag) = self.ocr_drag.as_ref() {
                            self.ocr_selection =
                                Some(OcrSelection::range(drag.anchor, drag.current));
                        }
                        self.sync_overlays(ui);
                        self.update_context_props(ui);
                    }
                    "up" => {
                        if let Some(drag) = self.ocr_drag.take() {
                            let final_boundary = self
                                .ocr_layout
                                .as_ref()
                                .and_then(|layout| layout.boundary_at(document_point));
                            let focus = if drag.moved {
                                final_boundary.unwrap_or(drag.current)
                            } else {
                                drag.anchor
                            };
                            self.ocr_selection = Some(if drag.moved {
                                OcrSelection::range(drag.anchor, focus)
                            } else {
                                OcrSelection::caret(drag.anchor)
                            });
                            self.ocr_phase = OcrPhase::Ready;
                            self.refresh(ui, Some(self.ocr_status()));
                        } else {
                            self.ocr_phase = OcrPhase::Ready;
                            self.refresh(ui, Some(self.ocr_status()));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn handle_pointer(
        &mut self,
        ui: &AppWindow,
        kind: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        if width > 0.0 && height > 0.0 {
            self.canvas_width = width;
            self.canvas_height = height;
        }
        if kind == "hover" || kind == "hover-leave" {
            return;
        }
        match kind {
            "pan-down" => {
                self.pan_last = Some((x, y));
                return;
            }
            "pan-move" => {
                if let Some((last_x, last_y)) = self.pan_last {
                    let dx = x - last_x;
                    let dy = y - last_y;
                    let view_w = self.view_width();
                    let view_h = self.view_height();
                    self.viewport.pan_by(
                        dx,
                        dy,
                        view_w,
                        view_h,
                        self.canvas_width,
                        self.canvas_height,
                    );
                    self.pan_last = Some((x, y));
                    self.update_viewport_props(ui);
                    self.sync_overlays(ui);
                }
                return;
            }
            "pan-up" => {
                self.pan_last = None;
                return;
            }
            _ => {}
        }

        if kind == "down" && self.popup.is_open() {
            self.popup_outside_down(ui);
            return;
        }
        if kind == "down" && self.text_editing.is_some() {
            self.commit_text_editing(ui, TextCommitPolicy::OutsideClick);
            return;
        }
        if self.ocr_active() {
            self.handle_ocr_pointer(ui, kind, x, y);
            return;
        }

        let view_point = if kind == "down" {
            self.canvas_to_view(x, y, false)
        } else {
            self.canvas_to_view(x, y, true)
        };
        let Some(point) = view_point else {
            if self.cancel_gesture() {
                self.render_and_update(ui, Some("Operation cancelled".to_owned()));
            } else if kind == "up" || kind == "cancel" {
                self.refresh(ui, None);
            }
            return;
        };

        match kind {
            "down" => {
                if self.document.tool() == EditorTool::Text {
                    if let Some(index) = self.document.annotation_at(point.x, point.y) {
                        self.document.select_annotation(Some(index));
                        if self.document.selected_text().is_some() {
                            self.begin_text_existing(ui, index);
                            return;
                        }
                    }
                    self.document.select_annotation(None);
                    self.begin_text_new(ui, point.x, point.y);
                    return;
                }
                self.document.pointer_down(point.x, point.y);
                self.refresh(ui, None);
            }
            "move" => {
                self.document.pointer_move(point.x, point.y);
                if self.document.drag_changes_rendering() {
                    self.rerender_live(ui);
                } else {
                    self.sync_overlays(ui);
                    self.update_context_props(ui);
                }
            }
            "up" => {
                let tool = self.document.tool();
                match self.document.pointer_up(point.x, point.y) {
                    Ok(true) => {
                        let message = if tool == EditorTool::Crop {
                            Some("Crop updated".to_owned())
                        } else {
                            None
                        };
                        self.render_and_update(ui, message);
                    }
                    Ok(false) => {
                        self.rerender_live(ui);
                        self.status_after_change(ui, None);
                    }
                    Err(error) => {
                        self.rerender_live(ui);
                        self.report_error(ui, error);
                    }
                }
            }
            "cancel" => {
                if self.cancel_gesture() {
                    self.render_and_update(ui, Some("Operation cancelled".to_owned()));
                } else {
                    self.refresh(ui, None);
                }
            }
            _ => {}
        }
    }

    fn handle_scroll(&mut self, ui: &AppWindow, delta: f32, x: f32, y: f32) {
        if self.document.is_dragging()
            || self.ocr_region_drag.is_some()
            || self.ocr_drag.is_some()
            || self.pan_last.is_some()
        {
            return;
        }
        let Some(factor) = scroll_zoom_factor(delta) else {
            return;
        };
        if self.viewport.zoom_at(
            factor,
            Point { x, y },
            (self.view_width(), self.view_height()),
            (self.canvas_width, self.canvas_height),
        ) {
            self.update_viewport_props(ui);
            self.sync_overlays(ui);
        }
    }

    fn handle_canvas_size(&mut self, ui: &AppWindow, width: f32, height: f32) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        self.canvas_width = width;
        self.canvas_height = height;
        self.update_viewport_props(ui);
        self.sync_overlays(ui);
    }

    fn prepare_action(&mut self, ui: &AppWindow) {
        self.close_popup(ui);
        self.commit_pending_text(ui);
        if self.cancel_gesture() {
            self.rerender_live(ui);
        }
    }

    fn handle_tool_selected(&mut self, ui: &AppWindow, tool: &str) {
        match tool.parse::<EditorTool>() {
            Ok(tool) => {
                self.prepare_action(ui);
                if self.ocr_active() {
                    self.exit_ocr_mode();
                }
                let was_crop = self.document.tool() == EditorTool::Crop;
                self.document.set_tool(tool);
                self.crop_session_baseline =
                    (tool == EditorTool::Crop).then(|| self.document.crop_bounds());
                if was_crop != (tool == EditorTool::Crop) {
                    self.viewport.fit();
                }
                let message = if tool == EditorTool::Crop {
                    "Drag to select a crop region; adjust with handles. Esc cancels the drag."
                } else if tool == EditorTool::Text {
                    "Click the image and type; click outside to commit."
                } else {
                    ""
                };
                self.render_and_update(
                    ui,
                    if message.is_empty() {
                        None
                    } else {
                        Some(message.to_owned())
                    },
                );
            }
            Err(error) => self.report_error(ui, error),
        }
    }

    fn handle_shape_selected(&mut self, ui: &AppWindow, tool: &str) {
        let parsed = match tool.parse::<EditorTool>() {
            Ok(parsed) if parsed.is_shape() => parsed,
            Ok(_) => {
                self.report_error(ui, "shape selection must be a shape tool");
                return;
            }
            Err(error) => {
                self.report_error(ui, error);
                return;
            }
        };
        self.prepare_action(ui);
        if self.ocr_active() {
            self.exit_ocr_mode();
        }
        let was_crop = self.document.tool() == EditorTool::Crop;
        if let Err(error) = apply_shape_tool(&mut self.document, tool) {
            self.report_error(ui, error);
            return;
        }
        self.crop_session_baseline = None;
        if was_crop {
            self.viewport.fit();
        }
        self.render_and_update(ui, Some(format!("{} tool", parsed.label())));
    }

    fn handle_undo(&mut self, ui: &AppWindow) {
        self.prepare_action(ui);
        if self.document.undo() {
            self.render_and_update(ui, None);
        } else {
            self.refresh(ui, Some("Nothing to undo".to_owned()));
        }
    }

    fn handle_redo(&mut self, ui: &AppWindow) {
        self.prepare_action(ui);
        if self.document.redo() {
            self.render_and_update(ui, None);
        } else {
            self.refresh(ui, Some("Nothing to redo".to_owned()));
        }
    }

    fn output_destination(ui: &AppWindow) -> Option<PathBuf> {
        let raw = ui.get_output_path();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(trimmed))
        }
    }

    fn start_output(&mut self, ui: &AppWindow, copy: bool) {
        self.prepare_action(ui);
        if self.output_busy {
            return;
        }
        let raster = match self.document.render() {
            Ok(raster) => raster,
            Err(error) => {
                ui.set_show_unsaved(false);
                self.report_error(ui, error.to_string());
                return;
            }
        };
        let destination = Self::output_destination(ui);
        let settings = self.settings.clone();
        self.output_busy = true;
        ui.set_show_unsaved(false);
        self.set_status(
            ui,
            if copy {
                "Copying image…"
            } else {
                "Saving image…"
            },
            false,
        );
        // Hide immediately for instant feedback; the worker keeps the event loop
        // responsive and a failure restores the window with an error status.
        hide_window(ui);
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let outcome = (|| -> Result<String, String> {
                let png = lugsnap_io::image::encode_png(&raster).map_err(|e| e.to_string())?;
                let image = EncodedImage::new(ImageFormat::Png, png).map_err(|e| e.to_string())?;
                let service = EditorOutputService::new(
                    FileExporter::with_options(ExportOptions {
                        output_dir: settings.output_dir.clone(),
                        naming: settings.file_naming.clone(),
                    }),
                    WlCopyClipboard::new(),
                );
                if copy {
                    service.copy(&image).map_err(|e| e.to_string())?;
                    Ok("Copied image to clipboard".to_owned())
                } else {
                    let result = service
                        .save(&image, destination.as_deref(), false)
                        .map_err(|e| e.to_string())?;
                    Ok(format!("Saved to {}", result.path.display()))
                }
            })();
            let (ok, message) = match outcome {
                Ok(message) => (true, message),
                Err(error) => (false, error),
            };
            let mark_saved = ok && !copy;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    // This callback completes a save/copy attempt (success or
                    // failure), so it is always a close-path completion; OCR
                    // text copy uses close=false from its own worker.
                    ui.invoke_output_finished(ok, message.into(), true, mark_saved);
                }
            });
        });
    }

    fn save_and_exit(&mut self, ui: &AppWindow) {
        self.start_output(ui, false);
    }

    fn copy_and_exit(&mut self, ui: &AppWindow) {
        self.start_output(ui, true);
    }

    fn handle_output_finished(
        &mut self,
        ui: &AppWindow,
        ok: bool,
        message: &str,
        close: bool,
        mark_saved: bool,
    ) {
        if close && !self.output_busy {
            return;
        }
        if close {
            self.output_busy = false;
        }
        if !ok {
            if close {
                self.restore_window(ui);
            }
            self.report_error(ui, message.to_owned());
            return;
        }
        if mark_saved {
            self.document.mark_saved();
        }
        self.update_chrome(ui);
        ui.set_show_unsaved(false);
        self.set_status(ui, message.to_owned(), false);
        if close {
            self.finish_session(
                ui,
                if mark_saved {
                    SessionOutcome::Saved
                } else {
                    SessionOutcome::Copied
                },
            );
        }
    }

    fn request_close(&mut self, ui: &AppWindow) -> CloseRequestResponse {
        self.close_popup(ui);
        self.commit_pending_text(ui);
        if self.document.is_dirty() && self.settings.confirm_before_discarding {
            ui.set_show_unsaved(true);
            CloseRequestResponse::KeepWindowShown
        } else {
            self.finish_session(ui, SessionOutcome::Closed);
            CloseRequestResponse::KeepWindowShown
        }
    }

    fn handle_close_button(&mut self, ui: &AppWindow) {
        self.close_popup(ui);
        self.commit_pending_text(ui);
        if self.document.is_dirty() && self.settings.confirm_before_discarding {
            ui.set_show_unsaved(true);
        } else {
            self.finish_session(ui, SessionOutcome::Closed);
        }
    }

    fn hide_or_prompt_close(&mut self, ui: &AppWindow) {
        if self.document.is_dirty() && self.settings.confirm_before_discarding {
            ui.set_show_unsaved(true);
        } else {
            self.finish_session(ui, SessionOutcome::Closed);
        }
    }

    /// Escape always cancels: dialogs, popups, inline text, active pointer
    /// gestures, OCR/annotation selection, temporary tools, then close prompt.
    /// It never commits, saves, copies, or exports.
    fn handle_escape(&mut self, ui: &AppWindow) {
        if ui.get_show_unsaved() {
            ui.set_show_unsaved(false);
            self.refresh(ui, None);
            return;
        }
        if self.popup.is_open() {
            self.popup_dismiss(ui);
            return;
        }
        if self.text_editing.is_some() {
            self.commit_text_editing(ui, TextCommitPolicy::Escape);
            return;
        }
        if self.ocr_active() {
            if self.ocr_region_drag.take().is_some() {
                self.refresh(ui, Some("OCR region selection cancelled".to_owned()));
                return;
            }
            match self.ocr_phase {
                OcrPhase::SelectingRegion | OcrPhase::Processing | OcrPhase::Error => {
                    self.exit_ocr_mode();
                    self.refresh(ui, Some("OCR cancelled".to_owned()));
                    return;
                }
                OcrPhase::Ready | OcrPhase::SelectingText => {
                    if self.ocr_drag.take().is_some() || self.ocr_selection.take().is_some() {
                        self.ocr_phase = OcrPhase::Ready;
                        self.refresh(ui, Some("OCR selection cleared".to_owned()));
                        return;
                    }
                    self.exit_ocr_mode();
                    self.refresh(ui, Some("OCR cancelled".to_owned()));
                    return;
                }
                OcrPhase::Idle => {}
            }
        }
        if self.cancel_gesture() {
            self.render_and_update(ui, Some("Operation cancelled".to_owned()));
            return;
        }
        if self.document.tool() == EditorTool::Crop
            && let Some(baseline) = self.crop_session_baseline.take()
            && self.document.crop_bounds() != baseline
        {
            let mut guard = 0;
            while self.document.crop_bounds() != baseline && self.document.can_undo() && guard < 128
            {
                self.document.undo();
                guard += 1;
            }
            if self.document.crop_bounds() != baseline {
                let _ = self.document.set_crop_bounds(baseline);
            }
            let _ = self.document.set_crop_aspect(None);
            self.document.set_tool(EditorTool::Select);
            self.viewport.fit();
            self.render_and_update(ui, Some("Crop cancelled".to_owned()));
            return;
        }
        if self.document.selected_index().is_some() {
            self.document.select_annotation(None);
            self.refresh(ui, None);
            return;
        }
        if self.document.tool() != EditorTool::Select {
            self.document.set_tool(EditorTool::Select);
            self.viewport.fit();
            self.render_and_update(ui, None);
            return;
        }
        self.hide_or_prompt_close(ui);
    }

    fn handle_confirm_save(&mut self, ui: &AppWindow) {
        self.save_and_exit(ui);
    }

    fn handle_confirm_discard(&mut self, ui: &AppWindow) {
        ui.set_show_unsaved(false);
        self.finish_session(ui, SessionOutcome::Closed);
    }

    fn handle_confirm_cancel(&mut self, ui: &AppWindow) {
        ui.set_show_unsaved(false);
        self.refresh(ui, None);
    }

    fn handle_key(&mut self, ui: &AppWindow, key: &str, control: bool, shift: bool, alt: bool) {
        if ui.get_show_unsaved() {
            if key == "\u{1b}" {
                self.handle_confirm_cancel(ui);
            } else if key == "\n" || key == "\r" {
                self.handle_confirm_save(ui);
            }
            return;
        }
        if key == "\u{1b}" {
            self.handle_escape(ui);
            return;
        }
        if self.popup.is_open() {
            self.close_popup(ui);
        }
        if self.ocr_active()
            && let Some(shortcut) = ocr_editor_shortcut(key, control, shift, alt)
        {
            match shortcut {
                OcrEditorShortcut::SelectAll => self.ocr_select_all(ui),
                OcrEditorShortcut::Copy => self.handle_copy_shortcut(ui),
            }
            return;
        }
        let Some(action) = self.settings.shortcuts.resolve(key, control, shift, alt) else {
            return;
        };
        match action {
            ShortcutAction::Select => self.handle_tool_selected(ui, "select"),
            ShortcutAction::Crop => self.handle_tool_selected(ui, "crop"),
            ShortcutAction::Text => self.handle_tool_selected(ui, "text"),
            ShortcutAction::Rectangle => self.handle_shape_selected(ui, "rectangle"),
            ShortcutAction::Ellipse => self.handle_shape_selected(ui, "ellipse"),
            ShortcutAction::Arrow => self.handle_shape_selected(ui, "arrow"),
            ShortcutAction::Line => self.handle_shape_selected(ui, "line"),
            ShortcutAction::Freehand => self.handle_shape_selected(ui, "freehand"),
            ShortcutAction::Blur => self.handle_tool_selected(ui, "blur"),
            ShortcutAction::Pixelate => self.handle_tool_selected(ui, "pixelate"),
            ShortcutAction::DetectText => self.start_ocr(ui),
            ShortcutAction::Undo => self.handle_undo(ui),
            ShortcutAction::Redo => self.handle_redo(ui),
            ShortcutAction::Save => self.save_and_exit(ui),
            ShortcutAction::Copy => self.handle_copy_shortcut(ui),
            ShortcutAction::Delete => {
                self.prepare_action(ui);
                if self.document.delete_selected() {
                    self.render_and_update(ui, Some("Deleted selected annotation".to_owned()));
                } else {
                    self.refresh(ui, Some("Select an annotation to delete".to_owned()));
                }
            }
            ShortcutAction::Escape => self.handle_escape(ui),
            ShortcutAction::ZoomIn => self.zoom_in(ui),
            ShortcutAction::ZoomOut => self.zoom_out(ui),
            ShortcutAction::Fit => self.fit_view(ui),
        }
    }

    fn zoom_in(&mut self, ui: &AppWindow) {
        let width = self.view_width();
        let height = self.view_height();
        self.viewport
            .zoom_by(1.25, width, height, self.canvas_width, self.canvas_height);
        self.update_viewport_props(ui);
        self.sync_overlays(ui);
    }

    fn zoom_out(&mut self, ui: &AppWindow) {
        let width = self.view_width();
        let height = self.view_height();
        self.viewport
            .zoom_by(0.8, width, height, self.canvas_width, self.canvas_height);
        self.update_viewport_props(ui);
        self.sync_overlays(ui);
    }

    fn fit_view(&mut self, ui: &AppWindow) {
        self.close_popup(ui);
        self.viewport.fit();
        self.update_viewport_props(ui);
        self.sync_overlays(ui);
        self.set_status(ui, "Fit image to canvas", false);
    }

    fn parse_crop_aspect(aspect: &str) -> Result<Option<f32>, String> {
        match aspect {
            "free" => Ok(None),
            "16:9" => Ok(Some(16.0 / 9.0)),
            "4:3" => Ok(Some(4.0 / 3.0)),
            "1:1" => Ok(Some(1.0)),
            other => Err(format!("unknown crop aspect ratio `{other}`")),
        }
    }

    fn crop_aspect(&mut self, ui: &AppWindow, aspect: &str) {
        self.close_popup(ui);
        match Self::parse_crop_aspect(aspect) {
            Ok(ratio) => match self.document.set_crop_aspect(ratio) {
                Ok(true) => {
                    self.render_and_update(ui, Some(format!("Crop aspect set to {aspect}")))
                }
                Ok(false) => {
                    self.render_and_update(ui, Some(format!("Crop aspect set to {aspect}")));
                }
                Err(error) => self.report_error(ui, error),
            },
            Err(error) => self.report_error(ui, error),
        }
    }

    fn reset_crop(&mut self, ui: &AppWindow) {
        self.close_popup(ui);
        self.commit_pending_text(ui);
        if self.document.reset_crop() {
            self.render_and_update(ui, Some("Crop reset".to_owned()));
        } else {
            self.status_after_change(ui, Some("Crop already covers the full image".to_owned()));
        }
    }

    fn color_picked(&mut self, ui: &AppWindow, index: i32) {
        let Some(color) = usize::try_from(index)
            .ok()
            .and_then(|index| COLOR_PRESETS.get(index))
            .copied()
        else {
            return;
        };
        let kind = self.popup.open_kind();
        self.popup.close();
        self.sync_popup(ui);
        if self.text_editing.is_some() {
            self.update_text_draft_style(ui, |state| state.set_color(color));
            return;
        }
        match kind {
            Some(PopupKind::FillColor) => self.document.set_fill_color(color),
            _ => self.document.set_color(color),
        }
        if self.document.selected_index().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn fill_toggle(&mut self, ui: &AppWindow) {
        self.close_popup(ui);
        let current = self.effective_style().fill_enabled;
        self.document.set_fill_enabled(!current);
        if self.document.selected_index().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn stroke_step(&mut self, ui: &AppWindow, delta: f32) {
        let current = self.effective_style().stroke_width;
        self.document.set_stroke_width(current + delta);
        if self.document.selected_index().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn font_step(&mut self, ui: &AppWindow, delta: f32) {
        if self.update_text_draft_style(ui, |state| state.step_font_size(delta)) {
            return;
        }
        let current = self.effective_style().font_size;
        self.document.set_font_size(current + delta);
        if self.document.selected_text().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn font_bold_toggle(&mut self, ui: &AppWindow) {
        let next = !self.effective_style().font_bold;
        if self.update_text_draft_style(ui, |state| state.set_font_bold(next)) {
            return;
        }
        self.document.set_font_bold(next);
        if self.document.selected_text().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn font_italic_toggle(&mut self, ui: &AppWindow) {
        let next = !self.effective_style().font_italic;
        if self.update_text_draft_style(ui, |state| state.set_font_italic(next)) {
            return;
        }
        self.document.set_font_italic(next);
        if self.document.selected_text().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn opacity_step(&mut self, ui: &AppWindow, delta: f32) {
        let current = self.effective_style().opacity * 100.0;
        self.document.set_opacity((current + delta) / 100.0);
        if self.document.selected_index().is_some() {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn strength_step(&mut self, ui: &AppWindow, delta: f32) {
        let current = self.effective_style().effect_strength;
        self.document.set_effect_strength(current + delta);
        if self
            .document
            .selected_kind()
            .is_some_and(EditorTool::is_privacy)
        {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn set_text_align(&mut self, ui: &AppWindow, align: &str) {
        match align.parse::<TextAlign>() {
            Ok(align) => {
                if self.update_text_draft_style(ui, |state| state.set_text_align(align)) {
                    return;
                }
                self.document.set_text_align(align);
                if self.document.selected_text().is_some() {
                    self.render_and_update(ui, None);
                } else {
                    self.status_after_change(ui, None);
                }
            }
            Err(error) => self.report_error(ui, error),
        }
    }

    fn dimension_step(&mut self, ui: &AppWindow, dimension: &str, delta: f32) {
        let Some((width, height)) = self.document.selected_dimensions() else {
            return;
        };
        let (next_width, next_height) = match dimension {
            "width" => ((width + delta).clamp(2.0, 16384.0), height),
            "height" => (width, (height + delta).clamp(2.0, 16384.0)),
            _ => return,
        };
        if self.document.set_selected_size(next_width, next_height) {
            self.render_and_update(ui, None);
        } else {
            self.status_after_change(ui, None);
        }
    }

    fn ensure_ocr_tool(&mut self) -> bool {
        let mut changed = false;
        if self.document.tool() != EditorTool::Select {
            let was_crop = self.document.tool() == EditorTool::Crop;
            self.document.set_tool(EditorTool::Select);
            self.crop_session_baseline = None;
            if was_crop {
                self.viewport.fit();
            }
            changed = true;
        }
        self.document.select_annotation(None);
        changed
    }

    fn start_ocr(&mut self, ui: &AppWindow) {
        self.close_popup(ui);
        self.commit_pending_text(ui);
        if !self.settings.ocr_enabled {
            self.set_status(
                ui,
                "OCR is disabled in config ([ocr] enabled = false)",
                false,
            );
            return;
        }
        if self.ocr_phase == OcrPhase::Processing {
            self.set_status(ui, "OCR is already running", false);
            return;
        }
        self.cancel_gesture();
        self.start_ocr_target(ui, OcrTarget::FullImage);
    }

    fn ocr_select_region(&mut self, ui: &AppWindow) {
        if !self.settings.ocr_enabled {
            self.set_status(
                ui,
                "OCR is disabled in config ([ocr] enabled = false)",
                false,
            );
            return;
        }
        self.close_popup(ui);
        self.commit_pending_text(ui);
        self.cancel_gesture();
        self.exit_ocr_mode();
        self.ensure_ocr_tool();
        self.ocr_phase = OcrPhase::SelectingRegion;
        self.render_and_update(
            ui,
            Some("Drag to select an OCR region; release to recognize".to_owned()),
        );
    }

    fn ocr_scan_full(&mut self, ui: &AppWindow) {
        if !self.settings.ocr_enabled {
            self.set_status(
                ui,
                "OCR is disabled in config ([ocr] enabled = false)",
                false,
            );
            return;
        }
        self.close_popup(ui);
        self.commit_pending_text(ui);
        self.cancel_gesture();
        self.start_ocr_target(ui, OcrTarget::FullImage);
    }

    fn ocr_retry(&mut self, ui: &AppWindow) {
        if !self.settings.ocr_enabled {
            self.set_status(
                ui,
                "OCR is disabled in config ([ocr] enabled = false)",
                false,
            );
            return;
        }
        if let Some(target) = self.ocr_target {
            self.start_ocr_target(ui, target);
        } else {
            self.start_ocr(ui);
        }
    }

    fn ocr_select_all(&mut self, ui: &AppWindow) {
        let Some(layout) = self.ocr_layout.as_ref() else {
            return;
        };
        if layout.is_empty() {
            self.set_status(ui, "No recognized text to select", false);
            return;
        }
        let (start, end) = layout.all_range();
        self.ocr_selection = Some(OcrSelection::range(start, end));
        self.ocr_drag = None;
        self.ocr_phase = OcrPhase::Ready;
        let status = self.ocr_status();
        self.refresh(ui, Some(status));
    }

    fn start_ocr_target(&mut self, ui: &AppWindow, target: OcrTarget) {
        self.complete_ocr_ready_cleanup();
        let view_changed = self.ensure_ocr_tool();
        if view_changed {
            self.render_and_update(ui, None);
        }
        let revision = self.document.source_revision();
        let Some(target) = target.clamped_to(self.view_width(), self.view_height()) else {
            self.ocr_phase = OcrPhase::SelectingRegion;
            self.ocr_error = None;
            self.refresh(
                ui,
                Some("OCR region too small — drag a larger area".to_owned()),
            );
            return;
        };
        self.ocr_operation = self.ocr_operation.wrapping_add(1);
        let operation = self.ocr_operation;
        self.ocr_phase = OcrPhase::Processing;
        self.ocr_target = Some(target);
        self.ocr_region_drag = None;
        self.ocr_layout = None;
        self.ocr_selection = None;
        self.ocr_drag = None;
        self.ocr_error = None;
        self.ocr_result_revision = None;
        self.ocr_pending_revision = Some(revision);
        self.last_ocr_click = None;

        let cache_key = target.cache_key();
        if let Some(cached) = self.ocr_cache.get(revision, cache_key).cloned() {
            self.ocr_pending_revision = None;
            self.ocr_layout = Some(OcrTextLayout::from_document(&cached));
            self.ocr_phase = OcrPhase::Ready;
            self.ocr_result_revision = Some(revision);
            self.refresh(
                ui,
                Some("Using cached OCR result (source unchanged)".to_owned()),
            );
            return;
        }

        let snapshot = self.document.ocr_snapshot();
        let language = self.settings.ocr_language.clone();
        let language_label = language.to_string();
        let weak = ui.as_weak();
        self.update_chrome(ui);
        self.update_context_props(ui);
        self.sync_overlays(ui);
        let scope = if target.cache_key().is_some() {
            "region"
        } else {
            "image"
        };
        self.set_status(
            ui,
            format!("Recognizing {scope} text with {language_label}…"),
            false,
        );

        std::thread::spawn(move || {
            let options = OcrOptions::new(language);
            let service = OcrService::new(TesseractEngine::new(), WlCopyClipboard::new());
            let outcome = snapshot
                .render()
                .map_err(|error| error.to_string())
                .and_then(|raster| match target {
                    OcrTarget::FullImage => Ok(raster),
                    OcrTarget::Region(rect) => crop_raster_region(&raster, rect)
                        .ok_or_else(|| "failed to extract OCR region pixels".to_owned()),
                })
                .and_then(|raster| {
                    lugsnap_io::image::encode_png(&raster).map_err(|error| error.to_string())
                })
                .and_then(|png| {
                    EncodedImage::new(ImageFormat::Png, png).map_err(|error| error.to_string())
                })
                .and_then(|encoded| {
                    service
                        .recognize_encoded(&encoded, options)
                        .map_err(|error| error.to_string())
                })
                .and_then(|document| encode_document(&document));
            let (payload, error) = match outcome {
                Ok(payload) => (payload, String::new()),
                Err(error) => (String::new(), error),
            };
            let operation = i32::try_from(operation).unwrap_or(i32::MAX);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_ocr_finished(payload.into(), error.into(), operation);
                }
            });
        });
    }

    fn complete_ocr_ready_cleanup(&mut self) {
        self.ocr_phase = OcrPhase::Idle;
        self.ocr_target = None;
        self.ocr_region_drag = None;
        self.ocr_layout = None;
        self.ocr_selection = None;
        self.ocr_drag = None;
        self.ocr_error = None;
        self.ocr_pending_revision = None;
        self.ocr_result_revision = None;
        self.last_ocr_click = None;
    }

    fn handle_ocr_finished(&mut self, ui: &AppWindow, payload: &str, error: &str, operation: i32) {
        let Ok(callback_operation) = u64::try_from(operation) else {
            return;
        };
        let current_revision = self.document.source_revision();
        if callback_operation == self.ocr_operation
            && self.ocr_phase == OcrPhase::Processing
            && self
                .ocr_pending_revision
                .is_some_and(|pending| pending != current_revision)
        {
            self.ocr_pending_revision = None;
            self.ocr_phase = OcrPhase::Error;
            self.ocr_error =
                Some("Image changed while detecting text; press OCR to scan again".to_owned());
            self.ocr_target = None;
            self.update_chrome(ui);
            self.sync_overlays(ui);
            self.update_context_props(ui);
            self.set_status(
                ui,
                "Image changed while detecting text; press OCR to scan again",
                true,
            );
            return;
        }
        if !should_accept_ocr_result(
            callback_operation,
            self.ocr_operation,
            self.ocr_phase,
            self.ocr_pending_revision,
            current_revision,
        ) {
            return;
        }
        self.ocr_pending_revision = None;
        if !error.is_empty() {
            self.ocr_phase = OcrPhase::Error;
            self.ocr_error = Some(error.to_owned());
            self.update_chrome(ui);
            self.sync_overlays(ui);
            self.update_context_props(ui);
            self.report_error(ui, error);
            return;
        }
        let document = match decode_document(payload) {
            Ok(document) => document,
            Err(error) => {
                self.ocr_phase = OcrPhase::Error;
                self.ocr_error = Some(error.clone());
                self.update_chrome(ui);
                self.sync_overlays(ui);
                self.update_context_props(ui);
                self.report_error(ui, error);
                return;
            }
        };
        let Some(target) = self.ocr_target else {
            return;
        };
        let word_count: usize = document
            .blocks()
            .iter()
            .flat_map(|block| block.lines())
            .map(|line| line.words().len())
            .sum();
        let layout = OcrTextLayout::from_document(&document);
        let char_count = layout.glyph_count();
        self.ocr_cache
            .store(current_revision, target.cache_key(), document);
        self.ocr_layout = Some(layout);
        self.ocr_phase = OcrPhase::Ready;
        self.ocr_result_revision = Some(current_revision);
        self.ocr_selection = None;
        self.ocr_drag = None;
        self.ocr_error = None;
        self.last_ocr_click = None;
        self.refresh(
            ui,
            Some(if word_count == 0 {
                "No text detected".to_owned()
            } else {
                format!(
                    "Recognized {word_count} words ({char_count} characters); drag to select text, Ctrl+C copies"
                )
            }),
        );
    }

    fn ocr_clear(&mut self, ui: &AppWindow) {
        self.exit_ocr_mode();
        self.refresh(ui, Some("OCR cleared".to_owned()));
    }

    fn copy_text_to_clipboard(&mut self, ui: &AppWindow, text: &str, label: &str) {
        let text = text.to_owned();
        let label = label.to_owned();
        let weak = ui.as_weak();
        self.set_status(ui, "Copying text…", false);
        std::thread::spawn(move || {
            let service = OcrService::new(TesseractEngine::new(), WlCopyClipboard::new());
            let (ok, message) = match service.copy_text(&text) {
                Ok(()) => (true, label),
                Err(error) => (false, error.to_string()),
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_output_finished(ok, message.into(), false, false);
                }
            });
        });
    }

    fn handle_copy_shortcut(&mut self, ui: &AppWindow) {
        let action = copy_shortcut_action(self.ocr_phase, self.ocr_selected_text().is_some());
        match action {
            CopyShortcutAction::CopyImageAndExit => self.copy_and_exit(ui),
            CopyShortcutAction::CopyOcrText => self.ocr_copy_selection(ui),
            CopyShortcutAction::NoOcrTextSelected => {
                self.set_status(ui, "Select OCR text to copy", false);
            }
            CopyShortcutAction::OcrProcessing => {
                self.set_status(ui, "OCR is still processing; wait or press Esc", false);
            }
            CopyShortcutAction::OcrSelectingRegion => {
                self.set_status(ui, "Select an OCR region first", false);
            }
            CopyShortcutAction::OcrError => {
                self.set_status(ui, "OCR failed; retry or press Esc", false);
            }
        }
    }

    fn ocr_copy_selection(&mut self, ui: &AppWindow) {
        match self.ocr_selected_text() {
            Some(text) if !text.is_empty() => {
                self.copy_text_to_clipboard(ui, &text, "Copied selected OCR text")
            }
            _ => self.set_status(ui, "Select OCR text to copy", false),
        }
    }

    fn ocr_copy_all(&mut self, ui: &AppWindow) {
        let Some(layout) = self.ocr_layout.as_ref() else {
            return;
        };
        if layout.is_empty() {
            self.set_status(ui, "No recognized text to copy", false);
            return;
        }
        let text = layout.text().to_owned();
        self.copy_text_to_clipboard(ui, &text, "Copied all recognized text");
    }

    fn popup_toggle(&mut self, ui: &AppWindow, kind: &str) {
        let kind = match kind {
            "shapes" => PopupKind::Shapes,
            "more" => PopupKind::More,
            "text-color" => PopupKind::TextColor,
            "border-color" => PopupKind::BorderColor,
            "fill-color" => PopupKind::FillColor,
            _ => return,
        };
        self.popup.toggle(kind);
        self.sync_popup(ui);
    }

    fn popup_dismiss(&mut self, ui: &AppWindow) {
        if self.popup.handle_escape() {
            self.sync_popup(ui);
        }
    }

    fn popup_outside_down(&mut self, ui: &AppWindow) {
        if self.popup.handle_outside_click() {
            self.sync_popup(ui);
        }
    }

    fn popup_hover(&mut self, ui: &AppWindow, index: i32) {
        if let Ok(index) = usize::try_from(index) {
            self.popup.hover_item(index);
            ui.set_popup_focus(self.popup.focus_index().map_or(-1, |focus| focus as i32));
        }
    }

    fn popup_move(&mut self, ui: &AppWindow, delta: i32) {
        if delta >= 0 {
            self.popup.move_next();
        } else {
            self.popup.move_previous();
        }
        self.sync_popup(ui);
    }

    fn popup_click(&mut self, ui: &AppWindow, index: i32) {
        let action = usize::try_from(index)
            .ok()
            .and_then(|index| self.popup.click_item(index));
        self.sync_popup(ui);
        if let Some(action) = action {
            self.execute_context_action(ui, action);
        }
    }

    fn popup_activate(&mut self, ui: &AppWindow) {
        let action = self.popup.activate_focused();
        self.sync_popup(ui);
        if let Some(action) = action {
            self.execute_context_action(ui, action);
        }
    }

    fn context_menu_requested(&mut self, ui: &AppWindow, request: ContextMenuRequest) {
        if self.ocr_active() {
            self.refresh(ui, None);
            return;
        }
        self.commit_pending_text(ui);
        if self.cancel_gesture() {
            self.rerender_live(ui);
        }
        let point = self.canvas_to_view(request.x, request.y, true);
        let target = if self.ocr_active() {
            ContextTarget::None
        } else if let Some(point) = point {
            match self.document.annotation_at(point.x, point.y) {
                Some(index) => {
                    self.document.select_annotation(Some(index));
                    if self.document.selected_text().is_some() {
                        ContextTarget::Text
                    } else {
                        ContextTarget::Annotation
                    }
                }
                None => ContextTarget::None,
            }
        } else {
            ContextTarget::None
        };
        let crop_active = !self.document.crop_is_full();
        let can_deselect = self.document.selected_index().is_some();
        self.popup
            .open_context_menu(target, crop_active, can_deselect);
        let menu_height = context_menu_height(self.popup.items().len());
        let usable_height = (request.window_height - BOTTOM_CHROME_HEIGHT).max(0.0);
        let (placed_x, placed_y) = place_menu(
            request.abs_x,
            request.abs_y,
            request.window_width,
            usable_height,
            MENU_WIDTH,
            menu_height,
        );
        self.popup.set_origin(placed_x, placed_y);
        self.sync_popup(ui);
        self.update_context_props(ui);
    }

    fn execute_context_action(&mut self, ui: &AppWindow, action: ContextAction) {
        match action {
            ContextAction::EditText => {
                if let Some(index) = self.document.selected_index()
                    && self.document.selected_text().is_some()
                {
                    self.begin_text_existing(ui, index);
                } else {
                    self.set_status(ui, "Right-click a text annotation to edit it", false);
                }
            }
            ContextAction::Delete => {
                if self.document.delete_selected() {
                    self.render_and_update(ui, Some("Deleted selected annotation".to_owned()));
                } else {
                    self.refresh(ui, Some("No annotation selected".to_owned()));
                }
            }
            ContextAction::Deselect => {
                self.document.select_annotation(None);
                self.refresh(ui, None);
            }
            ContextAction::FitImage => self.fit_view(ui),
            ContextAction::ResetCrop => self.reset_crop(ui),
            ContextAction::CopyImage => self.copy_and_exit(ui),
            ContextAction::SaveAndExit => self.save_and_exit(ui),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BottomContext {
    Crop,
    Select,
    Ocr,
    Text,
    Shape,
    Effect,
}

impl BottomContext {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Crop => "crop",
            Self::Select => "select",
            Self::Ocr => "ocr",
            Self::Text => "text",
            Self::Shape => "shape",
            Self::Effect => "effect",
        }
    }

    fn label(self, tool: EditorTool, selected: Option<EditorTool>) -> &'static str {
        match self {
            Self::Crop => "Crop",
            Self::Select => "Select",
            Self::Ocr => "OCR",
            Self::Text => "Text",
            Self::Shape => selected
                .filter(|kind| kind.is_shape())
                .unwrap_or(tool)
                .label(),
            Self::Effect => selected
                .filter(|kind| kind.is_privacy())
                .unwrap_or(tool)
                .label(),
        }
    }
}

fn bottom_context(
    tool: EditorTool,
    selected: Option<EditorTool>,
    ocr_active: bool,
) -> BottomContext {
    if tool == EditorTool::Crop {
        return BottomContext::Crop;
    }
    match selected {
        Some(EditorTool::Text) => return BottomContext::Text,
        Some(kind) if kind.is_shape() => return BottomContext::Shape,
        Some(kind) if kind.is_privacy() => return BottomContext::Effect,
        _ => {}
    }
    match tool {
        EditorTool::Text => BottomContext::Text,
        EditorTool::Select if ocr_active => BottomContext::Ocr,
        EditorTool::Select => BottomContext::Select,
        tool if tool.is_shape() => BottomContext::Shape,
        _ => BottomContext::Effect,
    }
}

fn shape_fillable(tool: EditorTool, selected: Option<EditorTool>) -> bool {
    let kind = selected.filter(|kind| kind.is_shape()).unwrap_or(tool);
    matches!(kind, EditorTool::Rectangle | EditorTool::Ellipse)
}

fn rect_to_bounds(rect: Rect) -> Bounds {
    Bounds {
        x: rect.x() as f32,
        y: rect.y() as f32,
        width: rect.width() as f32,
        height: rect.height() as f32,
    }
}

fn apply_shape_tool(document: &mut EditorDocument, tool: &str) -> Result<EditorTool, String> {
    let parsed = tool
        .parse::<EditorTool>()
        .map_err(|error| error.to_string())?;
    if !parsed.is_shape() {
        return Err("shape selection must be a shape tool".to_owned());
    }
    document.set_tool(parsed);
    document.select_annotation(None);
    Ok(parsed)
}

fn color_index(color: [u8; 4]) -> i32 {
    COLOR_PRESETS
        .iter()
        .position(|preset| *preset == color)
        .map_or(-1, |index| index as i32)
}

fn slint_color(color: [u8; 4]) -> Color {
    Color::from_argb_u8(color[3], color[0], color[1], color[2])
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(limit).collect();
    result.push('…');
    result
}

fn hide_window(ui: &AppWindow) {
    if let Err(error) = ui.hide() {
        eprintln!("error: failed to hide editor window: {error}");
    }
}

fn raster_to_slint(raster: &RasterImage) -> SlintImage {
    let mut buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::new(raster.width(), raster.height());
    buffer.make_mut_bytes().copy_from_slice(raster.rgba());
    SlintImage::from_rgba8(buffer)
}

/// Creates the Slint editor window with the app identity and version set.
pub(crate) fn create_editor_ui() -> Result<AppWindow, DesktopError> {
    let ui = AppWindow::new().map_err(|error| DesktopError::Platform(error.to_string()))?;
    slint::set_xdg_app_id(APP_ID).map_err(|error| {
        DesktopError::Platform(format!("failed to set application id: {error}"))
    })?;
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    Ok(ui)
}

/// Applies per-session image names, output path, hints, and theme to the UI.
pub(crate) fn configure_editor_ui(
    ui: &AppWindow,
    name: &str,
    output: Option<&Path>,
    settings: &DesktopSettings,
) {
    ui.set_image_name(name.into());
    ui.set_output_path(
        output
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into(),
    );
    ui.set_preview_visible(false);
    ui.set_selection_visible(false);
    ui.set_selection_handles_visible(false);
    ui.set_crop_visible(false);
    ui.set_show_unsaved(false);
    ui.set_show_toolbar(settings.show_toolbar);
    let hint = |action: ShortcutAction| {
        settings
            .shortcuts
            .chord_for(action)
            .map(ToString::to_string)
            .unwrap_or_else(|| action.default_binding().to_owned())
    };
    ui.set_hint_select(hint(ShortcutAction::Select).into());
    ui.set_hint_crop(hint(ShortcutAction::Crop).into());
    ui.set_hint_detect_text(hint(ShortcutAction::DetectText).into());
    ui.set_hint_rectangle(hint(ShortcutAction::Rectangle).into());
    ui.set_hint_ellipse(hint(ShortcutAction::Ellipse).into());
    ui.set_hint_arrow(hint(ShortcutAction::Arrow).into());
    ui.set_hint_line(hint(ShortcutAction::Line).into());
    ui.set_hint_freehand(hint(ShortcutAction::Freehand).into());
    ui.set_hint_text(hint(ShortcutAction::Text).into());
    ui.set_hint_blur(hint(ShortcutAction::Blur).into());
    ui.set_hint_pixelate(hint(ShortcutAction::Pixelate).into());
    ui.set_hint_undo(hint(ShortcutAction::Undo).into());
    ui.set_hint_redo(hint(ShortcutAction::Redo).into());
    ui.set_hint_save(hint(ShortcutAction::Save).into());
    ui.set_hint_copy(hint(ShortcutAction::Copy).into());
    ui.set_hint_escape(hint(ShortcutAction::Escape).into());
    ui.set_theme_mode(match settings.theme {
        ThemePreference::System => 0,
        ThemePreference::Dark => 1,
        ThemePreference::Light => 2,
    });
    ui.global::<Theme>().set_mode(match settings.theme {
        ThemePreference::System => 0,
        ThemePreference::Dark => 1,
        ThemePreference::Light => 2,
    });
}

/// Shows the editor window and applies its requested fullscreen mode.
pub(crate) fn show_editor_window(ui: &AppWindow, fullscreen: bool) -> Result<(), DesktopError> {
    ui.show()
        .map_err(|error| DesktopError::Platform(error.to_string()))?;
    if !fullscreen {
        ui.window().set_fullscreen(false);
        return Ok(());
    }
    // Wayland ignores a fullscreen request made before the surface maps. The
    // exact map timing varies; apply at 50 ms and retry twice more (110/170 ms)
    // so fullscreen is reliable without always paying the old 200 ms delay.
    let weak = ui.as_weak();
    slint::invoke_from_event_loop(move || {
        fn apply_delayed(weak: slint::Weak<AppWindow>, delay_ms: u64, remaining: u32) {
            slint::Timer::single_shot(std::time::Duration::from_millis(delay_ms), move || {
                if let Some(ui) = weak.upgrade() {
                    ui.window().set_fullscreen(true);
                    if remaining > 1 {
                        apply_delayed(weak, 60, remaining - 1);
                    }
                }
            });
        }
        apply_delayed(weak, 50, 3);
    })
    .map_err(|error| DesktopError::Platform(error.to_string()))?;
    Ok(())
}

/// Wires all Slint callbacks once to a replaceable controller slot.
pub(crate) fn wire_ui_callbacks(ui: &AppWindow, controller: Rc<RefCell<EditorController>>) {
    macro_rules! wire_ui {
        ($callback:ident, |$ui:ident $(, $arg:ident : $ty:ty)*| { $method:ident ( $($call:expr),* ) }) => {
            wire_ui!($callback, |$ui $(, $arg: $ty)*| $method($($call),*));
        };
        ($callback:ident, |$ui:ident $(, $arg:ident : $ty:ty)*| $method:ident ( $($call:expr),* )) => {{
            let controller = Rc::clone(&controller);
            let weak = ui.as_weak();
            ui.$callback(move |$($arg: $ty),*| {
                if let Some($ui) = weak.upgrade() {
                    controller.borrow_mut().$method(&$ui, $($call),*);
                }
            });
        }};
    }

    wire_ui!(
        on_canvas_pointer,
        |ui, kind: slint::SharedString, x: f32, y: f32, width: f32, height: f32| handle_pointer(
            kind.as_str(),
            x,
            y,
            width,
            height
        )
    );
    wire_ui!(
        on_canvas_scrolled,
        |ui, delta: f32, x: f32, y: f32, _width: f32, _height: f32| handle_scroll(delta, x, y)
    );
    wire_ui!(on_canvas_size, |ui, width: f32, height: f32| {
        handle_canvas_size(width, height)
    });
    wire_ui!(on_tool_selected, |ui, tool: slint::SharedString| {
        handle_tool_selected(tool.as_str())
    });
    wire_ui!(on_shape_selected, |ui, tool: slint::SharedString| {
        handle_shape_selected(tool.as_str())
    });
    wire_ui!(on_undo, |ui| handle_undo());
    wire_ui!(on_redo, |ui| handle_redo());
    wire_ui!(on_save, |ui| save_and_exit());
    wire_ui!(on_copy_image, |ui| copy_and_exit());
    wire_ui!(
        on_output_finished,
        |ui, ok: bool, message: slint::SharedString, close: bool, mark_saved: bool| {
            handle_output_finished(ok, message.as_str(), close, mark_saved)
        }
    );
    wire_ui!(on_close_requested, |ui| handle_close_button());
    wire_ui!(on_key_event, |ui,
                            key: slint::SharedString,
                            control: bool,
                            shift: bool,
                            alt: bool| {
        handle_key(key.as_str(), control, shift, alt)
    });
    wire_ui!(on_confirm_save, |ui| handle_confirm_save());
    wire_ui!(on_confirm_discard, |ui| handle_confirm_discard());
    wire_ui!(on_confirm_cancel, |ui| handle_confirm_cancel());
    wire_ui!(on_inline_text_edited, |ui, text: slint::SharedString| {
        handle_inline_text_edited(text.as_str())
    });
    wire_ui!(on_inline_cancel, |ui| commit_text_editing(
        TextCommitPolicy::Escape
    ));
    wire_ui!(on_color_picked, |ui, index: i32| color_picked(index));
    wire_ui!(on_fill_toggle, |ui| fill_toggle());
    wire_ui!(on_stroke_step, |ui, delta: f32| stroke_step(delta));
    wire_ui!(on_font_step, |ui, delta: f32| font_step(delta));
    wire_ui!(on_font_bold_toggle, |ui| font_bold_toggle());
    wire_ui!(on_font_italic_toggle, |ui| font_italic_toggle());
    wire_ui!(on_opacity_step, |ui, delta: f32| opacity_step(delta));
    wire_ui!(on_strength_step, |ui, delta: f32| strength_step(delta));
    wire_ui!(on_set_text_align, |ui, align: slint::SharedString| {
        set_text_align(align.as_str())
    });
    wire_ui!(
        on_dimension_step,
        |ui, dimension: slint::SharedString, delta: f32| dimension_step(dimension.as_str(), delta)
    );
    wire_ui!(on_crop_aspect, |ui, aspect: slint::SharedString| {
        crop_aspect(aspect.as_str())
    });
    wire_ui!(on_reset_crop, |ui| reset_crop());
    wire_ui!(on_detect_text, |ui| start_ocr());
    wire_ui!(on_ocr_select_region, |ui| ocr_select_region());
    wire_ui!(on_ocr_select_all, |ui| ocr_select_all());
    wire_ui!(on_ocr_scan_full, |ui| ocr_scan_full());
    wire_ui!(on_ocr_retry, |ui| ocr_retry());
    wire_ui!(on_ocr_clear, |ui| ocr_clear());
    wire_ui!(on_ocr_copy_selection, |ui| ocr_copy_selection());
    wire_ui!(on_ocr_copy_all, |ui| ocr_copy_all());
    wire_ui!(
        on_ocr_finished,
        |ui, payload: slint::SharedString, error: slint::SharedString, operation: i32| {
            handle_ocr_finished(payload.as_str(), error.as_str(), operation)
        }
    );
    wire_ui!(on_fit_view, |ui| fit_view());
    wire_ui!(on_zoom_in, |ui| zoom_in());
    wire_ui!(on_zoom_out, |ui| zoom_out());
    wire_ui!(on_popup_toggle, |ui, kind: slint::SharedString| {
        popup_toggle(kind.as_str())
    });
    wire_ui!(on_popup_dismiss, |ui| popup_dismiss());
    wire_ui!(on_popup_outside_down, |ui| popup_outside_down());
    wire_ui!(on_popup_hover, |ui, index: i32| popup_hover(index));
    wire_ui!(on_popup_click, |ui, index: i32| popup_click(index));
    wire_ui!(on_popup_move, |ui, delta: i32| popup_move(delta));
    wire_ui!(on_popup_activate, |ui| popup_activate());
    wire_ui!(
        on_context_menu_requested,
        |ui, x: f32, y: f32, abs_x: f32, abs_y: f32, window_w: f32, window_h: f32| {
            context_menu_requested(ContextMenuRequest {
                x,
                y,
                abs_x,
                abs_y,
                window_width: window_w,
                window_height: window_h,
            })
        }
    );

    ui.window().on_close_requested({
        let controller = Rc::clone(&controller);
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else {
                return CloseRequestResponse::HideWindow;
            };
            controller.borrow_mut().request_close(&ui)
        }
    });
}

/// Creates the Slint editor window, wires callbacks, and runs a one-shot session.
pub fn run_editor(
    raster: RasterImage,
    name: String,
    options: &EditorOpenOptions,
    settings: DesktopSettings,
) -> Result<(), DesktopError> {
    let ui = create_editor_ui()?;
    configure_editor_ui(&ui, &name, options.output.as_deref(), &settings);
    let controller = Rc::new(RefCell::new(EditorController::new(
        raster, name, options, settings,
    )));
    controller
        .borrow_mut()
        .set_session_end(Box::new(|_outcome| {
            let _ = slint::quit_event_loop();
        }));
    controller
        .borrow_mut()
        .render_and_update(&ui, Some("Ready".to_owned()));
    wire_ui_callbacks(&ui, Rc::clone(&controller));
    show_editor_window(&ui, options.fullscreen)?;
    slint::run_event_loop_until_quit().map_err(|error| DesktopError::Platform(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_aspect_labels_round_trip() {
        assert_eq!(EditorController::parse_crop_aspect("free"), Ok(None));
        assert_eq!(
            EditorController::parse_crop_aspect("16:9"),
            Ok(Some(16.0 / 9.0))
        );
        assert_eq!(
            EditorController::parse_crop_aspect("4:3"),
            Ok(Some(4.0 / 3.0))
        );
        assert_eq!(EditorController::parse_crop_aspect("1:1"), Ok(Some(1.0)));
        assert!(EditorController::parse_crop_aspect("bogus").is_err());
    }

    #[test]
    fn color_presets_map_to_indices() {
        for (index, color) in COLOR_PRESETS.iter().enumerate() {
            assert_eq!(color_index(*color), index as i32);
        }
        assert_eq!(color_index([1, 2, 3, 4]), -1);
    }

    fn tiny_document() -> EditorDocument {
        let raster = RasterImage::new(8, 8, vec![0; 8 * 8 * 4]).expect("raster");
        EditorDocument::new(raster)
    }

    #[test]
    fn choosing_a_shape_preserves_default_fill_style() {
        let mut doc = tiny_document();
        doc.set_fill_enabled(true);
        doc.set_fill_color([10, 20, 30, 255]);
        doc.set_color([255, 0, 0, 255]);

        assert_eq!(
            apply_shape_tool(&mut doc, "rectangle").expect("rectangle"),
            EditorTool::Rectangle
        );
        assert!(doc.style().fill_enabled);
        assert_eq!(doc.style().fill_color, [10, 20, 30, 255]);
        assert_eq!(doc.style().color, [255, 0, 0, 255]);

        assert!(apply_shape_tool(&mut doc, "ellipse").is_ok());
        assert!(doc.style().fill_enabled);
        assert_eq!(doc.tool(), EditorTool::Ellipse);
        assert!(apply_shape_tool(&mut doc, "select").is_err());
        assert!(apply_shape_tool(&mut doc, "arrow").is_ok());
        assert!(doc.style().fill_enabled);
    }

    #[test]
    fn bottom_context_prefers_selection_and_handles_ocr_interplay() {
        use BottomContext::*;
        assert_eq!(
            bottom_context(EditorTool::Crop, Some(EditorTool::Rectangle), true),
            Crop
        );
        assert_eq!(
            bottom_context(EditorTool::Select, Some(EditorTool::Rectangle), true),
            Shape
        );
        assert_eq!(
            bottom_context(EditorTool::Select, Some(EditorTool::Text), true),
            Text
        );
        assert_eq!(bottom_context(EditorTool::Select, None, true), Ocr);
        assert_eq!(bottom_context(EditorTool::Select, None, false), Select);
        assert_eq!(bottom_context(EditorTool::Rectangle, None, false), Shape);
        assert_eq!(bottom_context(EditorTool::Blur, None, false), Effect);
        assert_eq!(
            Shape.label(EditorTool::Select, Some(EditorTool::Rectangle)),
            "Rectangle"
        );
        assert_eq!(Shape.label(EditorTool::Rectangle, None), "Rectangle");
        assert_eq!(Effect.label(EditorTool::Pixelate, None), "Pixelate");
        assert_eq!(Ocr.label(EditorTool::Select, None), "OCR");
    }

    #[test]
    fn ctrl_c_prefers_ocr_text_and_never_exits_while_ocr_active() {
        use CopyShortcutAction::*;
        assert_eq!(
            copy_shortcut_action(OcrPhase::Idle, false),
            CopyImageAndExit
        );
        assert_eq!(copy_shortcut_action(OcrPhase::Idle, true), CopyImageAndExit);
        assert_eq!(copy_shortcut_action(OcrPhase::Ready, true), CopyOcrText);
        assert_eq!(
            copy_shortcut_action(OcrPhase::Ready, false),
            NoOcrTextSelected
        );
        assert_eq!(
            copy_shortcut_action(OcrPhase::SelectingText, true),
            CopyOcrText
        );
        assert_eq!(
            copy_shortcut_action(OcrPhase::Processing, true),
            OcrProcessing
        );
        assert_eq!(
            copy_shortcut_action(OcrPhase::SelectingRegion, true),
            OcrSelectingRegion
        );
        assert_eq!(copy_shortcut_action(OcrPhase::Error, false), OcrError);
    }

    #[test]
    fn ocr_editor_shortcuts_require_ctrl_and_do_not_capture_plain_keys() {
        assert_eq!(
            ocr_editor_shortcut("a", true, false, false),
            Some(OcrEditorShortcut::SelectAll)
        );
        assert_eq!(
            ocr_editor_shortcut("C", true, false, false),
            Some(OcrEditorShortcut::Copy)
        );
        assert_eq!(ocr_editor_shortcut("c", false, false, false), None);
        assert_eq!(ocr_editor_shortcut("a", false, false, false), None);
        assert_eq!(ocr_editor_shortcut("c", true, false, true), None);
        assert_eq!(ocr_editor_shortcut("a", true, true, false), None);
    }

    #[test]
    fn fill_controls_only_apply_to_rectangle_and_ellipse() {
        assert!(shape_fillable(EditorTool::Rectangle, None));
        assert!(shape_fillable(
            EditorTool::Select,
            Some(EditorTool::Ellipse)
        ));
        assert!(!shape_fillable(EditorTool::Arrow, None));
        assert!(!shape_fillable(EditorTool::Select, Some(EditorTool::Arrow)));
        assert!(!shape_fillable(EditorTool::Freehand, None));
    }
}
