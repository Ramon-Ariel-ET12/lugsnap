use std::fmt;

use thiserror::Error;

use super::geometry::Rect;

/// Tesseract-style language selection, such as `eng` or `eng+deu`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OcrLanguage(String);

impl OcrLanguage {
    /// Creates a validated language specification.
    ///
    /// A specification is one or more `+`-separated non-empty segments made of
    /// ASCII letters, digits, `_`, `-`, or `/`. This accepts common traineddata
    /// names such as `eng`, `chi_sim`, and `script/Latin`.
    pub fn new(value: impl Into<String>) -> Result<Self, OcrLanguageError> {
        let value = value.into();
        if value.is_empty() {
            return Err(OcrLanguageError::Empty);
        }
        for segment in value.split('+') {
            if segment.is_empty() {
                return Err(OcrLanguageError::EmptySegment);
            }
            for character in segment.chars() {
                if !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '/')) {
                    return Err(OcrLanguageError::InvalidCharacter(character));
                }
            }
        }
        Ok(Self(value))
    }

    /// Returns the value passed to Tesseract's `-l` option.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Individual `+`-separated language codes in request order.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('+')
    }
}

impl Default for OcrLanguage {
    fn default() -> Self {
        Self("eng".to_owned())
    }
}

impl fmt::Display for OcrLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reasons an OCR language specification is invalid.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OcrLanguageError {
    #[error("language specification must not be empty")]
    Empty,
    #[error("language specification contains an empty `+` segment")]
    EmptySegment,
    #[error("language specification contains unsupported character `{0}`")]
    InvalidCharacter(char),
}

/// Options controlling text recognition.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OcrOptions {
    language: OcrLanguage,
}

impl OcrOptions {
    /// Creates options for the given language selection.
    pub fn new(language: OcrLanguage) -> Self {
        Self { language }
    }

    /// Selected language specification.
    pub fn language(&self) -> &OcrLanguage {
        &self.language
    }
}

/// Recognition confidence on a 0–100 percentage scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Confidence(f32);

impl Confidence {
    /// Zero recognition confidence.
    pub const ZERO: Self = Self(0.0);

    /// Creates a confidence value, rejecting NaN, infinity, and out-of-range values.
    pub fn new(value: f32) -> Result<Self, ConfidenceError> {
        if !value.is_finite() {
            return Err(ConfidenceError::NotFinite);
        }
        if !(0.0..=100.0).contains(&value) {
            return Err(ConfidenceError::OutOfRange);
        }
        Ok(Self(value))
    }

    /// Returns the percentage value.
    pub const fn value(&self) -> f32 {
        self.0
    }
}

/// Reasons a confidence value is invalid.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ConfidenceError {
    #[error("confidence must be a finite number")]
    NotFinite,
    #[error("confidence must be between 0 and 100")]
    OutOfRange,
}

/// A recognized character or grapheme cluster with its own bounding box.
///
/// Character boxes come from engine character-level recognition data; they are
/// never derived by evenly splitting a word rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrChar {
    text: String,
    bounding_box: Rect,
    confidence: Confidence,
}

impl OcrChar {
    /// Creates a recognized character or grapheme.
    pub fn new(text: impl Into<String>, bounding_box: Rect, confidence: Confidence) -> Self {
        Self {
            text: text.into(),
            bounding_box,
            confidence,
        }
    }

    /// Recognized character or grapheme text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Position and size in image pixels.
    pub fn bounding_box(&self) -> Rect {
        self.bounding_box
    }

    /// Recognition confidence.
    pub fn confidence(&self) -> Confidence {
        self.confidence
    }
}

/// A recognized word with its bounding box and confidence.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    text: String,
    bounding_box: Rect,
    confidence: Confidence,
    characters: Vec<OcrChar>,
}

impl OcrWord {
    /// Creates a recognized word without character-level boxes.
    pub fn new(text: impl Into<String>, bounding_box: Rect, confidence: Confidence) -> Self {
        Self {
            text: text.into(),
            bounding_box,
            confidence,
            characters: Vec::new(),
        }
    }

    /// Creates a recognized word with engine-provided character boxes.
    pub fn with_characters(
        text: impl Into<String>,
        bounding_box: Rect,
        confidence: Confidence,
        characters: Vec<OcrChar>,
    ) -> Self {
        Self {
            text: text.into(),
            bounding_box,
            confidence,
            characters,
        }
    }

    /// Recognized text without surrounding whitespace.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Position and size in image pixels.
    pub fn bounding_box(&self) -> Rect {
        self.bounding_box
    }

    /// Recognition confidence.
    pub fn confidence(&self) -> Confidence {
        self.confidence
    }

    /// Recognition characters in reading order, when the engine provides them.
    pub fn characters(&self) -> &[OcrChar] {
        &self.characters
    }
}

/// A recognized line of words.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    text: String,
    bounding_box: Rect,
    confidence: Confidence,
    words: Vec<OcrWord>,
}

impl OcrLine {
    /// Creates a recognized line.
    pub fn new(
        text: impl Into<String>,
        bounding_box: Rect,
        confidence: Confidence,
        words: Vec<OcrWord>,
    ) -> Self {
        Self {
            text: text.into(),
            bounding_box,
            confidence,
            words,
        }
    }

    /// Text of the line, normally the words joined by single spaces.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Position and size in image pixels.
    pub fn bounding_box(&self) -> Rect {
        self.bounding_box
    }

    /// Aggregate recognition confidence.
    pub fn confidence(&self) -> Confidence {
        self.confidence
    }

    /// Recognized words in reading order.
    pub fn words(&self) -> &[OcrWord] {
        &self.words
    }
}

/// A recognized block made of lines.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrBlock {
    text: String,
    bounding_box: Rect,
    confidence: Confidence,
    lines: Vec<OcrLine>,
}

impl OcrBlock {
    /// Creates a recognized block.
    pub fn new(
        text: impl Into<String>,
        bounding_box: Rect,
        confidence: Confidence,
        lines: Vec<OcrLine>,
    ) -> Self {
        Self {
            text: text.into(),
            bounding_box,
            confidence,
            lines,
        }
    }

    /// Text of the block's lines joined by newlines.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Position and size in image pixels.
    pub fn bounding_box(&self) -> Rect {
        self.bounding_box
    }

    /// Aggregate recognition confidence.
    pub fn confidence(&self) -> Confidence {
        self.confidence
    }

    /// Recognized lines in reading order.
    pub fn lines(&self) -> &[OcrLine] {
        &self.lines
    }
}

/// Complete recognition result for one image.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrDocument {
    language: OcrLanguage,
    blocks: Vec<OcrBlock>,
}

impl OcrDocument {
    /// Creates a document for the given language and blocks.
    pub fn new(language: OcrLanguage, blocks: Vec<OcrBlock>) -> Self {
        Self { language, blocks }
    }

    /// Language configuration used for recognition.
    pub fn language(&self) -> &OcrLanguage {
        &self.language
    }

    /// Recognized blocks in reading order.
    pub fn blocks(&self) -> &[OcrBlock] {
        &self.blocks
    }

    /// All recognized lines joined with newlines.
    pub fn text(&self) -> String {
        let lines = self
            .blocks
            .iter()
            .flat_map(|block| block.lines.iter().map(OcrLine::text));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// All recognized text with a blank line between blocks.
    pub fn formatted_text(&self) -> String {
        self.blocks
            .iter()
            .filter(|block| !block.lines.is_empty())
            .map(|block| block.text())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::new(1, 2, 3, 4).expect("valid rectangle")
    }

    fn confidence(value: f32) -> Confidence {
        Confidence::new(value).expect("valid confidence")
    }

    #[test]
    fn accepts_common_language_specifications() {
        for value in ["eng", "eng+deu", "chi_sim", "script/Latin"] {
            assert!(OcrLanguage::new(value).is_ok(), "rejected {value}");
        }
    }

    #[test]
    fn exposes_language_segments_in_order() {
        let language = OcrLanguage::new("eng+deu+spa").expect("valid language");
        assert_eq!(
            language.segments().collect::<Vec<_>>(),
            vec!["eng", "deu", "spa"]
        );
    }

    #[test]
    fn rejects_malformed_language_specifications() {
        assert_eq!(OcrLanguage::new(""), Err(OcrLanguageError::Empty));
        assert_eq!(
            OcrLanguage::new("eng+"),
            Err(OcrLanguageError::EmptySegment)
        );
        assert_eq!(
            OcrLanguage::new("eng deu"),
            Err(OcrLanguageError::InvalidCharacter(' '))
        );
    }

    #[test]
    fn validates_confidence_range() {
        assert!(Confidence::new(0.0).is_ok());
        assert!(Confidence::new(100.0).is_ok());
        assert_eq!(Confidence::new(-0.1), Err(ConfidenceError::OutOfRange));
        assert_eq!(Confidence::new(100.1), Err(ConfidenceError::OutOfRange));
        assert_eq!(Confidence::new(f32::NAN), Err(ConfidenceError::NotFinite));
    }

    #[test]
    fn renders_document_text_from_lines() {
        let word = OcrWord::new("hello", rect(), confidence(90.0));
        let line = OcrLine::new("hello", rect(), confidence(90.0), vec![word]);
        let block = OcrBlock::new("hello", rect(), confidence(90.0), vec![line]);
        let document = OcrDocument::new(OcrLanguage::default(), vec![block]);

        assert_eq!(document.text(), "hello");
        assert_eq!(document.language().as_str(), "eng");
    }
}
