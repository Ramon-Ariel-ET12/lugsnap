//! JSON payload used to move OCR results from a worker thread back to Slint.

use lugsnap_core::domain::{
    Confidence, OcrBlock, OcrChar, OcrDocument, OcrLanguage, OcrLine, OcrWord, Rect,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct RectPayload {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl From<Rect> for RectPayload {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x(),
            y: rect.y(),
            width: rect.width(),
            height: rect.height(),
        }
    }
}

impl RectPayload {
    fn into_rect(self) -> Result<Rect, String> {
        Rect::new(self.x, self.y, self.width, self.height).map_err(|error| error.to_string())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct CharPayload {
    text: String,
    rect: RectPayload,
    confidence: f32,
}

#[derive(Debug, Serialize, Deserialize)]
struct WordPayload {
    text: String,
    rect: RectPayload,
    confidence: f32,
    #[serde(default)]
    characters: Vec<CharPayload>,
}

#[derive(Debug, Serialize, Deserialize)]
struct LinePayload {
    text: String,
    rect: RectPayload,
    confidence: f32,
    words: Vec<WordPayload>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BlockPayload {
    text: String,
    rect: RectPayload,
    confidence: f32,
    lines: Vec<LinePayload>,
}

#[derive(Debug, Serialize, Deserialize)]
struct DocumentPayload {
    language: String,
    blocks: Vec<BlockPayload>,
}

/// Serializes an OCR document for transport through a Slint callback.
pub fn encode_document(document: &OcrDocument) -> Result<String, String> {
    let payload = DocumentPayload {
        language: document.language().as_str().to_owned(),
        blocks: document
            .blocks()
            .iter()
            .map(|block| BlockPayload {
                text: block.text().to_owned(),
                rect: block.bounding_box().into(),
                confidence: block.confidence().value(),
                lines: block
                    .lines()
                    .iter()
                    .map(|line| LinePayload {
                        text: line.text().to_owned(),
                        rect: line.bounding_box().into(),
                        confidence: line.confidence().value(),
                        words: line
                            .words()
                            .iter()
                            .map(|word| WordPayload {
                                text: word.text().to_owned(),
                                rect: word.bounding_box().into(),
                                confidence: word.confidence().value(),
                                characters: word
                                    .characters()
                                    .iter()
                                    .map(|character| CharPayload {
                                        text: character.text().to_owned(),
                                        rect: character.bounding_box().into(),
                                        confidence: character.confidence().value(),
                                    })
                                    .collect(),
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
    };
    serde_json::to_string(&payload).map_err(|error| error.to_string())
}

/// Parses an OCR document received from the worker callback.
pub fn decode_document(payload: &str) -> Result<OcrDocument, String> {
    let payload: DocumentPayload =
        serde_json::from_str(payload).map_err(|error| format!("invalid OCR payload: {error}"))?;
    let language = OcrLanguage::new(payload.language).map_err(|error| error.to_string())?;
    let mut blocks = Vec::with_capacity(payload.blocks.len());
    for block in payload.blocks {
        let confidence = Confidence::new(block.confidence).map_err(|error| error.to_string())?;
        let mut lines = Vec::with_capacity(block.lines.len());
        for line in block.lines {
            let line_confidence =
                Confidence::new(line.confidence).map_err(|error| error.to_string())?;
            let mut words = Vec::with_capacity(line.words.len());
            for word in line.words {
                let word_confidence =
                    Confidence::new(word.confidence).map_err(|error| error.to_string())?;
                let mut characters = Vec::with_capacity(word.characters.len());
                for character in word.characters {
                    let character_confidence =
                        Confidence::new(character.confidence).map_err(|error| error.to_string())?;
                    characters.push(OcrChar::new(
                        character.text,
                        character.rect.into_rect()?,
                        character_confidence,
                    ));
                }
                words.push(OcrWord::with_characters(
                    word.text,
                    word.rect.into_rect()?,
                    word_confidence,
                    characters,
                ));
            }
            lines.push(OcrLine::new(
                line.text,
                line.rect.into_rect()?,
                line_confidence,
                words,
            ));
        }
        blocks.push(OcrBlock::new(
            block.text,
            block.rect.into_rect()?,
            confidence,
            lines,
        ));
    }
    Ok(OcrDocument::new(language, blocks))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> OcrDocument {
        let rect = Rect::new(1, 2, 10, 12).expect("rect");
        let confidence = Confidence::new(87.5).expect("confidence");
        let characters = vec![
            OcrChar::new(
                "h",
                Rect::new(1, 2, 4, 12).expect("char rect"),
                Confidence::new(98.0).expect("char confidence"),
            ),
            OcrChar::new(
                "é",
                Rect::new(6, 2, 5, 12).expect("char rect"),
                Confidence::new(97.0).expect("char confidence"),
            ),
        ];
        let word = OcrWord::with_characters("hé", rect, confidence, characters);
        let line = OcrLine::new("hé", rect, confidence, vec![word]);
        let block = OcrBlock::new("hé", rect, confidence, vec![line]);
        OcrDocument::new(OcrLanguage::new("eng").expect("lang"), vec![block])
    }

    #[test]
    fn round_trips_document_and_characters_through_payload() {
        let doc = document();
        let payload = encode_document(&doc).expect("encode");
        let decoded = decode_document(&payload).expect("decode");
        assert_eq!(decoded, doc);
        assert_eq!(
            decoded.blocks()[0].lines()[0].words()[0].characters().len(),
            2
        );
    }

    #[test]
    fn decodes_legacy_payload_without_characters() {
        let legacy = r#"{
            "language":"eng",
            "blocks":[{
                "text":"hi",
                "rect":{"x":0,"y":0,"width":20,"height":10},
                "confidence":90.0,
                "lines":[{
                    "text":"hi",
                    "rect":{"x":0,"y":10,"width":20,"height":10},
                    "confidence":90.0,
                    "words":[{
                        "text":"hi",
                        "rect":{"x":0,"y":10,"width":20,"height":10},
                        "confidence":88.0
                    }]
                }]
            }]
        }"#;
        let decoded = decode_document(legacy).expect("legacy decode");
        assert_eq!(decoded.text(), "hi");
        assert!(
            decoded.blocks()[0].lines()[0].words()[0]
                .characters()
                .is_empty()
        );
    }

    #[test]
    fn rejects_malformed_payload() {
        assert!(decode_document("not json").is_err());
        assert!(decode_document("{\"language\":\"eng\",\"blocks\":[]}").is_ok());
    }
}
