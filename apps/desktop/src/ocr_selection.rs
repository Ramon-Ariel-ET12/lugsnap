//! Read-only text layout and range selection for recognized OCR text.
//!
//! Recognized text is flattened into a logical reading-order string of glyph
//! and whitespace units. Selection is stored as anchor/focus insertion
//! boundaries, like a text editor, not as selected graphic objects.

use lugsnap_core::domain::{OcrDocument, OcrWord, Rect};
use lugsnap_editor::{Bounds, Point};

/// One unit in the selectable OCR text stream.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UnitKind {
    Glyph,
    Space,
    LineBreak,
    ParagraphBreak,
}

#[derive(Debug, Clone)]
struct TextUnit {
    text: String,
    bbox: Option<Rect>,
    kind: UnitKind,
}

#[derive(Debug, Clone)]
struct LineGroup {
    bbox: Rect,
    glyph_units: Vec<usize>,
}

#[derive(Debug, Clone)]
struct WordSpan {
    bbox: Rect,
    glyph_units: Vec<usize>,
}

/// Flattened, read-only text representation of an OCR document.
#[derive(Debug, Clone, Default)]
pub struct OcrTextLayout {
    units: Vec<TextUnit>,
    lines: Vec<LineGroup>,
    words: Vec<WordSpan>,
    text: String,
}

impl OcrTextLayout {
    /// Builds a logical text layout preserving reading order, word spacing,
    /// line breaks, and paragraph separation.
    pub fn from_document(document: &OcrDocument) -> Self {
        let mut units: Vec<TextUnit> = Vec::new();
        let mut lines: Vec<LineGroup> = Vec::new();
        let mut words: Vec<WordSpan> = Vec::new();
        let mut line_index: Option<(usize, usize, usize)> = None; // (units line index, block, line)
        let mut previous_block: Option<usize> = None;
        let mut previous_line: Option<(usize, usize)> = None;
        let mut previous_word: Option<&OcrWord> = None;

        for (block_index, block) in document.blocks().iter().enumerate() {
            for (line_index_in_block, line) in block.lines().iter().enumerate() {
                let current_line = (block_index, line_index_in_block);
                for (word_index, word) in line.words().iter().enumerate() {
                    let glyph_texts: Vec<(&str, Rect, Option<usize>)> =
                        if word.characters().is_empty() {
                            vec![(word.text(), word.bounding_box(), None)]
                        } else {
                            word.characters()
                                .iter()
                                .enumerate()
                                .map(|(index, character)| {
                                    (character.text(), character.bounding_box(), Some(index))
                                })
                                .collect()
                        };
                    let Some(first_glyph) = glyph_texts.first() else {
                        continue;
                    };
                    if first_glyph.0.is_empty() {
                        continue;
                    }

                    if let (Some(previous_line_key), Some(previous_word)) =
                        (previous_line, previous_word)
                    {
                        if previous_block != Some(block_index) {
                            units.push(TextUnit {
                                text: "\n\n".to_owned(),
                                bbox: None,
                                kind: UnitKind::ParagraphBreak,
                            });
                        } else if previous_line_key != current_line {
                            units.push(TextUnit {
                                text: "\n".to_owned(),
                                bbox: None,
                                kind: UnitKind::LineBreak,
                            });
                        } else {
                            let previous_last = previous_word.text().chars().last();
                            let next_first = first_glyph.0.chars().next();
                            if !attaches_without_space(previous_last, next_first) {
                                units.push(TextUnit {
                                    text: " ".to_owned(),
                                    bbox: None,
                                    kind: UnitKind::Space,
                                });
                            }
                        }
                    }
                    previous_block = Some(block_index);
                    previous_line = Some(current_line);
                    previous_word = Some(word);

                    // Ensure a line group exists for this visual line.
                    let group_index = match line_index {
                        Some((index, group_block, group_line))
                            if group_block == block_index && group_line == line_index_in_block =>
                        {
                            index
                        }
                        _ => {
                            let index = lines.len();
                            lines.push(LineGroup {
                                bbox: line.bounding_box(),
                                glyph_units: Vec::new(),
                            });
                            line_index = Some((index, block_index, line_index_in_block));
                            index
                        }
                    };
                    let mut word_glyph_units = Vec::new();
                    for (text, bbox, character) in glyph_texts {
                        if text.trim().is_empty() {
                            continue;
                        }
                        let unit_index = units.len();
                        let _ = (word_index, character);
                        units.push(TextUnit {
                            text: text.to_owned(),
                            bbox: Some(bbox),
                            kind: UnitKind::Glyph,
                        });
                        word_glyph_units.push(unit_index);
                        lines[group_index].glyph_units.push(unit_index);
                    }
                    if !word_glyph_units.is_empty() {
                        words.push(WordSpan {
                            bbox: word.bounding_box(),
                            glyph_units: word_glyph_units,
                        });
                    }
                }
            }
        }

        let mut text = String::new();
        for unit in &units {
            text.push_str(&unit.text);
        }
        Self {
            units,
            lines,
            words,
            text,
        }
    }

    /// Complete canonical recognized text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether no recognized text exists.
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    /// Total number of recognized glyph units.
    pub fn glyph_count(&self) -> usize {
        self.units
            .iter()
            .filter(|unit| matches!(unit.kind, UnitKind::Glyph))
            .count()
    }

    /// Word regions for the subtle scanned-text highlight overlay.
    pub fn word_rects(&self) -> Vec<Rect> {
        self.words.iter().map(|word| word.bbox).collect()
    }

    /// Maps a document-space point to the nearest text insertion boundary.
    ///
    /// Clicks inside a glyph choose before/after based on the glyph center.
    /// Clicks in whitespace map to the nearest boundary on the nearest line;
    /// clicks far from any text return `None`.
    pub fn boundary_at(&self, point: Point) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let mut containing: Option<(usize, Rect)> = None;
        for (unit_index, unit) in self.units.iter().enumerate().rev() {
            let UnitKind::Glyph = unit.kind else {
                continue;
            };
            let Some(rect) = unit.bbox else {
                continue;
            };
            if point_in_rect(point, rect) {
                containing = Some((unit_index, rect));
                break;
            }
        }
        if let Some((unit_index, rect)) = containing {
            let center = rect.x() as f32 + rect.width() as f32 / 2.0;
            return Some(if point.x < center {
                unit_index
            } else {
                unit_index + 1
            });
        }

        let line = self.nearest_line(point)?;
        let glyphs = &line.glyph_units;
        if glyphs.is_empty() {
            return None;
        }
        let first_rect = self.units[*glyphs.first()?].bbox?;
        if point.x <= first_rect.x() as f32 {
            return Some(*glyphs.first()?);
        }
        let last_unit = *glyphs.last()?;
        let last_rect = self.units[last_unit].bbox?;
        if point.x >= (last_rect.x() + last_rect.width() as i32) as f32 {
            return Some(last_unit + 1);
        }

        let mut best: Option<(f32, usize)> = None;
        for &unit_index in glyphs {
            let Some(rect) = self.units[unit_index].bbox else {
                continue;
            };
            let left = rect.x() as f32;
            let right = (rect.x() + rect.width() as i32) as f32;
            let left_distance = (point.x - left).abs();
            let right_distance = (point.x - right).abs();
            for (distance, boundary) in [
                (left_distance, unit_index),
                (right_distance, unit_index + 1),
            ] {
                if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                    best = Some((distance, boundary));
                }
            }
        }
        best.map(|(_, boundary)| boundary)
    }

    /// Finds the recognized word containing or nearest to a point.
    pub fn word_range_at(&self, point: Point) -> Option<(usize, usize)> {
        if self.words.is_empty() {
            return None;
        }
        let mut best: Option<(f32, usize)> = None;
        for (index, word) in self.words.iter().enumerate() {
            let distance = distance_to_rect(point, word.bbox);
            if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                best = Some((distance, index));
            }
        }
        let (distance, word_index) = best?;
        let word = &self.words[word_index];
        let tolerance = (word.bbox.height() as f32 * 1.5).max(16.0);
        if distance > tolerance {
            return None;
        }
        let start = *word.glyph_units.first()?;
        let end = *word.glyph_units.last()? + 1;
        Some((start, end))
    }

    /// Finds the recognized line containing or nearest to a point.
    pub fn line_range_at(&self, point: Point) -> Option<(usize, usize)> {
        let line = self.nearest_line(point)?;
        let start = *line.glyph_units.first()?;
        let end = *line.glyph_units.last()? + 1;
        Some((start, end))
    }

    /// Full-document selection range.
    pub fn all_range(&self) -> (usize, usize) {
        (0, self.units.len())
    }

    /// Text between two insertion boundaries, preserving natural whitespace.
    ///
    /// Whitespace-only ranges return `None` so an invisible selection can
    /// never be copied as a stray space/newline.
    pub fn text_between(&self, anchor: usize, focus: usize) -> Option<String> {
        let (start, end) = normalized_boundaries(anchor, focus, self.units.len());
        if start == end {
            return None;
        }
        let glyphs = self.units[start..end]
            .iter()
            .filter(|unit| matches!(unit.kind, UnitKind::Glyph))
            .count();
        if glyphs == 0 {
            return None;
        }
        let mut text = String::new();
        for unit in &self.units[start..end] {
            text.push_str(&unit.text);
        }
        (!text.is_empty()).then_some(text)
    }

    /// Number of glyph units between two insertion boundaries.
    pub fn glyph_count_between(&self, anchor: usize, focus: usize) -> usize {
        let (start, end) = normalized_boundaries(anchor, focus, self.units.len());
        self.units[start..end]
            .iter()
            .filter(|unit| matches!(unit.kind, UnitKind::Glyph))
            .count()
    }

    /// Visual highlight rectangles for the selected range. Glyphs on the same
    /// line are merged into a native-looking continuous selection band.
    pub fn selection_rects(&self, anchor: usize, focus: usize) -> Vec<Rect> {
        let (start, end) = normalized_boundaries(anchor, focus, self.units.len());
        let mut rects = Vec::new();
        for line in &self.lines {
            let mut selected: Vec<Rect> = Vec::new();
            for &unit_index in &line.glyph_units {
                if unit_index >= start
                    && unit_index < end
                    && let Some(rect) = self.units[unit_index].bbox
                {
                    selected.push(rect);
                }
            }
            if let Some(merged) = union_rects(selected.into_iter()) {
                rects.push(merged);
            }
        }
        rects
    }

    /// Caret rectangle at an insertion boundary, if adjacent to glyphs.
    pub fn caret_rect(&self, boundary: usize) -> Option<Rect> {
        if self.units.is_empty() {
            return None;
        }
        let boundary = boundary.min(self.units.len());
        let next = self
            .units
            .iter()
            .enumerate()
            .skip(boundary)
            .find(|(_, unit)| matches!(unit.kind, UnitKind::Glyph));
        if let Some((index, unit)) = next
            && let Some(rect) = unit.bbox
            && (index == boundary || self.units[boundary..index].iter().all(is_inline_space))
        {
            return Rect::new(rect.x(), rect.y(), 1, rect.height()).ok();
        }
        let previous = self
            .units
            .iter()
            .enumerate()
            .take(boundary)
            .rev()
            .find(|(_, unit)| matches!(unit.kind, UnitKind::Glyph))
            .map(|(_, unit)| unit);
        if let Some(unit) = previous
            && let Some(rect) = unit.bbox
        {
            let x = rect
                .x()
                .saturating_add(rect.width() as i32)
                .saturating_sub(1);
            return Rect::new(x, rect.y(), 1, rect.height()).ok();
        }
        None
    }

    fn nearest_line(&self, point: Point) -> Option<&LineGroup> {
        let mut best: Option<(f32, &LineGroup)> = None;
        for line in &self.lines {
            if line.glyph_units.is_empty() {
                continue;
            }
            let distance = distance_to_rect(point, line.bbox);
            let tolerance = (line.bbox.height() as f32 * 1.6).max(18.0);
            if distance <= tolerance
                && best.is_none_or(|(best_distance, _)| distance < best_distance)
            {
                best = Some((distance, line));
            }
        }
        best.map(|(_, line)| line)
    }
}

fn is_inline_space(unit: &TextUnit) -> bool {
    matches!(unit.kind, UnitKind::Space)
}

fn normalized_boundaries(anchor: usize, focus: usize, unit_count: usize) -> (usize, usize) {
    let a = anchor.min(unit_count);
    let b = focus.min(unit_count);
    if a <= b { (a, b) } else { (b, a) }
}

fn attaches_without_space(previous_last: Option<char>, next_first: Option<char>) -> bool {
    if previous_last.is_some_and(is_cjk) || next_first.is_some_and(is_cjk) {
        return true;
    }
    let closing = matches!(
        next_first,
        Some(
            ',' | '.'
                | ';'
                | ':'
                | '!'
                | '?'
                | ')'
                | ']'
                | '}'
                | '%'
                | '°'
                | '…'
                | '/'
                | '»'
                | '”'
                | '’'
        )
    );
    let opening = matches!(
        previous_last,
        Some('(' | '[' | '{' | '“' | '‘' | '«' | '"' | '\'')
    );
    closing || opening
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3040..=0x30ff // Hiragana + Katakana
            | 0x3400..=0x4dbf // CJK Extension A
            | 0x4e00..=0x9fff // CJK Unified Ideographs
            | 0xf900..=0xfaff // CJK Compatibility Ideographs
            | 0xac00..=0xd7af // Hangul Syllables
            | 0x20000..=0x2fa1f // CJK Extensions B-F + Compatibility Supplement
    )
}

fn point_in_rect(point: Point, rect: Rect) -> bool {
    point.x >= rect.x() as f32
        && point.x <= (rect.x() + rect.width() as i32) as f32
        && point.y >= rect.y() as f32
        && point.y <= (rect.y() + rect.height() as i32) as f32
}

fn distance_to_rect(point: Point, rect: Rect) -> f32 {
    let left = rect.x() as f32;
    let top = rect.y() as f32;
    let right = left + rect.width() as f32;
    let bottom = top + rect.height() as f32;
    let dx = if point.x < left {
        left - point.x
    } else if point.x > right {
        point.x - right
    } else {
        0.0
    };
    let dy = if point.y < top {
        top - point.y
    } else if point.y > bottom {
        point.y - bottom
    } else {
        0.0
    };
    dx.hypot(dy)
}

fn union_rects(rects: impl Iterator<Item = Rect>) -> Option<Rect> {
    let mut bounds: Option<(i64, i64, i64, i64)> = None;
    for rect in rects {
        let left = i64::from(rect.x());
        let top = i64::from(rect.y());
        let right = left + i64::from(rect.width());
        let bottom = top + i64::from(rect.height());
        bounds = Some(match bounds {
            Some((current_left, current_top, current_right, current_bottom)) => (
                current_left.min(left),
                current_top.min(top),
                current_right.max(right),
                current_bottom.max(bottom),
            ),
            None => (left, top, right, bottom),
        });
    }
    let (left, top, right, bottom) = bounds?;
    Rect::new(
        i32::try_from(left).ok()?,
        i32::try_from(top).ok()?,
        u32::try_from(right - left).ok()?,
        u32::try_from(bottom - top).ok()?,
    )
    .ok()
}

/// Text-editor style range selection using insertion boundaries in the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OcrSelection {
    anchor: usize,
    focus: usize,
}

impl OcrSelection {
    /// Creates a caret (empty selection) at one insertion boundary.
    pub const fn caret(boundary: usize) -> Self {
        Self {
            anchor: boundary,
            focus: boundary,
        }
    }

    /// Creates a selection range from anchor to focus.
    pub const fn range(anchor: usize, focus: usize) -> Self {
        Self { anchor, focus }
    }

    /// Moving end of the selection.
    pub const fn focus(&self) -> usize {
        self.focus
    }

    /// Whether the selection is only a caret.
    pub const fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    /// Selected text from the layout, or `None` for an empty selection.
    pub fn text(&self, layout: &OcrTextLayout) -> Option<String> {
        layout.text_between(self.anchor, self.focus)
    }

    /// Highlight rectangles for the selected text range.
    pub fn highlight_rects(&self, layout: &OcrTextLayout) -> Vec<Rect> {
        layout.selection_rects(self.anchor, self.focus)
    }

    /// Number of selected glyphs.
    pub fn selected_count(&self, layout: &OcrTextLayout) -> usize {
        layout.glyph_count_between(self.anchor, self.focus)
    }

    /// Human-readable status summary.
    pub fn summary(&self, layout: &OcrTextLayout) -> String {
        let count = self.selected_count(layout);
        if self.is_empty() {
            "Click and drag to select text; double-click word, triple-click line, Ctrl+A all"
                .to_owned()
        } else if count == 1 {
            let text = self.text(layout).unwrap_or_default();
            format!("Selected 1 character: {text}")
        } else {
            format!("Selected {count} characters")
        }
    }
}

/// Offset from OCR document coordinates to composition/view coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OcrOrigin {
    /// Horizontal view offset in pixels.
    pub x: i32,
    /// Vertical view offset in pixels.
    pub y: i32,
}

impl OcrOrigin {
    /// Maps an OCR document point to view coordinates.
    #[cfg(test)]
    pub fn to_view_point(self, point: Point) -> Point {
        Point {
            x: point.x + self.x as f32,
            y: point.y + self.y as f32,
        }
    }

    /// Maps a view point back to OCR document coordinates.
    pub fn to_document_point(self, point: Point) -> Point {
        Point {
            x: point.x - self.x as f32,
            y: point.y - self.y as f32,
        }
    }

    /// Maps an OCR document rectangle into view-space bounds.
    pub fn to_view_bounds(self, rect: Rect) -> Bounds {
        Bounds {
            x: (rect.x() + self.x) as f32,
            y: (rect.y() + self.y) as f32,
            width: rect.width() as f32,
            height: rect.height() as f32,
        }
    }

    /// Maps a view-space bounds rectangle back into OCR coordinates.
    #[cfg(test)]
    pub fn to_composition_bounds(self, bounds: Bounds) -> Bounds {
        Bounds {
            x: bounds.x - self.x as f32,
            y: bounds.y - self.y as f32,
            width: bounds.width,
            height: bounds.height,
        }
    }
}

#[cfg(test)]
mod tests {
    use lugsnap_core::domain::{Confidence, OcrBlock, OcrChar, OcrLanguage, OcrLine, OcrWord};

    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect::new(x, y, width, height).expect("rect")
    }

    fn confidence(value: f32) -> Confidence {
        Confidence::new(value).expect("confidence")
    }

    fn word_with_chars(
        text: &str,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        widths: &[u32],
    ) -> OcrWord {
        assert_eq!(text.chars().count(), widths.len());
        let mut cursor = x;
        let mut characters = Vec::new();
        for (character, width) in text.chars().zip(widths.iter().copied()) {
            characters.push(OcrChar::new(
                character.to_string(),
                rect(cursor, y, width, height),
                confidence(95.0),
            ));
            cursor += width as i32 + 2;
        }
        OcrWord::with_characters(
            text,
            rect(x, y, width, height),
            confidence(90.0),
            characters,
        )
    }

    fn document() -> OcrDocument {
        let hello = word_with_chars("Hello", 10, 10, 80, 10, &[10, 8, 4, 4, 10]);
        let comma = word_with_chars(",", 95, 10, 5, 10, &[5]);
        let world = word_with_chars("world", 110, 10, 70, 10, &[12, 10, 6, 5, 6]);
        let line1 = OcrLine::new(
            "Hello, world",
            rect(10, 10, 170, 10),
            confidence(90.0),
            vec![hello, comma, world],
        );
        let accented = word_with_chars("Café", 10, 30, 60, 10, &[10, 8, 5, 9]);
        let line2 = OcrLine::new(
            "Café",
            rect(10, 30, 60, 10),
            confidence(90.0),
            vec![accented],
        );
        let block1 = OcrBlock::new(
            "Hello, world\nCafé",
            rect(10, 10, 170, 30),
            confidence(90.0),
            vec![line1, line2],
        );
        let other = word_with_chars("Other", 60, 80, 50, 10, &[10, 7, 5, 8, 8]);
        let block2 = OcrBlock::new(
            "Other",
            rect(60, 80, 50, 10),
            confidence(90.0),
            vec![OcrLine::new(
                "Other",
                rect(60, 80, 50, 10),
                confidence(90.0),
                vec![other],
            )],
        );
        OcrDocument::new(
            OcrLanguage::new("eng").expect("language"),
            vec![block1, block2],
        )
    }

    #[test]
    fn layout_flattens_reading_order_with_natural_whitespace() {
        let doc = document();
        let layout = OcrTextLayout::from_document(&doc);
        assert_eq!(layout.text(), "Hello, world\nCafé\n\nOther");
        assert_eq!(layout.all_range(), (0, layout.units.len()));
        assert_eq!(layout.glyph_count_between(0, layout.units.len()), 20);
        // No uniform word division: proportional width glyph boxes remain intact.
        assert_eq!(layout.units[0].bbox, Some(rect(10, 10, 10, 10)));
        assert_eq!(layout.units[2].bbox, Some(rect(32, 10, 4, 10)));
    }

    #[test]
    fn boundary_mapping_handles_glyph_halves_gaps_and_outside() {
        let layout = OcrTextLayout::from_document(&document());
        // H spans x=10..20, e x=22..30.
        assert_eq!(layout.boundary_at(Point { x: 11.0, y: 15.0 }), Some(0));
        assert_eq!(layout.boundary_at(Point { x: 19.0, y: 15.0 }), Some(1));
        assert_eq!(layout.boundary_at(Point { x: 24.0, y: 15.0 }), Some(1));
        assert_eq!(layout.boundary_at(Point { x: 29.0, y: 15.0 }), Some(2));
        // Gap between Hello last char (44..54) and comma (95..100).
        let gap = layout.boundary_at(Point { x: 75.0, y: 15.0 }).expect("gap");
        assert!((5..=7).contains(&gap), "gap boundary {gap}");
        // Outside all text.
        assert_eq!(layout.boundary_at(Point { x: 400.0, y: 400.0 }), None);
    }

    #[test]
    fn drag_ranges_copy_natural_text_forward_reverse_and_multiline() {
        let doc = document();
        let layout = OcrTextLayout::from_document(&doc);
        let start = layout
            .boundary_at(Point { x: 11.0, y: 15.0 })
            .expect("start");
        let end = layout
            .boundary_at(Point { x: 123.0, y: 15.0 })
            .expect("end");
        let forward = OcrSelection::range(start, end);
        assert_eq!(forward.text(&layout).as_deref(), Some("Hello, w"));
        assert_eq!(forward.selected_count(&layout), 7);
        assert_eq!(forward.summary(&layout), "Selected 7 characters");
        let reverse = OcrSelection::range(end, start);
        assert_eq!(forward.text(&layout), reverse.text(&layout));

        let multi = OcrSelection::range(0, end);
        assert_eq!(multi.text(&layout).as_deref(), Some("Hello, w"));
        let full = OcrSelection::range(0, layout.units.len());
        assert_eq!(
            full.text(&layout).as_deref(),
            Some("Hello, world\nCafé\n\nOther")
        );
        let single = OcrSelection::range(1, 2);
        assert_eq!(single.text(&layout).as_deref(), Some("e"));
        assert_eq!(single.summary(&layout), "Selected 1 character: e");
    }

    #[test]
    fn word_and_line_ranges_support_double_and_triple_click() {
        let layout = OcrTextLayout::from_document(&document());
        let (word_start, word_end) = layout
            .word_range_at(Point { x: 115.0, y: 15.0 })
            .expect("word");
        assert_eq!(
            OcrSelection::range(word_start, word_end)
                .text(&layout)
                .as_deref(),
            Some("world")
        );
        let (line_start, line_end) = layout
            .line_range_at(Point { x: 50.0, y: 35.0 })
            .expect("line");
        assert_eq!(
            OcrSelection::range(line_start, line_end)
                .text(&layout)
                .as_deref(),
            Some("Café")
        );
        let (line_start, line_end) = layout
            .line_range_at(Point { x: 50.0, y: 15.0 })
            .expect("first line");
        assert_eq!(
            OcrSelection::range(line_start, line_end)
                .text(&layout)
                .as_deref(),
            Some("Hello, world")
        );
        assert!(layout.word_range_at(Point { x: 500.0, y: 500.0 }).is_none());
    }

    #[test]
    fn highlight_rects_merge_per_line_and_caret_sits_at_boundary() {
        let layout = OcrTextLayout::from_document(&document());
        let selection = OcrSelection::range(0, layout.units.len());
        let rects = selection.highlight_rects(&layout);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0], rect(10, 10, 147, 10));
        assert_eq!(rects[1], rect(10, 30, 38, 10));
        assert_eq!(rects[2], rect(60, 80, 46, 10));

        let caret = OcrSelection::caret(0);
        assert!(caret.is_empty());
        assert_eq!(caret.text(&layout), None);
        assert_eq!(layout.caret_rect(0), Some(rect(10, 10, 1, 10)));
        assert_eq!(
            layout.caret_rect(layout.units.len()),
            Some(rect(105, 80, 1, 10))
        );
        assert!(caret.summary(&layout).contains("drag"));
    }

    #[test]
    fn cjk_tokens_quotes_and_whitespace_only_ranges_are_handled() {
        let word = |text: &str, x: i32, y: i32, width: u32| {
            let chars = text
                .chars()
                .enumerate()
                .map(|(index, character)| {
                    OcrChar::new(
                        character.to_string(),
                        rect(x + index as i32 * 20, y, 18, 10),
                        confidence(96.0),
                    )
                })
                .collect::<Vec<_>>();
            OcrWord::with_characters(text, rect(x, y, width, 10), confidence(90.0), chars)
        };
        let line = OcrLine::new(
            "你好 世界 «hi»",
            rect(0, 0, 400, 10),
            confidence(90.0),
            vec![
                word("你好", 0, 0, 38),
                word("世界", 40, 0, 38),
                word("«hi»", 80, 0, 72),
            ],
        );
        let block = OcrBlock::new(
            "你好世界«hi»",
            rect(0, 0, 160, 10),
            confidence(90.0),
            vec![line],
        );
        let doc = OcrDocument::new(OcrLanguage::default(), vec![block]);
        let layout = OcrTextLayout::from_document(&doc);
        assert_eq!(layout.text(), "你好世界«hi»");
        let word_start = layout.boundary_at(Point { x: 5.0, y: 5.0 }).expect("start");
        let word_end = layout.boundary_at(Point { x: 160.0, y: 5.0 }).expect("end");
        assert_eq!(
            OcrSelection::range(word_start, word_end)
                .text(&layout)
                .as_deref(),
            Some("你好世界«hi»")
        );

        // A range covering only a space unit yields no copyable text.
        let spaced_line = OcrLine::new(
            "a b",
            rect(0, 20, 60, 10),
            confidence(90.0),
            vec![word("a", 0, 20, 10), word("b", 30, 20, 10)],
        );
        let spaced_doc = OcrDocument::new(
            OcrLanguage::default(),
            vec![OcrBlock::new(
                "a b",
                rect(0, 20, 60, 10),
                confidence(90.0),
                vec![spaced_line],
            )],
        );
        let spaced = OcrTextLayout::from_document(&spaced_doc);
        assert_eq!(spaced.text(), "a b");
        let space_unit = spaced
            .units
            .iter()
            .position(|unit| matches!(unit.kind, UnitKind::Space))
            .expect("space unit");
        assert_eq!(
            OcrSelection::range(space_unit, space_unit + 1).text(&spaced),
            None
        );
    }

    #[test]
    fn unicode_and_punctuation_are_preserved() {
        let combined = OcrChar::new("e\u{0301}", rect(0, 0, 8, 10), confidence(97.0));
        let cjk = OcrChar::new("你", rect(10, 0, 10, 10), confidence(99.0));
        let comma = OcrChar::new(",", rect(20, 0, 4, 10), confidence(99.0));
        let word = OcrWord::with_characters(
            "e\u{0301}你,",
            rect(0, 0, 24, 10),
            confidence(90.0),
            vec![combined, cjk, comma],
        );
        let line = OcrLine::new(
            "e\u{0301}你,",
            rect(0, 0, 24, 10),
            confidence(90.0),
            vec![word],
        );
        let block = OcrBlock::new(
            "e\u{0301}你,",
            rect(0, 0, 24, 10),
            confidence(90.0),
            vec![line],
        );
        let doc = OcrDocument::new(OcrLanguage::default(), vec![block]);
        let layout = OcrTextLayout::from_document(&doc);
        assert_eq!(layout.text(), "e\u{0301}你,");
        assert_eq!(
            OcrSelection::range(0, layout.units.len())
                .text(&layout)
                .as_deref(),
            Some("e\u{0301}你,")
        );
        assert_eq!(layout.glyph_count_between(0, layout.units.len()), 3);
    }

    #[test]
    fn words_without_character_boxes_remain_selectable_as_units() {
        let word = OcrWord::new("plain", rect(200, 10, 40, 10), confidence(80.0));
        let doc = OcrDocument::new(
            OcrLanguage::default(),
            vec![OcrBlock::new(
                "plain",
                rect(200, 10, 40, 10),
                confidence(80.0),
                vec![OcrLine::new(
                    "plain",
                    rect(200, 10, 40, 10),
                    confidence(80.0),
                    vec![word],
                )],
            )],
        );
        let layout = OcrTextLayout::from_document(&doc);
        assert_eq!(layout.text(), "plain");
        assert_eq!(layout.glyph_count_between(0, layout.units.len()), 1);
        assert_eq!(
            OcrSelection::range(0, layout.units.len())
                .text(&layout)
                .as_deref(),
            Some("plain")
        );
    }

    #[test]
    fn empty_document_layout_is_graceful() {
        let doc = OcrDocument::new(OcrLanguage::default(), Vec::new());
        let layout = OcrTextLayout::from_document(&doc);
        assert!(layout.is_empty());
        assert_eq!(layout.text(), "");
        assert_eq!(layout.boundary_at(Point { x: 0.0, y: 0.0 }), None);
        assert_eq!(layout.caret_rect(0), None);
        assert_eq!(OcrSelection::range(0, 0).text(&layout), None);
    }

    #[test]
    fn origin_maps_composition_and_view_coordinates_in_both_directions() {
        let origin = OcrOrigin { x: 100, y: 40 };
        let point = Point { x: 10.0, y: 20.0 };
        assert_eq!(origin.to_view_point(point), Point { x: 110.0, y: 60.0 });
        assert_eq!(origin.to_document_point(Point { x: 110.0, y: 60.0 }), point);
        let bounds = origin.to_view_bounds(rect(10, 20, 30, 12));
        assert_eq!(
            bounds,
            Bounds {
                x: 110.0,
                y: 60.0,
                width: 30.0,
                height: 12.0
            }
        );
        assert_eq!(
            origin.to_composition_bounds(bounds),
            Bounds {
                x: 10.0,
                y: 20.0,
                width: 30.0,
                height: 12.0
            }
        );
        assert_eq!(OcrOrigin { x: 0, y: 0 }.to_view_point(point), point);
    }
}
