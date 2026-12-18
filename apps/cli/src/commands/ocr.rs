use lugsnap_core::application::{OcrCommand, OcrResult, OcrService};
use lugsnap_core::domain::{
    OcrBlock, OcrDocument, OcrLanguage, OcrLine, OcrOptions, OcrWord, Rect,
};
use lugsnap_platform::clipboard::WlCopyClipboard;
use lugsnap_platform::ocr::TesseractEngine;
use serde::Serialize;
use tracing::debug;

use crate::cli::OcrArgs;
use crate::error::CliError;
use crate::output::print_json;

#[derive(Debug, Serialize)]
struct BoundingBoxDto {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl From<Rect> for BoundingBoxDto {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x(),
            y: rect.y(),
            width: rect.width(),
            height: rect.height(),
        }
    }
}

#[derive(Debug, Serialize)]
struct WordDto {
    text: String,
    bounding_box: BoundingBoxDto,
    confidence: f32,
}

impl From<&OcrWord> for WordDto {
    fn from(word: &OcrWord) -> Self {
        Self {
            text: word.text().to_owned(),
            bounding_box: word.bounding_box().into(),
            confidence: word.confidence().value(),
        }
    }
}

#[derive(Debug, Serialize)]
struct LineDto {
    text: String,
    bounding_box: BoundingBoxDto,
    confidence: f32,
    words: Vec<WordDto>,
}

impl From<&OcrLine> for LineDto {
    fn from(line: &OcrLine) -> Self {
        Self {
            text: line.text().to_owned(),
            bounding_box: line.bounding_box().into(),
            confidence: line.confidence().value(),
            words: line.words().iter().map(WordDto::from).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
struct BlockDto {
    text: String,
    bounding_box: BoundingBoxDto,
    confidence: f32,
    lines: Vec<LineDto>,
}

impl From<&OcrBlock> for BlockDto {
    fn from(block: &OcrBlock) -> Self {
        Self {
            text: block.text().to_owned(),
            bounding_box: block.bounding_box().into(),
            confidence: block.confidence().value(),
            lines: block.lines().iter().map(LineDto::from).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
struct OcrOutput {
    command: &'static str,
    language: String,
    text: String,
    copied: bool,
    blocks: Vec<BlockDto>,
}

impl From<&OcrResult> for OcrOutput {
    fn from(result: &OcrResult) -> Self {
        Self {
            command: "ocr",
            language: result.document.language().as_str().to_owned(),
            text: result.document.text(),
            copied: result.copied,
            blocks: result
                .document
                .blocks()
                .iter()
                .map(BlockDto::from)
                .collect(),
        }
    }
}

/// Executes `lugsnap ocr`.
pub fn run(args: OcrArgs, json: bool) -> Result<(), CliError> {
    let language = match args.language {
        Some(language) => language,
        None => {
            let loaded = lugsnap_io::config::load().map_err(CliError::from_config)?;
            let configured = loaded.config.ocr_language_string();
            OcrLanguage::new(&configured).map_err(|error| {
                CliError::application(format!("invalid OCR language in config: {error}"))
            })?
        }
    };
    debug!(
        image = %args.image.display(),
        language = language.as_str(),
        copy = args.copy,
        "running OCR command"
    );

    let command = OcrCommand {
        image_path: args.image,
        options: OcrOptions::new(language),
        copy: args.copy,
    };
    let service = OcrService::new(TesseractEngine::new(), WlCopyClipboard::new());
    let result = service
        .execute(command)
        .map_err(CliError::from_application)?;

    render(&result, json)
}

fn render(result: &OcrResult, json: bool) -> Result<(), CliError> {
    if json {
        return print_json(&OcrOutput::from(result));
    }

    let text = document_text(&result.document);
    if !text.is_empty() {
        println!("{text}");
    }
    if result.copied {
        eprintln!("Copied recognized text to clipboard");
    }
    Ok(())
}

fn document_text(document: &OcrDocument) -> String {
    document.text()
}
