//! Live Tesseract integration test.
//!
//! Runs real recognition when a system `tesseract` binary with `eng` language
//! data is available. Otherwise prints a clear skip notice and returns so
//! headless CI without the native package remains green.

use lugsnap_core::application::{OcrEngine, OcrError};
use lugsnap_core::domain::{EncodedImage, ImageFormat, OcrLanguage, OcrOptions};
use lugsnap_platform::ocr::TesseractEngine;

const FIXTURE_PNG: &[u8] = include_bytes!("fixtures/hello.png");

fn language(code: &str) -> OcrLanguage {
    OcrLanguage::new(code).expect("valid test language")
}

fn fixture() -> EncodedImage {
    EncodedImage::new(ImageFormat::Png, FIXTURE_PNG.to_vec()).expect("non-empty fixture")
}

#[test]
fn live_tesseract_recognizes_fixture_and_reports_missing_languages() {
    let engine = TesseractEngine::new();
    let available = match engine.available_languages() {
        Ok(languages) => languages,
        Err(error) => {
            eprintln!("skipping live Tesseract test: {error}");
            return;
        }
    };
    if !available.iter().any(|code| code == "eng") {
        eprintln!(
            "skipping live Tesseract test: eng data missing (available: {})",
            available.join(", ")
        );
        return;
    }

    let document = engine
        .recognize_encoded(&fixture(), &OcrOptions::new(language("eng")))
        .expect("real OCR should recognize fixture");
    let text = document.text();
    assert!(text.contains("Hello"), "unexpected OCR text: {text}");
    assert!(text.contains("Lugsnap"), "unexpected OCR text: {text}");
    assert!(text.contains("Second"), "unexpected OCR text: {text}");
    assert!(!document.blocks().is_empty());
    let words: Vec<_> = document
        .blocks()
        .iter()
        .flat_map(|block| block.lines())
        .flat_map(|line| line.words())
        .collect();
    assert!(words.len() >= 5);
    assert!(words.iter().all(|word| {
        word.bounding_box().width() > 0
            && word.bounding_box().height() > 0
            && word.confidence().value() > 0.0
    }));
    let hello = words
        .iter()
        .find(|word| word.text() == "Hello")
        .expect("Hello word");
    let chars = hello.characters();
    assert_eq!(chars.len(), 5, "expected one engine box per glyph");
    assert_eq!(
        chars
            .iter()
            .map(|character| character.text())
            .collect::<String>(),
        "Hello"
    );
    for character in chars {
        assert!(character.bounding_box().width() > 0);
        assert!(character.bounding_box().height() > 0);
        assert!(character.confidence().value() > 0.0);
        let word_box = hello.bounding_box();
        assert!(character.bounding_box().x() >= word_box.x());
        assert!(character.bounding_box().y() >= word_box.y());
        assert!(
            character.bounding_box().x() + character.bounding_box().width() as i32
                <= word_box.x() + word_box.width() as i32
        );
        assert!(
            character.bounding_box().y() + character.bounding_box().height() as i32
                <= word_box.y() + word_box.height() as i32
        );
    }
    assert_ne!(
        chars[0].bounding_box().width(),
        chars[2].bounding_box().width(),
        "character boxes must reflect proportional glyph widths, not word division"
    );

    let error = engine
        .recognize_encoded(&fixture(), &OcrOptions::new(language("zz_missing_lang")))
        .expect_err("missing language must fail");
    match error {
        OcrError::MissingLanguages {
            missing,
            available: reported,
            hint,
        } => {
            assert_eq!(missing, vec!["zz_missing_lang"]);
            assert_eq!(reported, available);
            assert!(hint.contains("tesseract-data-zz_missing_lang"));
        }
        other => panic!("unexpected error: {other}"),
    }

    if available.iter().any(|code| code == "spa") {
        let multi = engine
            .recognize_encoded(&fixture(), &OcrOptions::new(language("eng+spa")))
            .expect("multi-language OCR should work when both packs are installed");
        assert!(multi.text().contains("Hello"));
    } else {
        let error = engine
            .recognize_encoded(&fixture(), &OcrOptions::new(language("eng+spa")))
            .expect_err("missing spa must be reported");
        assert!(matches!(
            error,
            OcrError::MissingLanguages { ref missing, .. } if missing == &["spa".to_owned()]
        ));
    }
}
