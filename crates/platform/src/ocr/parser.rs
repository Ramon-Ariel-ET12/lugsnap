use lugsnap_core::application::OcrError;
use lugsnap_core::domain::{
    Confidence, OcrBlock, OcrChar, OcrDocument, OcrLanguage, OcrLine, OcrWord, Rect,
};

/// Parses Tesseract 5 hOCR output with character boxes enabled
/// (`-c hocr_char_boxes=1`) into blocks, lines, words, and characters.
pub(crate) fn parse_hocr(language: OcrLanguage, input: &[u8]) -> Result<OcrDocument, OcrError> {
    let text = std::str::from_utf8(input)
        .map_err(|_| OcrError::InvalidOutput("hOCR output is not valid UTF-8".to_owned()))?;
    if text.trim().is_empty() {
        return Err(invalid("tesseract returned empty hOCR output".to_owned()));
    }

    let mut parser = HocrParser::new(language);
    parser.consume(text)?;
    parser.finish()
}

fn invalid(message: String) -> OcrError {
    OcrError::InvalidOutput(message)
}

#[derive(Debug, Clone)]
struct ParsedTag {
    name: String,
    class: String,
    title: String,
    self_closing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    Block,
    Paragraph,
    Line,
    Word,
    Character,
}

#[derive(Debug)]
struct BlockBuilder {
    rect: Option<Rect>,
    lines: Vec<OcrLine>,
}

#[derive(Debug)]
struct LineBuilder {
    rect: Option<Rect>,
    words: Vec<OcrWord>,
}

#[derive(Debug)]
struct WordBuilder {
    rect: Option<Rect>,
    confidence: Option<f32>,
    characters: Vec<OcrChar>,
    fallback_text: String,
}

#[derive(Debug)]
struct CharBuilder {
    rect: Option<Rect>,
    confidence: Option<f32>,
    text: String,
}

#[derive(Debug)]
struct OpenTag {
    name: String,
    element: Option<Element>,
}

struct HocrParser {
    language: OcrLanguage,
    blocks: Vec<OcrBlock>,
    block: Option<BlockBuilder>,
    line: Option<LineBuilder>,
    word: Option<WordBuilder>,
    character: Option<CharBuilder>,
    element_stack: Vec<OpenTag>,
    saw_html: bool,
    saw_page: bool,
}

impl HocrParser {
    fn new(language: OcrLanguage) -> Self {
        Self {
            language,
            blocks: Vec::new(),
            block: None,
            line: None,
            word: None,
            character: None,
            element_stack: Vec::new(),
            saw_html: false,
            saw_page: false,
        }
    }

    fn consume(&mut self, input: &str) -> Result<(), OcrError> {
        let mut cursor = 0;
        while cursor < input.len() {
            let Some(open_rel) = input[cursor..].find('<') else {
                self.on_text(&decode_entities(&input[cursor..]));
                break;
            };
            let open = cursor + open_rel;
            if open > cursor {
                self.on_text(&decode_entities(&input[cursor..open]));
            }
            let rest = &input[open..];
            if rest.starts_with("<!--") {
                let Some(end) = rest.find("-->") else {
                    return Err(invalid("unterminated hOCR comment".to_owned()));
                };
                cursor = open + end + 3;
                continue;
            }
            if rest.starts_with("<![CDATA[") {
                let Some(end) = rest.find("]]>") else {
                    return Err(invalid("unterminated hOCR CDATA section".to_owned()));
                };
                cursor = open + end + 3;
                continue;
            }
            if rest.starts_with("<!") || rest.starts_with("<?") {
                let Some(end) = find_tag_end(rest) else {
                    return Err(invalid("unterminated hOCR declaration".to_owned()));
                };
                cursor = open + end + 1;
                continue;
            }
            let Some(end) = find_tag_end(rest) else {
                return Err(invalid("unterminated hOCR tag".to_owned()));
            };
            let tag_body = &rest[1..end];
            cursor = open + end + 1;
            if let Some(stripped) = tag_body.strip_prefix('/') {
                let name = stripped.trim().to_ascii_lowercase();
                self.on_end(&name);
            } else {
                let tag = parse_tag(tag_body)?;
                self.on_start(&tag)?;
            }
        }
        Ok(())
    }

    fn on_start(&mut self, tag: &ParsedTag) -> Result<(), OcrError> {
        if tag.name == "html" {
            self.saw_html = true;
        }
        let classes: Vec<&str> = tag.class.split_whitespace().collect();
        let has_class = |names: &[&str]| classes.iter().any(|class| names.contains(class));
        let element = if has_class(&["ocr_page", "ocrx_page"]) {
            self.saw_page = true;
            None
        } else if has_class(&["ocr_carea", "ocrx_block", "ocr_block"]) {
            Some(Element::Block)
        } else if has_class(&["ocr_par"]) {
            Some(Element::Paragraph)
        } else if has_class(&["ocr_line", "ocrx_line", "ocr_textfloat"]) {
            Some(Element::Line)
        } else if has_class(&["ocrx_word", "ocr_word"]) {
            Some(Element::Word)
        } else if has_class(&["ocrx_cinfo", "ocr_char", "ocrx_char", "ocr_char_box"]) {
            Some(Element::Character)
        } else {
            None
        };

        if tag.self_closing || is_void_tag(&tag.name) {
            return Ok(());
        }

        match element {
            Some(Element::Block) => {
                self.finalize_line();
                self.finalize_block()?;
                self.block = Some(BlockBuilder {
                    rect: parse_bbox(&tag.title, "bbox"),
                    lines: Vec::new(),
                });
            }
            Some(Element::Paragraph) => {
                self.finalize_line();
                self.finalize_block()?;
                self.block = Some(BlockBuilder {
                    rect: parse_bbox(&tag.title, "bbox"),
                    lines: Vec::new(),
                });
            }
            Some(Element::Line) => {
                self.finalize_line();
                if self.block.is_none() {
                    self.block = Some(BlockBuilder {
                        rect: None,
                        lines: Vec::new(),
                    });
                }
                self.line = Some(LineBuilder {
                    rect: parse_bbox(&tag.title, "bbox"),
                    words: Vec::new(),
                });
            }
            Some(Element::Word) => {
                self.finalize_word();
                self.word = Some(WordBuilder {
                    rect: parse_bbox(&tag.title, "bbox"),
                    confidence: parse_number(&tag.title, "x_wconf")
                        .map(|value| value.clamp(0.0, 100.0)),
                    characters: Vec::new(),
                    fallback_text: String::new(),
                });
            }
            Some(Element::Character) => {
                self.finalize_character();
                self.character = Some(CharBuilder {
                    rect: parse_bbox(&tag.title, "x_bboxes")
                        .or_else(|| parse_bbox(&tag.title, "bbox")),
                    confidence: parse_number(&tag.title, "x_conf")
                        .or_else(|| parse_number(&tag.title, "x_wconf"))
                        .map(|value| value.clamp(0.0, 100.0)),
                    text: String::new(),
                });
            }
            None => {}
        }
        self.element_stack.push(OpenTag {
            name: tag.name.clone(),
            element,
        });
        Ok(())
    }

    fn on_text(&mut self, text: &str) {
        if let Some(character) = self.character.as_mut() {
            character.text.push_str(text);
        } else if let Some(word) = self.word.as_mut() {
            word.fallback_text.push_str(text);
        }
    }

    fn on_end(&mut self, name: &str) {
        let Some(match_index) = self
            .element_stack
            .iter()
            .rposition(|frame| frame.name == name)
        else {
            return;
        };
        while self.element_stack.len() > match_index {
            let Some(frame) = self.element_stack.pop() else {
                break;
            };
            match frame.element {
                Some(Element::Character) => self.finalize_character(),
                Some(Element::Word) => self.finalize_word(),
                Some(Element::Line) => self.finalize_line(),
                Some(Element::Paragraph) => {
                    self.finalize_line();
                    let _ = self.finalize_block();
                }
                Some(Element::Block) => {
                    self.finalize_line();
                    let _ = self.finalize_block();
                }
                None => {}
            }
        }
    }

    fn finalize_open_tags(&mut self) {
        while let Some(frame) = self.element_stack.pop() {
            match frame.element {
                Some(Element::Character) => self.finalize_character(),
                Some(Element::Word) => self.finalize_word(),
                Some(Element::Line) => self.finalize_line(),
                Some(Element::Paragraph) => {
                    self.finalize_line();
                    let _ = self.finalize_block();
                }
                Some(Element::Block) => {
                    self.finalize_line();
                    let _ = self.finalize_block();
                }
                None => {}
            }
        }
    }

    fn finalize_character(&mut self) {
        let Some(character) = self.character.take() else {
            return;
        };
        let Some(rect) = character.rect else {
            return;
        };
        if rect.width() == 0 || rect.height() == 0 {
            return;
        }
        let text = character.text.trim_matches('\n').trim_matches('\r');
        if text.trim().is_empty() {
            return;
        }
        let confidence = Confidence::new(character.confidence.unwrap_or(0.0).clamp(0.0, 100.0))
            .unwrap_or(Confidence::ZERO);
        if let Some(word) = self.word.as_mut() {
            word.characters
                .push(OcrChar::new(text.to_owned(), rect, confidence));
        }
    }

    fn finalize_word(&mut self) {
        self.finalize_character();
        let Some(word) = self.word.take() else {
            return;
        };
        if word.characters.is_empty() && word.fallback_text.trim().is_empty() {
            return;
        }
        if self.block.is_none() {
            self.block = Some(BlockBuilder {
                rect: None,
                lines: Vec::new(),
            });
        }
        let rect = word
            .rect
            .or_else(|| union_rects(word.characters.iter().map(OcrChar::bounding_box)));
        let Some(rect) = rect else {
            return;
        };
        if rect.width() == 0 || rect.height() == 0 {
            return;
        }
        let text = if word.characters.is_empty() {
            word.fallback_text.trim().to_owned()
        } else {
            word.characters
                .iter()
                .map(OcrChar::text)
                .collect::<String>()
        };
        if text.is_empty() {
            return;
        }
        let confidence_value = word.confidence.unwrap_or_else(|| {
            mean_confidence(word.characters.iter().map(OcrChar::confidence)).unwrap_or(0.0)
        });
        let confidence =
            Confidence::new(confidence_value.clamp(0.0, 100.0)).unwrap_or(Confidence::ZERO);
        let built = OcrWord::with_characters(text, rect, confidence, word.characters);
        if self.line.is_none() {
            self.line = Some(LineBuilder {
                rect: None,
                words: Vec::new(),
            });
        }
        if let Some(line) = self.line.as_mut() {
            line.words.push(built);
        }
    }

    fn finalize_line(&mut self) {
        self.finalize_word();
        let Some(line) = self.line.take() else {
            return;
        };
        if line.words.is_empty() {
            return;
        }
        if self.block.is_none() {
            self.block = Some(BlockBuilder {
                rect: None,
                lines: Vec::new(),
            });
        }
        let rect = line
            .rect
            .or_else(|| union_rects(line.words.iter().map(OcrWord::bounding_box)));
        let Some(rect) = rect else {
            return;
        };
        let confidence_value =
            mean_confidence(line.words.iter().map(OcrWord::confidence)).unwrap_or(0.0);
        let confidence =
            Confidence::new(confidence_value.clamp(0.0, 100.0)).unwrap_or(Confidence::ZERO);
        let text = line
            .words
            .iter()
            .map(OcrWord::text)
            .collect::<Vec<_>>()
            .join(" ");
        let built = OcrLine::new(text, rect, confidence, line.words);
        if let Some(block) = self.block.as_mut() {
            block.lines.push(built);
        }
    }

    fn finalize_block(&mut self) -> Result<(), OcrError> {
        let Some(block) = self.block.take() else {
            return Ok(());
        };
        if block.lines.is_empty() {
            return Ok(());
        }
        let rect = block
            .rect
            .or_else(|| union_rects(block.lines.iter().map(OcrLine::bounding_box)));
        let Some(rect) = rect else {
            return Ok(());
        };
        let confidence_value = mean_confidence(
            block
                .lines
                .iter()
                .flat_map(|line| line.words().iter())
                .map(OcrWord::confidence),
        )
        .unwrap_or(0.0);
        let confidence =
            Confidence::new(confidence_value.clamp(0.0, 100.0)).unwrap_or(Confidence::ZERO);
        let text = block
            .lines
            .iter()
            .map(OcrLine::text)
            .collect::<Vec<_>>()
            .join("\n");
        self.blocks
            .push(OcrBlock::new(text, rect, confidence, block.lines));
        Ok(())
    }

    fn finish(mut self) -> Result<OcrDocument, OcrError> {
        if !self.element_stack.is_empty() {
            self.finalize_open_tags();
            return Err(invalid("hOCR output contains unclosed elements".to_owned()));
        }
        self.finalize_line();
        self.finalize_block()?;
        if !self.saw_html || !self.saw_page {
            return Err(invalid(
                "hOCR output is missing html/ocr_page structure".to_owned(),
            ));
        }
        Ok(OcrDocument::new(self.language, self.blocks))
    }
}

fn is_void_tag(name: &str) -> bool {
    matches!(
        name,
        "meta"
            | "link"
            | "br"
            | "hr"
            | "img"
            | "input"
            | "area"
            | "base"
            | "col"
            | "embed"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn find_tag_end(input: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (index, byte) in input.bytes().enumerate().skip(1) {
        match quote {
            Some(active) if byte == active => quote = None,
            Some(_) => {}
            None if byte == b'\'' || byte == b'"' => quote = Some(byte),
            None if byte == b'>' => return Some(index),
            None => {}
        }
    }
    None
}

fn parse_tag(body: &str) -> Result<ParsedTag, OcrError> {
    let trimmed = body.trim();
    let self_closing = trimmed.ends_with('/');
    let trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed).trim();
    let bytes = trimmed.as_bytes();
    let mut cursor = 0;
    while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if cursor == 0 {
        return Err(invalid("empty hOCR tag".to_owned()));
    }
    let name = trimmed[..cursor].to_ascii_lowercase();
    let mut class = String::new();
    let mut title = String::new();
    while cursor < bytes.len() {
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= bytes.len() {
            break;
        }
        let key_start = cursor;
        while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() && bytes[cursor] != b'='
        {
            cursor += 1;
        }
        let key = trimmed[key_start..cursor].to_ascii_lowercase();
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let value = if cursor < bytes.len() && bytes[cursor] == b'=' {
            cursor += 1;
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if cursor < bytes.len() && (bytes[cursor] == b'\'' || bytes[cursor] == b'"') {
                let quote = bytes[cursor];
                cursor += 1;
                let start = cursor;
                while cursor < bytes.len() && bytes[cursor] != quote {
                    cursor += 1;
                }
                let value = trimmed[start..cursor].to_owned();
                if cursor < bytes.len() {
                    cursor += 1;
                }
                value
            } else {
                let start = cursor;
                while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                trimmed[start..cursor].to_owned()
            }
        } else {
            String::new()
        };
        if key == "class" {
            class = value;
        } else if key == "title" {
            title = decode_entities(&value);
        }
    }
    Ok(ParsedTag {
        name,
        class,
        title,
        self_closing,
    })
}

fn parse_bbox(title: &str, key: &str) -> Option<Rect> {
    let value = title_value(title, key)?;
    let numbers: Vec<f64> = value
        .split_whitespace()
        .filter_map(|part| part.parse::<f64>().ok())
        .collect();
    if numbers.len() != 4 || numbers.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let left = numbers[0].round();
    let top = numbers[1].round();
    let right = numbers[2].round();
    let bottom = numbers[3].round();
    if left < f64::from(i32::MIN)
        || left > f64::from(i32::MAX)
        || top < f64::from(i32::MIN)
        || top > f64::from(i32::MAX)
        || right < left
        || bottom < top
    {
        return None;
    }
    Rect::new(
        left as i32,
        top as i32,
        (right - left).round().max(0.0) as u32,
        (bottom - top).round().max(0.0) as u32,
    )
    .ok()
}

fn parse_number(title: &str, key: &str) -> Option<f32> {
    let value = title_value(title, key)?;
    let parsed = value.trim().parse::<f32>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn title_value<'a>(title: &'a str, key: &str) -> Option<&'a str> {
    for part in title.split(';') {
        let trimmed = part.trim();
        let Some(space) = trimmed.find(char::is_whitespace) else {
            continue;
        };
        let (name, rest) = trimmed.split_at(space);
        if name.eq_ignore_ascii_case(key) {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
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

fn mean_confidence(confidences: impl Iterator<Item = Confidence>) -> Option<f32> {
    let mut sum = 0.0_f64;
    let mut count = 0_u32;
    for confidence in confidences {
        sum += f64::from(confidence.value());
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some((sum / f64::from(count)).clamp(0.0, 100.0) as f32)
}

fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let Some(rel) = input[cursor..].find('&') else {
            result.push_str(&input[cursor..]);
            break;
        };
        let amp = cursor + rel;
        result.push_str(&input[cursor..amp]);
        let Some(semi_rel) = input[amp..].find(';') else {
            result.push_str(&input[amp..]);
            break;
        };
        let semi = amp + semi_rel;
        let entity = &input[amp + 1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{00a0}'),
            value if value.starts_with('#') => decode_numeric_entity(value),
            _ => None,
        };
        if let Some(decoded) = decoded {
            result.push(decoded);
            cursor = semi + 1;
        } else {
            result.push('&');
            cursor = amp + 1;
        }
    }
    result
}

fn decode_numeric_entity(value: &str) -> Option<char> {
    let number = value.strip_prefix('#')?;
    let code = if let Some(hex) = number
        .strip_prefix('x')
        .or_else(|| number.strip_prefix('X'))
    {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        number.parse::<u32>().ok()?
    };
    char::from_u32(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang() -> OcrLanguage {
        OcrLanguage::new("eng").expect("valid language")
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect::new(x, y, width, height).expect("valid rect")
    }

    fn hocr(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\">\n<body>\n<div class='ocr_page' id='page_1' title='bbox 0 0 300 200'>\n{body}\n</div>\n</body>\n</html>\n"
        )
    }

    #[test]
    fn parses_blocks_lines_words_and_character_boxes_in_order() {
        let input = hocr(
            r#"<div class='ocr_carea' id='block_1_1' title="bbox 28 34 511 149">
  <p class='ocr_par' title="bbox 28 34 511 149">
   <span class='ocr_line' title="bbox 30 34 435 91">
    <span class='ocrx_word' id='word_1_1' title='bbox 30 34 169 80; x_wconf 91'>
     <span class='ocrx_cinfo' title='x_bboxes 30 36 62 79; x_conf 98.8'>H</span>
     <span class='ocrx_cinfo' title='x_bboxes 71 46 101 80; x_conf 99.0'>e</span>
     <span class='ocrx_cinfo' title='x_bboxes 110 34 115 79; x_conf 99.0'>l</span>
     <span class='ocrx_cinfo' title='x_bboxes 126 34 131 79; x_conf 99.0'>l</span>
     <span class='ocrx_cinfo' title='x_bboxes 139 46 169 80; x_conf 99.0'>o</span>
    </span>
    <span class='ocrx_word' title='bbox 197 36 435 91; x_wconf 89'>
     <span class='ocrx_cinfo' title='x_bboxes 197 36 223 79; x_conf 94.5'>L</span>
     <span class='ocrx_cinfo' title='x_bboxes 228 47 255 80; x_conf 94.6'>u</span>
    </span>
   </span>
   <span class='ocr_line' title="bbox 28 103 511 149">
    <span class='ocrx_word' title='bbox 28 103 234 149; x_wconf 91'>
     <span class='ocrx_cinfo' title='x_bboxes 28 104 58 149; x_conf 93.0'>S</span>
     <span class='ocrx_cinfo' title='x_bboxes 64 115 94 149; x_conf 93.1'>e</span>
    </span>
   </span>
  </p>
 </div>
 <div class='ocr_carea' id='block_1_2' title="bbox 10 10 30 20">
  <span class='ocr_line' title="bbox 10 10 30 20">
   <span class='ocrx_word' title='bbox 10 10 30 20; x_wconf 60'>
    <span class='ocrx_cinfo' title='x_bboxes 10 10 20 20; x_conf 60'>O</span>
   </span>
  </span>
 </div>"#,
        );
        let document = parse_hocr(lang(), input.as_bytes()).expect("parse");
        assert_eq!(document.language(), &lang());
        assert_eq!(document.text(), "Hello Lu\nSe\nO");
        assert_eq!(document.blocks().len(), 2);
        let first = &document.blocks()[0];
        assert_eq!(first.text(), "Hello Lu\nSe");
        assert_eq!(first.bounding_box(), rect(28, 34, 483, 115));
        assert_eq!(first.lines().len(), 2);
        let line = &first.lines()[0];
        assert_eq!(line.bounding_box(), rect(30, 34, 405, 57));
        assert!((line.confidence().value() - 90.0).abs() < 0.01);
        let word = &line.words()[0];
        assert_eq!(word.text(), "Hello");
        assert_eq!(word.bounding_box(), rect(30, 34, 139, 46));
        assert_eq!(word.confidence().value(), 91.0);
        let chars = word.characters();
        assert_eq!(chars.len(), 5);
        assert_eq!(chars[0].text(), "H");
        assert_eq!(chars[0].bounding_box(), rect(30, 36, 32, 43));
        assert_eq!(chars[2].bounding_box(), rect(110, 34, 5, 45));
        assert!((chars[0].confidence().value() - 98.8).abs() < 0.01);
        assert!(
            chars[0]
                .bounding_box()
                .width()
                .abs_diff(chars[2].bounding_box().width())
                > 1
        );
        let second = &first.lines()[1];
        assert_eq!(second.text(), "Se");
        assert_eq!(second.words()[0].text(), "Se");
        assert_eq!(second.words()[0].characters().len(), 2);
        assert_eq!(document.blocks()[1].text(), "O");
    }

    #[test]
    fn handles_entities_unicode_and_attribute_quotes() {
        let input = hocr(
            r#"<div class='ocr_carea'><span class='ocr_line' title="bbox 0 0 100 20">
<span class='ocrx_word' title="bbox 0 0 100 20; x_wconf 88">
<span class="ocrx_cinfo" title="x_bboxes 0 0 20 20; x_conf 99">&#xE9;</span>
<span class='ocrx_cinfo' title='x_bboxes 20 0 35 20; x_conf 98'>&amp;</span>
<span class='ocrx_cinfo' title='x_bboxes 35 0 45 20; x_conf 97'>&lt;</span>
<span class='ocrx_cinfo' title='x_bboxes 45 0 65 20; x_conf 96'>你</span>
<span class='ocrx_cinfo' title='x_bboxes 65 0 70 20; x_conf 95'>,</span>
</span></span></div>"#,
        );
        let document = parse_hocr(lang(), input.as_bytes()).expect("parse");
        assert_eq!(document.text(), "é&<你,");
        let word = &document.blocks()[0].lines()[0].words()[0];
        assert_eq!(word.characters().len(), 5);
        assert_eq!(word.characters()[0].text(), "é");
        assert_eq!(word.characters()[3].text(), "你");
        assert_eq!(word.characters()[4].text(), ",");
        assert_eq!(word.characters()[4].bounding_box(), rect(65, 0, 5, 20));
    }

    #[test]
    fn falls_back_to_word_text_when_character_spans_are_absent() {
        let input = hocr(
            r#"<div class='ocr_carea'><span class='ocr_line' title="bbox 5 5 60 20">
<span class='ocrx_word' title='bbox 5 5 60 20; x_wconf 77'>Lé&amp;gacy</span>
</span></div>"#,
        );
        let document = parse_hocr(lang(), input.as_bytes()).expect("parse");
        assert_eq!(document.text(), "Lé&gacy");
        let word = &document.blocks()[0].lines()[0].words()[0];
        assert!(word.characters().is_empty());
        assert_eq!(word.bounding_box(), rect(5, 5, 55, 15));
    }

    #[test]
    fn returns_empty_document_for_header_only_and_rejects_garbage() {
        let empty = hocr("");
        let document = parse_hocr(lang(), empty.as_bytes()).expect("empty");
        assert!(document.blocks().is_empty());
        assert_eq!(document.text(), "");
        for bad in [
            "",
            "not html",
            "<html><body>no page</body></html>",
            "<html><div class='ocr_page'><span class='ocrx_word' title='bbox 0 0 10 10'>x",
        ] {
            assert!(
                matches!(
                    parse_hocr(lang(), bad.as_bytes()),
                    Err(OcrError::InvalidOutput(_))
                ),
                "input `{bad}` should fail"
            );
        }
        assert!(matches!(
            parse_hocr(lang(), &[0xff, 0xfe]),
            Err(OcrError::InvalidOutput(_))
        ));
    }

    #[test]
    fn skips_invalid_boxes_and_clamps_confidence() {
        let input = hocr(
            r#"<div class='ocr_carea'><span class='ocr_line' title="bbox 0 0 100 20">
<span class='ocrx_word' title='bbox 0 0 100 20; x_wconf 150'>
<span class='ocrx_cinfo' title='x_bboxes 0 0 0 20; x_conf 99'>x</span>
<span class='ocrx_cinfo' title='x_bboxes 10 0 30 20; x_conf 99'>y</span>
</span>
<span class='ocrx_word' title='bbox 0 0 100 20; x_wconf 80'>   </span>
</span></div>"#,
        );
        let document = parse_hocr(lang(), input.as_bytes()).expect("parse");
        assert_eq!(document.text(), "y");
        let word = &document.blocks()[0].lines()[0].words()[0];
        assert_eq!(word.confidence().value(), 100.0);
        assert_eq!(word.characters().len(), 1);
    }

    #[test]
    fn splits_paragraphs_into_blocks_and_ignores_unknown_wrappers() {
        let input = hocr(
            r#"<div class='ocr_carea' title="bbox 0 0 100 80">
<p class='ocr_par' title="bbox 0 0 100 30">
<span class='ocr_line' title="bbox 0 0 100 20">
<span class='ocrx_word' title='bbox 0 0 100 20; x_wconf 90'><strong><span class='ocrx_cinfo' title='x_bboxes 0 0 20 20; x_conf 99'>A</span><span class='ocrx_cinfo' title='x_bboxes 21 0 40 20; x_conf 98'>B</span></strong></span>
</span>
</p>
<p class='ocr_par' title="bbox 0 50 100 80">
<span class='ocr_line' title="bbox 0 50 100 70">
<span class='ocrx_word' title='bbox 0 50 40 70; x_wconf 88'><span class='ocrx_cinfo' title='x_bboxes 0 50 20 70; x_conf 97'>C</span></span>
</span>
</p>
</div>"#,
        );
        let document = parse_hocr(lang(), input.as_bytes()).expect("parse");
        assert_eq!(document.blocks().len(), 2);
        assert_eq!(document.blocks()[0].text(), "AB");
        assert_eq!(document.blocks()[1].text(), "C");
        assert_eq!(
            document.blocks()[0].lines()[0].words()[0]
                .characters()
                .len(),
            2
        );
    }

    #[test]
    fn accepts_windows_line_endings_and_uppercase_entities() {
        let input = hocr(
            "<div class='ocr_carea'><span class='ocr_line' title='bbox 0 0 20 10'><span class='ocrx_word' title='bbox 0 0 20 10; x_wconf 70'>A&#X42;</span></span></div>\r\n",
        );
        let document = parse_hocr(lang(), input.as_bytes()).expect("parse");
        assert_eq!(document.text(), "AB");
    }
}
