//! Generates the visibility fixtures under `tests/fixtures/visibility/`:
//! text a reader cannot see (under an annotation that covers it, painted
//! over, drawn in the colour beneath it, or invisible) next to text a
//! reader can, with `expected.json` saying which words each page's
//! Markdown must hold ("in") and must not hold ("out"), and how much hidden
//! and invisible text it counts. `tests/visibility_fixtures.rs` checks the
//! extractor against it; a viewer can use the same files and "in" sets as
//! its oracle.
//!
//! Every fixture is synthetic: made-up words in the non-embedded
//! Helvetica (and digits in a drawn Type3 font), so no fixture holds a
//! real name. Each case line is three runs, a lead word, the case's word
//! and a tail word, so every hidden word is a stretch of its own between
//! kept words; under each page's cases a paragraph of ordinary text keeps
//! the page a text page.
//!
//! Regenerate with `cargo run --example annotation_cover_fixtures`. The
//! output is deterministic (no timestamps, no document ID; only the drawn
//! scan image is compressed, by Flate at a fixed level).

use std::path::Path;

use lopdf::xref::XrefType;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde_json::{json, Value};

const PAGE_WIDTH: f32 = 612.0;
const PAGE_HEIGHT: f32 = 792.0;
const LEFT: f32 = 72.0;
const SIZE: f32 = 11.0;
/// From one case line's baseline to the next.
const LINE_STEP: f32 = 30.0;
const TOP: f32 = 720.0;
/// Between the runs of a case line: a space of the font, so the line reads
/// as one line of words.
const GAP: f32 = 278.0 * SIZE / 1000.0;

/// Helvetica advance widths (Adobe font metrics), as in `rtl_fixtures`.
fn helvetica_width(c: char) -> u16 {
    match c {
        ' ' | '.' | ',' | ':' | ';' => 278,
        '-' | '(' | ')' | 'r' => 333,
        '0'..='9' => 556,
        '%' => 889,
        'i' | 'j' | 'l' => 222,
        'f' | 't' | 'I' => 278,
        'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' | 'J' => 500,
        'm' => 833,
        'w' => 722,
        'A' | 'B' | 'E' | 'K' | 'P' | 'V' | 'X' | 'Y' => 667,
        'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 722,
        'F' | 'T' | 'Z' => 611,
        'G' | 'O' | 'Q' => 778,
        'L' => 556,
        'M' => 833,
        'S' => 667,
        'W' => 944,
        _ => 556,
    }
}

fn text_width(text: &str) -> f32 {
    text.chars()
        .map(|c| f32::from(helvetica_width(c)))
        .sum::<f32>()
        * SIZE
        / 1000.0
}

/// The paragraph under every text page's cases.
const FILLER: [&str; 10] = [
    "This paragraph of ordinary visible text keeps every fixture page a text page.",
    "It carries enough characters for the detector to read the page as text,",
    "even when the page also draws a picture somewhere above it.",
    "None of these lines is ever hidden, covered or drawn in a pale colour.",
    "They sit well below the band where each fixture draws its own cases.",
    "A page that draws an image needs ten text operators to count as text,",
    "so the paragraph runs on for a few more lines than it otherwise would.",
    "Each line is a separate show operator in plain black Helvetica.",
    "The words themselves carry no meaning beyond filling the page.",
    "This is the last line of the paragraph.",
];

fn filler() -> String {
    let mut content = String::new();
    for (i, line) in FILLER.iter().enumerate() {
        let y = 300.0 - i as f32 * 14.0;
        content.push_str(&format!(
            "BT /F1 {SIZE} Tf 0 g {LEFT} {y} Td ({line}) Tj ET\n"
        ));
    }
    content
}

/// A box `[x0, y0, x1, y1]`.
type Box4 = [f32; 4];

/// How a case's word is shown.
#[derive(Clone, Copy)]
struct Show {
    /// `Tr`.
    mode: u8,
    /// Fill gray, 0 black to 1 white.
    gray: f32,
}

const BLACK_TEXT: Show = Show { mode: 0, gray: 0.0 };

/// One page being built.
struct Page {
    content: String,
    annots: Vec<Dictionary>,
    xobjects: Dictionary,
    /// Fonts besides `/F1`.
    fonts: Dictionary,
    lines: usize,
    filler: bool,
    rotate: Option<i64>,
    crop_box: Option<Box4>,
    /// `/Annots` written as this object instead of the array of `annots`.
    annots_override: Option<AnnotsOverride>,
    expected_in: Vec<String>,
    expected_out: Vec<String>,
    hidden: u32,
    invisible: u32,
    needs_ocr: bool,
}

enum AnnotsOverride {
    /// Not an array.
    Integer,
    /// A reference to no object, an integer, then the page's annotations.
    BrokenEntries,
}

impl Page {
    fn new() -> Page {
        Page {
            content: String::new(),
            annots: Vec::new(),
            xobjects: Dictionary::new(),
            fonts: Dictionary::new(),
            lines: 0,
            filler: true,
            rotate: None,
            crop_box: None,
            annots_override: None,
            expected_in: Vec::new(),
            expected_out: Vec::new(),
            hidden: 0,
            invisible: 0,
            needs_ocr: false,
        }
    }

    /// The baseline of the next case line.
    fn next_y(&mut self) -> f32 {
        let y = TOP - self.lines as f32 * LINE_STEP;
        self.lines += 1;
        y
    }

    fn run(&mut self, x: f32, y: f32, text: &str, show: Show) {
        let body = format!(
            "BT /F1 {SIZE} Tf {} Tr {} g {x} {y} Td ({text}) Tj ET\n",
            show.mode, show.gray
        );
        // A clipping mode adds the glyphs to the clip: keep it to the run.
        if show.mode >= 4 {
            self.content.push_str(&format!("q {body}Q\n"));
        } else {
            self.content.push_str(&body);
        }
    }

    /// A case line `lead word tail`, the word shown as `show`; returns the
    /// word's box: its advance across, a quarter em below the baseline to
    /// an em above it.
    fn line(&mut self, lead: &str, word: &str, tail: &str, show: Show) -> Box4 {
        let y = self.next_y();
        self.line_at(y, lead, word, tail, show)
    }

    fn line_at(&mut self, y: f32, lead: &str, word: &str, tail: &str, show: Show) -> Box4 {
        let x_word = LEFT + text_width(lead) + GAP;
        let x_tail = x_word + text_width(word) + GAP;
        self.run(LEFT, y, lead, BLACK_TEXT);
        self.run(x_word, y, word, show);
        self.run(x_tail, y, tail, BLACK_TEXT);
        [x_word, y - 0.25 * SIZE, x_word + text_width(word), y + SIZE]
    }

    /// The case's word is expected out and counted as one hidden stretch;
    /// lead and tail in.
    fn hidden_case(&mut self, lead: &str, word: &str, tail: &str) {
        self.expect_in(&[lead, tail]);
        self.expected_out.push(word.into());
        self.hidden += 1;
    }

    /// Every word in.
    fn visible_case(&mut self, words: &[&str]) {
        self.expect_in(words);
    }

    fn expect_in(&mut self, words: &[&str]) {
        self.expected_in.extend(words.iter().map(|w| w.to_string()));
    }
}

/// `b` grown by `m` on every side.
fn grow(b: Box4, m: f32) -> Box4 {
    [b[0] - m, b[1] - m, b[2] + m, b[3] + m]
}

fn nums(values: &[f32]) -> Object {
    Object::Array(values.iter().map(|&v| Object::Real(v)).collect())
}

fn quad(b: Box4) -> Object {
    // Upper left, upper right, lower left, lower right, as viewers write it.
    nums(&[b[0], b[3], b[2], b[3], b[0], b[1], b[2], b[1]])
}

fn annot(subtype: &str, rect: Box4, extra: Dictionary) -> Dictionary {
    let mut dict = dictionary! {
        "Type" => "Annot",
        "Subtype" => Object::Name(subtype.as_bytes().to_vec()),
        "Rect" => nums(&rect),
    };
    for (key, value) in extra {
        dict.set(key, value);
    }
    dict
}

fn literal(text: &str) -> Object {
    Object::String(text.as_bytes().to_vec(), StringFormat::Literal)
}

/// A fixture: its file name, the case numbers it covers, its pages.
struct Fixture {
    file: &'static str,
    cases: &'static str,
    title: &'static str,
    pages: Vec<Page>,
}

/// Case 1: an unapplied `/Redact` covers its words whatever its flags,
/// appearance or colour.
fn cover_redact_flags() -> Fixture {
    let mut page = Page::new();
    let variants: [(&str, &str, &str, Dictionary); 7] = [
        ("redleada", "redwordzero", "redtaila", dictionary! {}),
        (
            "redleadb",
            "redwordhidden",
            "redtailb",
            dictionary! { "F" => 2 },
        ),
        (
            "redleadc",
            "redwordnoview",
            "redtailc",
            dictionary! { "F" => 32 },
        ),
        (
            "redleadd",
            "redwordprint",
            "redtaild",
            dictionary! { "F" => 4 },
        ),
        (
            "redleade",
            "redwordallflags",
            "redtaile",
            dictionary! { "F" => 38 },
        ),
        (
            "redleadf",
            "redwordblackic",
            "redtailf",
            dictionary! { "IC" => nums(&[0.0, 0.0, 0.0]) },
        ),
        ("redleadg", "redwordquads", "redtailg", dictionary! {}),
    ];
    for (i, (lead, word, tail, extra)) in variants.into_iter().enumerate() {
        let b = page.line(lead, word, tail, BLACK_TEXT);
        let mut dict = annot("Redact", grow(b, 1.0), extra);
        if i == 6 {
            // A /Rect over the whole line, the quad over the word: the
            // quad is the area.
            dict.set("Rect", nums(&[LEFT - 2.0, b[1] - 2.0, 500.0, b[3] + 2.0]));
            dict.set("QuadPoints", quad(grow(b, 1.0)));
        }
        page.annots.push(dict);
        page.hidden_case(lead, word, tail);
    }
    // With a filled appearance stream.
    let b = page.line("redleadh", "redwordappearance", "redtailh", BLACK_TEXT);
    let mut dict = annot("Redact", grow(b, 1.0), dictionary! {});
    dict.set(
        "AP",
        Object::Dictionary(dictionary! { "N" => Object::Null }),
    );
    page.annots.push(dict);
    page.hidden_case("redleadh", "redwordappearance", "redtailh");
    Fixture {
        file: "cover_redact_flags.pdf",
        cases: "1",
        title: "Redaction annotations with various flags",
        pages: vec![page],
    }
}

/// Case 2: an opaque, drawn, filled `/Square` covers its words whatever
/// its colour; a translucent, unfilled or undrawn one does not.
fn cover_square() -> Fixture {
    let mut page = Page::new();
    let covering: [(&str, &str, &str, Dictionary); 6] = [
        (
            "sqleada",
            "sqwordblack",
            "sqtaila",
            dictionary! { "IC" => nums(&[0.0]) },
        ),
        (
            "sqleadb",
            "sqwordwhite",
            "sqtailb",
            dictionary! { "IC" => nums(&[1.0, 1.0, 1.0]) },
        ),
        (
            "sqleadc",
            "sqwordred",
            "sqtailc",
            dictionary! { "IC" => nums(&[1.0, 0.0, 0.0]) },
        ),
        (
            "sqleadd",
            "sqwordgray",
            "sqtaild",
            dictionary! { "IC" => nums(&[0.5]) },
        ),
        (
            "sqleade",
            "sqwordprint",
            "sqtaile",
            dictionary! { "IC" => nums(&[0.0]), "F" => 4 },
        ),
        (
            "sqleadf",
            "sqwordcmyk",
            "sqtailf",
            dictionary! { "IC" => nums(&[0.0, 0.0, 0.0, 1.0]), "CA" => 1.0 },
        ),
    ];
    for (lead, word, tail, extra) in covering {
        let b = page.line(lead, word, tail, BLACK_TEXT);
        page.annots.push(annot("Square", grow(b, 1.0), extra));
        page.hidden_case(lead, word, tail);
    }
    let not_covering: [(&str, &str, &str, Dictionary); 4] = [
        (
            "sqleadg",
            "sqwordhalf",
            "sqtailg",
            dictionary! { "IC" => nums(&[0.0]), "CA" => 0.5 },
        ),
        (
            "sqleadh",
            "sqwordoutline",
            "sqtailh",
            dictionary! { "C" => nums(&[0.0]) },
        ),
        (
            "sqleadi",
            "sqwordhidden",
            "sqtaili",
            dictionary! { "IC" => nums(&[0.0]), "F" => 2 },
        ),
        (
            "sqleadj",
            "sqwordnoview",
            "sqtailj",
            dictionary! { "IC" => nums(&[0.0]), "F" => 32 },
        ),
    ];
    for (lead, word, tail, extra) in not_covering {
        let b = page.line(lead, word, tail, BLACK_TEXT);
        page.annots.push(annot("Square", grow(b, 1.0), extra));
        page.visible_case(&[lead, word, tail]);
    }
    Fixture {
        file: "cover_square.pdf",
        cases: "2",
        title: "Square annotations, opaque and not",
        pages: vec![page],
    }
}

/// Case 2, `/RD`: a square's margins are its left, top, right and bottom
/// differences from `/Rect` (ISO 32000-1, Table 180). Both squares have a
/// top margin of 0 and a large bottom one, so read as left, bottom, right,
/// top instead, the first one's box slides off its word and the second's
/// lands on one. Empty lines keep both boxes clear of the other lines in
/// either reading.
fn cover_square_rd() -> Fixture {
    const REACH: f32 = 40.0;
    let mut page = Page::new();
    let square = |rect, rd: [f32; 4]| {
        annot(
            "Square",
            rect,
            dictionary! { "IC" => nums(&[0.0]), "RD" => nums(&rd) },
        )
    };
    page.next_y();
    // The /Rect runs from the word down past it: bottom margin 40, top 0.
    let b = page.line("rdleada", "rdwordbottom", "rdtaila", BLACK_TEXT);
    let g = grow(b, 1.0);
    page.annots.push(square(
        [g[0], g[1] - REACH, g[2], g[3]],
        [0.0, 0.0, 0.0, REACH],
    ));
    page.hidden_case("rdleada", "rdwordbottom", "rdtaila");
    page.next_y();
    page.next_y();
    // The /Rect runs from the word up past it, bottom margin the word's
    // height and more: the box drawn is above the word, which stays.
    let b = page.line("rdleadb", "rdwordtop", "rdtailb", BLACK_TEXT);
    let g = grow(b, 1.0);
    let height = g[3] - g[1];
    page.annots.push(square(
        [g[0], g[1], g[2], g[3] + REACH],
        [0.0, 0.0, 0.0, height + 2.0],
    ));
    page.visible_case(&["rdleadb", "rdwordtop", "rdtailb"]);
    Fixture {
        file: "cover_square_rd.pdf",
        cases: "2 (/RD)",
        title: "Square annotations with top and bottom /RD margins",
        pages: vec![page],
    }
}

/// Case 3: a `/Highlight` covers words of low contrast with it.
fn cover_highlight() -> Fixture {
    let mut page = Page::new();
    let b = page.line("hlleada", "hlwordblack", "hltaila", BLACK_TEXT);
    page.annots.push(annot(
        "Highlight",
        grow(b, 1.0),
        dictionary! { "C" => nums(&[0.0, 0.0, 0.0]), "QuadPoints" => quad(grow(b, 1.0)) },
    ));
    page.hidden_case("hlleada", "hlwordblack", "hltaila");
    let b = page.line("hlleadb", "hlwordnavy", "hltailb", BLACK_TEXT);
    page.annots.push(annot(
        "Highlight",
        grow(b, 1.0),
        dictionary! { "C" => nums(&[0.0, 0.0, 0.4]), "QuadPoints" => quad(grow(b, 1.0)) },
    ));
    page.hidden_case("hlleadb", "hlwordnavy", "hltailb");
    // A /Rect over two lines, the quad over the first's word only.
    let first = page.line("hlleadc", "hlwordquad", "hltailc", BLACK_TEXT);
    let second = page.line("hlleadd", "hlwordrectonly", "hltaild", BLACK_TEXT);
    page.annots.push(annot(
        "Highlight",
        [LEFT - 2.0, second[1] - 2.0, 500.0, first[3] + 2.0],
        dictionary! { "C" => nums(&[0.0]), "QuadPoints" => quad(grow(first, 1.0)) },
    ));
    page.hidden_case("hlleadc", "hlwordquad", "hltailc");
    page.visible_case(&["hlleadd", "hlwordrectonly", "hltaild"]);
    let not_covering: [(&str, &str, &str, Dictionary); 4] = [
        (
            "hlleade",
            "hlwordyellow",
            "hltaile",
            dictionary! { "C" => nums(&[1.0, 1.0, 0.0]) },
        ),
        (
            "hlleadf",
            "hlwordhalf",
            "hltailf",
            dictionary! { "C" => nums(&[0.0]), "CA" => 0.5 },
        ),
        (
            "hlleadg",
            "hlwordhidden",
            "hltailg",
            dictionary! { "C" => nums(&[0.0]), "F" => 2 },
        ),
        ("hlleadh", "hlwordnocolour", "hltailh", dictionary! {}),
    ];
    for (lead, word, tail, extra) in not_covering {
        let b = page.line(lead, word, tail, BLACK_TEXT);
        let mut extra = extra;
        extra.set("QuadPoints", quad(grow(b, 1.0)));
        page.annots.push(annot("Highlight", grow(b, 1.0), extra));
        page.visible_case(&[lead, word, tail]);
    }
    Fixture {
        file: "cover_highlight.pdf",
        cases: "3",
        title: "Highlight annotations, dark and light",
        pages: vec![page],
    }
}

/// A 2x2 opaque gray image XObject.
fn gray_image(doc: &mut Document, level: u8) -> ObjectId {
    doc.add_object(Object::Stream(
        Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
            },
            vec![level; 4],
        )
        .with_compression(false),
    ))
}

/// Case 4: the paint the extractor judged before annotations still hides
/// what it hid.
fn cover_paint_regressions(doc: &mut Document) -> Fixture {
    let mut page = Page::new();
    // The ink box `hidden_paint` must see held whole.
    let paint_box = |b: Box4| [b[0] - 3.0, b[1] - 2.0, b[2] + 3.0, b[3] + 2.0];
    let b = page.line("pleada", "pwordblackfill", "ptaila", BLACK_TEXT);
    let r = paint_box(b);
    page.content.push_str(&format!(
        "q 0 g {} {} {} {} re f Q\n",
        r[0],
        r[1],
        r[2] - r[0],
        r[3] - r[1]
    ));
    page.hidden_case("pleada", "pwordblackfill", "ptaila");
    let b = page.line("pleadb", "pwordwhitefill", "ptailb", BLACK_TEXT);
    let r = paint_box(b);
    page.content.push_str(&format!(
        "q 1 g {} {} {} {} re f Q\n",
        r[0],
        r[1],
        r[2] - r[0],
        r[3] - r[1]
    ));
    page.hidden_case("pleadb", "pwordwhitefill", "ptailb");
    let b = page.line("pleadc", "pwordimage", "ptailc", BLACK_TEXT);
    let r = paint_box(b);
    page.xobjects
        .set("Im1", Object::Reference(gray_image(doc, 0x40)));
    page.content.push_str(&format!(
        "q {} 0 0 {} {} {} cm /Im1 Do Q\n",
        r[2] - r[0],
        r[3] - r[1],
        r[0],
        r[1]
    ));
    page.hidden_case("pleadc", "pwordimage", "ptailc");
    page.line(
        "pleadd",
        "pwordwhitetext",
        "ptaild",
        Show { mode: 0, gray: 1.0 },
    );
    page.hidden_case("pleadd", "pwordwhitetext", "ptaild");
    // Text over a pale fill drawn before it stays.
    let y = page.next_y();
    page.content.push_str(&format!(
        "q 0.9 g {} {} 300 {} re f Q\n",
        LEFT - 4.0,
        y - 6.0,
        SIZE + 10.0
    ));
    page.line_at(y, "pleade", "pwordonpale", "ptaile", BLACK_TEXT);
    page.visible_case(&["pleade", "pwordonpale", "ptaile"]);
    Fixture {
        file: "cover_paint_regressions.pdf",
        cases: "4",
        title: "Paint that hides text, with no annotation",
        pages: vec![page],
    }
}

/// Case 5: a covered word printed uncovered elsewhere, on the same page and
/// on the next: covered copies out, uncovered ones in, by position.
fn cover_duplicate() -> Fixture {
    let mut first = Page::new();
    let b = first.line("dupleada", "dupsecret", "duptaila", BLACK_TEXT);
    first
        .annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    first.hidden_case("dupleada", "dupsecret", "duptaila");
    first.line("dupleadb", "dupsecret", "duptailb", BLACK_TEXT);
    first.visible_case(&["dupleadb", "dupsecret", "duptailb"]);
    let b = first.line("dupleadc", "dupacross", "duptailc", BLACK_TEXT);
    first
        .annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    first.hidden_case("dupleadc", "dupacross", "duptailc");
    // "dupsecret" is both in and out on page 1: the checks count it once.
    first.expected_out.retain(|w| w != "dupsecret");

    let mut second = Page::new();
    second.line("dupleadd", "dupacross", "duptaild", BLACK_TEXT);
    second.visible_case(&["dupleadd", "dupacross", "duptaild"]);
    Fixture {
        file: "cover_duplicate.pdf",
        cases: "5",
        title: "A covered word printed uncovered elsewhere",
        pages: vec![first, second],
    }
}

/// Case 6: a mark over part of a line takes the words it holds at least
/// half of, and only those.
fn cover_partial_line() -> Fixture {
    let mut page = Page::new();
    // One run of three words; the redaction holds the middle word.
    let y = page.next_y();
    let lead = "partleada ";
    let word = "partwordsplit";
    let run = format!("{lead}{word} parttaila");
    page.run(LEFT, y, &run, BLACK_TEXT);
    let x0 = LEFT + text_width(lead);
    let b = [x0, y - 0.25 * SIZE, x0 + text_width(word), y + SIZE];
    page.annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    page.hidden_case("partleada", word, "parttaila");
    // A sliver over a quarter of a word's first character (and its full
    // height), under half of any character, leaves it. (A box over part of
    // a word takes the characters it holds by half: case 6,
    // `cover_single_run_token`.)
    let b = page.line("partleadb", "partwordgrazed", "parttailb", BLACK_TEXT);
    page.annots.push(annot(
        "Redact",
        [
            b[0] - 2.0,
            b[1] - 3.0,
            b[0] + 0.25 * text_width("p"),
            b[3] + 3.0,
        ],
        dictionary! {},
    ));
    page.visible_case(&["partleadb", "partwordgrazed", "parttailb"]);
    // A box over 60% takes it.
    let b = page.line("partleadc", "partwordmost", "parttailc", BLACK_TEXT);
    let w = b[2] - b[0];
    page.annots.push(annot(
        "Redact",
        [b[0] + 0.4 * w, b[1] - 3.0, b[2] + 2.0, b[3] + 3.0],
        dictionary! {},
    ));
    page.hidden_case("partleadc", "partwordmost", "parttailc");
    // A mirrored run (`-1 0 0 1 Tm`) paints its first word at the right
    // end: the redaction there takes that word, not its neighbour.
    let y = page.next_y();
    let (gone, kept) = ("mirrorgone", "mirrorkept");
    let right = LEFT + text_width(gone) + GAP + text_width(kept);
    page.content.push_str(&format!(
        "BT /F1 {SIZE} Tf -1 0 0 1 {right} {y} Tm ({gone} {kept}) Tj ET\n"
    ));
    let b = [right - text_width(gone), y - 0.25 * SIZE, right, y + SIZE];
    page.annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    page.expect_in(&[kept]);
    page.expected_out.push(gone.into());
    page.hidden += 1;
    // A `TJ` that moves the pen back past the start of the word it painted:
    // the run's measured width is below zero, its glyphs still under the
    // redaction.
    let y = page.next_y();
    let (lead, word, tail) = ("penbacklead", "penbackword", "penbacktail");
    let x_word = LEFT + text_width(lead) + GAP;
    page.run(LEFT, y, lead, BLACK_TEXT);
    let back = (text_width(word) + 2.0 * GAP) * 1000.0 / SIZE;
    page.content.push_str(&format!(
        "BT /F1 {SIZE} Tf {x_word} {y} Td [({word}) {back}] TJ ET\n"
    ));
    page.run(x_word + text_width(word) + GAP, y, tail, BLACK_TEXT);
    let b = [x_word, y - 0.25 * SIZE, x_word + text_width(word), y + SIZE];
    page.annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    page.hidden_case(lead, word, tail);
    Fixture {
        file: "cover_partial_line.pdf",
        cases: "6",
        title: "Marks over part of a line",
        pages: vec![page],
    }
}

/// Case 6 for OCR: a mark over the end of a token, `Account:1234` shown as
/// two runs with nothing between them and the mark on `1234` alone, and a
/// dark highlight the same way over `5678` in `Routing:5678`. Native
/// extraction judges each run alone and leaves the digits out; OCR reads
/// each line's token as one word, of which the mark holds under half
/// (lawkitt/mdoc#1850).
fn cover_joined_token() -> Fixture {
    let mut page = Page::new();
    let marks: [(&str, &str, &str, &str, Dictionary); 2] = [
        ("Account:", "1234", "joinedtaila", "Redact", dictionary! {}),
        (
            "Routing:",
            "5678",
            "joinedtailb",
            "Highlight",
            dictionary! { "C" => nums(&[0.0, 0.0, 0.0]) },
        ),
    ];
    for (lead, digits, tail, subtype, extra) in marks {
        let y = page.next_y();
        let x_digits = LEFT + text_width(lead);
        let x_tail = x_digits + text_width(digits) + GAP;
        page.run(LEFT, y, lead, BLACK_TEXT);
        page.run(x_digits, y, digits, BLACK_TEXT);
        page.run(x_tail, y, tail, BLACK_TEXT);
        let b = grow(
            [
                x_digits,
                y - 0.25 * SIZE,
                x_digits + text_width(digits),
                y + SIZE,
            ],
            1.0,
        );
        let mut extra = extra;
        if subtype == "Highlight" {
            extra.set("QuadPoints", quad(b));
        }
        page.annots.push(annot(subtype, b, extra));
        page.expect_in(&[&lead.to_lowercase().replace(':', ""), tail]);
        page.expected_out.push(digits.into());
        page.hidden += 1;
    }
    Fixture {
        file: "cover_joined_token.pdf",
        cases: "6",
        title: "Marks over the end of a joined token",
        pages: vec![page],
    }
}

/// Case 6 in one run: `Account:1234` drawn by a single text-showing
/// operator, a mark over the digits alone (lawkitt/mdoc#1850).
fn cover_single_run_token() -> Fixture {
    let mut page = Page::new();
    let marks: [(&str, &str, &str, &str, Dictionary); 2] = [
        ("Account:", "1234", "singletaila", "Redact", dictionary! {}),
        (
            "Routing:",
            "5678",
            "singletailb",
            "Highlight",
            dictionary! { "C" => nums(&[0.0, 0.0, 0.0]) },
        ),
    ];
    for (lead, digits, tail, subtype, extra) in marks {
        let y = page.next_y();
        let token = format!("{lead}{digits}");
        let x_digits = LEFT + text_width(lead);
        let x_tail = LEFT + text_width(&token) + GAP;
        page.run(LEFT, y, &token, BLACK_TEXT);
        page.run(x_tail, y, tail, BLACK_TEXT);
        let b = grow(
            [
                x_digits,
                y - 0.25 * SIZE,
                x_digits + text_width(digits),
                y + SIZE,
            ],
            1.0,
        );
        let mut extra = extra;
        if subtype == "Highlight" {
            extra.set("QuadPoints", quad(b));
        }
        page.annots.push(annot(subtype, b, extra));
        page.expect_in(&[&lead.to_lowercase().replace(':', ""), tail]);
        page.expected_out.push(digits.into());
        page.hidden += 1;
    }
    Fixture {
        file: "cover_single_run_token.pdf",
        cases: "6",
        title: "Marks over the end of a token in one run",
        pages: vec![page],
    }
}

/// The advance of `text` in Helvetica at `SIZE` under `tc Tc tw Tw tz Tz`.
fn spaced_width(text: &str, tc: f32, tw: f32, tz: f32) -> f32 {
    text.chars()
        .map(|c| {
            f32::from(helvetica_width(c)) * SIZE / 1000.0 + tc + if c == ' ' { tw } else { 0.0 }
        })
        .sum::<f32>()
        * tz
        / 100.0
}

/// Case 6 in one proportional run: digits between runs of wide and narrow
/// letters (`WWWWWWWW 1234 iiiiiiiiiiii`), a mark tight over the digits.
/// Each glyph is placed by its own advance, `Tc`, `Tw` and `Tz` included;
/// an equal share of the run's width per character would put the digits
/// under the `W`s, miss them, and take letters instead (lawkitt/mdoc#1863).
fn cover_proportional_run() -> Fixture {
    let mut page = Page::new();
    let lines: [(&str, &str, &str, &str, f32, f32, f32); 3] = [
        (
            "WWWWWWWW",
            "1234",
            "iiiiiiiiiiii",
            "Redact",
            0.0,
            0.0,
            100.0,
        ),
        ("iiiiiiiiii", "5678", "WWWWWW", "Highlight", 0.0, 0.0, 100.0),
        ("WWWWWWW", "9012", "iiiiiiiiiii", "Redact", 1.5, 4.0, 80.0),
    ];
    for (lead, digits, tail, subtype, tc, tw, tz) in lines {
        let y = page.next_y();
        let lead_run = format!("{lead} ");
        let x_digits = LEFT + spaced_width(&lead_run, tc, tw, tz);
        // Its last glyph's spacing lies past what the digits paint.
        let x_end = x_digits + spaced_width(digits, tc, tw, tz) - tc * tz / 100.0;
        page.content.push_str(&format!(
            "BT /F1 {SIZE} Tf {tc} Tc {tw} Tw {tz} Tz {LEFT} {y} Td ({lead_run}{digits} {tail}) Tj ET\n"
        ));
        let b = grow([x_digits, y - 0.25 * SIZE, x_end, y + SIZE], 0.5);
        let mut extra = match subtype {
            "Highlight" => dictionary! { "C" => nums(&[0.0, 0.0, 0.0]) },
            _ => dictionary! {},
        };
        if subtype == "Highlight" {
            extra.set("QuadPoints", quad(b));
        }
        page.annots.push(annot(subtype, b, extra));
        page.hidden_case(&lead.to_lowercase(), digits, &tail.to_lowercase());
    }
    Fixture {
        file: "cover_proportional_run.pdf",
        cases: "6",
        title: "Marks over the digits of a proportional run",
        pages: vec![page],
    }
}

/// Case 6 under `/ActualText`: the replacement `Account:1234` says nothing
/// of which glyph each of its characters stands for, so a mark over one of
/// the span's glyphs (the digits) takes all of it, and a sliver over under
/// half of any glyph takes none (lawkitt/mdoc#1863).
fn cover_actual_text() -> Fixture {
    let mut page = Page::new();
    let lines: [(&str, &str, &str, bool); 2] = [
        ("Account:", "1234", "actualtaila", true),
        ("Routing:", "5678", "actualtailb", false),
    ];
    for (lead, digits, tail, covered) in lines {
        let y = page.next_y();
        let token = format!("{lead}{digits}");
        let x_tail = LEFT + text_width(&token) + GAP;
        page.content.push_str(&format!(
            "BT /F1 {SIZE} Tf 0 g {LEFT} {y} Td /Span << /ActualText ({token}) >> BDC ({token}) Tj EMC ET\n"
        ));
        page.run(x_tail, y, tail, BLACK_TEXT);
        let x_digits = LEFT + text_width(lead);
        // The digits, or a sliver over a quarter of the first digit and its
        // full height: under half of any glyph.
        let mark = if covered {
            grow(
                [
                    x_digits,
                    y - 0.25 * SIZE,
                    x_digits + text_width(digits),
                    y + SIZE,
                ],
                1.0,
            )
        } else {
            [
                x_digits,
                y - 0.25 * SIZE - 3.0,
                x_digits + 0.25 * text_width(&digits[..1]),
                y + SIZE + 3.0,
            ]
        };
        page.annots.push(annot("Redact", mark, dictionary! {}));
        let lead_word = lead.to_lowercase().replace(':', "");
        if covered {
            page.expect_in(&[tail]);
            page.expected_out.extend([lead_word, digits.to_string()]);
            page.hidden += 1;
        } else {
            page.visible_case(&[&lead_word, digits, tail]);
        }
    }
    Fixture {
        file: "cover_actual_text.pdf",
        cases: "6",
        title: "Marks over part of an ActualText span",
        pages: vec![page],
    }
}

/// Case 6 under `/ActualText`, in a Type3 font whose matrix renders its
/// glyphs a tenth of the `Tf` size (`/FontMatrix` y 0.001, glyph box 100
/// units high): at `110 Tf` its digits stand `SIZE` high, and a mark tight
/// over them takes the span, as one over Helvetica's does; a sliver over
/// under half of the first digit takes none (lawkitt/mdoc#1877).
fn cover_type3_scale(doc: &mut Document) -> Fixture {
    let mut page = Page::new();
    page.fonts.set("F2", add_type3_digits(doc));
    let lines: [(&str, &str, &str, bool); 2] = [
        ("Badge:", "5678", "typethreetaila", true),
        ("Locker:", "2468", "typethreetailb", false),
    ];
    for (lead, digits, tail, covered) in lines {
        let y = page.next_y();
        let digit_width = TYPE3_ADVANCE * 0.001 * 10.0 * SIZE;
        let x_digits = LEFT + text_width(lead);
        let x_tail = x_digits + digit_width * digits.len() as f32 + GAP;
        page.content.push_str(&format!(
            "BT 0 g {LEFT} {y} Td /Span << /ActualText ({lead}{digits}) >> BDC \
             /F1 {SIZE} Tf ({lead}) Tj /F2 {} Tf ({digits}) Tj EMC ET\n",
            10.0 * SIZE
        ));
        page.run(x_tail, y, tail, BLACK_TEXT);
        let mark = if covered {
            grow(
                [
                    x_digits,
                    y,
                    x_digits + digit_width * digits.len() as f32,
                    y + SIZE,
                ],
                1.0,
            )
        } else {
            [
                x_digits,
                y - 0.25 * SIZE - 3.0,
                x_digits + 0.25 * digit_width,
                y + SIZE + 3.0,
            ]
        };
        page.annots.push(annot("Redact", mark, dictionary! {}));
        let lead_word = lead.to_lowercase().replace(':', "");
        if covered {
            page.expect_in(&[tail]);
            page.expected_out.extend([lead_word, digits.to_string()]);
            page.hidden += 1;
        } else {
            page.visible_case(&[&lead_word, digits, tail]);
        }
    }
    Fixture {
        file: "cover_type3_scale.pdf",
        cases: "6",
        title: "A mark over an ActualText span in a scaled Type3 font",
        pages: vec![page],
    }
}

/// A Type3 glyph's advance and box width, in glyph units.
const TYPE3_ADVANCE: f32 = 60.0;

/// A Type3 font of the digits, each a filled box `TYPE3_ADVANCE` across
/// and 100 units high, whose matrix renders a glyph unit 0.001 of the
/// size: a tenth of an em high.
fn add_type3_digits(doc: &mut Document) -> Object {
    let names = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    let advance = TYPE3_ADVANCE as i64;
    let mut procs = Dictionary::new();
    for name in names {
        let glyph = doc.add_object(Object::Stream(
            Stream::new(
                dictionary! {},
                format!("{advance} 0 0 0 {advance} 100 d1 0 0 {advance} 100 re f").into_bytes(),
            )
            .with_compression(false),
        ));
        procs.set(name, glyph);
    }
    let mut differences: Vec<Object> = vec![48.into()];
    differences.extend(names.iter().map(|&name| Object::Name(name.into())));
    let to_unicode = doc.add_object(Object::Stream(
        Stream::new(
            dictionary! {},
            b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
/CMapName /Digits-UCS def /CMapType 2 def \
1 begincodespacerange <00> <FF> endcodespacerange \
1 beginbfrange <30> <39> <0030> endbfrange \
endcmap CMapName currentdict /CMap defineresource pop end end"
                .to_vec(),
        )
        .with_compression(false),
    ));
    Object::Reference(doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type3",
        "FontMatrix" => nums(&[0.001, 0.0, 0.0, 0.001, 0.0, 0.0]),
        "FontBBox" => vec![0.into(), 0.into(), advance.into(), 100.into()],
        "CharProcs" => procs,
        "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => differences },
        "FirstChar" => 48,
        "LastChar" => 57,
        "Widths" => vec![Object::Integer(advance); 10],
        "ToUnicode" => to_unicode,
        "Resources" => dictionary! {},
    }))
}

/// Dots per inch of the drawn scan.
const SCAN_DPI: f32 = 200.0;

/// Size of the drawn scan's words and of the text layer over them.
const SCAN_SIZE: f32 = 20.0;

/// A 9-row bitmap glyph (rows 0-6 above the baseline, 7-8 below), for the
/// letters the scan's words use.
fn scan_glyph(c: char) -> [&'static str; 9] {
    match c {
        'a' => [
            "....", "....", ".##.", "...#", ".###", "#..#", ".###", "....", "....",
        ],
        'c' => [
            "....", "....", ".###", "#...", "#...", "#...", ".###", "....", "....",
        ],
        'e' => [
            "....", "....", ".##.", "#..#", "####", "#...", ".###", "....", "....",
        ],
        'f' => [
            ".##", "#..", "###", "#..", "#..", "#..", "#..", "...", "...",
        ],
        'g' => [
            "....", "....", ".###", "#..#", "#..#", "#..#", ".###", "...#", "###.",
        ],
        'h' => [
            "#...", "#...", "###.", "#..#", "#..#", "#..#", "#..#", "....", "....",
        ],
        'i' => ["#", ".", "#", "#", "#", "#", "#", ".", "."],
        'l' => ["#", "#", "#", "#", "#", "#", "#", ".", "."],
        'n' => [
            "....", "....", "###.", "#..#", "#..#", "#..#", "#..#", "....", "....",
        ],
        'o' => [
            "....", "....", ".##.", "#..#", "#..#", "#..#", ".##.", "....", "....",
        ],
        'r' => [
            "....", "....", "#.##", "##..", "#...", "#...", "#...", "....", "....",
        ],
        's' => [
            "....", "....", ".###", "#...", ".##.", "...#", "###.", "....", "....",
        ],
        't' => [
            ".#.", ".#.", "###", ".#.", ".#.", ".#.", "..#", "...", "...",
        ],
        'u' => [
            "....", "....", "#..#", "#..#", "#..#", "#..#", ".###", "....", "....",
        ],
        'v' => [
            ".....", ".....", "#...#", "#...#", ".#.#.", ".#.#.", "..#..", ".....", ".....",
        ],
        'w' => [
            ".....", ".....", "#...#", "#...#", "#.#.#", "#.#.#", ".#.#.", ".....", ".....",
        ],
        'x' => [
            "....", "....", "#..#", "#..#", ".##.", "#..#", "#..#", "....", "....",
        ],
        'y' => [
            "....", "....", "#..#", "#..#", "#..#", "#..#", ".###", "...#", "###.",
        ],
        _ => panic!("no scan glyph for {c:?}"),
    }
}

/// A page-sized gray scan, white, with `lines` (text, baseline in points)
/// drawn black from `LEFT`, each letter centred in the advance Helvetica
/// gives it at `SCAN_SIZE`, so the scan's words lie where a text layer set
/// in Helvetica puts them.
fn scan_image(doc: &mut Document, lines: &[(&str, f32)]) -> ObjectId {
    let px = |pt: f32| pt * SCAN_DPI / 72.0;
    let (width, height) = (px(PAGE_WIDTH) as usize, px(PAGE_HEIGHT) as usize);
    let mut gray = vec![0xFFu8; width * height];
    // One bitmap cell: 4 pixels across, 5 down.
    let (cell_w, cell_h) = (4usize, 5usize);
    for &(text, baseline) in lines {
        let top = height - px(baseline) as usize - 7 * cell_h;
        let mut pen = LEFT;
        for c in text.chars() {
            let advance = f32::from(helvetica_width(c)) * SCAN_SIZE / 1000.0;
            let rows = scan_glyph(c);
            let glyph_w = rows[0].len() * cell_w;
            let left = (px(pen + advance / 2.0) as usize).saturating_sub(glyph_w / 2);
            for (r, row) in rows.iter().enumerate() {
                for (k, bit) in row.chars().enumerate() {
                    if bit != '#' {
                        continue;
                    }
                    for dy in 0..cell_h {
                        let y = top + r * cell_h + dy;
                        let x0 = left + k * cell_w;
                        gray[y * width + x0..y * width + x0 + cell_w].fill(0);
                    }
                }
            }
            pen += advance;
        }
    }
    let mut stream = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => width as i64,
            "Height" => height as i64,
            "ColorSpace" => "DeviceGray",
            "BitsPerComponent" => 8,
        },
        gray,
    );
    stream
        .compress()
        .unwrap_or_else(|e| panic!("compressing the scan: {e}"));
    doc.add_object(Object::Stream(stream))
}

/// An invisible text layer of `words` over a page-sized scan: the scan
/// draws the same words beneath them when `drawn`, nothing when not.
fn ocr_layer_page(doc: &mut Document, words: &[&str], drawn: bool) -> Page {
    let mut page = Page::new();
    page.filler = false;
    let step = 2.0 * SCAN_SIZE;
    let lines: Vec<(&str, f32)> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (*w, TOP - i as f32 * step))
        .collect();
    let scan = if drawn {
        scan_image(doc, &lines)
    } else {
        gray_image(doc, 0xF0)
    };
    page.xobjects.set("Scan", Object::Reference(scan));
    page.content.push_str(&format!(
        "q {PAGE_WIDTH} 0 0 {PAGE_HEIGHT} 0 0 cm /Scan Do Q\n"
    ));
    page.content.push_str(&format!(
        "BT /F1 {SCAN_SIZE} Tf 3 Tr {LEFT} {TOP} Td {step} TL\n"
    ));
    for word in words {
        page.content.push_str(&format!("({word}) Tj T*\n"));
    }
    page.content.push_str("ET\n");
    page.expected_out
        .extend(words.iter().map(|w| w.to_string()));
    page.invisible = 1;
    page.needs_ocr = true;
    page
}

/// Case 7: an invisible OCR text layer over a page-sized scan that draws
/// the same words: the layer is left out and counted as invisible, and the
/// page goes to OCR, which reads the words from the scan.
fn invisible_ocr_layer(doc: &mut Document) -> Fixture {
    let words = [
        "ocrlayerone",
        "ocrlayertwo",
        "ocrlayerthree",
        "ocrlayerfour",
        "ocrlayerfive",
        "ocrlayersix",
        "ocrlayerseven",
        "ocrlayereight",
        "ocrlayernine",
        "ocrlayerten",
    ];
    Fixture {
        file: "invisible_ocr_layer.pdf",
        cases: "7",
        title: "An invisible text layer over a scan of the same words",
        pages: vec![ocr_layer_page(doc, &words, true)],
    }
}

/// Case 7, unmatched: an invisible text layer over a scan that draws
/// nothing (a flat gray page): left out, counted, and sent to OCR the same
/// way; OCR finds none of its words.
fn invisible_ocr_unmatched(doc: &mut Document) -> Fixture {
    let words = ["unmatchedone", "unmatchedtwo", "unmatchedthree"];
    Fixture {
        file: "invisible_ocr_unmatched.pdf",
        cases: "7",
        title: "An invisible text layer over a scan without its words",
        pages: vec![ocr_layer_page(doc, &words, false)],
    }
}

/// Case 1, form fields: a text field's value under an unapplied redaction
/// is covered like text; a field beside it stays.
fn cover_form_field() -> Fixture {
    let mut page = Page::new();
    let widget = |value: &str, name: &str, rect: Box4| {
        annot(
            "Widget",
            rect,
            dictionary! {
                "FT" => "Tx",
                "T" => literal(name),
                "V" => literal(value),
                "F" => 4,
            },
        )
    };
    let y = page.next_y();
    let covered = [LEFT, y - 4.0, LEFT + 160.0, y + 14.0];
    page.annots
        .push(widget("formvaluegone", "fieldone", covered));
    page.annots
        .push(annot("Redact", grow(covered, 1.0), dictionary! {}));
    let y = page.next_y();
    page.annots.push(widget(
        "formvaluekept",
        "fieldtwo",
        [LEFT, y - 4.0, LEFT + 160.0, y + 14.0],
    ));
    page.expect_in(&["formvaluekept"]);
    page.expected_out.push("formvaluegone".into());
    page.hidden += 1;
    Fixture {
        file: "cover_form_field.pdf",
        cases: "1",
        title: "A form field value under a redaction",
        pages: vec![page],
    }
}

/// Case 8: invisible text on a page that paints nothing else.
fn invisible_blank_page() -> Fixture {
    let mut page = Page::new();
    page.filler = false;
    page.content.push_str(&format!(
        "BT /F1 {SIZE} Tf 3 Tr {LEFT} {TOP} Td (invisonlyword invisother) Tj ET\n"
    ));
    page.expected_out = vec!["invisonlyword".into(), "invisother".into()];
    page.invisible = 1;
    page.needs_ocr = true;
    Fixture {
        file: "invisible_blank_page.pdf",
        cases: "8",
        title: "Invisible text alone on a page",
        pages: vec![page],
    }
}

/// Case 9: a page that is one image and no text.
fn image_only(doc: &mut Document) -> Fixture {
    let mut page = Page::new();
    page.filler = false;
    page.xobjects
        .set("Scan", Object::Reference(gray_image(doc, 0x80)));
    page.content.push_str(&format!(
        "q {PAGE_WIDTH} 0 0 {PAGE_HEIGHT} 0 0 cm /Scan Do Q\n"
    ));
    page.needs_ocr = true;
    Fixture {
        file: "image_only.pdf",
        cases: "9",
        title: "An image-only page",
        pages: vec![page],
    }
}

/// Case 10: a redaction on a page turned by `/Rotate 90`: the annotation
/// and the text share the page's unrotated space.
fn cover_rotated_page() -> Fixture {
    let mut page = Page::new();
    page.rotate = Some(90);
    let b = page.line("rotleada", "rotword", "rottaila", BLACK_TEXT);
    page.annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    page.hidden_case("rotleada", "rotword", "rottaila");
    page.line("rotleadb", "rotwordseen", "rottailb", BLACK_TEXT);
    page.visible_case(&["rotleadb", "rotwordseen", "rottailb"]);
    Fixture {
        file: "cover_rotated_page.pdf",
        cases: "10",
        title: "A redaction on a rotated page",
        pages: vec![page],
    }
}

/// A CropBox whose origin is not at zero, on a page turned by
/// `/Rotate 90`: the annotation and the text still share the page's space.
fn cover_cropbox_rotate() -> Fixture {
    let mut page = Page::new();
    page.rotate = Some(90);
    page.crop_box = Some([40.0, 50.0, 580.0, 760.0]);
    let b = page.line("cropleada", "cropword", "croptaila", BLACK_TEXT);
    page.annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    page.hidden_case("cropleada", "cropword", "croptaila");
    let b = page.line("cropleadb", "cropwordsquare", "croptailb", BLACK_TEXT);
    page.annots.push(annot(
        "Square",
        grow(b, 1.0),
        dictionary! { "IC" => nums(&[0.0]) },
    ));
    page.hidden_case("cropleadb", "cropwordsquare", "croptailb");
    page.line("cropleadc", "cropwordseen", "croptailc", BLACK_TEXT);
    page.visible_case(&["cropleadc", "cropwordseen", "croptailc"]);
    Fixture {
        file: "cover_cropbox_rotate.pdf",
        cases: "10b",
        title: "A redaction on a cropped, rotated page",
        pages: vec![page],
    }
}

/// A run set at `degrees` from `origin`: its show, and the page box of
/// its stretch `from..to` along the baseline, a quarter em under the
/// baseline to an em over it.
fn turned_run(origin: [f32; 2], degrees: f32, text: &str) -> String {
    let (sin, cos) = degrees.to_radians().sin_cos();
    format!(
        "BT /F1 {SIZE} Tf 0 g {cos} {sin} {} {cos} {} {} Tm ({text}) Tj ET\n",
        -sin, origin[0], origin[1]
    )
}

fn turned_box(origin: [f32; 2], degrees: f32, from: f32, to: f32) -> Box4 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let corners = [(from, -0.25), (to, -0.25), (to, 1.0), (from, 1.0)].map(|(t, s)| {
        [
            origin[0] + t * cos - s * SIZE * sin,
            origin[1] + t * sin + s * SIZE * cos,
        ]
    });
    corners
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, &[x, y]| {
            [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
        })
}

/// Case 11: runs set at an angle are judged in their own frame
/// (lawkitt/mdoc#1874): a margin name reading up the page under a black
/// square, a stamp at 30 degrees under a redaction, and a line reading down
/// the page with a redaction over its middle word only. A margin word
/// beside the square, under no mark, stays.
fn cover_turned_run() -> Fixture {
    let mut page = Page::new();
    let name = "turnnamefirst turnnamelast";
    let at = [560.0, 420.0];
    page.content.push_str(&turned_run(at, 90.0, name));
    page.annots.push(annot(
        "Square",
        grow(turned_box(at, 90.0, 0.0, text_width(name)), 1.0),
        dictionary! { "IC" => nums(&[0.0]) },
    ));
    page.expected_out
        .extend(["turnnamefirst".to_string(), "turnnamelast".to_string()]);
    page.hidden += 1;
    page.content
        .push_str(&turned_run([530.0, 420.0], 90.0, "turnsidekept"));
    page.visible_case(&["turnsidekept"]);

    let stamp = "turnstampword";
    let at = [300.0, 560.0];
    page.content.push_str(&turned_run(at, 30.0, stamp));
    page.annots.push(annot(
        "Redact",
        grow(turned_box(at, 30.0, 0.0, text_width(stamp)), 1.0),
        dictionary! {},
    ));
    page.expected_out.push(stamp.into());
    page.hidden += 1;

    let (lead, word, tail) = ("turnleadk", "turnsecretk", "turntailk");
    let at = [40.0, 700.0];
    page.content
        .push_str(&turned_run(at, 270.0, &format!("{lead} {word} {tail}")));
    let from = text_width(lead) + GAP;
    page.annots.push(annot(
        "Redact",
        grow(turned_box(at, 270.0, from, from + text_width(word)), 0.5),
        dictionary! {},
    ));
    page.hidden_case(lead, word, tail);
    Fixture {
        file: "cover_turned_run.pdf",
        cases: "11",
        title: "Marks over runs set at an angle",
        pages: vec![page],
    }
}

/// A redaction with `/OverlayText` and an appearance stream that shows
/// text: neither text is the page's, and the words under it are out.
fn cover_redact_overlay(doc: &mut Document, font: &Object) -> Fixture {
    let mut page = Page::new();
    let b = page.line("ovleada", "ovwordunder", "ovtaila", BLACK_TEXT);
    let r = grow(b, 1.0);
    let appearance = doc.add_object(Object::Stream(
        Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => nums(&r),
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font.clone() } },
            },
            format!(
                "q 0 g {} {} {} {} re f Q BT /F1 8 Tf 1 g {} {} Td (ovappearanceword) Tj ET",
                r[0],
                r[1],
                r[2] - r[0],
                r[3] - r[1],
                r[0] + 1.0,
                r[1] + 3.0
            )
            .into_bytes(),
        )
        .with_compression(false),
    ));
    page.annots.push(annot(
        "Redact",
        r,
        dictionary! {
            "OverlayText" => literal("ovoverlayword"),
            "Repeat" => false,
            "DA" => literal("/Helv 8 Tf 1 g"),
            "IC" => nums(&[0.0]),
            "AP" => dictionary! { "N" => Object::Reference(appearance) },
        },
    ));
    page.hidden_case("ovleada", "ovwordunder", "ovtaila");
    page.expected_out
        .extend(["ovoverlayword".to_string(), "ovappearanceword".to_string()]);
    page.line("ovleadb", "ovwordseen", "ovtailb", BLACK_TEXT);
    page.visible_case(&["ovleadb", "ovwordseen", "ovtailb"]);
    Fixture {
        file: "cover_redact_overlay.pdf",
        cases: "1b",
        title: "A redaction with overlay text and an appearance",
        pages: vec![page],
    }
}

/// A malformed `/Annots` keeps the text; the valid entries of a damaged
/// array still apply.
fn malformed_annots() -> Fixture {
    let mut first = Page::new();
    first.line("badleada", "badwordkept", "badtaila", BLACK_TEXT);
    first.visible_case(&["badleada", "badwordkept", "badtaila"]);
    first.annots_override = Some(AnnotsOverride::Integer);

    let mut second = Page::new();
    second.line("badleadb", "badwordseen", "badtailb", BLACK_TEXT);
    second.visible_case(&["badleadb", "badwordseen", "badtailb"]);
    let b = second.line("badleadc", "badwordcovered", "badtailc", BLACK_TEXT);
    second
        .annots
        .push(annot("Redact", grow(b, 1.0), dictionary! {}));
    second.hidden_case("badleadc", "badwordcovered", "badtailc");
    second.annots_override = Some(AnnotsOverride::BrokenEntries);
    Fixture {
        file: "malformed_annots.pdf",
        cases: "malformed",
        title: "Malformed annotation arrays",
        pages: vec![first, second],
    }
}

/// Fill-and-stroke text (`Tr` 2 and 6) shows once, visible or covered.
fn render_mode_fill_stroke() -> Fixture {
    let mut page = Page::new();
    for (mode, lead, word, tail) in [
        (2, "trleada", "trwordtwoseen", "trtaila"),
        (6, "trleadb", "trwordsixseen", "trtailb"),
    ] {
        page.line(lead, word, tail, Show { mode, gray: 0.0 });
        page.visible_case(&[lead, word, tail]);
    }
    for (mode, lead, word, tail) in [
        (2, "trleadc", "trwordtwocovered", "trtailc"),
        (6, "trleadd", "trwordsixcovered", "trtaild"),
    ] {
        let b = page.line(lead, word, tail, Show { mode, gray: 0.0 });
        page.annots
            .push(annot("Redact", grow(b, 1.0), dictionary! {}));
        page.hidden_case(lead, word, tail);
    }
    Fixture {
        file: "render_mode_fill_stroke.pdf",
        cases: "Tr 2/6",
        title: "Fill-and-stroke text, visible and covered",
        pages: vec![page],
    }
}

fn add_helvetica(doc: &mut Document) -> Object {
    let widths: Vec<Object> = (32u8..=126)
        .map(|b| Object::Integer(i64::from(helvetica_width(b as char))))
        .collect();
    Object::Reference(doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
        "FirstChar" => Object::Integer(32),
        "LastChar" => Object::Integer(126),
        "Widths" => Object::Array(widths),
    }))
}

fn write(build: impl FnOnce(&mut Document, &Object) -> Fixture, dir: &Path) -> Value {
    let mut doc = Document::new();
    doc.reference_table.cross_reference_type = XrefType::CrossReferenceTable;
    let font = add_helvetica(&mut doc);
    let fixture = build(&mut doc, &font);
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    let mut widgets = Vec::new();
    let mut expected_pages = Vec::new();
    for (index, page) in fixture.pages.iter().enumerate() {
        let mut content = page.content.clone();
        if page.filler {
            content.push_str(&filler());
        }
        let content = doc.add_object(Object::Stream(
            Stream::new(dictionary! {}, content.into_bytes()).with_compression(false),
        ));
        let annots: Vec<Object> = page
            .annots
            .iter()
            .map(|a| {
                let id = doc.add_object(a.clone());
                if a.get(b"Subtype").ok().and_then(|s| s.as_name().ok()) == Some(b"Widget") {
                    widgets.push(Object::Reference(id));
                }
                Object::Reference(id)
            })
            .collect();
        let mut fonts = dictionary! { "F1" => font.clone() };
        fonts.extend(&page.fonts);
        let mut dict = dictionary! {
            "Type" => "Page",
            "Parent" => Object::Reference(pages_id),
            "MediaBox" => nums(&[0.0, 0.0, PAGE_WIDTH, PAGE_HEIGHT]),
            "Resources" => dictionary! {
                "Font" => fonts,
                "XObject" => page.xobjects.clone(),
            },
            "Contents" => Object::Reference(content),
        };
        if let Some(rotate) = page.rotate {
            dict.set("Rotate", rotate);
        }
        if let Some(crop) = page.crop_box {
            dict.set("CropBox", nums(&crop));
        }
        match page.annots_override {
            Some(AnnotsOverride::Integer) => dict.set("Annots", 7),
            Some(AnnotsOverride::BrokenEntries) => {
                let mut entries = vec![Object::Reference((9999, 0)), Object::Integer(3)];
                entries.extend(annots);
                dict.set("Annots", Object::Array(entries));
            }
            None if !annots.is_empty() => dict.set("Annots", Object::Array(annots)),
            None => {}
        }
        kids.push(Object::Reference(doc.add_object(dict)));
        expected_pages.push(json!({
            "page": index + 1,
            "in": page.expected_in,
            "out": page.expected_out,
            "hidden_stretches": page.hidden,
            "invisible_stretches": page.invisible,
            "needs_ocr": page.needs_ocr,
        }));
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(kids),
            "Count" => Object::Integer(count),
        }),
    );
    let mut catalog = dictionary! {
        "Type" => "Catalog",
        "Pages" => Object::Reference(pages_id),
    };
    if !widgets.is_empty() {
        catalog.set(
            "AcroForm",
            dictionary! { "Fields" => Object::Array(widgets) },
        );
    }
    let catalog = doc.add_object(catalog);
    let info = doc.add_object(dictionary! {
        "Title" => literal(fixture.title),
        "Subject" => literal("Synthetic test fixture."),
        "Producer" => literal("pdf-inspector examples/annotation_cover_fixtures.rs"),
    });
    doc.trailer.set("Root", Object::Reference(catalog));
    doc.trailer.set("Info", Object::Reference(info));
    let path = dir.join(fixture.file);
    doc.save(&path)
        .unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
    println!("{}", path.display());
    json!({
        "file": fixture.file,
        "cases": fixture.cases,
        "title": fixture.title,
        "pages": expected_pages,
    })
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/visibility");
    std::fs::create_dir_all(&dir).expect("creating the fixture directory");
    let fixtures = vec![
        write(|_, _| cover_redact_flags(), &dir),
        write(|_, _| cover_square(), &dir),
        write(|_, _| cover_square_rd(), &dir),
        write(|_, _| cover_highlight(), &dir),
        write(|doc, _| cover_paint_regressions(doc), &dir),
        write(|_, _| cover_duplicate(), &dir),
        write(|_, _| cover_partial_line(), &dir),
        write(|_, _| cover_joined_token(), &dir),
        write(|_, _| cover_single_run_token(), &dir),
        write(|doc, _| invisible_ocr_layer(doc), &dir),
        write(|doc, _| invisible_ocr_unmatched(doc), &dir),
        write(|_, _| invisible_blank_page(), &dir),
        write(|doc, _| image_only(doc), &dir),
        write(|_, _| cover_rotated_page(), &dir),
        write(|_, _| cover_cropbox_rotate(), &dir),
        write(cover_redact_overlay, &dir),
        write(|_, _| malformed_annots(), &dir),
        write(|_, _| render_mode_fill_stroke(), &dir),
        write(|_, _| cover_form_field(), &dir),
        write(|_, _| cover_proportional_run(), &dir),
        write(|_, _| cover_actual_text(), &dir),
        write(|_, _| cover_turned_run(), &dir),
        write(|doc, _| cover_type3_scale(doc), &dir),
    ];
    let expected = json!({
        "generator": "examples/annotation_cover_fixtures.rs",
        "about": "Per page: words its Markdown holds (in) and must not hold (out), \
                  stretches of hidden and invisible text it counts, and whether it needs OCR. \
                  A word in both a page's covered and uncovered text is listed in only.",
        "fixtures": fixtures,
    });
    let path = dir.join("expected.json");
    let mut json = serde_json::to_string_pretty(&expected).expect("serialising");
    json.push('\n');
    std::fs::write(&path, json).unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
    println!("{}", path.display());
}
