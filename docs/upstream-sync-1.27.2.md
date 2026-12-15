# lawkitt upstream sync to 1.27.2

The fork merges Firecrawl revision
`fb599f2ff4637d96c09aa5cbdeaff6893e40bcbc` (1.27.2 plus #705–#709) into
fork `main` at `7e35e4d`, as a merge commit that keeps both histories, the
fork's OCR runtime (ONNX Runtime 1.32 from NuGet) and its AcroForm link
handling. Reviewed range: `c09c4f7..fb599f2` (the previous sync merged
1.26.1, `c09c4f7`). Tracked in
[lawkitt/mdoc#1563](https://github.com/lawkitt/mdoc/issues/1563).

## What came in from upstream

- [#677](https://github.com/firecrawl/pdf-inspector/pull/677) and
  [#682](https://github.com/firecrawl/pdf-inspector/pull/682): LaTeX for
  formula regions from the text layer (`src/math/`,
  `src/extractor/math_glyphs.rs`), and TeX symbol fonts without a ToUnicode
  read by their code tables. A new API beside Markdown; mdoc does not call
  it, and Markdown output is unchanged (see Verification).
- [#694](https://github.com/firecrawl/pdf-inspector/pull/694): AcroForm
  names and values decoded as PDF text strings. The fork already had this
  fix from #616 (`3de561d`, 1.26.1 sync).
- [#705](https://github.com/firecrawl/pdf-inspector/pull/705): nested Form
  XObject traversal in the detector is depth-bounded.
- [#706](https://github.com/firecrawl/pdf-inspector/pull/706): the
  detector's stream decompression shares one per-page byte budget
  (`PageBytesBudget`).
- [#707](https://github.com/firecrawl/pdf-inspector/pull/707): xref repair
  bounds trailer nesting depth and the size of what it emits.
- [#708](https://github.com/firecrawl/pdf-inspector/pull/708): object-stream
  member spans computed in one pass at load.
- [#709](https://github.com/firecrawl/pdf-inspector/pull/709) and the 1.27.0,
  1.27.1 and 1.27.2 release bumps (manifests, napi/wasm lockfiles,
  changelog).

### Not taken

- [#678](https://github.com/firecrawl/pdf-inspector/pull/678) (CI fetches
  ONNX Runtime 1.27.0 from the PyPI wheel): `.github/workflows/ci.yml` and
  `docs/ocr-runtime.md` keep the fork's side, which pins ONNX Runtime 1.32
  from NuGet (`docs/fork-ci.md`).
- #694's test in `src/extractor/links.rs` expects `name: value`; the fork
  writes a field's value only (1.26.1 sync, "AcroForm field names leave the
  text"), and keeps its own UTF-16 test from #616.

### Merge conflicts

- `CHANGELOG.md`: the fork's `Unreleased` section stays above 1.27.2.
- `src/extractor/mod.rs`: both module lines (`math_glyphs`,
  `optional_content`).
- `src/extractor/content_stream.rs`: the fork's tokenizer helpers stay;
  `strip_pdf_comments` becomes `pub(crate)` because `math_glyphs` calls it.
- `src/detector/content_scan.rs`: the scan result carries the fork's
  `rule_dots` and upstream's `page_bytes_exceeded`; upstream's
  `ScannedForms` comes in beside them.
- `src/detector.rs`: `PageAnalysis` keeps the fork's `pictures` and
  `paints_page` beside upstream's `content_decode_truncated`. The fork's
  unbudgeted `used_fonts_have_decodable_text` call goes; upstream's budgeted
  one replaces it. The vector-text block keeps the fork's rule-dot test and
  runs `decoded_text_counts_with_budget` only while the page budget lasts.
  The fork checks fonts before it decodes text counts, so the shared budget
  is spent in a different order than upstream's; a page near the budget may
  give up on the other check than upstream does.
- No textual conflict, but needed: `math_glyphs.rs` calls the fork's
  three-argument `get_form_fonts` and `get_form_xobjects` with empty parent
  maps. The fork's helpers fall back to the parent's resources when a form
  has none; empty maps keep upstream's behaviour, in which `math_glyphs`
  merges the parent's fonts itself and a form without `/Resources` sees no
  XObjects (so a nested form it invokes is not read; upstream's behaviour,
  outside mdoc's use).
- Found in review: a page whose content is past the shared decompression
  budget now counts as painting (`PageAnalysis::paints_page`), so it goes
  to OCR instead of being taken for a blank page. The fork's blank-page
  test (`paints_page`) and upstream's budget (`page_bytes_exceeded`) met
  only in this merge.

## Verification on Windows 11 (x86_64), 2026-12-15

- `rustfmt --check` on the changed files, `cargo clippy -- -D warnings`
  (default and `--features ocr`), `cargo test` and `cargo test --features ocr`
  pass.
- `tests/snapshots/markdown_digests.txt` (the Markdown of every fixture
  through `process_pdf_mem`, `extract_pages_markdown_mem` and the OCR
  pipeline's native pass, release build): every existing fixture's digest
  is unchanged; upstream's `math_scripts.pdf` is added to the manifest.
