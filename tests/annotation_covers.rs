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
/// a two-byte (Identity-H) font with the same widths, `/F4` a Type3 font
/// for the digits whose glyphs stand a tenth of its em high (see
/// [`TYPE3_ADVANCE`]), `/F5` a Type3 font for the digits whose matrix
/// turns its glyphs over (shown through a y-flipped text matrix, they
/// stand upright), `/F6` a font whose every width is zero, `/F7` a Type3
/// font for the digits whose glyphs stand half its font box high (see
/// [`small_digits`]), `/F8` a Type3 font for the digits whose matrix turns
/// its glyphs over and lifts them an em, so they stand upright over the
/// baseline, `/F9` a Type3 font for the digits whose font box says a tenth
/// of its em and whose glyphs stand 0.7 em high, `/F10` the `/F3` font
/// written top to bottom (Identity-V, every width 1000), `/F11` a TrueType
/// font of widths 600 whose font box hangs under the baseline, `/F12` a
/// Type1 font of widths 600 whose embedded program's matrix turns its
/// glyphs over, `/F13` the same with its descriptor a stream, `/F14` a
/// Type1 font of widths 600 whose own `/FontMatrix` turns its glyphs over,
/// `/F15` the `/F10` font with code 1 three ems tall (`/W2`), `/F16` the
/// `/F3` font with a `/WMode` of 1 in its font dictionary, which no viewer
/// reads, `/F17` the `/F10` font with an embedded CMap whose program alone
/// says it is written top to bottom, `/F18` a two-byte font of widths 600
/// whose descendant's `/FontMatrix` turns its glyphs over, `/F19` a
/// two-byte font of widths 1000 (500 for the space and `1` to `4`) whose
/// embedded CMap's dictionary alone says `/WMode 1`, so it may be written
/// either way, `/F20` the `/F17` font with the program's `/WMode` packed
/// between a name and a comment, `/F21` the `/F3` font encoded by a
/// CMap named `TestCustom-V`, none of Adobe's, `/F22` the `/F19` font's
/// descendant under `Identity-V`, `/F23` the `/F10` font with an embedded
/// CMap whose dictionary gives its `/WMode` as a name, `/F24` the `/F4`
/// font with glyphs 600 units wide, `/F25` the `/F10` font with code 5 of
/// no width, `/G#FE` and
/// `/K#FF` the `/F12` font and `/G#FF` and `/K#FE` the `/F1` font, `/H#FE`
/// the `/F1` font and `/H#FF` the `/F5` font, the graphics states `/GS12`
/// and `/GS5` setting the `/F12` and `/F5` fonts at 12, `/GS5S` the
/// `/GS5` state written as a stream, the forms
/// `/X1`, … showing `forms`, and `marks` as the page's annotations.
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
    let f4 = type3_digits(&mut doc, 0.001, 100, TYPE3_ADVANCE);
    let f5 = type3_digits(&mut doc, -0.001, 1000, 556);
    let f6 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "FirstChar" => 0, "LastChar" => 255, "Widths" => vec![Object::Integer(0); 256],
    });
    let f7 = small_digits(&mut doc);
    let f8 = type3_font(
        &mut doc,
        [0.001, 0.0, 0.0, -0.001, 0.0, 1.0],
        [1000, 1000],
        600,
    );
    let f9 = type3_font(
        &mut doc,
        [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
        [100, 700],
        600,
    );
    let vertical_cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "TestCID",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => 1000,
    });
    let f10 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "Identity-V",
        "DescendantFonts" => vec![vertical_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let low_box = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "TestLow", "Flags" => 32,
        "FontBBox" => vec![0.into(), (-1000).into(), 600.into(), 0.into()],
        "ItalicAngle" => 0, "Ascent" => 0, "Descent" => -1000,
        "CapHeight" => 0, "StemV" => 80,
    });
    let f11 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "TestLow",
        "FirstChar" => 0, "LastChar" => 255, "Widths" => vec![Object::Integer(600); 256],
        "FontDescriptor" => low_box,
    });
    let cleartext =
        b"%!PS-AdobeFont-1.0: TestTurned\n/FontMatrix [0.001 0 0 -0.001 0 0] readonly def\n";
    let program = doc.add_object(Stream::new(
        dictionary! {
            "Length1" => cleartext.len() as i64, "Length2" => 0, "Length3" => 0,
        },
        cleartext.to_vec(),
    ));
    let turned_box = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "TestTurned", "Flags" => 32,
        "FontBBox" => vec![0.into(), (-200).into(), 600.into(), 800.into()],
        "ItalicAngle" => 0, "Ascent" => 800, "Descent" => -200,
        "CapHeight" => 700, "StemV" => 80, "FontFile" => program,
    });
    let f12 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "TestTurned",
        "FirstChar" => 0, "LastChar" => 255, "Widths" => vec![Object::Integer(600); 256],
        "FontDescriptor" => turned_box,
    });
    let stream_descriptor = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "FontDescriptor", "FontName" => "TestTurned", "Flags" => 32,
            "FontBBox" => vec![0.into(), (-200).into(), 600.into(), 800.into()],
            "ItalicAngle" => 0, "Ascent" => 800, "Descent" => -200,
            "CapHeight" => 700, "StemV" => 80, "FontFile" => program,
        },
        Vec::new(),
    ));
    let f13 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "TestTurned",
        "FirstChar" => 0, "LastChar" => 255, "Widths" => vec![Object::Integer(600); 256],
        "FontDescriptor" => stream_descriptor,
    });
    let f14 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "FirstChar" => 0, "LastChar" => 255, "Widths" => vec![Object::Integer(600); 256],
        "FontMatrix" => nums(&[0.001, 0.0, 0.0, -0.001, 0.0, 0.0]),
    });
    let tall_cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "TestCID",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => 1000,
        "W2" => vec![1.into(), 1.into(), (-3000).into(), 500.into(), 880.into()],
    });
    let f15 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "Identity-V",
        "DescendantFonts" => vec![tall_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let f16 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "Identity-H", "WMode" => 1,
        "DescendantFonts" => vec![cid_font.into()],
        "ToUnicode" => to_unicode,
    });
    let embedded_cmap = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "CMap", "CMapName" => "TestEmbedded",
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
        },
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap 
/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> def 
/CMapName /TestEmbedded def /CMapType 1 def /WMode 1 def 
1 begincodespacerange <0000> <FFFF> endcodespacerange 
1 begincidrange <0000> <FFFF> 0 endcidrange 
endcmap CMapName currentdict /CMap defineresource pop end end"
            .to_vec(),
    ));
    let f17 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => embedded_cmap,
        "DescendantFonts" => vec![vertical_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let turned_cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "TestCID",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => 600,
        "FontMatrix" => nums(&[0.001, 0.0, 0.0, -0.001, 0.0, 0.0]),
    });
    let f18 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![turned_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let doubtful_cmap = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "CMap", "CMapName" => "TestDoubtful", "WMode" => 1,
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
        },
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap 
/CMapName /TestDoubtful def /CMapType 1 def 
1 begincodespacerange <0000> <FFFF> endcodespacerange 
1 begincidrange <0000> <FFFF> 0 endcidrange 
endcmap CMapName currentdict /CMap defineresource pop end end"
            .to_vec(),
    ));
    let wide_cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "TestCID",
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => 1000,
        "W" => vec![
            32.into(), vec![500.into()].into(),
            49.into(), vec![500.into(), 500.into(), 500.into(), 500.into()].into(),
        ],
    });
    let f19 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => doubtful_cmap,
        "DescendantFonts" => vec![wide_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let packed_cmap = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "CMap", "CMapName" => "TestPacked",
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
        },
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap 
/CMapName/TestPacked def/CMapType 1 def/WMode%the writing mode
1 def 
1 begincodespacerange <0000> <FFFF> endcodespacerange 
1 begincidrange <0000> <FFFF> 0 endcidrange 
endcmap CMapName currentdict /CMap defineresource pop end end"
            .to_vec(),
    ));
    let f20 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => packed_cmap,
        "DescendantFonts" => vec![vertical_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let f21 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "TestCustom-V",
        "DescendantFonts" => vec![cid_font.into()],
        "ToUnicode" => to_unicode,
    });
    let f22 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => "Identity-V",
        "DescendantFonts" => vec![wide_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let named_cmap = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "CMap", "CMapName" => "TestNamedMode", "WMode" => "Vertical",
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
        },
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap 
/CMapName /TestNamedMode def /CMapType 1 def 
1 begincodespacerange <0000> <FFFF> endcodespacerange 
1 begincidrange <0000> <FFFF> 0 endcidrange 
endcmap CMapName currentdict /CMap defineresource pop end end"
            .to_vec(),
    ));
    let f23 = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "TestCID",
        "Encoding" => named_cmap,
        "DescendantFonts" => vec![vertical_cid.into()],
        "ToUnicode" => to_unicode,
    });
    let f24 = type3_digits(&mut doc, 0.001, 100, 600);
    let mut no_width_cid = doc.get_dictionary(vertical_cid).unwrap().clone();
    no_width_cid.set("W", vec![5.into(), vec![0.into()].into()]);
    let no_width_cid = doc.add_object(no_width_cid);
    let mut f25 = doc.get_dictionary(f10).unwrap().clone();
    f25.set("DescendantFonts", vec![no_width_cid.into()]);
    let f25 = doc.add_object(f25);
    let mut fonts = dictionary! {
        "F1" => f1, "F2" => f2, "F3" => f3, "F4" => f4, "F5" => f5, "F6" => f6,
        "F7" => f7, "F8" => f8, "F9" => f9, "F10" => f10, "F11" => f11, "F12" => f12,
        "F13" => f13, "F14" => f14, "F15" => f15, "F16" => f16, "F17" => f17, "F18" => f18,
        "F19" => f19, "F20" => f20, "F21" => f21, "F22" => f22,
        "F23" => f23, "F24" => f24, "F25" => f25,
    };
    // Names whose bytes are no UTF-8, pairs that read the same once
    // decoded: `/G#FE` and `/G#FF`, `/K#FE` and `/K#FF`, `/H#FE` and `/H#FF`.
    for (name, font) in [
        (b"G\xfe", f12),
        (b"G\xff", f1),
        (b"K\xfe", f1),
        (b"K\xff", f12),
        (b"H\xfe", f1),
        (b"H\xff", f5),
    ] {
        fonts.set(name.to_vec(), font);
    }
    let gs5_stream = doc.add_object(Stream::new(
        dictionary! { "Type" => "ExtGState", "Font" => vec![f5.into(), 12.into()] },
        Vec::new(),
    ));
    let states = dictionary! {
        "GS5S" => gs5_stream,
        "GS12" => dictionary! { "Type" => "ExtGState", "Font" => vec![f12.into(), 12.into()] },
        "GS5" => dictionary! { "Type" => "ExtGState", "Font" => vec![f5.into(), 12.into()] },
    };
    let mut xobjects = Dictionary::new();
    for (i, form) in forms.iter().enumerate() {
        let form_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Resources" => dictionary! { "Font" => fonts.clone(), "ExtGState" => states.clone() },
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
        "Resources" => dictionary! {
            "Font" => fonts, "XObject" => xobjects, "ExtGState" => states,
        },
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

/// A Type3 glyph's advance, in its 1/1000 font units.
const TYPE3_ADVANCE: i64 = 60;

/// A Type3 font for the digits `0`–`9` whose matrix scales by a
/// thousandth across and `scale_y` up, whose glyphs are `advance` units
/// wide and whose glyph box is `height` units high. With `0.001` and
/// `100`, at `120 Tf` its glyphs stand 12 points high.
fn type3_digits(doc: &mut Document, scale_y: f32, height: i64, advance: i64) -> lopdf::ObjectId {
    type3_font(
        doc,
        [0.001, 0.0, 0.0, scale_y, 0.0, 0.0],
        [height, height],
        advance,
    )
}

/// A Type3 font for the digits whose matrix is the identity, whose font
/// box is 100 units high and whose glyphs are boxes 50 units wide and
/// high: its matrix and font box tell a scale of 100, but at `0.12 Tf` its
/// glyphs stand 6 points high, half of the 12 that scale says.
fn small_digits(doc: &mut Document) -> lopdf::ObjectId {
    type3_font(doc, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [100, 50], 50)
}

/// A Type3 font for the digits `0`–`9` under `matrix`, whose font box is
/// `box_height` units high and whose glyphs are boxes `advance` units wide
/// and `glyph_height` high, from the baseline up in glyph space.
fn type3_font(
    doc: &mut Document,
    matrix: [f32; 6],
    [box_height, height]: [i64; 2],
    advance: i64,
) -> lopdf::ObjectId {
    let names = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    let mut procs = Dictionary::new();
    for name in names {
        let glyph = doc.add_object(Stream::new(
            dictionary! {},
            format!("{advance} 0 0 0 {advance} {height} d1 0 0 {advance} {height} re f")
                .into_bytes(),
        ));
        procs.set(name, glyph);
    }
    let mut differences: Vec<Object> = vec![48.into()];
    differences.extend(names.iter().map(|&name| Object::Name(name.into())));
    let to_unicode = doc.add_object(Stream::new(
        dictionary! {},
        b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap \
/CMapName /Digits-UCS def /CMapType 2 def \
1 begincodespacerange <00> <FF> endcodespacerange \
1 beginbfrange <30> <39> <0030> endbfrange \
endcmap CMapName currentdict /CMap defineresource pop end end"
            .to_vec(),
    ));
    doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type3",
        "FontMatrix" => nums(&matrix),
        "FontBBox" => vec![0.into(), 0.into(), advance.into(), box_height.into()],
        "CharProcs" => procs,
        "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => differences },
        "FirstChar" => 48, "LastChar" => 57,
        "Widths" => vec![Object::Integer(advance); 10],
        "ToUnicode" => to_unicode,
        "Resources" => dictionary! {},
    })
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
    let [sin, cos] = sin_cos(degrees);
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

/// The sine and cosine of `degrees`, exact at a quarter turn.
fn sin_cos(degrees: f32) -> [f32; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [sin, cos].map(|v| if v.abs() < 1e-6 { 0.0 } else { v })
}

/// `Tm` setting a run at `degrees` from `origin`.
fn turned_tm(origin: [f32; 2], degrees: f32) -> String {
    let [sin, cos] = sin_cos(degrees);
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

#[test]
fn digits_up_the_page_after_the_pen_moved_back_are_judged_by_their_glyphs() {
    // `[(WWWWWWWW1234) -run] TJ` at 90 degrees: the run's page box has no
    // height, but its glyphs paint up the page.
    let at = [540.0, 300.0];
    let back = (width("WWWWWWWW1234", 0.0) / SIZE * 1000.0).round();
    let from = width("WWWWWWWW", 0.0);
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {} [(WWWWWWWW1234) {back}] TJ ET",
            turned_tm(at, 90.0)
        ),
        &[],
        vec![redact(turned_box(
            at,
            90.0,
            from,
            from + width("1234", 0.0),
            0.5,
        ))],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("WWWWWWWW"), "the W's went:\n{md}");
    assert_left_out(&md, &["1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_upright_digits_of_a_span_that_starts_upside_down_takes_it() {
    // The span's first show is upside down; its digits, shown upright
    // further down the page, lie under the mark.
    let pdf = pdf(
        "BT /F1 12 Tf 0 g -1 0 0 -1 300 600 Tm /Span << /ActualText (Label:1234) >> BDC \
         (Label:) Tj 1 0 0 1 100 400 Tm (1234) Tj EMC ET",
        &[],
        vec![redact([99.0, 397.0, 130.0, 412.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Label", "1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn digits_of_a_mirrored_sheared_run_under_a_mark_are_left_out() {
    // `0 1 1 0.25` reads up the page with its glyphs on its right, leaning:
    // the digits lie at x 77..92, y 394..421, inside the mark.
    let pdf = pdf(
        "BT /F1 12 Tf 0 g 0 1 1 0.25 80 300 Tm (WWWWWWWW 1234) Tj ET",
        &[],
        vec![redact([76.0, 393.0, 94.0, 425.0])],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("WWWWWWWW"), "the W's went:\n{md}");
    assert_left_out(&md, &["1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_exactly_half_of_a_word_up_the_page_takes_it() {
    // `1234` up the page from (540, 300) is judged over x 528..543: the
    // mark holds exactly half of it; a tenth of a point less holds under
    // half of the word and of each digit.
    let at = [540.0, 300.0];
    let page = |left: f32| {
        pdf(
            &format!("BT /F1 12 Tf 0 g {} (1234) Tj ET", turned_tm(at, 90.0)),
            &[],
            vec![redact([left, 299.0, 544.0, 330.0])],
        )
    };
    let (md, hidden) = read(&page(535.5));
    assert_left_out(&md, &["1234"]);
    assert_eq!(hidden, 1, "{md}");
    let (md, hidden) = read(&page(535.6));
    assert!(md.contains("1234"), "under half took it:\n{md}");
    assert_eq!(hidden, 0, "{md}");
}

#[test]
fn a_type3_run_up_the_page_is_judged_by_its_rendered_size() {
    // `120 Tf` of a font whose glyphs stand a tenth of an em high: the run
    // is 12 points across, and a mark that tight holds all of it.
    let at = [540.0, 300.0];
    let length = 4.0 * TYPE3_ADVANCE as f32 * 0.12;
    let pdf = pdf(
        &format!("BT /F4 120 Tf 0 g {} (5678) Tj ET", turned_tm(at, 90.0)),
        &[],
        vec![redact([527.0, 299.0, 544.0, 301.0 + length])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["5678"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_an_upright_span_of_a_type3_font_turned_over_twice_takes_it() {
    // The font's matrix turns its glyphs over and the text matrix turns
    // them back: they stand over the baseline, under the mark.
    let y = 300.0;
    let pdf = pdf(
        &format!(
            "BT /F5 12 Tf 0 g 1 0 0 -1 {LEFT} {y} Tm /Span << /ActualText (2468) >> BDC \
             (2468) Tj EMC ET"
        ),
        &[],
        vec![redact(over(LEFT, LEFT + 4.0 * 0.556 * SIZE, y))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["2468"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn digits_of_a_form_s_run_turned_around_in_a_font_with_no_metrics_are_left_out() {
    // Upside down in a form: which way the run reads is not recorded, so
    // it goes whole rather than lose the word beside the mark.
    let pdf = pdf(
        "q /X1 Do Q",
        &["BT /F2 12 Tf 0 g -1 0 0 -1 400 400 Tm (1234 KEEP) Tj ET"],
        vec![redact([372.0, 387.0, 401.0, 404.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_turned_digits_after_a_glyph_of_no_size_takes_the_span() {
    // The span's first show is set at size 0; its label and digits run up
    // the page apart, the digits under the mark.
    let digits = [400.0, 300.0];
    let pdf = pdf(
        &format!(
            "BT /F1 0 Tf 0 g {} /Span << /ActualText (Lab:4321) >> BDC (L) Tj \
             /F1 12 Tf (ab:) Tj {} (4321) Tj EMC ET",
            turned_tm([540.0, 300.0], 90.0),
            turned_tm(digits, 90.0)
        ),
        &[],
        vec![redact(turned_box(
            digits,
            90.0,
            0.0,
            width("4321", 0.0),
            1.0,
        ))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Lab", "4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_turned_run_whose_glyphs_have_no_width_under_a_mark_is_left_out() {
    // Every width zero: the glyphs are measured where the pen stands.
    let at = [540.0, 300.0];
    let pdf = pdf(
        &format!("BT /F6 12 Tf 0 g {} (9999) Tj ET", turned_tm(at, 90.0)),
        &[],
        vec![redact(turned_box(at, 90.0, 0.0, 0.0, 2.0))],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["9999"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_through_the_middle_of_an_oblique_word_takes_it() {
    // `kkkk` at 45 degrees, its em 12 times the square root of two: the
    // mark's right edge cuts the word's rectangle exactly in half.
    let pdf = pdf(
        "BT /F1 12 Tf 0 g 1 1 -1 1 100 400 Tm (kkkk) Tj ET",
        &[],
        vec![redact([80.0, 390.0, 107.5, 445.0])],
    );
    let (md, hidden) = read(&pdf);
    assert!(
        !md.split_whitespace().any(|w| w.chars().all(|c| c == 'k')),
        "a k leaked:\n{md}"
    );
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_turned_digits_of_a_type3_font_turned_over_takes_the_span() {
    // The span starts upright; its digits, in a font whose matrix turns
    // its glyphs over, read up the margin through a mirrored matrix and
    // stand at x 528..543, under the mark.
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} 600 Td /Span << /ActualText (Flip:1357) >> BDC \
             (Flip:) Tj /F5 12 Tf 0 1 1 0 540 300 Tm (1357) Tj EMC ET"
        ),
        &[],
        vec![redact([527.0, 299.0, 544.0, 330.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Flip", "1357"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_upside_down_digits_of_an_upright_span_takes_the_span() {
    // The span starts upright; its digits hang upside down under the
    // baseline at y 400, at y 388..403, under the mark.
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} 600 Td /Span << /ActualText (Upside:1234) >> BDC \
             (Upside:) Tj -1 0 0 -1 300 400 Tm (1234) Tj EMC ET"
        ),
        &[],
        vec![redact([270.0, 388.0, 301.0, 403.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Upside", "1234"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_turned_glyph_of_no_width_in_an_upright_span_takes_it() {
    // The digit reads up the margin with no advance: it stands across
    // x 528..540 at y 300, under the mark.
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} 600 Td /Span << /ActualText (Zero:9) >> BDC \
             (Zero:) Tj /F6 12 Tf 0 1 -1 0 540 300 Tm (9) Tj EMC ET"
        ),
        &[],
        vec![redact([527.0, 299.75, 544.0, 307.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Zero", "9"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_exactly_half_of_an_upside_down_glyph_takes_its_span() {
    // A `1` at 62.5 points hangs upside down from y 400 across x
    // 55.25..90: the mark holds exactly half of it, then a hair under.
    let page = |left: f32| {
        pdf(
            &format!(
                "BT /F1 12 Tf 0 g {LEFT} 600 Td /Span << /ActualText (Half:1) >> BDC \
                 (Half:) Tj /F1 62.5 Tf -1 0 0 -1 90 400 Tm (1) Tj EMC ET"
            ),
            &[],
            vec![redact([left, 337.0, 91.0, 416.0])],
        )
    };
    let (md, hidden) = read(&page(72.625));
    assert_left_out(&md, &["Half"]);
    assert_eq!(hidden, 1, "{md}");
    let (md, hidden) = read(&page(72.75));
    assert!(md.contains("Half:1"), "under half took it:\n{md}");
    assert_eq!(hidden, 0, "{md}");
}

#[test]
fn a_tight_mark_over_a_span_of_a_type3_font_far_from_its_matrix_takes_it() {
    // `120 Tf` of a font whose glyphs stand a tenth of an em high: the
    // digits stand 12 points high and 7.2 across, under the mark.
    let y = 300.0;
    let length = 4.0 * TYPE3_ADVANCE as f32 * 0.12;
    let pdf = pdf(
        &format!(
            "BT /F4 120 Tf 0 g {LEFT} {y} Td /Span << /ActualText (5678) >> BDC \
             (5678) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT - 1.0, y - 1.0, LEFT + length + 1.0, y + 13.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["5678"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_over_a_span_of_a_type3_font_lifted_by_its_matrix_takes_it() {
    // The matrix turns the glyphs over and lifts them an em: they stand
    // upright over the baseline at y 300, at y 300..312 and 7.2 across,
    // exactly under the mark (lawkitt/pdf-inspector#36, Codex 1).
    let y = 300.0;
    let length = 4.0 * 7.2;
    let pdf = pdf(
        &format!(
            "BT /F8 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y, LEFT + length, y + 12.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_over_a_span_of_a_type3_font_smaller_than_its_box_takes_it() {
    // At `0.12 Tf` the digits stand 6 points high and 6 across, half of
    // the 12 their font box and matrix tell, exactly under the mark
    // (lawkitt/pdf-inspector#36, Codex 2).
    let y = 300.0;
    let pdf = pdf(
        &format!(
            "BT /F7 0.12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (8642) >> BDC \
             (8642) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y, LEFT + 24.0, y + 6.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["8642"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_under_a_flat_stroked_glyph_turned_around_takes_its_span() {
    // At `0 Tz` the `7` has no width; at `-12 Tf` it hangs under its
    // baseline at y 400, a stroke at x 300 down to y 391, under the mark
    // (lawkitt/pdf-inspector#36, Codex 3).
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {LEFT} 600 Td /Span << /ActualText (Flat:7) >> BDC \
             (Flat:) Tj 0 Tz 1 Tr 0 G /F1 -12 Tf 1 0 0 1 300 400 Tm (7) Tj EMC ET"
        ),
        &[],
        vec![redact([299.0, 386.0, 301.0, 397.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["Flat", "7"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_sliver_over_a_digit_of_a_type3_font_far_from_its_matrix_leaves_the_span() {
    // `110 Tf` of a font whose glyphs stand a tenth of an em high: the
    // digits stand 11 points high and 6.6 across; the mark covers a
    // quarter of the first.
    let y = 300.0;
    let digits = LEFT + width("Locker:", 0.0);
    let pdf = pdf(
        &format!(
            "BT 0 g {LEFT} {y} Td /Span << /ActualText (Locker:2468) >> BDC \
             /F1 12 Tf (Locker:) Tj /F4 110 Tf (2468) Tj EMC ET"
        ),
        &[],
        vec![redact([digits, y - 6.0, digits + 0.25 * 6.6, y + 15.0])],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("Locker:2468"), "the span went:\n{md}");
    assert_eq!(hidden, 0, "{md}");
}

#[test]
fn a_mark_over_a_span_of_a_font_written_top_to_bottom_takes_it() {
    // Identity-V hangs each glyph under its pen, down the page; the span
    // is laid out along x all the same, so a mark from under the baseline
    // to over it must be judged on both sides of it
    // (lawkitt/pdf-inspector#36, privacy read P1-1).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact([292.0, 650.0, 308.0, 702.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_whose_box_hangs_under_its_baseline_takes_it() {
    // The font box `[0 -1000 600 0]` says the glyphs are drawn under the
    // baseline at y 300, at y 288..300 and 7.2 across, exactly under the
    // mark (lawkitt/pdf-inspector#36, privacy read P1-2).
    let y = 300.0;
    let length = 4.0 * 7.2;
    let pdf = pdf(
        &format!(
            "BT /F11 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y - 12.0, LEFT + length, y])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_whose_program_turns_it_over_takes_it() {
    // The embedded program's matrix turns the glyphs over, under the
    // baseline at y 300, at y 288..300 and 7.2 across, exactly under the
    // mark; its font box says nothing of that (lawkitt/pdf-inspector#36,
    // privacy read P1-2).
    let y = 300.0;
    let length = 4.0 * 7.2;
    let pdf = pdf(
        &format!(
            "BT /F12 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y - 12.0, LEFT + length, y])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_type3_glyphs_taller_than_their_font_box_takes_the_span() {
    // The font box says a tenth of the em, but each glyph's own `d1` box
    // stands 0.7 em high, at y 300..308.4 and 7.2 across: the mark holds
    // more than half of each (lawkitt/pdf-inspector#36, privacy read P1-3).
    let y = 300.0;
    let pdf = pdf(
        &format!(
            "BT /F9 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([71.0, 300.6, 101.0, 309.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_the_lower_glyphs_of_a_span_written_top_to_bottom_takes_it() {
    // Identity-V steps the pen down the page an em a glyph: from y 700
    // the digits fill 688..700, 676..688, 664..676 and 652..664, and the
    // mark holds the last two but no box of the first, on either side of
    // its baseline (lawkitt/pdf-inspector#36, privacy re-reads P1-1, P2-D).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact(LOWER_GLYPHS)],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

/// The column under `300 700 Td` at 12 points that a font written top to
/// bottom fills with its third and fourth glyphs, 652..676, an em a glyph:
/// it holds no box of the first, 688..700, judged on either side of its
/// baseline.
const LOWER_GLYPHS: [f32; 4] = [292.0, 640.0, 308.0, 675.0];

#[test]
fn a_mark_over_the_lower_glyphs_of_a_span_written_top_to_bottom_a_glyph_a_show_takes_it() {
    // Each show carries on down the page from where the last one left the
    // pen, not from the top of the column again
    // (lawkitt/pdf-inspector#36, privacy re-read P1-A).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001> Tj <0002> Tj <0003> Tj <0004> Tj EMC ET",
        &[],
        vec![redact(LOWER_GLYPHS)],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_the_last_glyph_of_a_kerned_span_written_top_to_bottom_takes_it() {
    // The 500 moves the pen down half an em: the last digit fills
    // 646..658, wholly under the mark, where it would fill 652..664 were
    // the strings laid out from the top of the column one by one
    // (lawkitt/pdf-inspector#36, privacy re-read P1-A).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         [<0001> 500 <000200030004>] TJ EMC ET",
        &[],
        vec![redact([292.0, 630.0, 308.0, 660.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_the_last_glyph_of_a_span_written_top_to_bottom_past_a_tall_glyph_takes_it() {
    // `/W2` makes the first digit three ems tall: the last fills 628..640,
    // under the mark, where an em a glyph would leave it at 652..664
    // (lawkitt/pdf-inspector#36, privacy re-read P2-D).
    let pdf = pdf(
        "BT /F15 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001> Tj <0002> Tj <0003> Tj <0004> Tj EMC ET",
        &[],
        vec![redact([292.0, 615.0, 308.0, 641.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_span_of_a_font_with_a_writing_mode_of_its_own_takes_it() {
    // Viewers take the writing mode from the CMap alone: Identity-H draws
    // the digits left to right from x 300 whatever the font dictionary's
    // `/WMode` says, and the mark holds the last three
    // (lawkitt/pdf-inspector#36, privacy re-read P1-B).
    let pdf = pdf(
        "BT /F16 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact([311.0, 690.0, 349.0, 712.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_the_lower_glyphs_of_a_span_whose_cmap_program_writes_top_to_bottom_takes_it() {
    // The embedded CMap says `/WMode 1` in its program alone, not in its
    // dictionary: a viewer draws the digits down the page
    // (lawkitt/pdf-inspector#36, privacy re-read P2-C).
    let pdf = pdf(
        "BT /F17 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact(LOWER_GLYPHS)],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_whose_descendant_has_a_matrix_takes_it() {
    // The descendant's `/FontMatrix` turns the glyphs over, under the
    // baseline at y 300, exactly under the mark
    // (lawkitt/pdf-inspector#36, privacy re-read P3-6).
    let y = 300.0;
    let length = 4.0 * 7.2;
    let pdf = pdf(
        &format!(
            "BT /F18 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             <0001000200030004> Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y - 12.0, LEFT + length, y])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_over_the_last_digits_of_a_run_of_a_font_that_may_be_written_either_way_takes_them()
{
    // `/F19`'s CMap may be written either way: a plain run still lays
    // its glyphs left to right by their own widths, an em each for the
    // A's and half one for the rest, so the mark over `34` holds half of
    // `1234`'s box and takes the word, where an even share a character
    // would leave `3` mostly outside it
    // (lawkitt/pdf-inspector#36, privacy re-read of 495c1f8, P1).
    let y = 600.0;
    let x = LEFT + 7.0 * 12.0 + 4.0 * 6.0;
    let pdf = pdf(
        &format!(
            "BT /F19 12 Tf 0 g {LEFT} {y} Td \
             <004100410041004100410041004100200031003200330034> Tj ET"
        ),
        &[],
        vec![redact([x - 6.0, y - 3.0, x + 6.0, y + 12.0])],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("AAAAAAA"), "the run went:\n{md}");
    assert_left_out(&md, &["1", "2", "3", "4"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_span_written_top_to_bottom_after_a_plain_show_takes_it() {
    // The plain show carries the pen two ems down the column: the span's
    // glyph fills 664..676 at x 300, wholly under the mark
    // (lawkitt/pdf-inspector#36, privacy re-read of 495c1f8, P2-1).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td <00310032> Tj \
         /Span << /ActualText (34) >> BDC <0033> Tj EMC ET",
        &[],
        vec![redact([292.0, 660.0, 308.0, 680.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["34"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_span_written_top_to_bottom_after_an_invisible_show_takes_it() {
    // The invisible show moves the pen as a painted one does
    // (lawkitt/pdf-inspector#36, privacy re-read of 495c1f8, P2-1).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td 3 Tr <00310032> Tj 0 Tr \
         /Span << /ActualText (34) >> BDC <0033> Tj EMC ET",
        &[],
        vec![redact([292.0, 660.0, 308.0, 680.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["34"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_the_lower_glyphs_of_a_span_whose_packed_cmap_program_writes_top_to_bottom_takes_it()
{
    // `/F20`'s program writes `def/WMode%…` with the 1 on the next line,
    // tokens a viewer reads apart without white space
    // (lawkitt/pdf-inspector#36, privacy re-read of 495c1f8, P2-2).
    let pdf = pdf(
        "BT /F20 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact(LOWER_GLYPHS)],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_span_of_a_font_encoded_by_a_cmap_name_of_its_own_takes_it() {
    // A viewer may draw a font whose CMap name ends in `V` left to right,
    // the digits from x 300: the mark holds the last three
    // (lawkitt/pdf-inspector#36, privacy re-read of 495c1f8, P2-3).
    let pdf = pdf(
        "BT /F21 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact([311.0, 690.0, 349.0, 712.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_glyph_written_top_to_bottom_after_a_line_move_takes_it() {
    // `12 0 Td` sets the text position afresh at x 312, the top of a new
    // column, though it is where the first show left the text matrix
    // (lawkitt/pdf-inspector#36, privacy re-read of 495c1f8, P3).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td /Span << /ActualText (34) >> BDC \
         <0001> Tj 12 0 Td <0002> Tj EMC ET",
        &[],
        vec![redact([304.0, 685.0, 320.0, 703.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["34"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_whose_descriptor_is_a_stream_takes_it() {
    // A viewer reads a descriptor written as a stream by its dictionary,
    // and draws the embedded program turned over, under the baseline at y
    // 300, exactly under the mark (lawkitt/pdf-inspector#36, privacy
    // re-read P1-2).
    let y = 300.0;
    let length = 4.0 * 7.2;
    let pdf = pdf(
        &format!(
            "BT /F13 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y - 12.0, LEFT + length, y])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_with_a_matrix_of_its_own_takes_it() {
    // A `/FontMatrix` on a font that is not Type3 says nothing a viewer
    // must honour, but one may: the glyphs it turns over stand under the
    // baseline at y 300, exactly under the mark (lawkitt/pdf-inspector#36,
    // privacy re-read P3-6).
    let y = 300.0;
    let length = 4.0 * 7.2;
    let pdf = pdf(
        &format!(
            "BT /F14 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y - 12.0, LEFT + length, y])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_span_of_an_identity_v_font_laid_out_left_to_right_takes_it() {
    // A viewer may draw an `Identity-V` font left to right, as `main`
    // laid it out: the mark over glyphs 2–4 along x takes the span
    // (lawkitt/pdf-inspector#36, privacy re-read of d31932b, P1).
    let pdf = pdf(
        "BT /F10 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact([311.0, 690.0, 349.0, 712.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_over_the_last_digits_of_a_run_of_an_identity_v_font_takes_them() {
    // `/F22` is the `/F19` font under `Identity-V`: a plain run is laid
    // out left to right by its own widths, as `main` laid it out, so the
    // mark over `34` holds half of `1234`'s box and takes the word
    // (lawkitt/pdf-inspector#36, privacy re-read of d31932b, P1).
    let y = 600.0;
    let x = LEFT + 7.0 * 12.0 + 4.0 * 6.0;
    let pdf = pdf(
        &format!(
            "BT /F22 12 Tf 0 g {LEFT} {y} Td \
             <00410041004100410041004100410020003100320033 0034> Tj ET"
        ),
        &[],
        vec![redact([x - 6.0, y - 3.0, x + 6.0, y + 12.0])],
    );
    let (md, hidden) = read(&pdf);
    assert!(md.contains("AAAAAAA"), "the run went:\n{md}");
    assert_left_out(&md, &["1", "2", "3", "4"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_named_as_an_upright_one_reads_takes_it() {
    // `/G#FE` (the `/F12` font, its program turning the glyphs over) and
    // `/G#FF` (the upright `/F1` font) read the same once decoded, and
    // `/K#FF` and `/K#FE` the same the other way round: the turned glyphs
    // under the baseline are judged there, whichever name comes first
    // (lawkitt/pdf-inspector#36, privacy re-read of 1e657f0, P1, probe C).
    let y = 300.0;
    let length = 4.0 * 7.2;
    for font in ["G#FE", "K#FF"] {
        let pdf = pdf(
            &format!(
                "BT /{font} 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
                 (4321) Tj EMC ET"
            ),
            &[],
            vec![redact([LEFT, y - 12.0, LEFT + length, y])],
        );
        let (md, hidden) = read(&pdf);
        assert_left_out(&md, &["4321"]);
        assert_eq!(hidden, 1, "/{font}: {md}");
    }
}

#[test]
fn a_mark_over_a_span_of_an_upright_font_named_as_a_turned_over_one_reads_takes_it() {
    // `/H#FE` (the upright `/F1` font) and `/H#FF` (the `/F5` Type3 font,
    // whose matrix turns its glyphs over) read the same once decoded: the
    // upright glyphs over the baseline are judged there too
    // (lawkitt/pdf-inspector#36, privacy re-read of 1e657f0, P1, probe D).
    let y = 300.0;
    let pdf = pdf(
        &format!(
            "BT /H#FE 12 Tf 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([LEFT, y, LEFT + width("4321", 0.0), y + 12.0])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_the_lower_glyphs_of_a_span_whose_cmap_names_its_writing_mode_takes_it() {
    // The embedded CMap's dictionary gives `/WMode` as a name, no number:
    // in doubt, the digits are judged down the page too
    // (lawkitt/pdf-inspector#36, privacy re-read of 1e657f0, P3).
    let pdf = pdf(
        "BT /F23 12 Tf 0 g 300 700 Td /Span << /ActualText (4321) >> BDC \
         <0001000200030004> Tj EMC ET",
        &[],
        vec![redact(LOWER_GLYPHS)],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

/// A span of `4321` at `LEFT`, 300, shown after `before` sets its font,
/// and a tight mark under its baseline, where glyphs turned over
/// stand: `(Markdown, hidden stretches)`.
fn under_a_state_font(before: &str) -> (String, u32) {
    let y = 300.0;
    let content = format!(
        "{before} BT 0 g {LEFT} {y} Td /Span << /ActualText (4321) >> BDC (4321) Tj EMC ET"
    );
    let mark = redact([LEFT, y - 12.0, LEFT + width("4321", 0.0), y]);
    read(&pdf(&content, &[], vec![mark]))
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_a_graphics_state_sets_takes_it() {
    // `/GS12` sets the `/F12` font, whose program turns its glyphs over,
    // after `Tf` set the upright `/F1`: a viewer draws the `/F12` glyphs
    // under the baseline (lawkitt/pdf-inspector#36, privacy re-read of
    // c627d39, P1, probes E1 and E1b).
    for before in [
        "/F1 12 Tf /GS12 gs",
        "BT /F1 12 Tf ET /GS12 gs",
        "/F1 12 Tf /GS12 gs q Q",
        "/GS12 gs q /F1 12 Tf Q",
    ] {
        let (md, hidden) = under_a_state_font(before);
        assert_left_out(&md, &["4321"]);
        assert_eq!(hidden, 1, "{before}: {md}");
    }
}

#[test]
fn a_tight_mark_under_a_span_of_a_type3_font_a_graphics_state_sets_takes_it() {
    // `/GS5` sets the `/F5` Type3 font, whose matrix turns its glyphs over
    // (lawkitt/pdf-inspector#36, privacy re-read of c627d39, P1, probe E2).
    let (md, hidden) = under_a_state_font("/F1 12 Tf /GS5 gs");
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_tight_mark_under_a_span_after_a_graphics_state_of_many_operands_takes_it() {
    // `gs` with more operands than its one name still sets `/GS5`'s font,
    // whose matrix turns its glyphs over (lawkitt/pdf-inspector#36, privacy
    // re-read of 23163f1).
    for before in ["/F1 12 Tf 1 /GS5 gs", "/F1 12 Tf /Junk /GS5 gs"] {
        let (md, hidden) = under_a_state_font(before);
        assert_left_out(&md, &["4321"]);
        assert_eq!(hidden, 1, "{before}: {md}");
    }
}

#[test]
fn a_tight_mark_under_a_span_after_a_font_of_many_operands_takes_it() {
    // `Tf` with more operands than a name and a size may set `/F5`, whose
    // matrix turns its glyphs over, not the `/F1` its first operand names
    // (lawkitt/pdf-inspector#36, privacy re-read of 23163f1).
    for before in ["/F1 12 Tf 12 /F5 12 Tf", "/F1 12 Tf /F1 /F5 12 Tf"] {
        let (md, hidden) = under_a_state_font(before);
        assert_left_out(&md, &["4321"]);
        assert_eq!(hidden, 1, "{before}: {md}");
    }
}

#[test]
fn a_tight_mark_under_a_span_of_a_font_a_graphics_state_stream_sets_takes_it() {
    // `/GS5S` is `/GS5` written as a stream (lawkitt/pdf-inspector#36,
    // privacy re-read of 23163f1).
    let (md, hidden) = under_a_state_font("/F1 12 Tf /GS5S gs");
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_over_a_span_of_a_type3_font_turned_over_on_an_almost_flat_axis_takes_it() {
    // `/F5`'s matrix turns its glyphs over, and the text matrix's y axis
    // lies almost along x: the glyphs stand a hair high, all under the
    // mark (lawkitt/pdf-inspector#36, privacy re-read of 2e5ab0c, P1-1).
    for d in ["-0.0000009", "-0.0001"] {
        let pdf = pdf(
            &format!(
                "BT /F5 1000 Tf 1 Tz 0 g 1 0 1 {d} {LEFT} 300 Tm \
                 /Span << /ActualText (4321) >> BDC (4321) Tj EMC ET"
            ),
            &[],
            vec![redact([0.0, 290.0, 612.0, 310.0])],
        );
        let (md, hidden) = read(&pdf);
        assert_left_out(&md, &["4321"]);
        assert_eq!(hidden, 1, "{d}: {md}");
    }
}

#[test]
fn a_mark_under_exactly_half_of_a_glyph_turned_over_takes_its_span() {
    // The mark reaches from under the glyph to the middle of its box turned
    // over, as `main` sums that box: `main` takes the span, and an area
    // summed otherwise fell a hair short (lawkitt/pdf-inspector#36, privacy
    // re-read of 2e5ab0c, P1-2). Set clear of the control paragraph.
    let (x, y) = (LEFT + 410.0, 125.012);
    let pdf = pdf(
        &format!(
            "BT /F1 12 Tf 0 g {x} {y} Td /Span << /ActualText (4321) >> BDC \
             (4321) Tj EMC ET"
        ),
        &[],
        vec![redact([
            x - 1.0,
            110.0,
            x + width("4", 0.0) + 1.0,
            120.511925,
        ])],
    );
    let (md, hidden) = read(&pdf);
    assert_left_out(&md, &["4321"]);
    assert_eq!(hidden, 1, "{md}");
}

#[test]
fn a_mark_under_a_run_of_a_type3_font_turned_over_on_an_almost_flat_axis_takes_it() {
    // The run of the span test above, with no span: its frame is the one
    // `main` judged it in, so a mark under its baseline takes it as on
    // `main` (lawkitt/pdf-inspector#36, privacy re-read of 2e5ab0c, P1-1).
    for d in ["-0.0000009", "-0.0001"] {
        for mark in [[70.0, 299.0, 80.0, 300.0], [0.0, 200.0, 612.0, 300.0]] {
            let pdf = pdf(
                &format!("BT /F5 1000 Tf 1 Tz 0 g 1 0 1 {d} {LEFT} 300 Tm (4321) Tj ET"),
                &[],
                vec![redact(mark)],
            );
            let (md, hidden) = read(&pdf);
            assert_left_out(&md, &["4321"]);
            assert_eq!(hidden, 1, "{d} {mark:?}: {md}");
        }
    }
}

#[test]
fn a_mark_over_a_run_under_a_negative_size_on_a_baseline_that_goes_nowhere_takes_it() {
    // A negative size on a matrix whose baseline steps almost nowhere:
    // the run is judged on the side `main` judged it on
    // (lawkitt/pdf-inspector#36, privacy re-read of fbbaef7).
    let content = "BT /F1 -12 Tf 1000 Tc 0 g 0.000000000000001 0.00000001 0 1 0 300 Tm \
                   (4321) Tj ET";
    let mut marks = vec![[-1.0, 296.0, 1.0, 306.0], [-1.0, 296.0, 1.0, 311.0]];
    for y0 in [300.0, 304.0] {
        for h in [8.0, 10.0, 15.0] {
            marks.push([-1.0, y0, 1.0, y0 + h]);
        }
    }
    let leaked: Vec<_> = marks
        .into_iter()
        .filter(|&mark| {
            let (md, hidden) = read(&pdf(content, &[], vec![redact(mark)]));
            md.contains("4321") || hidden != 1
        })
        .collect();
    assert!(leaked.is_empty(), "\"4321\" leaked under {leaked:?}");
}

#[test]
fn a_mark_over_a_turned_run_of_a_type3_font_its_scale_shrank_takes_it() {
    // A plain run in a font whose matrix shrinks its glyphs to a tenth of
    // an em, at angles; each mark ends where `main` still hides the run
    // (lawkitt/pdf-inspector#36, privacy re-read of 6f1b095).
    let cases: [(f32, [f32; 2], &str, u32); 6] = [
        (102.0, [300.0, 400.0], "right", 1133584969),
        (113.0, [300.0, 400.0], "top", 1138208922),
        (113.0, [300.0, 400.0], "left", 1133307218),
        (47.0, [300.0, 400.0], "top", 1138143969),
        (146.0, [520.0, 700.0], "top", 1144199579),
        (36.0, [520.0, 700.0], "right", 1141415595),
    ];
    let leaked: Vec<_> = cases
        .into_iter()
        .filter(|&(deg, [x, y], edge, bits)| {
            let (sin, cos) = deg.to_radians().sin_cos();
            let content = format!(
                "BT /F24 120 Tf 0 g {cos} {sin} {} {cos} {x} {y} Tm (4321) Tj ET",
                -sin
            );
            let ([l, b, r, t], v) = (
                [x - 60.0, y - 60.0, x + 60.0, y + 60.0],
                f32::from_bits(bits),
            );
            let mark = match edge {
                "top" => [l, b, r, v],
                "right" => [l, b, v, t],
                _ => [v, b, r, t],
            };
            let (md, hidden) = read(&pdf(&content, &[], vec![redact(mark)]));
            md.contains("4321") || hidden != 1
        })
        .map(|(deg, at, edge, _)| (deg, at, edge))
        .collect();
    assert!(leaked.is_empty(), "\"4321\" leaked at {leaked:?}");
}

#[test]
fn a_mark_over_an_upright_show_after_a_turned_glyph_of_no_width_takes_its_span() {
    // A span whose first show is a glyph of no width, turned 30°, in a
    // font that may be written top to bottom, and whose next show is
    // sheared or upright: the run is placed by that show, as on `main`
    // (lawkitt/pdf-inspector#36, privacy re-read of b94c86c).
    let turned = "/F25 12 Tf 0.8660254 0.5 -0.5 0.8660254 300 400 Tm <0005> Tj";
    for (matrix, mark) in [
        ("1 0 1 1", [400.0, 405.0, 407.2, 420.0]),
        ("1 0 0 1", [400.0, 388.0, 407.2, 395.49997]),
    ] {
        let content = format!(
            "BT 0 g /Span << /ActualText (4321) >> BDC {turned} \
             /F1 12 Tf {matrix} 400 400 Tm (4321) Tj EMC ET"
        );
        let (md, hidden) = read(&pdf(&content, &[], vec![redact(mark)]));
        assert_left_out(&md, &["4321"]);
        assert_eq!(hidden, 1, "{matrix}: {md}");
    }
}
