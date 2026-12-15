#![cfg(all(feature = "ocr-oar", not(target_arch = "wasm32")))]

#[cfg(feature = "ocr")]
use pdf_inspector::vision::{
    process_pdf_with_ocr_mem, ModelDownloadPolicy, OcrPdfOptions, OcrPipelineError,
    PageContentSource,
};
use pdf_inspector::vision::{
    ModelStore, OarOcrEngine, OcrEngine, OcrMode, OcrOptions, PageTransform, RenderPixelFormat,
    RenderedPage, PP_OCR_V6_SMALL,
};
#[cfg(feature = "render-pdfium")]
use pdf_inspector::vision::{PdfiumRenderer, RenderError, RenderOptions};
#[cfg(feature = "ocr")]
use pdf_inspector::AnnotationKind;

const MODEL_DIRECTORY_ENV: &str = "PDF_INSPECTOR_OCR_TEST_MODELS";
const IMAGE_ENV: &str = "PDF_INSPECTOR_OCR_TEST_IMAGE";
const EXPECTED_TEXT_ENV: &str = "PDF_INSPECTOR_OCR_TEST_EXPECTED";

#[cfg(feature = "render-pdfium")]
fn load_renderer() -> Option<PdfiumRenderer> {
    match PdfiumRenderer::load() {
        Ok(renderer) => Some(renderer),
        Err(RenderError::PdfiumLoad { .. }) => {
            eprintln!("skipping OCR runtime test because no native PDFium library is installed");
            None
        }
        Err(error) => panic!("failed to load PDFium: {error}"),
    }
}

#[test]
fn recognizes_an_rgb_image_with_verified_models() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(image_path) = std::env::var_os(IMAGE_ENV) else {
        eprintln!("skipping OCR runtime test because {IMAGE_ENV} is not set");
        return;
    };

    let image = image::open(image_path).unwrap().into_rgb8();
    let (width, height) = image.dimensions();
    let transform = PageTransform::from_corners(
        width,
        height,
        (0.0, f64::from(height)),
        (f64::from(width), f64::from(height)),
        (0.0, 0.0),
    )
    .unwrap();
    let page = RenderedPage::new(
        1,
        width as f32,
        height as f32,
        width,
        height,
        width as usize * 3,
        RenderPixelFormat::Rgb8,
        image.into_raw(),
        transform,
    )
    .unwrap();
    let results = recognize(&model_directory, &[page]);
    assert_usable_result(&results);

    let text = results[0]
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    eprintln!("recognized: {text}");
    if let Ok(expected) = std::env::var(EXPECTED_TEXT_ENV) {
        assert!(
            text.to_lowercase().contains(&expected.to_lowercase()),
            "expected OCR output to contain {expected:?}, got {text:?}"
        );
    }
}

#[cfg(feature = "render-pdfium")]
#[test]
fn recognizes_a_pdfium_rendered_fixture_with_verified_models() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(renderer) = load_renderer() else {
        return;
    };

    let bytes = std::fs::read("tests/fixtures/thermo-freon12.pdf").unwrap();
    let pages = renderer
        .render_pages(
            &bytes,
            &[1],
            None,
            &RenderOptions::new().dpi(150.0).form_fields(false),
        )
        .unwrap();
    let results = recognize(&model_directory, &pages);
    assert_usable_result(&results);
}

#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn complete_ocr_pipeline_routes_and_assembles_a_scanned_fixture() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let bytes = std::fs::read("tests/fixtures/scan_with_native_header_text.pdf").unwrap();
    let ocr = OcrOptions::new()
        .mode(OcrMode::Auto)
        .minimum_confidence(0.3)
        .model_directory(model_directory)
        .model_downloads(ModelDownloadPolicy::Offline);
    let options = OcrPdfOptions::new().ocr(ocr);
    let result = process_pdf_with_ocr_mem(&bytes, options.clone()).unwrap();
    let repeated = process_pdf_with_ocr_mem(&bytes, options).unwrap();

    assert_eq!(result.pages_routed_to_ocr, vec![1]);
    assert!(!result.markdown.trim().is_empty());
    assert!(result
        .markdown
        .contains("Order Date Item Code Description Status Unit Cost\n\n03/14/2024"));
    assert!(result.markdown.contains("$482,110.40\n\n05/02/2024"));
    assert_eq!(result.pages[0].provenance.source, PageContentSource::Fused);
    assert!(result.pages[0]
        .provenance
        .warnings
        .iter()
        .any(|warning| warning.contains("complementary OCR")));
    assert_eq!(
        result.pages[0].provenance.ocr_model.as_ref().unwrap().name,
        PP_OCR_V6_SMALL.id
    );
    assert_eq!(repeated.markdown, result.markdown);
}

#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn auto_recovers_credible_native_text_before_loading_ocr_models() {
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let bytes = std::fs::read("tests/fixtures/shinagawa_identity_h.pdf").unwrap();
    let ocr = OcrOptions::new()
        .mode(OcrMode::Auto)
        .model_directory("/models/must-not-be-read")
        .model_downloads(ModelDownloadPolicy::Offline);
    let result = process_pdf_with_ocr_mem(&bytes, OcrPdfOptions::new().ocr(ocr)).unwrap();

    assert_eq!(result.pages_recommended_for_ocr, vec![1]);
    assert!(result.pages_routed_to_ocr.is_empty());
    assert!(result.markdown.contains("羽田空港新飛行経路"));
    assert!(result.markdown.contains("|4月30日|有|81.0|"));
    assert!(result.markdown.contains("※１ 最大騒音レベル"));
    assert!(result.pages_with_tables.contains(&1));
    assert_eq!(result.pages[0].provenance.source, PageContentSource::Native);
    assert!(result.pages[0].provenance.ocr_model.is_none());
}

#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn auto_rejects_garbled_native_recovery_and_continues_to_ocr() {
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let bytes = std::fs::read("tests/fixtures/shifted_cipher_tounicode.pdf").unwrap();
    let ocr = OcrOptions::new()
        .mode(OcrMode::Auto)
        .model_directory("/models/must-not-be-read")
        .model_downloads(ModelDownloadPolicy::Offline);
    let error = process_pdf_with_ocr_mem(&bytes, OcrPdfOptions::new().ocr(ocr)).unwrap_err();

    assert!(matches!(
        error,
        OcrPipelineError::ModelAcquire(_) | OcrPipelineError::ModelStore(_)
    ));
}

/// A scanned page under a FreeText box, a note and a highlight with a
/// comment, and a stamp: OCR reads the page and the stamp, the comments stay
/// out of the Markdown and are reported as annotations, and asking for
/// comment annotations to be drawn brings their text back.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn ocr_leaves_comment_annotations_out_of_a_scanned_page() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let bytes = std::fs::read("tests/fixtures/scanned_comments.pdf").unwrap();
    let ocr = OcrOptions::new()
        .mode(OcrMode::Force)
        .minimum_confidence(0.3)
        .model_directory(model_directory)
        .model_downloads(ModelDownloadPolicy::Offline);
    let result = process_pdf_with_ocr_mem(&bytes, OcrPdfOptions::new().ocr(ocr.clone())).unwrap();

    assert_eq!(result.pages_routed_to_ocr, vec![1]);
    let markdown = result.markdown.to_lowercase();
    for kept in ["approved", "delivery", "otter"] {
        assert!(
            markdown.contains(kept),
            "{kept:?} missing from {markdown:?}"
        );
    }
    for comment in ["zebra", "walrus", "heron", "reviewer", "sticky"] {
        assert!(
            !markdown.contains(comment),
            "{comment:?} reached the Markdown: {markdown:?}"
        );
    }
    let reported: Vec<_> = result
        .annotations
        .iter()
        .map(|annotation| (annotation.kind, annotation.text.as_str()))
        .collect();
    assert_eq!(
        reported,
        [
            (AnnotationKind::FreeText, "Reviewer remark zebra"),
            (AnnotationKind::Text, "Sticky note walrus"),
            (AnnotationKind::Highlight, "Highlight comment heron"),
        ]
    );

    let drawn = process_pdf_with_ocr_mem(
        &bytes,
        OcrPdfOptions::new()
            .ocr(ocr)
            .render(RenderOptions::new().comment_annotations(true)),
    )
    .unwrap();
    let markdown = drawn.markdown.to_lowercase();
    for comment in ["zebra", "walrus"] {
        assert!(
            markdown.contains(comment),
            "{comment:?} missing from {markdown:?}"
        );
    }
}

fn recognize(
    model_directory: &std::ffi::OsStr,
    pages: &[RenderedPage],
) -> Vec<pdf_inspector::vision::OcrPage> {
    let store = ModelStore::new(model_directory).override_root(model_directory);
    let models = store.resolve(&PP_OCR_V6_SMALL).unwrap();
    let engine = OarOcrEngine::from_models(&models).unwrap();
    engine
        .recognize(
            pages,
            &OcrOptions::new()
                .mode(OcrMode::Force)
                .minimum_confidence(0.3),
        )
        .unwrap()
}

fn assert_usable_result(results: &[pdf_inspector::vision::OcrPage]) {
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].page_number, 1);
    assert_eq!(results[0].model.name, PP_OCR_V6_SMALL.id);
    assert_eq!(results[0].model.revision, PP_OCR_V6_SMALL.revision);
    assert!(!results[0].spans.is_empty());
    assert!(results[0].spans.iter().all(|span| span.confidence >= 0.3));
}

/// The model set the runtime tests resolve from `PDF_INSPECTOR_OCR_TEST_MODELS`:
/// PP-OCRv6 Small unless `PDF_INSPECTOR_OCR_TEST_MANIFEST` names the Cyrillic
/// set mdoc ships.
#[cfg(feature = "ocr")]
fn test_manifest() -> &'static pdf_inspector::vision::ModelManifest {
    match std::env::var("PDF_INSPECTOR_OCR_TEST_MANIFEST").as_deref() {
        Ok(id) if id == pdf_inspector::vision::PP_OCR_CYRILLIC.id => {
            &pdf_inspector::vision::PP_OCR_CYRILLIC
        }
        _ => &PP_OCR_V6_SMALL,
    }
}

#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
fn force_ocr(path: &str, model_directory: &std::ffi::OsStr) -> pdf_inspector::vision::OcrPdfResult {
    let bytes = std::fs::read(path).unwrap();
    let ocr = OcrOptions::new()
        .mode(OcrMode::Force)
        .model_directory(model_directory)
        .model_downloads(ModelDownloadPolicy::Offline);
    let options = OcrPdfOptions {
        model_manifest: test_manifest(),
        retain_recognition: true,
        ..OcrPdfOptions::new().ocr(ocr)
    };
    process_pdf_with_ocr_mem(&bytes, options).unwrap()
}

/// #622: a page scanned sideways or upside down reads as the upright page
/// does, and every span reports how the text was turned.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn turned_scans_read_like_the_upright_page() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let upright = force_ocr(
        "tests/fixtures/ocr_qualification_english.pdf",
        &model_directory,
    );
    assert!(upright
        .markdown
        .contains("Payment must arrive within thirty working days."));
    assert!(upright.recognition[0]
        .spans
        .iter()
        .all(|span| span.orientation_degrees.is_none()));
    for degrees in [90.0, 180.0, 270.0] {
        let turned = force_ocr(
            &format!("tests/fixtures/ocr_rotated_{degrees}.pdf"),
            &model_directory,
        );
        eprintln!("{degrees}: {}", turned.markdown);
        assert_eq!(turned.markdown, upright.markdown, "turned {degrees}");
        let spans = &turned.recognition[0].spans;
        assert_eq!(spans.len(), upright.recognition[0].spans.len());
        assert!(spans
            .iter()
            .all(|span| span.orientation_degrees == Some(degrees)));
        assert!(turned.pages[0].provenance.warnings.is_empty());
        assert!(turned.pages_recommending_hosted.is_empty());
    }
}

/// #624: a clean scan keeps the native page's headings, paragraphs and list
/// items instead of running the page together.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn a_clean_scan_keeps_the_native_pages_structure() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let native = process_pdf_with_ocr_mem(
        &std::fs::read("tests/fixtures/ocr_clean_scan_paragraphs_native.pdf").unwrap(),
        OcrPdfOptions::new(),
    )
    .unwrap();
    let scanned = force_ocr(
        "tests/fixtures/ocr_clean_scan_paragraphs.pdf",
        &model_directory,
    );
    eprintln!("native:\n{}\nOCR:\n{}", native.markdown, scanned.markdown);

    // Block by block: a heading (at any level), a list item or a paragraph,
    // with the same words.
    let blocks = |markdown: &str| -> Vec<String> {
        markdown
            .split("\n\n")
            .flat_map(|block| {
                if block.lines().all(|line| line.starts_with(char::is_numeric)) {
                    block.lines().map(str::to_string).collect::<Vec<_>>()
                } else {
                    vec![block.to_string()]
                }
            })
            .map(|block| {
                let heading = block.starts_with('#');
                let words = block
                    .trim_start_matches('#')
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("{}{words}", if heading { "# " } else { "" })
            })
            .filter(|block| !block.is_empty())
            .collect()
    };
    assert_eq!(blocks(&scanned.markdown), blocks(&native.markdown));
}

/// The words of `text`, with `I` read as `l`: the fixtures' words are
/// lower case, and the models read their `l` either way.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.replace('I', "l"))
        .collect()
}

/// The words OCR read on every page, `retain_recognition` on.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
fn recognized_words(result: &pdf_inspector::vision::OcrPdfResult) -> Vec<String> {
    result
        .recognition
        .iter()
        .flat_map(|page| &page.spans)
        .flat_map(|span| words_of(&span.text))
        .collect()
}

/// #1563: a dark highlight, which the OCR render leaves out, and an
/// unapplied redaction, which draws nothing, cover their words: OCR's
/// reading of them leaves the Markdown and is counted as hidden, as native
/// extraction counts it, and the words beside them stay; so do the digits
/// a mark covers at the end of a token (#1850).
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn ocr_leaves_out_words_under_a_covering_annotation() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    for (fixture, covered, kept, stretches) in [
        (
            "cover_highlight",
            &["hlwordblack", "hlwordnavy", "hlwordquad"][..],
            &["hlwordyellow", "hlwordhidden", "hlleada", "hlleadc"][..],
            3,
        ),
        (
            "cover_redact_flags",
            &["redwordzero", "redwordhidden", "redwordquads"][..],
            &["redleada", "redtailh"][..],
            8,
        ),
        (
            "cover_rotated_page",
            &["rotword"][..],
            &["rotwordseen"][..],
            1,
        ),
        (
            "cover_cropbox_rotate",
            &["cropword"][..],
            &["cropwordseen"][..],
            2,
        ),
        // lawkitt/mdoc#1850: OCR reads `Account:1234` as one word, of which
        // the redaction on `1234` holds under half; the render is painted
        // over under the mark, so the digits are never read.
        (
            "cover_joined_token",
            &["1234", "5678"][..],
            &["Account", "Routing", "joinedtaila", "joinedtailb"][..],
            2,
        ),
        // The same in one run: native extraction drops the characters
        // the mark holds by half, and OCR reads none under it.
        (
            "cover_single_run_token",
            &["1234", "5678"][..],
            &["Account", "Routing", "singletaila", "singletailb"][..],
            2,
        ),
    ] {
        let result = force_ocr(
            &format!("tests/fixtures/visibility/{fixture}.pdf"),
            &model_directory,
        );
        eprintln!("{fixture}:\n{}", result.markdown);
        let shown = words_of(&result.markdown);
        let read = recognized_words(&result);
        for word in covered {
            assert!(!shown.iter().any(|w| w == word), "{fixture}: {word} shown");
            assert!(!read.iter().any(|w| w == word), "{fixture}: {word} kept");
        }
        for word in kept {
            assert!(shown.iter().any(|w| w == word), "{fixture}: {word} lost");
        }
        assert_eq!(
            result.hidden_text_by_page,
            vec![pdf_inspector::PageHiddenText { page: 1, stretches }],
            "{fixture}"
        );
    }
}

/// `cover_redact_overlay.pdf` with its redaction's quads holding one word
/// and its `/Rect` and appearance grown up into the empty space above the
/// line, where the appearance writes `ovappearanceword`.
#[cfg(feature = "render-pdfium")]
fn redaction_with_appearance_text() -> Vec<u8> {
    use lopdf::{Document, Object};

    let mut doc = Document::load_mem(
        &std::fs::read("tests/fixtures/visibility/cover_redact_overlay.pdf").unwrap(),
    )
    .unwrap();
    let redact = doc
        .objects
        .iter()
        .find(|(_, object)| {
            object.as_dict().is_ok_and(|d| {
                d.get(b"Subtype")
                    .is_ok_and(|s| matches!(s.as_name(), Ok(b"Redact")))
            })
        })
        .map(|(&id, _)| id)
        .unwrap();
    let dict = doc.get_dictionary(redact).unwrap();
    let r: Vec<f32> = dict
        .get(b"Rect")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_float().unwrap())
        .collect();
    let appearance = dict
        .get(b"AP")
        .and_then(Object::as_dict)
        .and_then(|ap| ap.get(b"N"))
        .and_then(Object::as_reference)
        .unwrap();
    let nums = |values: &[f32]| Object::Array(values.iter().map(|&v| v.into()).collect());
    // The quads keep the word's box; the /Rect and the appearance grow up
    // into the empty space above the line, where the appearance writes.
    let rect = [r[0], r[1], r[2], r[3] + 26.0];
    let dict = doc.get_dictionary_mut(redact).unwrap();
    dict.set(
        "QuadPoints",
        nums(&[r[0], r[3], r[2], r[3], r[0], r[1], r[2], r[1]]),
    );
    dict.set("Rect", nums(&rect));
    let Object::Stream(stream) = doc.get_object_mut(appearance).unwrap() else {
        panic!("the appearance is a stream");
    };
    stream.dict.set("BBox", nums(&rect));
    stream.set_plain_content(
        format!(
            "BT /F1 7 Tf 0 g {} {} Td (ovappearanceword) Tj ET",
            r[0] + 1.0,
            r[3] + 8.0
        )
        .into_bytes(),
    );
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

/// #1563: the redaction hiding is the OCR pipeline's own, as it leaves out
/// the words under a redaction by its area. A caller that renders pages
/// itself, for `run_ocr_pages` or any other use, still has the redaction
/// drawn over what it covers.
#[cfg(feature = "render-pdfium")]
#[test]
fn a_renderer_s_caller_still_has_redactions_drawn() {
    let Some(renderer) = load_renderer() else {
        return;
    };
    let bytes = redaction_with_appearance_text();
    let options = RenderOptions::new().dpi(72.0);
    let drawn = renderer.render_pages(&bytes, &[1], None, &options).unwrap();
    let bare = renderer
        .render_pages(&bytes, &[1], None, &options.clone().annotations(false))
        .unwrap();
    assert!(
        drawn[0].pixels() != bare[0].pixels(),
        "the redaction is drawn"
    );
}

/// #1563: an unapplied redaction whose quads hold one word and whose
/// appearance shows text of its own elsewhere in its wider `/Rect`. The
/// appearance is not the page's text: the OCR render leaves it out, and the
/// word under the quads stays out too.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn a_redaction_s_appearance_text_stays_out_of_ocr() {
    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    let bytes = redaction_with_appearance_text();

    let ocr = OcrOptions::new()
        .mode(OcrMode::Force)
        .model_directory(&model_directory)
        .model_downloads(ModelDownloadPolicy::Offline);
    let options = OcrPdfOptions {
        model_manifest: test_manifest(),
        retain_recognition: true,
        ..OcrPdfOptions::new().ocr(ocr)
    };
    let result = process_pdf_with_ocr_mem(&bytes, options).unwrap();
    eprintln!("{}", result.markdown);

    // With the spaces small models read into long words taken out.
    let shown = words_of(&result.markdown).concat();
    let read = recognized_words(&result).concat();
    // The appearance's word is clipped to the /Rect if it runs long.
    for word in ["ovappearance", "ovwordunder"] {
        assert!(!shown.contains(word), "{word} shown");
        assert!(!read.contains(word), "{word} kept");
    }
    for word in ["ovleada", "ovtaila", "ovwordseen"] {
        assert!(shown.contains(word), "{word} lost");
    }
}

/// #1563: an unapplied redaction over one word of an invisible OCR layer on
/// a scan. The scan still draws the word and PDFium still reads it, but
/// neither OCR nor the text layer brings it back in Auto mode.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn a_redacted_word_of_an_ocr_layer_stays_out_in_auto_mode() {
    use lopdf::{dictionary, Document, Object};

    let Some(model_directory) = std::env::var_os(MODEL_DIRECTORY_ENV) else {
        eprintln!("skipping OCR runtime test because {MODEL_DIRECTORY_ENV} is not set");
        return;
    };
    let Some(_renderer) = load_renderer() else {
        return;
    };

    // The fixture's third line, "ocrlayerthree", sits on the baseline at
    // y 640 in 20 pt type from x 72 (`examples/annotation_cover_fixtures.rs`).
    let mut doc = Document::load_mem(
        &std::fs::read("tests/fixtures/visibility/invisible_ocr_layer.pdf").unwrap(),
    )
    .unwrap();
    let redact = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Redact",
        "Rect" => vec![60.into(), 632.into(), 340.into(), 664.into()],
    });
    let page = *doc.get_pages().get(&1).unwrap();
    doc.get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .unwrap()
        .set("Annots", vec![Object::Reference(redact)]);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();

    let ocr = OcrOptions::new()
        .mode(OcrMode::Auto)
        .model_directory(&model_directory)
        .model_downloads(ModelDownloadPolicy::Offline);
    let options = OcrPdfOptions {
        model_manifest: test_manifest(),
        retain_recognition: true,
        ..OcrPdfOptions::new().ocr(ocr)
    };
    let result = process_pdf_with_ocr_mem(&bytes, options).unwrap();
    eprintln!("{}", result.markdown);

    // Small models read spaces into these long words ("o crlayert w o"),
    // so the words are looked for with the spaces taken out.
    let shown = words_of(&result.markdown).concat();
    assert!(!shown.contains("three"));
    assert!(!recognized_words(&result).concat().contains("three"));
    for word in ["ocrlayerone", "ocrlayertwo", "ocrlayerseven"] {
        assert!(shown.contains(word), "{word} lost");
    }
    assert_eq!(
        result.hidden_text_by_page,
        vec![pdf_inspector::PageHiddenText {
            page: 1,
            stretches: 1
        }]
    );
}

/// #1563: a render-mode-3 word under an unapplied redaction, on a page Auto
/// mode recovers from PDFium's text layer before OCR. Native extraction
/// leaves the word out as invisible text, so the page is still recovered;
/// PDFium reads the word, and the redaction keeps it out of the recovery.
#[cfg(all(feature = "ocr", feature = "render-pdfium"))]
#[test]
fn native_recovery_leaves_out_a_redacted_word() {
    use lopdf::{dictionary, Document, Object, Stream};

    let Some(_renderer) = load_renderer() else {
        return;
    };

    let mut doc =
        Document::load_mem(&std::fs::read("tests/fixtures/shinagawa_identity_h.pdf").unwrap())
            .unwrap();
    let page = *doc.get_pages().get(&1).unwrap();
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let mut resources = doc
        .get_page_resources(page)
        .unwrap()
        .0
        .cloned()
        .unwrap_or_default();
    let mut fonts = match resources.get(b"Font") {
        Ok(Object::Reference(id)) => doc.get_dictionary(*id).unwrap().clone(),
        Ok(Object::Dictionary(fonts)) => fonts.clone(),
        _ => lopdf::Dictionary::new(),
    };
    fonts.set("ZzRedacted", Object::Reference(font));
    resources.set("Font", Object::Dictionary(fonts));
    let layer = doc.add_object(Stream::new(
        dictionary! {},
        b"BT /ZzRedacted 10 Tf 3 Tr 40 10 Td (zzredactedword) Tj ET".to_vec(),
    ));
    let redact = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Redact",
        "Rect" => vec![36.into(), 6.into(), 130.into(), 22.into()],
    });
    let dict = doc
        .get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .unwrap();
    let mut contents = match dict.get(b"Contents").unwrap().clone() {
        Object::Array(contents) => contents,
        single => vec![single],
    };
    contents.push(Object::Reference(layer));
    dict.set("Contents", contents);
    dict.set("Resources", resources);
    dict.set("Annots", vec![Object::Reference(redact)]);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();

    let ocr = OcrOptions::new()
        .mode(OcrMode::Auto)
        .model_directory("/models/must-not-be-read")
        .model_downloads(ModelDownloadPolicy::Offline);
    let result = process_pdf_with_ocr_mem(&bytes, OcrPdfOptions::new().ocr(ocr)).unwrap();

    assert_eq!(result.pages[0].provenance.source, PageContentSource::Native);
    assert!(result.markdown.contains("羽田空港新飛行経路"));
    assert!(!result.markdown.contains("zzredacted"));
    assert_eq!(
        result.hidden_text_by_page,
        vec![pdf_inspector::PageHiddenText {
            page: 1,
            stretches: 1
        }]
    );
}
