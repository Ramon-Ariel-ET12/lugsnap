use std::collections::BTreeMap;
use std::fmt::Display;
use std::str::FromStr;

use lugsnap_application::OcrError;
use lugsnap_domain::{Confidence, OcrBlock, OcrDocument, OcrLanguage, OcrLine, OcrWord, Rect};

const HEADER: [&str; 12] = [
    "level",
    "page_num",
    "block_num",
    "par_num",
    "line_num",
    "word_num",
    "left",
    "top",
    "width",
    "height",
    "conf",
    "text",
];

struct ParsedWord {
    page: u32,
    block: u32,
    paragraph: u32,
    line: u32,
    word_number: u32,
    word: OcrWord,
}

/// Parses Tesseract 5 TSV output into structured blocks, lines, and words.
pub(crate) fn parse_tsv(language: OcrLanguage, input: &[u8]) -> Result<OcrDocument, OcrError> {
    let text = std::str::from_utf8(input)
        .map_err(|_| OcrError::InvalidOutput("TSV output is not valid UTF-8".to_owned()))?;
    let mut lines = text.lines();

    let header = lines
        .next()
        .ok_or_else(|| OcrError::InvalidOutput("tesseract returned empty TSV output".to_owned()))?;
    let header = header.trim_start_matches('\u{feff}');
    let columns: Vec<&str> = header.split('\t').collect();
    if columns.as_slice() != &HEADER[..] {
        return Err(OcrError::InvalidOutput(format!(
            "unexpected TSV header: expected {} columns, found {}",
            HEADER.len(),
            columns.len()
        )));
    }

    let mut parsed = Vec::new();
    for (index, line) in lines.enumerate() {
        let line_number = index + 2;
        if line.trim().is_empty() {
            continue;
        }

        let fields: Vec<&str> = line.splitn(12, '\t').collect();
        if fields.len() != 12 {
            return Err(OcrError::InvalidOutput(format!(
                "malformed TSV row at line {line_number}: expected 12 columns, found {}",
                fields.len()
            )));
        }

        let level: u32 = parse_column(fields[0], "level", line_number)?;
        let page: u32 = parse_column(fields[1], "page_num", line_number)?;
        let block: u32 = parse_column(fields[2], "block_num", line_number)?;
        let paragraph: u32 = parse_column(fields[3], "par_num", line_number)?;
        let line_num: u32 = parse_column(fields[4], "line_num", line_number)?;
        let word_number: u32 = parse_column(fields[5], "word_num", line_number)?;
        let left: i32 = parse_column(fields[6], "left", line_number)?;
        let top: i32 = parse_column(fields[7], "top", line_number)?;
        let width: u32 = parse_column(fields[8], "width", line_number)?;
        let height: u32 = parse_column(fields[9], "height", line_number)?;
        let conf: f64 = parse_column(fields[10], "conf", line_number)?;
        if !conf.is_finite() {
            return Err(invalid(format!(
                "line {line_number}: confidence is not finite"
            )));
        }

        if level != 5 {
            continue;
        }
        if conf < 0.0 {
            continue;
        }
        let word_text = fields[11].trim();
        if word_text.is_empty() || width == 0 || height == 0 {
            continue;
        }
        let Ok(rect) = Rect::new(left, top, width, height) else {
            continue;
        };
        let confidence = Confidence::new(conf.clamp(0.0, 100.0) as f32)
            .map_err(|error| invalid(format!("line {line_number}: invalid confidence: {error}")))?;

        parsed.push(ParsedWord {
            page,
            block,
            paragraph,
            line: line_num,
            word_number,
            word: OcrWord::new(word_text, rect, confidence),
        });
    }

    parsed.sort_by_key(|entry| {
        (
            entry.page,
            entry.block,
            entry.paragraph,
            entry.line,
            entry.word_number,
        )
    });

    let mut line_groups: BTreeMap<(u32, u32, u32, u32), Vec<OcrWord>> = BTreeMap::new();
    for entry in parsed {
        line_groups
            .entry((entry.page, entry.block, entry.paragraph, entry.line))
            .or_default()
            .push(entry.word);
    }

    let mut block_groups: BTreeMap<(u32, u32), Vec<OcrLine>> = BTreeMap::new();
    for ((page, block, _paragraph, _line), words) in line_groups {
        let line = build_line(words)?;
        block_groups.entry((page, block)).or_default().push(line);
    }

    let mut blocks = Vec::with_capacity(block_groups.len());
    for lines in block_groups.into_values() {
        blocks.push(build_block(lines)?);
    }

    Ok(OcrDocument::new(language, blocks))
}

fn parse_column<T>(value: &str, column: &str, line_number: usize) -> Result<T, OcrError>
where
    T: FromStr,
    T::Err: Display,
{
    value.parse::<T>().map_err(|error| {
        invalid(format!(
            "line {line_number}: invalid {column} `{value}`: {error}"
        ))
    })
}

fn invalid(message: String) -> OcrError {
    OcrError::InvalidOutput(message)
}

fn build_line(words: Vec<OcrWord>) -> Result<OcrLine, OcrError> {
    let rect = union_rects(words.iter().map(OcrWord::bounding_box))?
        .ok_or_else(|| invalid("TSV line contained no usable words".to_owned()))?;
    let confidence = mean_confidence(words.iter().map(OcrWord::confidence))?;
    let text = words
        .iter()
        .map(OcrWord::text)
        .collect::<Vec<_>>()
        .join(" ");
    Ok(OcrLine::new(text, rect, confidence, words))
}

fn build_block(lines: Vec<OcrLine>) -> Result<OcrBlock, OcrError> {
    let rect = union_rects(lines.iter().map(OcrLine::bounding_box))?
        .ok_or_else(|| invalid("TSV block contained no usable lines".to_owned()))?;
    let confidence = mean_confidence(
        lines
            .iter()
            .flat_map(|line| line.words().iter())
            .map(OcrWord::confidence),
    )?;
    let text = lines
        .iter()
        .map(OcrLine::text)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(OcrBlock::new(text, rect, confidence, lines))
}

fn union_rects(rects: impl Iterator<Item = Rect>) -> Result<Option<Rect>, OcrError> {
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

    let Some((left, top, right, bottom)) = bounds else {
        return Ok(None);
    };
    let x = i32::try_from(left)
        .map_err(|_| invalid("TSV bounding box x coordinate overflowed".to_owned()))?;
    let y = i32::try_from(top)
        .map_err(|_| invalid("TSV bounding box y coordinate overflowed".to_owned()))?;
    let width = u32::try_from(right - left)
        .map_err(|_| invalid("TSV bounding box width overflowed".to_owned()))?;
    let height = u32::try_from(bottom - top)
        .map_err(|_| invalid("TSV bounding box height overflowed".to_owned()))?;
    let rect = Rect::new(x, y, width, height)
        .map_err(|error| invalid(format!("invalid TSV bounding box: {error}")))?;
    Ok(Some(rect))
}

fn mean_confidence(confidences: impl Iterator<Item = Confidence>) -> Result<Confidence, OcrError> {
    let mut sum = 0.0_f64;
    let mut count = 0_u32;
    for confidence in confidences {
        sum += f64::from(confidence.value());
        count += 1;
    }
    if count == 0 {
        return Err(invalid("TSV aggregate contained no confidences".to_owned()));
    }
    let mean = (sum / f64::from(count)).clamp(0.0, 100.0) as f32;
    Confidence::new(mean).map_err(|error| invalid(format!("invalid aggregate confidence: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> String {
        HEADER.join("\t")
    }

    fn lang() -> OcrLanguage {
        OcrLanguage::new("eng").expect("valid language")
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect::new(x, y, width, height).expect("valid rect")
    }

    fn fixture() -> String {
        let mut tsv = header();
        tsv.push('\n');
        // Non-word rows are skipped.
        tsv.push_str("1\t1\t0\t0\t0\t0\t0\t0\t300\t200\t-1\t\n");
        tsv.push_str("4\t1\t1\t1\t1\t0\t10\t20\t70\t13\t-1\tHello world\n");
        tsv.push_str("5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t90.0\tHello\n");
        tsv.push_str("5\t1\t1\t1\t1\t2\t45\t21\t35\t12\t80.0\tworld\n");
        tsv.push_str("5\t1\t1\t1\t2\t1\t10\t40\t40\t10\t70.0\tagain\n");
        tsv.push_str("4\t1\t2\t1\t1\t0\t100\t50\t50\t12\t-1\tSecond\n");
        tsv.push_str("5\t1\t2\t1\t1\t1\t100\t50\t50\t12\t60.0\tSecond\n");
        tsv
    }

    #[test]
    fn builds_blocks_lines_and_words_in_order() {
        let document = parse_tsv(lang(), fixture().as_bytes()).expect("parse succeeds");

        assert_eq!(document.language(), &lang());
        assert_eq!(document.text(), "Hello world\nagain\nSecond");

        let blocks = document.blocks();
        assert_eq!(blocks.len(), 2);

        let first = &blocks[0];
        assert_eq!(first.text(), "Hello world\nagain");
        assert_eq!(first.bounding_box(), rect(10, 20, 70, 30));
        assert!((first.confidence().value() - 80.0).abs() < 0.001);
        assert_eq!(first.lines().len(), 2);

        let hello_line = &first.lines()[0];
        assert_eq!(hello_line.text(), "Hello world");
        assert_eq!(hello_line.bounding_box(), rect(10, 20, 70, 13));
        assert!((hello_line.confidence().value() - 85.0).abs() < 0.001);
        assert_eq!(hello_line.words().len(), 2);
        assert_eq!(hello_line.words()[0].text(), "Hello");
        assert_eq!(hello_line.words()[1].text(), "world");
        assert_eq!(hello_line.words()[0].bounding_box(), rect(10, 20, 30, 12));

        let second_line = &first.lines()[1];
        assert_eq!(second_line.text(), "again");
        assert_eq!(second_line.bounding_box(), rect(10, 40, 40, 10));

        let second = &blocks[1];
        assert_eq!(second.text(), "Second");
        assert_eq!(second.bounding_box(), rect(100, 50, 50, 12));
        assert!((second.confidence().value() - 60.0).abs() < 0.001);
    }

    #[test]
    fn header_only_is_empty_document() {
        let document =
            parse_tsv(lang(), format!("{}\n", header()).as_bytes()).expect("empty result parses");

        assert!(document.blocks().is_empty());
        assert_eq!(document.text(), "");
    }

    #[test]
    fn rejects_empty_missing_and_wrong_header() {
        for input in ["", "not a header\n", "level\tpage_num\n"] {
            let error = parse_tsv(lang(), input.as_bytes()).expect_err("must fail");
            assert!(
                matches!(error, OcrError::InvalidOutput(_)),
                "input `{input}`"
            );
        }
    }

    #[test]
    fn rejects_malformed_rows() {
        let short_row = format!("{}\n5\t1\t1\n", header());
        let bad_number = format!("{}\n5\tx\t1\t1\t1\t1\t0\t0\t10\t10\t90\text\n", header());

        assert!(matches!(
            parse_tsv(lang(), short_row.as_bytes()),
            Err(OcrError::InvalidOutput(_))
        ));
        assert!(matches!(
            parse_tsv(lang(), bad_number.as_bytes()),
            Err(OcrError::InvalidOutput(_))
        ));
    }

    #[test]
    fn skips_negative_confidence_empty_text_and_zero_size_words() {
        let tsv = format!(
            "{}\n5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t-5\tbad\n5\t1\t1\t1\t1\t2\t10\t20\t30\t12\t90.0\t   \n5\t1\t1\t1\t1\t3\t10\t20\t0\t12\t90.0\tempty\n5\t1\t1\t1\t1\t4\t10\t20\t30\t12\t90.0\tvalid\n",
            header()
        );

        let document = parse_tsv(lang(), tsv.as_bytes()).expect("parse succeeds");

        assert_eq!(document.text(), "valid");
        assert_eq!(document.blocks()[0].lines()[0].words().len(), 1);
    }

    #[test]
    fn clamps_out_of_range_confidence() {
        let tsv = format!(
            "{}\n5\t1\t1\t1\t1\t1\t0\t0\t10\t10\t150.0\tclamped\n",
            header()
        );

        let document = parse_tsv(lang(), tsv.as_bytes()).expect("parse succeeds");

        assert_eq!(document.blocks()[0].confidence().value(), 100.0);
    }

    #[test]
    fn accepts_windows_line_endings() {
        let tsv = format!(
            "{}\r\n5\t1\t1\t1\t1\t1\t0\t0\t10\t10\t90.0\tline\r\n",
            header()
        );

        let document = parse_tsv(lang(), tsv.as_bytes()).expect("parse succeeds");
        assert_eq!(document.text(), "line");
    }

    #[test]
    fn sorts_unsorted_rows_and_groups_separate_paragraphs() {
        let tsv = format!(
            "{}\n\
             5\t1\t1\t2\t1\t1\t0\t100\t20\t10\t80.0\tsecond\n\
             5\t1\t1\t1\t2\t1\t0\t40\t20\t10\t70.0\tlower\n\
             5\t1\t1\t1\t1\t2\t30\t20\t20\t10\t90.0\tupper\n\
             5\t1\t1\t1\t1\t1\t0\t20\t20\t10\t90.0\tfirst\n",
            header()
        );

        let document = parse_tsv(lang(), tsv.as_bytes()).expect("parse succeeds");

        assert_eq!(document.text(), "first upper\nlower\nsecond");
        let lines = document.blocks()[0].lines();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].words()[0].text(), "first");
        assert_eq!(lines[0].words()[1].text(), "upper");
        assert_eq!(lines[1].text(), "lower");
        assert_eq!(lines[2].text(), "second");
        assert_eq!(lines[0].bounding_box(), rect(0, 20, 50, 10));
    }

    #[test]
    fn rejects_non_utf8_output() {
        let error = parse_tsv(lang(), &[0xff, 0xfe]).expect_err("must fail");
        assert!(matches!(error, OcrError::InvalidOutput(_)));
    }
}
