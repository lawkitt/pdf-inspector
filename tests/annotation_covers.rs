//! Marks over part of a run, where its glyphs lie (lawkitt/mdoc#1863): an
//! ActualText span judged glyph by glyph on its own lines and in its own
//! paint, a run whose pen moved back, glyphs shown hidden or in a font
//! with no width metrics, a two-byte code 32 under word spacing, and a form
//! shown with the character spacing it was invoked with. Each page carries
//! a visible control paragraph, so a test also shows that ordinary text
//! stays next to the case.

use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use pdf_inspector::{extract_pages_markdown_mem, process_pdf_mem};

/// The visible text every test page starts with, so the page reads as a
/// text page.
const CONTROL: &str = "BT /F1 12 Tf 0 g 72 760 Td (Control line stays) Tj ET\n\
BT /F1 10 Tf 0 g 72 160 Td 12 TL \
(This paragraph of ordinary visible text keeps every test page a text page.) Tj T* \
(It carries enough characters for the detector to read the page as text.) Tj T* \
(None of these lines is ever hidden, covered or drawn in a pale colour.) Tj T* \
(They sit well below the band where each test draws its own case.) Tj T* \
(This is the last line of the control paragraph.) Tj ET\n";

const SIZE: f32 = 12.0;
const LEFT: f32 = 72.0;

/// Helvetica's advance of `c`, in thousandths of an em, for the few
/// characters the tests set; 556 for the rest.
fn advance(c: u8) -> i64 {
    match c {
        b'W' => 944,
        b'i' | b'l' => 222,
        b' ' | b':' => 278,
        b'A' | b'K' | b'S' => 667,
        b'o' | b'u' | b'e' | b'd' => 556,
        b'r' | b't' => 333,
        b'c' | b'k' | b'y' => 500,
        _ => 556,
    }
}

/// The advance of `text` at the test size, with `tc` after every glyph.
fn width(text: &str, tc: f32) -> f32 {
    text.bytes()
        .map(|c| advance(c) as f32 * SIZE / 1000.0 + tc)
        .sum()
}

/// A one-page PDF showing `content` after the control paragraph, with
/// `/F1` a proportional font with width metrics, `/F2` one without, `/F3`
/// a two-byte (Identity-H) font with the same widths, the forms `/X1`, …
/// showing `forms`, and `marks` as the page's annotations.
fn pdf(content: &str, forms: &[&str], marks: Vec<Dictionary>) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let widths: Vec<Object> = (0..=255u8).map(|c| advance(c).into()).collect();
    let f1 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "FirstChar" => 0, "LastChar" => 255, "Widths" => widths.clone(),
    });
    let f2 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "SyntheticUnknown",
    });
    let to_unicode = doc.add_object(Stream::new(
        dictionary! {},
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def \
/CMapName /Adobe-Identity-UCS def /CMapType 2 def \
1 begincodespacerange <0000> <FFFF> endcodespacerange \
1 beginbfrange <0000> <00FF> <0000> endbfrange \
endcmap CMapName currentdict /CMap defineresource pop end end"
            .to_vec(),
    ));
    let descriptor = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "TestCID", "Flags" => 32,
        "FontBBox" => vec![0.into(), (-200).into(), 1000.into(), 900.into()],
        "ItalicAngle" => 0, "Ascent" => 900, "Descent" => -200,
        "CapHeight" => 700, "StemV" => 80,
    });
    let cid_font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "TestCID",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => 556,
        "W" => vec![0.into(), Object::Array(widths)],
    });
    let f3 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![cid_font.into()],
        "ToUnicode" => to_unicode,
    });
    let fonts = dictionary! { "F1" => f1, "F2" => f2, "F3" => f3 };
    let mut xobjects = Dictionary::new();
    for (i, form) in forms.iter().enumerate() {
        let form_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Resources" => dictionary! { "Font" => fonts.clone() },
            },
            form.as_bytes().to_vec(),
        ));
        xobjects.set(format!("X{}", i + 1), form_id);
    }
    let content_id = doc.add_object(Stream::new(
        dictionary! {},
        format!("{CONTROL}{content}").into_bytes(),
    ));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "Font" => fonts, "XObject" => xobjects },
        "Contents" => content_id,
        "Annots" => marks.into_iter().map(Object::Dictionary).collect::<Vec<_>>(),
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![page_id.into()],
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("the test PDF saves");
    out
}

fn nums(values: &[f32]) -> Object {
    Object::Array(values.iter().map(|&v| Object::Real(v)).collect())
}

/// An unapplied redaction over `area` (`[left, bottom, right, top]`).
fn redact(area: [f32; 4]) -> Dictionary {
    dictionary! { "Type" => "Annot", "Subtype" => "Redact", "Rect" => nums(&area) }
}

/// A black highlight over `area`.
fn black_highlight(area: [f32; 4]) -> Dictionary {
    let [l, b, r, t] = area;
    dictionary! {
        "Type" => "Annot", "Subtype" => "Highlight", "Rect" => nums(&area),
        "C" => nums(&[0.0]), "QuadPoints" => nums(&[l, t, r, t, l, b, r, b]),
    }
}

/// The box of the line at baseline `y` from `left` to `right`, a point
/// wider each side.
fn over(left: f32, right: f32, y: f32) -> [f32; 4] {
    [
        left - 1.0,
        y - 0.25 * SIZE - 1.0,
        right + 1.0,
        y + SIZE + 1.0,
    ]
}

/// The page's Markdown, which must keep the control line, and its hidden
/// stretches.
fn read(pdf: &[u8]) -> (String, u32) {
    let md = process_pdf_mem(pdf)
        .expect("the test PDF parses")
        .markdown
        .unwrap_or_default();
    assert!(md.contains("Control line stays"), "control lost:\n{md}");
    let hidden = extract_pages_markdown_mem(pdf, None)
        .expect("the test PDF parses")
        .hidden_text_by_page
        .iter()
        .map(|page| page.stretches)
        .sum();
    (md, hidden)
}

#[track_caller]
fn assert_left_out(md: &str, phrases: &[&str]) {
    for phrase in phrases {
        assert!(!md.contains(phrase), "{phrase:?} leaked:\n{md}");
    }
}

#[test]
fn a_mark_over_the_second_line_of_an_actual_text_span_takes_it() {
    // The span's first glyphs set its place on the first line; the mark
    // lies over its digits on the next one down.
    let y = 600.0;
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (Account:1234) >> BDC \
             (Account:) Tj 0 -20 Td (1234) Tj EMC ET"
        ),
        &[],
        vec![redact(over(LEFT, LEFT + width("1234", 0.0), y - 20.0))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Account", "1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_black_highlight_over_black_digits_after_a_red_label_takes_the_span() {
    // The span's first glyphs are red, which a black highlight leaves
    // readable; its digits are black.
    let y = 600.0;
    let x = LEFT + width("Routing:", 0.0);
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf {LEFT} {y} Td /Span << /ActualText (Routing:5678) >> BDC \
             1 0 0 rg (Routing:) Tj 0 g (5678) Tj EMC ET"
        ),
        &[],
        vec![black_highlight(over(x, x + width("5678", 0.0), y))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Routing", "5678"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_hidden_glyphs_before_visible_ones_takes_the_span() {
    // The digits are shown hidden first; the visible label after them
    // takes the span's place. The mark lies over the digits' glyphs.
    let y = 600.0;
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (Sort:3456) >> BDC \
             3 Tr (3456) Tj 0 Tr (Sort:) Tj EMC ET"
        ),
        &[],
        vec![redact(over(LEFT, LEFT + width("3456", 0.0), y))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["3456"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_glyphs_of_a_font_with_no_metrics_takes_the_span() {
    // The second show's font has no widths: its glyphs take their share of
    // its estimated advance, half an em each, on its own line.
    let y = 600.0;
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (Code:7890) >> BDC \
             (Code:) Tj /F2 12 Tf 0 -20 Td (7890) Tj EMC ET"
        ),
        &[],
        vec![redact(over(LEFT, LEFT + 4.0 * 0.5 * SIZE, y - 20.0))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Code", "7890"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_digits_shown_after_the_pen_moved_back_takes_them_alone() {
    // `[(WWWWWWWW1234) -run] TJ`: the array takes back its whole advance,
    // but its glyphs paint where their own advances put them.
    let y = 600.0;
    let back = (width("WWWWWWWW1234", 0.0) / SIZE * 1000.0).round();
    let x = LEFT + width("WWWWWWWW", 0.0);
    let pdf = pdf(
        &format!("BT /F1 12 Tf 0 g {LEFT} {y} Td [(WWWWWWWW1234) {back}] TJ ET"),
        &[],
        vec![redact(over(x, x + width("1234", 0.0), y))],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("WWWWWWWW"), "the W's went:\n{md}");
    assert_left_out(&md, &["1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn word_spacing_leaves_a_two_byte_code_32_where_it_is() {
    // `20 Tw` applies to the single-byte code 32 only: the digits after a
    // two-byte space lie right after it, under the mark.
    let y = 600.0;
    let x = LEFT + width("Key ", 0.0);
    let pdf = pdf(
        &format!("BT /F3 12 Tf 0 g 20 Tw {LEFT} {y} Td <004B0065007900200031003200330034> Tj ET"),
        &[],
        vec![redact(over(x, x + width("1234", 0.0), y))],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("Key"), "the label went:\n{md}");
    assert_left_out(&md, &["1", "2", "3", "4"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_form_places_its_glyphs_with_the_character_spacing_it_was_invoked_with() {
    // `3 Tc` set by the page before `Do`: the form's run is spaced by it,
    // and the mark lies over its digits where they are drawn.
    let y = 600.0;
    let x = LEFT + width("WWWW ", 3.0);
    let pdf = pdf(
        "BT 3 Tc ET q /X1 Do Q",
        &[&format!("BT /F1 12 Tf 0 g {LEFT} {y} Td (WWWW 5678) Tj ET")],
        vec![redact(over(x, x + width("5678", 3.0) - 3.0, y))],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("WWWW"), "the W's went:\n{md}");
    assert_left_out(&md, &["5", "6", "7", "8"]);
    assert_eq!(hidden, 1, "{md}");
}

/// A black square over `area`.
fn black_square(area: [f32; 4]) -> Dictionary {
    dictionary! {
        "Type" => "Annot", "Subtype" => "Square", "Rect" => nums(&area), "IC" => nums(&[0.0]),
    }
}

/// The page box of the stretch `from..to` along a run set at `degrees`
/// from `origin` at the test size, a quarter em under its baseline to an
/// em over it: its corners' bounds, `grow` wider each side.
fn turned_box(origin: [f32; 2], degrees: f32, from: f32, to: f32, grow: f32) -> [f32; 4] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let corners = [(from, -0.25), (to, -0.25), (to, 1.0), (from, 1.0)].map(|(t, s)| {
        [
            origin[0] + t * cos - s * SIZE * sin,
            origin[1] + t * sin + s * SIZE * cos,
        ]
    });
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for [x, y] in corners {
        lo = [lo[0].min(x), lo[1].min(y)];
        hi = [hi[0].max(x), hi[1].max(y)];
    }
    [lo[0] - grow, lo[1] - grow, hi[0] + grow, hi[1] + grow]
}

/// `Tm` setting a run at `degrees` from `origin`.
fn turned_tm(origin: [f32; 2], degrees: f32) -> String {
    let (sin, cos) = degrees.to_radians().sin_cos();
    format!("{cos} {sin} {} {cos} {} {} Tm", -sin, origin[0], origin[1])
}

#[test]
fn a_name_set_at_90_degrees_under_a_black_square_is_left_out() {
    // A margin name reading up the page; another one beside it, under no
    // mark, stays.
    let name = "Marginname Surnamex";
    let at = [540.0, 300.0];
    let beside = [500.0, 300.0];
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {} ({name}) Tj ET\nBT /F1 12 Tf 0 g {} (Sidekept) Tj ET",
            turned_tm(at, 90.0),
            turned_tm(beside, 90.0)
        ),
        &[],
        vec![black_square(turned_box(
            at,
            90.0,
            0.0,
            width(name, 0.0),
            1.0,
        ))],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("Sidekept"), "the name beside went:\n{md}");
    assert_left_out(&md, &["Marginname", "Surnamex"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_stamp_set_at_30_degrees_under_a_redaction_is_left_out() {
    let stamp = "Stampword Thirtyword";
    let at = [300.0, 400.0];
    let pdf = pdf(
        &format!("BT /F1 12 Tf 0 g {} ({stamp}) Tj ET", turned_tm(at, 30.0)),
        &[],
        vec![redact(turned_box(at, 30.0, 0.0, width(stamp, 0.0), 1.0))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Stampword", "Thirtyword"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_one_word_of_a_turned_run_takes_that_word_alone() {
    // Down the page at 270 degrees: the mark lies over the middle word only.
    let line = "Leadturned Hiddenturned Tailturned";
    let at = [80.0, 700.0];
    let from = width("Leadturned ", 0.0);
    let to = from + width("Hiddenturned", 0.0);
    let pdf = pdf(
        &format!("BT /F1 12 Tf 0 g {} ({line}) Tj ET", turned_tm(at, 270.0)),
        &[],
        vec![redact(turned_box(at, 270.0, from, to, 0.5))],
    );
    let (md, hidden) = read(&pdf);
    assert!(
        md.contains("Leadturned") && md.contains("Tailturned"),
        "the words beside the mark went:\n{md}"
    );
    assert_left_out(&md, &["Hiddenturned"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_grazing_a_turned_word_leaves_it() {
    // A sliver over the first glyph's edge, under half of any glyph.
    let word = "Grazedturned";
    let at = [300.0, 400.0];
    let sliver = turned_box(at, 30.0, 0.0, 1.0, 0.0);
    let pdf = pdf(
        &format!("BT /F1 12 Tf 0 g {} ({word}) Tj ET", turned_tm(at, 30.0)),
        &[],
        vec![redact([sliver[0], sliver[1], sliver[0] + 1.0, sliver[3]])],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains(word), "a grazed word went:\n{md}");
    assert_eq!(hidden, 0, "{md}");
}

#[test]
fn a_mark_over_a_turned_actual_text_glyph_takes_the_span() {
    let at = [540.0, 300.0];
    let from = width("Stamped:", 0.0);
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {} /Span << /ActualText (Stamped:9999) >> BDC \
             (Stamped:9999) Tj EMC ET",
            turned_tm(at, 90.0)
        ),
        &[],
        vec![redact(turned_box(
            at,
            90.0,
            from,
            from + width("9999", 0.0),
            0.5,
        ))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Stamped", "9999"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_turned_run_of_a_font_with_no_metrics_under_a_mark_is_left_out() {
    // No widths: the run's length is half an em a glyph.
    let word = "Nometricsturned";
    let at = [540.0, 300.0];
    let length = word.len() as f32 * 0.5 * SIZE;
    let pdf = pdf(
        &format!("BT /F2 12 Tf 0 g {} ({word}) Tj ET", turned_tm(at, 90.0)),
        &[],
        vec![redact(turned_box(at, 90.0, 0.0, length, 1.0))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &[word]);
    assert_eq!(hidden, 1, "{md}");
}
