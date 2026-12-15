//! The visibility fixtures (`tests/fixtures/visibility/`, written by
//! `examples/annotation_cover_fixtures.rs`) against `expected.json`: every
//! page's Markdown holds its "in" words and none of its "out" words, counts
//! the hidden and invisible stretches it expects, and goes to OCR when it
//! should (lawkitt/mdoc#1563). Extraction leaves the file's bytes as they
//! were.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pdf_inspector::extract_pages_markdown_mem;
use serde_json::Value;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/visibility")
}

/// How many times each word is in `markdown`.
fn words(markdown: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for word in markdown
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        *counts.entry(word.to_lowercase()).or_insert(0) += 1;
    }
    counts
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|v| v.as_str().expect("a string").to_string())
        .collect()
}

fn check(fixture: &Value) -> Vec<String> {
    let file = fixture["file"].as_str().expect("file");
    let path = dir().join(file);
    let before = std::fs::read(&path).unwrap_or_else(|e| panic!("reading {file}: {e}"));
    let result = extract_pages_markdown_mem(&before, None)
        .unwrap_or_else(|e| panic!("extracting {file}: {e:?}"));
    let after = std::fs::read(&path).unwrap_or_else(|e| panic!("rereading {file}: {e}"));
    let mut failures = Vec::new();
    if before != after {
        failures.push(format!("{file}: extraction changed the file"));
    }
    let expected_pages = fixture["pages"].as_array().expect("pages");
    if result.pages.len() != expected_pages.len() {
        failures.push(format!(
            "{file}: {} pages, expected {}",
            result.pages.len(),
            expected_pages.len()
        ));
        return failures;
    }
    for (page, expected) in result.pages.iter().zip(expected_pages) {
        let number = expected["page"].as_u64().expect("page") as u32;
        let label = format!("{file} p{number}");
        let found = words(&page.markdown);
        // Each "in" word as many times as it is listed: once for every
        // fixture word, so text shown twice (fill then stroke) would fail.
        let mut wanted: BTreeMap<String, usize> = BTreeMap::new();
        for word in strings(&expected["in"]) {
            *wanted.entry(word).or_insert(0) += 1;
        }
        for (word, want) in wanted {
            let got = found.get(&word).copied().unwrap_or(0);
            if got != want {
                failures.push(format!(
                    "{label}: \"{word}\" {got} times in the Markdown, expected {want}"
                ));
            }
        }
        for word in strings(&expected["out"]) {
            if found.contains_key(&word) {
                failures.push(format!("{label}: \"{word}\" in the Markdown"));
            }
        }
        let hidden = result
            .hidden_text_by_page
            .iter()
            .find(|h| h.page == number)
            .map_or(0, |h| h.stretches);
        let want = expected["hidden_stretches"].as_u64().expect("hidden") as u32;
        if hidden != want {
            failures.push(format!(
                "{label}: {hidden} hidden stretches, expected {want}"
            ));
        }
        let invisible = result
            .invisible_text_by_page
            .iter()
            .find(|h| h.page == number)
            .map_or(0, |h| h.stretches);
        let want = expected["invisible_stretches"].as_u64().expect("invisible") as u32;
        if invisible != want {
            failures.push(format!(
                "{label}: {invisible} invisible stretches, expected {want}"
            ));
        }
        let needs_ocr = result.pages_needing_ocr.contains(&number);
        let want = expected["needs_ocr"].as_bool().expect("needs_ocr");
        if needs_ocr != want {
            failures.push(format!("{label}: needs_ocr {needs_ocr}, expected {want}"));
        }
        if page.needs_ocr != needs_ocr {
            failures.push(format!(
                "{label}: the page's needs_ocr disagrees with pages_needing_ocr"
            ));
        }
    }
    failures
}

#[test]
fn visibility_fixtures_match_expected() {
    let text = std::fs::read_to_string(dir().join("expected.json")).expect("expected.json");
    let expected: Value = serde_json::from_str(&text).expect("parsing expected.json");
    let fixtures = expected["fixtures"].as_array().expect("fixtures");
    assert!(!fixtures.is_empty());
    let failures: Vec<String> = fixtures.iter().flat_map(check).collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Every PDF in the folder is listed, so a fixture cannot go unchecked.
#[test]
fn every_visibility_fixture_is_listed() {
    let text = std::fs::read_to_string(dir().join("expected.json")).expect("expected.json");
    let expected: Value = serde_json::from_str(&text).expect("parsing expected.json");
    let listed: BTreeSet<String> = expected["fixtures"]
        .as_array()
        .expect("fixtures")
        .iter()
        .map(|f| f["file"].as_str().expect("file").to_string())
        .collect();
    let on_disk: BTreeSet<String> = std::fs::read_dir(dir())
        .expect("reading the fixture folder")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.ends_with(".pdf"))
        .collect();
    assert_eq!(listed, on_disk);
}
