//! Text a page's annotations cover: words under an unapplied redaction, an
//! opaque filled square, or a highlight too dark to read the text through.
//! A reader sees the mark, not the words, so the words are left out of the
//! text and counted as hidden text (`hidden_paint::HiddenText`), like text
//! drawn in the colour of what lies under it.
//!
//! The rules are ported from PdfCraft's audit (`crates/audit/src/lib.rs` at
//! `e56494bf`, <https://github.com/storytold/pdfcraft>), MIT OR
//! Apache-2.0, Copyright (c) 2026 ArtCraft Team and the PdfCraft
//! contributors. A mark covers text when it is
//!
//! - a `/Redact` annotation, whatever its flags or optional content: its
//!   `/QuadPoints` boxes when it has any, else its `/Rect` (PdfCraft reads
//!   `/Rect` only; the specification makes the quads the marked area when
//!   present). Marked for redaction means the producer meant the words gone;
//!   whether the redaction was applied is not this crate's to guess.
//! - a `/Square` whose interior colour `/IC` is a colour, drawn (neither
//!   `Hidden` nor `NoView` in `/F`), opaque (`/CA` 1, the default), and not
//!   in optional content the default configuration turns off: its `/Rect`,
//!   less its `/RD` margins. Whatever its colour. PdfCraft hides only under
//!   a white square or one within the contrast below of the text; but an
//!   annotation is painted over the page with no blending, so a red square
//!   hides black text as well as a black one does, as an opaque fill drawn
//!   over text does in `hidden_paint`.
//! - a `/Highlight` whose colour `/C` is a colour, drawn and opaque as for a
//!   square, and within [`COVER_CONTRAST`] of every colour the text paints
//!   with: its `/QuadPoints` boxes, else its `/Rect`. Viewers multiply a
//!   highlight onto the page, so a yellow highlight leaves black text
//!   readable and only a dark one hides it (PdfCraft's rule, unchanged).
//!
//! The colour a run paints with is its fill colour, its stroke colour in
//! the stroke modes (`Tr` 1 and 5), and both in the fill-and-stroke modes (2
//! and 6), which a highlight hides only when it hides both; black when the
//! colour is not known.
//!
//! # Which words are covered
//!
//! The unit is a word: the non-whitespace characters of one text run
//! between whitespace (CJK text written without spaces is one word; a run
//! carrying a producer's ActualText is one word). Its box spans, across the
//! run, what its characters' glyphs paint, each glyph placed by its own
//! advance from the font's widths, the `Tf` size, `Tc`, `Tw` and `Tz` (the
//! advances the run's width sums; see `glyph_boxes`), and, up the run, from
//! a quarter of the run's height below the baseline to its height above it.
//! A run whose glyphs were not measured (its font carries no widths) or
//! whose text no longer reads as its glyphs gives every character the same
//! share of the run's width instead (half an em each when the font gives no
//! advance, the estimate the run's width already holds): in a proportional
//! run (`WWWWWWWW 1234 iiiiiiiiiiii`) that share would put the digits under
//! the `W`s, and a mark drawn tight over the digits would miss them
//! (lawkitt/mdoc#1863). A word is covered when one box of one covering mark holds at
//! least [`WORD_FRACTION`] of the word box's area (PdfCraft's rule): a mark
//! grazing a word leaves it, a box over one number in a long line takes the
//! number. Only runs within half a degree of upright are judged; text set at
//! another angle stays. A run that reads towards -x (a mirrored text matrix,
//! a negative `Tf` size or `Tz`) paints its first character at the right end
//! of its box, and its words are placed from there.
//!
//! A run narrower than [`MIN_EM_PER_CHAR`] of its height per character
//! cannot place its words: a `TJ` that moves the pen back over what it
//! painted, a font whose widths are zero. Its width is where the pen ended,
//! not what it painted. Such a run is judged whole, over a box reaching
//! [`UNMEASURED_REACH`] of its height per character to either side of it,
//! and is covered when any covering box touches that box.
//!
//! A word the rule keeps is then judged a character at a time: a character
//! goes when one mark's box holds [`WORD_FRACTION`] of its box, so a mark
//! over the end of a token (`Account:1234` under a mark on `1234`) takes
//! the characters it covers and the rest of the word stays
//! (lawkitt/mdoc#1850).
//!
//! A run that stands for other text (`/ActualText`) cannot say which glyph
//! each of its characters stands for, so it is not split: it is left out
//! whole, and counts as hidden, when one mark's box holds [`WORD_FRACTION`]
//! of any one of the glyphs its span paints (lawkitt/mdoc#1863);
//! `/ActualText (Account:1234)` under a mark on the digits loses all of
//! `Account:1234`. Leaving out too much is the safe side of a redaction. A
//! span whose glyphs were not measured is judged by the same shares of its
//! characters.
//!
//! A run whose words are all covered is left out whole. A run with covered
//! and uncovered words or characters is split at the boundaries between them into
//! consecutive pieces of one kind, the whitespace at each cut dropped, every
//! piece placed where its characters are; the covered pieces are
//! left out and count, with the rest of the page's hidden runs, in
//! stretches.
//!
//! A malformed `/Annots` (not an array, a broken reference, an entry that is
//! not a dictionary) keeps the text: what it would cover cannot be known,
//! and the page's other annotations still apply. It is logged once a page.
//!
//! Reading is bounded, and a bound never lets a covered word through. A mark
//! with more `/QuadPoints` boxes than are read covers its whole `/Rect`. A
//! page with more covering boxes than are held, or with a covering mark
//! among the `/Annots` entries past those read, is covered whole: all its
//! text is left out as hidden text, and a warning is logged.
//!
//! A form field's value is covered when one box of a mark that hides its
//! colour (black, as fields carry none) holds [`WORD_FRACTION`] of its
//! widget's `/Rect`. It is left out and counted as hidden text, as a field
//! in optional content the default configuration turns off is.
//!
//! # What a mark's own text is
//!
//! None of a covering mark's text is the page's: a redaction's
//! `/OverlayText` and the text an appearance stream (`/AP`) draws are never
//! extracted, covering or not. PdfCraft's content-stream cover collector
//! (`crates/audit/src/cover.rs`) is `hidden_paint`'s fill and image rule,
//! which this crate already had; nothing is ported from it.
//!
//! # Invisible text and OCR
//!
//! Render-mode-3 text (a scan's OCR layer, or invisible text alone) is left
//! out of the Markdown before any mark is read, whatever lies over it, and
//! counted in `invisible_text_by_page`, not as hidden text. When the caller
//! asks for `include_invisible` it is kept as other text is, and a mark
//! covering it leaves it out as hidden text: no text layer is read through
//! a redaction. A page whose text is only such a layer over a picture, or
//! nothing at all, goes to OCR. The native text PDFium recovers for a page
//! sent to OCR as garbled or vector text is not used on a page that left
//! hidden text out.
//!
//! On a page that did not, a render-mode-3 word under a redaction would come
//! back through that recovered text, or through OCR of the rendered page:
//! the OCR render leaves highlights and unapplied redactions out with the
//! comments. So the OCR pipeline judges what PDFium recovers and what OCR
//! reads by the same marks ([`PageCovers::covers_ocr_word_in`]): a word
//! covered by half its box leaves, and is counted as hidden text
//! (`vision::ocr_covers`). A highlight hides a recognised word when it is
//! within contrast 3 of the ink the render shows under the word, and a
//! recovered word when it is within contrast 3 of black, as the text
//! layer's colours are not read.

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::annotations::{name, number, quads, rect, MAX_ANNOTATION_QUADS};
use super::clip_boundaries::ClipRect;
use super::fonts::resolve_array;
use super::glyph_boxes::{char_boxes, GlyphBox, ItemGlyphs};
use super::hidden_paint::ShownRun;
use super::optional_content::{owner_off, OffLayers};
use crate::types::{ItemCoverage, ItemType, TextItem};

/// The share of a word box one covering box must hold for the word to be
/// covered (PdfCraft's `WORD_FRACTION`).
pub(crate) const WORD_FRACTION: f32 = 0.5;

/// A highlight hides text whose colour is within this WCAG contrast ratio
/// of its own (PdfCraft's `COVER_CONTRAST`; the WCAG minimum for large
/// text).
pub(crate) const COVER_CONTRAST: f32 = 3.0;

/// The most `/Annots` entries read on one page.
const MAX_ANNOTS_PER_PAGE: usize = 10_000;

/// The most covering boxes one page holds; past them the page is covered
/// whole.
const MAX_COVER_BOXES: usize = 4_096;

/// A run narrower than this share of its height per character has not
/// measured what it painted (see the module docs). Helvetica's narrowest
/// letters take 0.22 em.
pub(crate) const MIN_EM_PER_CHAR: f32 = 0.2;

/// How far, in its height per character, an unmeasured run's box reaches to
/// either side of it. Helvetica's widest letters take 0.94 em; most well
/// under this.
pub(crate) const UNMEASURED_REACH: f32 = 0.6;

/// A box that holds the whole page, whatever its boxes.
const EVERYWHERE: [f32; 4] = [-1.0e30, -1.0e30, 1.0e30, 1.0e30];

/// How far from upright, in degrees, a run may turn and still be judged.
const UPRIGHT_SLACK: f32 = 0.5;

/// How a mark hides what it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hides {
    /// Any text: a redaction, an opaque square.
    All,
    /// Text within [`COVER_CONTRAST`] of this colour: a highlight.
    LowContrast([u8; 3]),
}

/// One box of a covering mark, in the page's user space.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cover {
    area: [f32; 4],
    hides: Hides,
}

/// The covering marks of one page's annotations.
#[derive(Clone, Debug, Default)]
pub(crate) struct PageCovers {
    covers: Vec<Cover>,
}

impl PageCovers {
    /// Read the covering marks of the page `page_id` (`page_num`, for the
    /// log), with `layers` the optional content the document's default
    /// configuration turns off.
    pub(crate) fn read(
        doc: &Document,
        page_id: ObjectId,
        page_num: u32,
        layers: &OffLayers,
    ) -> PageCovers {
        let mut covers = PageCovers::default();
        let Some(annots) = doc
            .get_dictionary(page_id)
            .ok()
            .and_then(|page| page.get(b"Annots").ok())
        else {
            return covers;
        };
        let Some(annots) = resolve_array(doc, annots) else {
            log::warn!("page {page_num}: /Annots is not an array; no annotation covers read");
            return covers;
        };
        let mut malformed = 0usize;
        for entry in annots.iter().take(MAX_ANNOTS_PER_PAGE) {
            let Some(dict) = entry_dict(doc, entry) else {
                malformed += 1;
                continue;
            };
            covers.add(doc, dict, layers);
            if covers.covers.len() > MAX_COVER_BOXES {
                log::warn!(
                    "page {page_num}: more than {MAX_COVER_BOXES} annotation cover boxes; \
                     the page's text is left out as covered"
                );
                return PageCovers::whole_page();
            }
        }
        if malformed > 0 {
            log::warn!(
                "page {page_num}: {malformed} /Annots entr(y/ies) not an annotation dictionary; \
                 any text they cover is kept"
            );
        }
        let unread = annots.iter().skip(MAX_ANNOTS_PER_PAGE);
        if unread
            .filter_map(|entry| entry_dict(doc, entry))
            .any(|dict| covering_subtype(doc, dict))
        {
            log::warn!(
                "page {page_num}: a covering annotation past the first {MAX_ANNOTS_PER_PAGE} \
                 /Annots entries; the page's text is left out as covered"
            );
            return PageCovers::whole_page();
        }
        covers
    }

    /// Covers that hold the whole page.
    fn whole_page() -> PageCovers {
        PageCovers {
            covers: vec![Cover {
                area: EVERYWHERE,
                hides: Hides::All,
            }],
        }
    }

    /// Whether a mark covers the form field value `item` (see the module
    /// docs), its box the widget's `/Rect` in the page's user space.
    pub(crate) fn covers_field(&self, item: &TextItem) -> bool {
        let area = item.width * item.height;
        if !(area > 0.0 && area.is_finite()) || !item.x.is_finite() || !item.y.is_finite() {
            return false;
        }
        let field = [item.x, item.y, item.x + item.width, item.y + item.height];
        self.covers.iter().any(|cover| {
            hides_ink(cover.hides, item) && overlap(cover.area, field) >= WORD_FRACTION * area
        })
    }

    /// Adds as a mark the `/Rect` of each form widget among the page
    /// `page_id`'s annotations that a mark covers by at least
    /// [`WORD_FRACTION`] (a highlight when within [`COVER_CONTRAST`] of
    /// black, as the value's colour is not read here). Native extraction
    /// leaves out a covered field's whole value even where the mark misses
    /// its ink ([`Self::covers_field`]); OCR reads the value from the
    /// rendered widget, and is to leave out all it reads there too. The
    /// widgets are read from the page itself, whatever field holds their
    /// value.
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    pub(crate) fn cover_widgets(&mut self, doc: &Document, page_id: ObjectId) {
        let Some(annots) = doc
            .get_dictionary(page_id)
            .ok()
            .and_then(|page| page.get(b"Annots").ok())
            .and_then(|annots| resolve_array(doc, annots))
        else {
            return;
        };
        let covered: Vec<Cover> = annots
            .iter()
            .take(MAX_ANNOTS_PER_PAGE)
            .filter_map(|entry| entry_dict(doc, entry))
            .filter(|dict| name(doc, dict, b"Subtype") == Some(b"Widget".as_slice()))
            .filter_map(|dict| rect(doc, dict))
            .filter(|&widget| {
                let area = (widget[2] - widget[0]) * (widget[3] - widget[1]);
                area > 0.0
                    && self.covers.iter().any(|cover| {
                        let hides = match cover.hides {
                            Hides::All => true,
                            Hides::LowContrast(mark) => contrast(BLACK, mark) < COVER_CONTRAST,
                        };
                        hides && overlap(cover.area, widget) >= WORD_FRACTION * area
                    })
            })
            .map(|area| Cover {
                area,
                hides: Hides::All,
            })
            .collect();
        self.covers.extend(covered);
    }

    /// Whether a mark covers a word printed in black that the OCR pipeline
    /// recovered or read, `word` its box in the page's user space (see
    /// [`covers_ocr_word_in`](Self::covers_ocr_word_in)).
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    pub(crate) fn covers_ocr_word(&self, word: [f32; 4]) -> bool {
        self.covers_ocr_word_in(word, || BLACK)
    }

    /// Whether a mark covers a word OCR read from the rendered page, `word`
    /// its box in the page's user space: one box of a mark holds at least
    /// [`WORD_FRACTION`] of it, and a highlight's is within
    /// [`COVER_CONTRAST`] of the word's ink, which `ink` gives (read only
    /// when a highlight's box holds the word). A word with no area is
    /// covered when such a box holds its centre, as no share of it can be
    /// measured; one that is not finite cannot be placed, and is covered
    /// when the page has any mark.
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    pub(crate) fn covers_ocr_word_in(&self, word: [f32; 4], ink: impl FnOnce() -> [u8; 3]) -> bool {
        if !word.iter().all(|v| v.is_finite()) {
            return !self.covers.is_empty();
        }
        let [x0, y0, x1, y1] = word;
        let area = (x1 - x0) * (y1 - y0);
        let mut ink = Some(ink);
        let mut colour = None;
        self.covers.iter().any(|cover| {
            let holds = if area > 0.0 {
                overlap(cover.area, word) >= WORD_FRACTION * area
            } else {
                let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let [a0, b0, a1, b1] = cover.area;
                (a0..=a1).contains(&cx) && (b0..=b1).contains(&cy)
            };
            let Hides::LowContrast(mark) = cover.hides else {
                return holds;
            };
            holds && {
                let ink = *colour.get_or_insert_with(|| ink.take().map_or(BLACK, |ink| ink()));
                contrast(ink, mark) < COVER_CONTRAST
            }
        })
    }

    /// The boxes, in the page's user space, of the marks that may hide what
    /// lies under them: with `None`, a box that hides any text; with a
    /// highlight's colour, one that hides ink of low contrast with it
    /// ([`hides_ink_of`]). A box that is not finite cannot be placed and is
    /// left out: no word is ever found under it either
    /// ([`Self::covers_ocr_word_in`]).
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    pub(crate) fn hiding_marks(&self) -> impl Iterator<Item = ([f32; 4], Option<[u8; 3]>)> + '_ {
        self.covers
            .iter()
            .filter(|cover| cover.area.iter().all(|v| v.is_finite()))
            .map(|cover| match cover.hides {
                Hides::All => (cover.area, None),
                Hides::LowContrast(mark) => (cover.area, Some(mark)),
            })
    }

    /// Marks for tests elsewhere in the crate: each box hides any text
    /// (`None`), or text of low contrast with the given highlight colour.
    #[cfg(all(test, feature = "ocr", not(target_arch = "wasm32")))]
    pub(crate) fn for_test(marks: &[([f32; 4], Option<[u8; 3]>)]) -> PageCovers {
        PageCovers {
            covers: marks
                .iter()
                .map(|&(area, colour)| Cover {
                    area,
                    hides: colour.map_or(Hides::All, Hides::LowContrast),
                })
                .collect(),
        }
    }

    /// Whether the page has no covering mark.
    pub(crate) fn is_empty(&self) -> bool {
        self.covers.is_empty()
    }

    fn add(&mut self, doc: &Document, dict: &Dictionary, layers: &OffLayers) {
        let Some(subtype) = name(doc, dict, b"Subtype") else {
            return;
        };
        match subtype {
            b"Redact" => {
                let boxes = all_quads(doc, dict);
                if boxes.is_empty() {
                    self.push(rect(doc, dict), Hides::All);
                } else {
                    for area in boxes {
                        self.push(Some(area), Hides::All);
                    }
                }
            }
            b"Square" => {
                if !shown(doc, dict, layers) || colour(doc, dict, b"IC").is_none() {
                    return;
                }
                self.push(
                    rect(doc, dict).and_then(|r| inset(doc, dict, r)),
                    Hides::All,
                );
            }
            b"Highlight" => {
                if !shown(doc, dict, layers) {
                    return;
                }
                let Some(colour) = colour(doc, dict, b"C") else {
                    return;
                };
                let boxes = all_quads(doc, dict);
                if boxes.is_empty() {
                    self.push(rect(doc, dict), Hides::LowContrast(colour));
                } else {
                    for area in boxes {
                        self.push(Some(area), Hides::LowContrast(colour));
                    }
                }
            }
            _ => {}
        }
    }

    fn push(&mut self, area: Option<[f32; 4]>, hides: Hides) {
        if let Some(area) = area.filter(|a| a[0] < a[2] && a[1] < a[3]) {
            self.covers.push(Cover { area, hides });
        }
    }

    /// Per word of `item` (see the module docs), whether a mark covers it;
    /// `None` when the run is not judged. `places` says where its
    /// characters lie; `glyphs` are the boxes of the glyphs its span paints,
    /// when measured.
    fn covered_words(
        &self,
        item: &TextItem,
        one_word: bool,
        places: Places<'_>,
        glyphs: Option<&[GlyphBox]>,
    ) -> Option<Vec<Word>> {
        if !matches!(item.item_type, ItemType::Text)
            || item.text.trim().is_empty()
            || item.height <= 0.0
            || ![item.x, item.y, item.width, item.height]
                .iter()
                .all(|v| v.is_finite())
        {
            return None;
        }
        let turn = item.rotation.rem_euclid(360.0);
        if turn > UPRIGHT_SLACK && turn < 360.0 - UPRIGHT_SLACK {
            return None;
        }
        let chars: Vec<char> = item.text.chars().collect();
        if one_word {
            if let Some(glyphs) = glyphs.filter(|glyphs| !glyphs.is_empty()) {
                // Replacement text says nothing of which glyph each
                // character stands for: a mark over one of the span's
                // glyphs, where it lies and in its own paint, takes it all.
                let covered = glyphs.iter().any(|glyph| {
                    self.covers.iter().any(|cover| {
                        hides_glyph(cover.hides, glyph, item)
                            && holds(
                                cover.area,
                                [glyph.left, glyph.bottom, glyph.right, glyph.top],
                            )
                    })
                });
                return Some(vec![Word {
                    start: 0,
                    end: chars.len(),
                    covered,
                }]);
            }
        }
        let bottom = item.y - 0.25 * item.height;
        let top = item.y + item.height;
        let painted = chars.iter().filter(|c| !c.is_whitespace()).count() as f32;
        // A run too narrow for its characters was not measured; one whose
        // glyphs were is judged by them, however far its pen moved back.
        let measured = matches!(places, Places::Glyphs(_));
        if !measured && item.width < MIN_EM_PER_CHAR * item.height * painted {
            let reach = UNMEASURED_REACH * item.height * chars.len() as f32;
            let reach_box = [
                item.x - reach,
                bottom,
                item.x + item.width.max(0.0) + reach,
                top,
            ];
            let covered = self
                .covers
                .iter()
                .any(|cover| overlap(cover.area, reach_box) > 0.0 && hides_ink(cover.hides, item));
            return covered.then(|| {
                vec![Word {
                    start: 0,
                    end: chars.len(),
                    covered: true,
                }]
            });
        }
        // The run's box reaches every glyph it was measured to paint.
        let (left, right) = glyphs
            .into_iter()
            .flatten()
            .fold((item.x, item.x + item.width), |(left, right), glyph| {
                (left.min(glyph.left), right.max(glyph.right))
            });
        let run_box = [left, bottom, right, top];
        let hiding: Vec<[f32; 4]> = self
            .covers
            .iter()
            .filter(|cover| overlap(cover.area, run_box) > 0.0 && hides_ink(cover.hides, item))
            .map(|cover| cover.area)
            .collect();
        if hiding.is_empty() {
            return None;
        }
        // Whether one mark holds the stretch `left..right` of the run.
        let covers_stretch = |left: f32, right: f32| {
            hiding
                .iter()
                .any(|cover| holds(*cover, [left, bottom, right, top]))
        };
        if one_word {
            // Unmeasured: each character takes its share of the run.
            let covered = (0..chars.len())
                .filter(|&i| !chars[i].is_whitespace())
                .any(|i| {
                    let (left, right) = span(item, chars.len(), i, i + 1, places);
                    covers_stretch(left, right)
                });
            return Some(vec![Word {
                start: 0,
                end: chars.len(),
                covered,
            }]);
        }
        let mut words = Vec::new();
        {
            let mut start = None;
            for (i, c) in chars.iter().enumerate() {
                match (c.is_whitespace(), start) {
                    (false, None) => start = Some(i),
                    (true, Some(s)) => {
                        words.push(Word {
                            start: s,
                            end: i,
                            covered: false,
                        });
                        start = None;
                    }
                    _ => {}
                }
            }
            if let Some(s) = start {
                words.push(Word {
                    start: s,
                    end: chars.len(),
                    covered: false,
                });
            }
        }
        let covers_box = |start: usize, end: usize| {
            let (left, right) = span(item, chars.len(), start, end, places);
            covers_stretch(left, right)
        };
        let mut pieces = Vec::with_capacity(words.len());
        for mut word in words {
            word.covered = covers_box(word.start, word.end);
            if word.covered {
                pieces.push(word);
                continue;
            }
            // A word the rule keeps loses the characters a mark covers by
            // half: `Account:1234` under a mark on `1234` keeps `Account:`.
            let mut start = word.start;
            for i in word.start..word.end {
                let covered = covers_box(i, i + 1);
                if i + 1 == word.end || covers_box(i + 1, i + 2) != covered {
                    pieces.push(Word {
                        start,
                        end: i + 1,
                        covered,
                    });
                    start = i + 1;
                }
            }
        }
        Some(pieces)
    }
}

/// Whether `cover` holds half of `stretch` (`[left, bottom, right, top]`);
/// a stretch that paints no width, when it holds its place across half its
/// height.
fn holds(cover: [f32; 4], stretch: [f32; 4]) -> bool {
    let [left, bottom, right, top] = stretch;
    if right > left {
        overlap(cover, stretch) >= WORD_FRACTION * (right - left) * (top - bottom)
    } else {
        cover[0] <= left
            && left <= cover[2]
            && cover[3].min(top) - cover[1].max(bottom) >= WORD_FRACTION * (top - bottom)
    }
}

/// Where the characters of a run lie across the page.
#[derive(Clone, Copy, Debug)]
enum Places<'a> {
    /// Each takes the same share of the run's width: from the left end, or
    /// from the right end when the run reads towards -x.
    Even { reads_back: bool },
    /// Each lies where its glyph does, one box per character (see
    /// `glyph_boxes`).
    Glyphs(&'a [[f32; 2]]),
}

/// Where characters `start..end` of the `len` of `item` lie across the page.
fn span(item: &TextItem, len: usize, start: usize, end: usize, places: Places<'_>) -> (f32, f32) {
    match places {
        Places::Glyphs(boxes) => boxes[start..end]
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(left, right), b| {
                (left.min(b[0]), right.max(b[1]))
            }),
        Places::Even { reads_back } => {
            let share = item.width / len as f32;
            if reads_back {
                (
                    item.x + (len - end) as f32 * share,
                    item.x + (len - start) as f32 * share,
                )
            } else {
                (item.x + start as f32 * share, item.x + end as f32 * share)
            }
        }
    }
}

/// The dictionary an `/Annots` entry names, if it names one.
fn entry_dict<'a>(doc: &'a Document, entry: &'a Object) -> Option<&'a Dictionary> {
    match entry {
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        Object::Dictionary(dict) => Some(dict),
        _ => None,
    }
}

/// Whether the annotation is of a kind that may cover text.
fn covering_subtype(doc: &Document, dict: &Dictionary) -> bool {
    matches!(
        name(doc, dict, b"Subtype"),
        Some(b"Redact" | b"Square" | b"Highlight")
    )
}

/// A mark's `/QuadPoints` boxes; its `/Rect` alone when it has more boxes
/// than are read, so that none of them goes unread.
fn all_quads(doc: &Document, dict: &Dictionary) -> Vec<[f32; 4]> {
    let count = dict
        .get(b"QuadPoints")
        .ok()
        .and_then(|object| resolve_array(doc, object))
        .map_or(0, |array| array.len() / 8);
    if count > MAX_ANNOTATION_QUADS {
        return rect(doc, dict).into_iter().collect();
    }
    quads(doc, dict)
}

/// A word of a run: characters `start..end`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Word {
    start: usize,
    end: usize,
    covered: bool,
}

/// Whether a highlight of colour `mark` hides `ink`: they are within
/// [`COVER_CONTRAST`] of each other.
#[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
pub(crate) fn hides_ink_of(mark: [u8; 3], ink: [u8; 3]) -> bool {
    contrast(ink, mark) < COVER_CONTRAST
}

/// Whether the annotation is drawn: neither `Hidden` (2) nor `NoView` (32)
/// in `/F`, opaque (`/CA` 1, the default), and not in optional content the
/// default configuration turns off.
fn shown(doc: &Document, dict: &Dictionary, layers: &OffLayers) -> bool {
    let flags = dict
        .get(b"F")
        .ok()
        .and_then(|f| number(doc, f))
        .map_or(0, |f| f as i64);
    let opacity = match dict.get(b"CA") {
        Ok(ca) => number(doc, ca),
        Err(_) => Some(1.0),
    };
    flags & (2 | 32) == 0 && opacity.is_some_and(|ca| ca >= 1.0) && !owner_off(doc, layers, dict)
}

/// The colour `key` holds as 8-bit sRGB: `[gray]`, `[r g b]` or
/// `[c m y k]` (converted as the specification converts CMYK to RGB);
/// `None` for an empty array (transparent), another length, or a value
/// that is not a number.
fn colour(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<[u8; 3]> {
    let array = resolve_array(doc, dict.get(key).ok()?)?;
    let values: Vec<f32> = array
        .iter()
        .map(|v| number(doc, v).map(|v| v.clamp(0.0, 1.0)))
        .collect::<Option<_>>()?;
    let rgb = match values[..] {
        [g] => [g, g, g],
        [r, g, b] => [r, g, b],
        [c, m, y, k] => [
            1.0 - (c + k).min(1.0),
            1.0 - (m + k).min(1.0),
            1.0 - (y + k).min(1.0),
        ],
        _ => return None,
    };
    Some(rgb.map(|v| (v * 255.0).round() as u8))
}

/// A square's `/Rect` less its `/RD` margins, when they are four
/// non-negative numbers that leave an area; the `/Rect` otherwise. The
/// margins are the left, top, right and bottom differences, in that order
/// (ISO 32000-1, Table 180).
fn inset(doc: &Document, dict: &Dictionary, r: [f32; 4]) -> Option<[f32; 4]> {
    let margins = dict
        .get(b"RD")
        .ok()
        .and_then(|rd| resolve_array(doc, rd))
        .and_then(|rd| {
            rd.iter()
                .map(|v| number(doc, v))
                .collect::<Option<Vec<f32>>>()
        });
    match margins.as_deref() {
        Some(&[l, t, rt, b]) if [l, t, rt, b].iter().all(|m| *m >= 0.0) => {
            let inner = [r[0] + l, r[1] + b, r[2] - rt, r[3] - t];
            Some(if inner[0] < inner[2] && inner[1] < inner[3] {
                inner
            } else {
                r
            })
        }
        _ => Some(r),
    }
}

/// The ink a run paints with when its colour is not known.
const BLACK: [u8; 3] = [0, 0, 0];

/// The area two boxes share.
fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = a[2].min(b[2]) - a[0].max(b[0]);
    let h = a[3].min(b[3]) - a[1].max(b[1]);
    if w > 0.0 && h > 0.0 {
        w * h
    } else {
        0.0
    }
}

/// Whether a mark hiding as `hides` hides the colours `item` paints with.
fn hides_ink(hides: Hides, item: &TextItem) -> bool {
    hides_paint(hides, item.fill_color, item.stroke_color, item.render_mode)
}

/// [`hides_ink`] for one glyph of an ActualText span, in its own paint when
/// recorded (a red label and black digits under one black highlight).
fn hides_glyph(hides: Hides, glyph: &GlyphBox, item: &TextItem) -> bool {
    match glyph.paint {
        Some(paint) => hides_paint(
            hides,
            paint.fill_color,
            paint.stroke_color,
            Some(paint.render_mode),
        ),
        None => hides_ink(hides, item),
    }
}

fn hides_paint(
    hides: Hides,
    fill: Option<[u8; 3]>,
    stroke: Option<[u8; 3]>,
    render_mode: Option<u8>,
) -> bool {
    let Hides::LowContrast(mark) = hides else {
        return true;
    };
    let fill = fill.unwrap_or(BLACK);
    let stroke = stroke.unwrap_or(BLACK);
    let low = |ink: [u8; 3]| contrast(ink, mark) < COVER_CONTRAST;
    match render_mode {
        Some(1 | 5) => low(stroke),
        Some(2 | 6) => low(fill) && low(stroke),
        _ => low(fill),
    }
}

/// WCAG relative luminance of an sRGB colour.
fn luminance(rgb: [u8; 3]) -> f32 {
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

/// WCAG contrast ratio of two colours, 1 to 21.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Split the runs of `items` that `covers` covers in part into pieces
/// covered whole or not at all (see the module docs), keeping the vectors
/// parallel to the items aligned: a piece takes its run's clip, ActualText
/// flag and shown run, and the first uncovered piece its coverage, so the
/// font diagnostics of the text that stays are kept. `glyphs` holds, by
/// item index, the boxes of the glyphs of the runs measured. Returns, per
/// item after the split, whether it is covered.
pub(super) fn split_covered_words(
    covers: &PageCovers,
    items: &mut Vec<TextItem>,
    clips: &mut Vec<Option<ClipRect>>,
    replaced_text: &mut Vec<bool>,
    coverage: &mut ItemCoverage,
    runs: &mut Vec<ShownRun>,
    glyphs: &ItemGlyphs,
) -> Vec<bool> {
    let n = items.len();
    if covers.is_empty() {
        return vec![false; n];
    }
    debug_assert!(clips.len() == n && replaced_text.len() == n && runs.len() == n);
    // Where each run's characters lie, when its glyphs were measured and
    // its text is still theirs.
    let places: Vec<Option<Vec<[f32; 2]>>> = items
        .iter()
        .enumerate()
        .zip(replaced_text.iter())
        .map(|((index, item), &replaced)| {
            glyphs
                .get(&index)
                .filter(|_| !replaced)
                .and_then(|glyphs| char_boxes(&item.text, glyphs))
        })
        .collect();
    let place = |index: usize, run: &ShownRun| match &places[index] {
        Some(boxes) => Places::Glyphs(boxes),
        None => Places::Even {
            reads_back: run.reads_back(),
        },
    };
    let verdicts: Vec<Option<Vec<Word>>> = items
        .iter()
        .enumerate()
        .zip(replaced_text.iter())
        .zip(runs.iter())
        .map(|(((index, item), &one_word), run)| {
            covers.covered_words(
                item,
                one_word,
                place(index, run),
                glyphs.get(&index).map(Vec::as_slice),
            )
        })
        .collect();
    if verdicts
        .iter()
        .all(|words| words.as_ref().is_none_or(|w| w.iter().all(|w| !w.covered)))
    {
        return vec![false; n];
    }

    let mut covered = Vec::with_capacity(n);
    let mut new_items = Vec::with_capacity(n);
    let mut new_clips = Vec::with_capacity(n);
    let mut new_replaced = Vec::with_capacity(n);
    let mut new_coverage = Vec::with_capacity(n);
    let mut new_runs = Vec::with_capacity(n);
    let old_coverage = std::mem::take(coverage);
    let mut old_coverage = old_coverage.into_iter();
    for (index, ((((item, clip), replaced), run), words)) in std::mem::take(items)
        .into_iter()
        .zip(clips.drain(..))
        .zip(replaced_text.drain(..))
        .zip(runs.drain(..))
        .zip(verdicts)
        .enumerate()
    {
        let item_coverage = old_coverage.next().unwrap_or_default();
        let words = words.unwrap_or_default();
        let any = words.iter().any(|w| w.covered);
        let all = !words.is_empty() && words.iter().all(|w| w.covered);
        if !any || all {
            covered.push(all);
            new_items.push(item);
            new_clips.push(clip);
            new_replaced.push(replaced);
            new_coverage.push(item_coverage);
            new_runs.push(run);
            continue;
        }
        let chars: Vec<char> = item.text.chars().collect();
        let mut item_coverage = Some(item_coverage);
        let mut i = 0;
        while i < words.len() {
            let mut j = i;
            while j + 1 < words.len() && words[j + 1].covered == words[i].covered {
                j += 1;
            }
            let (start, end) = (words[i].start, words[j].end);
            let (left, right) = span(&item, chars.len(), start, end, place(index, &run));
            let mut piece = item.clone();
            piece.text = chars[start..end].iter().collect();
            piece.x = left;
            piece.width = right - left;
            covered.push(words[i].covered);
            new_items.push(piece);
            new_clips.push(clip);
            new_replaced.push(replaced);
            new_coverage.push(if words[i].covered {
                Vec::new()
            } else {
                item_coverage.take().unwrap_or_default()
            });
            new_runs.push(run);
            i = j + 1;
        }
    }
    *items = new_items;
    *clips = new_clips;
    *replaced_text = new_replaced;
    *coverage = new_coverage;
    *runs = new_runs;
    covered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extractor::text_paint::RunPaint;
    use lopdf::dictionary;

    fn run(text: &str, x: f32, width: f32) -> TextItem {
        TextItem {
            text: text.to_string(),
            x,
            y: 700.0,
            width,
            height: 10.0,
            font: "Helvetica".into(),
            font_tag: "F1".into(),
            legacy_symbol_rewrite: false,
            font_size: 10.0,
            page: 1,
            is_bold: false,
            is_italic: false,
            font_weight: None,
            bold_source: None,
            fixed_pitch: None,
            fill_color: None,
            stroke_color: None,
            render_mode: Some(0),
            is_underline: false,
            is_strikeout: false,
            layout_strikeout: false,
            rotation: 0.0,
            advance_known: true,
            item_type: ItemType::Text,
            mcid: None,
            baseline_shift: 0.0,
        }
    }

    fn covers(areas: &[([f32; 4], Hides)]) -> PageCovers {
        PageCovers {
            covers: areas
                .iter()
                .map(|&(area, hides)| Cover { area, hides })
                .collect(),
        }
    }

    #[test]
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    fn an_ocr_word_is_covered_by_half_its_area_under_a_mark_that_hides_black() {
        let word = [100.0, 100.0, 140.0, 110.0];
        let redact = |area| covers(&[(area, Hides::All)]);
        assert!(redact([100.0, 100.0, 120.0, 110.0]).covers_ocr_word(word));
        assert!(!redact([100.0, 100.0, 119.0, 110.0]).covers_ocr_word(word));
        assert!(!redact([200.0, 100.0, 240.0, 110.0]).covers_ocr_word(word));
        let highlight = |rgb| covers(&[([90.0, 95.0, 150.0, 115.0], Hides::LowContrast(rgb))]);
        assert!(highlight([0, 0, 0]).covers_ocr_word(word));
        assert!(highlight([0, 0, 128]).covers_ocr_word(word));
        assert!(!highlight([255, 255, 0]).covers_ocr_word(word));
        assert!(!PageCovers::default().covers_ocr_word(word));
        assert!(PageCovers::whole_page().covers_ocr_word(word));
    }

    #[test]
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    fn an_ocr_word_without_area_is_judged_by_its_centre() {
        let mark = covers(&[([100.0, 100.0, 120.0, 110.0], Hides::All)]);
        assert!(mark.covers_ocr_word([110.0, 105.0, 110.0, 105.0]));
        assert!(!mark.covers_ocr_word([130.0, 105.0, 130.0, 105.0]));
        assert!(mark.covers_ocr_word([f32::NAN, 0.0, 1.0, 1.0]));
        assert!(!PageCovers::default().covers_ocr_word([f32::NAN, 0.0, 1.0, 1.0]));
    }

    /// The visibility fixture's first field, its widget at [72, 716, 232,
    /// 734], with its redaction cut to the widget's right 57.5%: native
    /// extraction leaves the whole value out though the mark misses the
    /// value's ink at the left, so OCR's reading of it leaves too.
    #[test]
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    fn ocr_words_in_a_covered_field_s_widget_are_covered() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/visibility/cover_form_field.pdf"
        );
        let mut doc = Document::load(path).unwrap();
        let page = *doc.get_pages().get(&1).unwrap();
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
        doc.get_object_mut(redact)
            .and_then(Object::as_dict_mut)
            .unwrap()
            .set("Rect", nums(&[140.0, 715.0, 233.0, 735.0]));
        let ink = [74.0, 718.0, 135.0, 730.0];
        let covers = crate::extractor::annotation_covers_by_page(&doc, [(1, page)]);
        assert!(covers[&1].covers_ocr_word(ink));
        // The second field's value, under no mark, is not.
        assert!(!covers[&1].covers_ocr_word([74.0, 688.0, 135.0, 700.0]));
    }

    /// A widget whose value its parent field holds is covered as well, and
    /// a widget of another page does not widen this page's marks.
    #[test]
    #[cfg(all(feature = "ocr", not(target_arch = "wasm32")))]
    fn a_covered_kid_widget_is_covered_whatever_holds_its_value() {
        let mut doc = Document::with_version("1.7");
        let (parent, first, second) = (
            doc.new_object_id(),
            doc.new_object_id(),
            doc.new_object_id(),
        );
        let widget = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "Parent" => parent,
            "Rect" => nums(&[100.0, 700.0, 300.0, 720.0]),
        });
        doc.objects.insert(
            parent,
            Object::Dictionary(dictionary! {
                "FT" => "Tx", "T" => Object::string_literal("account"),
                "V" => Object::string_literal("1234"), "Kids" => vec![widget.into()],
            }),
        );
        // A field of page 2, in the same place as the redaction of page 1.
        let other = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "P" => second,
            "T" => Object::string_literal("other"), "V" => Object::string_literal("5678"),
            "Rect" => nums(&[100.0, 600.0, 300.0, 620.0]),
        });
        let redact = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Redact",
            "Rect" => nums(&[180.0, 595.0, 300.0, 725.0]),
        });
        let pages = doc.new_object_id();
        for (id, annots) in [
            (first, vec![widget.into(), redact.into()]),
            (second, vec![other.into()]),
        ] {
            doc.objects.insert(
                id,
                Object::Dictionary(dictionary! {
                    "Type" => "Page", "Parent" => pages, "Annots" => annots,
                    "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                }),
            );
        }
        doc.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![first.into(), second.into()], "Count" => 2,
            }),
        );
        let form = doc.add_object(dictionary! { "Fields" => vec![parent.into(), other.into()] });
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages, "AcroForm" => form,
        });
        doc.trailer.set("Root", catalog);
        let covers = crate::extractor::annotation_covers_by_page(&doc, [(1, first)]);
        // The value's ink at the widget's left, outside the redaction.
        assert!(covers[&1].covers_ocr_word([105.0, 705.0, 140.0, 715.0]));
        // Where page 2's widget lies, the redaction alone decides.
        assert!(!covers[&1].covers_ocr_word([105.0, 605.0, 140.0, 615.0]));
    }

    fn split(covers: &PageCovers, items: Vec<TextItem>) -> (Vec<TextItem>, Vec<bool>) {
        split_reading(covers, items, false)
    }

    fn split_reading(
        covers: &PageCovers,
        items: Vec<TextItem>,
        reads_back: bool,
    ) -> (Vec<TextItem>, Vec<bool>) {
        let n = items.len();
        let mut items = items;
        let mut clips = vec![None; n];
        let mut replaced = vec![false; n];
        let mut coverage: ItemCoverage = vec![Vec::new(); n];
        let mut runs = vec![ShownRun::default().reading_back(reads_back); n];
        let covered = split_covered_words(
            covers,
            &mut items,
            &mut clips,
            &mut replaced,
            &mut coverage,
            &mut runs,
            &ItemGlyphs::new(),
        );
        assert_eq!(items.len(), covered.len());
        assert_eq!(clips.len(), covered.len());
        assert_eq!(coverage.len(), covered.len());
        assert_eq!(runs.len(), covered.len());
        (items, covered)
    }

    /// "alpha beta gamma": 16 characters, 5 points each.
    fn line() -> TextItem {
        run("alpha beta gamma", 100.0, 80.0)
    }

    #[test]
    fn a_box_over_one_word_takes_that_word() {
        // "beta" spans x 130..150.
        let page = covers(&[([128.0, 690.0, 152.0, 715.0], Hides::All)]);
        let (items, covered) = split(&page, vec![line()]);
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["alpha", "beta", "gamma"]);
        assert_eq!(covered, [false, true, false]);
        assert_eq!(items[1].x, 130.0);
        assert_eq!(items[1].width, 20.0);
        assert_eq!(items[2].x, 155.0);
    }

    #[test]
    fn a_box_over_part_of_a_word_takes_the_characters_it_covers() {
        // Over 40% of "beta" (x 130..138): all of "be", none of "ta".
        let page = covers(&[([130.0, 690.0, 138.0, 715.0], Hides::All)]);
        let (items, covered) = split(&page, vec![line()]);
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["alpha", "be", "ta gamma"]);
        assert_eq!(covered, [false, true, false]);
        assert_eq!(items[1].x, 130.0);
        assert_eq!(items[1].width, 10.0);
        assert_eq!(items[2].x, 140.0);
    }

    #[test]
    fn a_grazing_box_leaves_the_word() {
        // A sliver over 38% of the "b" of "beta" (x 130..135), under half of it.
        let page = covers(&[([129.0, 690.0, 131.9, 715.0], Hides::All)]);
        let (items, covered) = split(&page, vec![line()]);
        assert_eq!(items.len(), 1);
        assert_eq!(covered, [false]);
    }

    #[test]
    fn a_box_over_most_of_a_word_takes_it() {
        // Over 60% of "beta" (x 138..150) and none of "gamma".
        let page = covers(&[([138.0, 690.0, 154.0, 715.0], Hides::All)]);
        let (_, covered) = split(&page, vec![line()]);
        assert_eq!(covered, [false, true, false]);
    }

    #[test]
    fn a_box_over_every_word_takes_the_run_whole() {
        let page = covers(&[([90.0, 690.0, 190.0, 715.0], Hides::All)]);
        let (items, covered) = split(&page, vec![line()]);
        assert_eq!(items[0].text, "alpha beta gamma");
        assert_eq!(covered, [true]);
    }

    #[test]
    fn consecutive_covered_words_stay_one_piece() {
        let page = covers(&[([100.0, 690.0, 151.0, 715.0], Hides::All)]);
        let (items, covered) = split(&page, vec![line()]);
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["alpha beta", "gamma"]);
        assert_eq!(covered, [true, false]);
    }

    #[test]
    fn a_box_below_the_line_covers_nothing() {
        let page = covers(&[([90.0, 600.0, 190.0, 690.0], Hides::All)]);
        let (_, covered) = split(&page, vec![line()]);
        assert_eq!(covered, [false]);
    }

    #[test]
    fn a_turned_run_is_not_judged() {
        let mut turned = line();
        turned.rotation = 90.0;
        let page = covers(&[([0.0, 0.0, 1000.0, 1000.0], Hides::All)]);
        let (_, covered) = split(&page, vec![turned]);
        assert_eq!(covered, [false]);
    }

    #[test]
    fn an_actual_text_run_goes_whole_under_a_mark_on_any_of_its_glyphs() {
        let even = Places::Even { reads_back: false };
        // Over "beta" of the 16 even shares: the replacement goes whole.
        let page = covers(&[([128.0, 690.0, 152.0, 715.0], Hides::All)]);
        let words = page.covered_words(&line(), true, even, None).unwrap();
        assert_eq!(words.len(), 1);
        assert!(words[0].covered);
        // Over under half of one share: it stays.
        let edge = covers(&[([128.0, 690.0, 132.0, 715.0], Hides::All)]);
        let words = edge.covered_words(&line(), true, even, None).unwrap();
        assert!(!words[0].covered);
        // `/ActualText (Account:1234)` over glyphs drawn apart: a mark on
        // the last glyph alone takes the whole replacement.
        let replaced = run("Account:1234", 100.0, 120.0);
        let glyphs: Vec<GlyphBox> = (0..4)
            .map(|i| glyph_at("", 100.0 + 30.0 * i as f32, 110.0 + 30.0 * i as f32))
            .collect();
        let last = covers(&[([189.0, 690.0, 211.0, 715.0], Hides::All)]);
        let words = last
            .covered_words(&replaced, true, even, Some(&glyphs))
            .unwrap();
        assert!(words[0].covered);
        // A mark between the glyphs covers none of them.
        let between = covers(&[([111.0, 690.0, 129.0, 715.0], Hides::All)]);
        let words = between
            .covered_words(&replaced, true, even, Some(&glyphs))
            .unwrap();
        assert!(!words[0].covered);
    }

    /// A glyph of the test line at 700, 10 points high, in the run's paint.
    fn glyph_at(text: &str, left: f32, right: f32) -> GlyphBox {
        GlyphBox {
            text: text.into(),
            left,
            right,
            bottom: 697.5,
            top: 710.0,
            paint: None,
        }
    }

    #[test]
    fn an_actual_text_glyph_is_judged_on_its_own_line_and_in_its_own_paint() {
        let even = Places::Even { reads_back: false };
        let black = RunPaint {
            fill_color: Some([0, 0, 0]),
            stroke_color: None,
            render_mode: 0,
        };
        // `Account:` in red on the first line, `1234` in black on the next
        // one down: the item has the first show's place and paint.
        let mut replaced = run("Account:1234", 100.0, 40.0);
        replaced.fill_color = Some([220, 0, 0]);
        let mut glyphs = vec![glyph_at("", 100.0, 140.0)];
        glyphs.push(GlyphBox {
            text: String::new(),
            left: 100.0,
            right: 122.0,
            bottom: 667.5,
            top: 680.0,
            paint: Some(black),
        });
        // A black highlight tight over the digits' line takes it all.
        let digits = covers(&[([99.0, 667.0, 123.0, 681.0], Hides::LowContrast([0, 0, 0]))]);
        let words = digits
            .covered_words(&replaced, true, even, Some(&glyphs))
            .expect("judged");
        assert!(words[0].covered);
        // The same highlight over the red label hides nothing.
        let label = covers(&[([99.0, 697.0, 141.0, 711.0], Hides::LowContrast([0, 0, 0]))]);
        assert!(label
            .covered_words(&replaced, true, even, Some(&glyphs))
            .is_none_or(|words| !words[0].covered));
    }

    #[test]
    fn a_run_whose_pen_moved_back_is_judged_by_its_glyphs() {
        // `[(WWWWWWWW1234) 9776] TJ`: the run's advance comes out near zero,
        // but its glyphs were measured where they paint.
        let mut glyphs = Vec::new();
        let mut pen = 100.0;
        for c in "WWWWWWWW1234".chars() {
            let width = if c == 'W' { 9.44 } else { 5.56 };
            glyphs.push(glyph_at(&c.to_string(), pen, pen + width));
            pen += width;
        }
        let item = run("WWWWWWWW1234", 100.0, 0.24);
        let digits = covers(&[([175.0, 698.0, 198.0, 708.0], Hides::All)]);
        assert_eq!(
            split_measured(&digits, item, glyphs),
            [("WWWWWWWW".to_string(), false), ("1234".to_string(), true)]
        );
    }

    /// The pieces `covers` splits `item` into, with its glyphs measured.
    fn split_measured(
        covers: &PageCovers,
        item: TextItem,
        glyphs: Vec<GlyphBox>,
    ) -> Vec<(String, bool)> {
        let mut items = vec![item];
        let mut clips = vec![None];
        let mut replaced = vec![false];
        let mut coverage: ItemCoverage = vec![Vec::new()];
        let mut runs = vec![ShownRun::default()];
        let covered = split_covered_words(
            covers,
            &mut items,
            &mut clips,
            &mut replaced,
            &mut coverage,
            &mut runs,
            &ItemGlyphs::from([(0, glyphs)]),
        );
        items
            .into_iter()
            .map(|item| item.text)
            .zip(covered)
            .collect()
    }

    /// `WWWWWWWW 1234 iiiiiiiiiiii` in Helvetica at 10 points, from 100:
    /// its glyph boxes and the item it makes.
    fn proportional_run() -> (TextItem, Vec<GlyphBox>) {
        let mut glyphs = Vec::new();
        let mut pen = 100.0;
        for c in "WWWWWWWW 1234 iiiiiiiiiiii".chars() {
            let width = match c {
                'W' => 9.44,
                'i' => 2.22,
                ' ' => 2.78,
                _ => 5.56,
            };
            glyphs.push(glyph_at(&c.to_string(), pen, pen + width));
            pen += width;
        }
        (
            run("WWWWWWWW 1234 iiiiiiiiiiii", 100.0, pen - 100.0),
            glyphs,
        )
    }

    #[test]
    fn a_mark_tight_over_the_digits_of_a_proportional_run_takes_them() {
        let (item, glyphs) = proportional_run();
        // The digits lie at 178.30..200.54; their even shares at
        // 135.46..150.11, under the W's.
        let digits = covers(&[([178.0, 698.0, 200.8, 708.0], Hides::All)]);
        let mut items = vec![item.clone()];
        let mut clips = vec![None];
        let mut replaced = vec![false];
        let mut coverage: ItemCoverage = vec![Vec::new()];
        let mut runs = vec![ShownRun::default()];
        let covered = split_covered_words(
            &digits,
            &mut items,
            &mut clips,
            &mut replaced,
            &mut coverage,
            &mut runs,
            &ItemGlyphs::from([(0, glyphs)]),
        );
        let texts: Vec<(&str, bool)> = items
            .iter()
            .map(|item| item.text.as_str())
            .zip(covered.iter().copied())
            .collect();
        assert_eq!(
            texts,
            [("WWWWWWWW", false), ("1234", true), ("iiiiiiiiiiii", false)]
        );
        // The covered piece lies where the digits do.
        assert!((items[1].x - 178.3).abs() < 0.01 && (items[1].width - 22.24).abs() < 0.01);
        // Without the glyphs the same mark misses the digits.
        let (items, covered) = split(&digits, vec![item]);
        assert!(items
            .iter()
            .zip(covered)
            .any(|(item, covered)| item.text.contains("1234") && !covered));
    }

    #[test]
    fn a_highlight_hides_only_text_of_low_contrast() {
        let yellow = covers(&[(
            [90.0, 690.0, 190.0, 715.0],
            Hides::LowContrast([255, 255, 0]),
        )]);
        let black = covers(&[([90.0, 690.0, 190.0, 715.0], Hides::LowContrast([0, 0, 0]))]);
        assert_eq!(split(&yellow, vec![line()]).1, [false]);
        assert_eq!(split(&black, vec![line()]).1, [true]);
        // Fill and stroke: hidden only when both are.
        let mut outlined = line();
        outlined.render_mode = Some(2);
        outlined.stroke_color = Some([255, 255, 255]);
        assert_eq!(split(&black, vec![outlined.clone()]).1, [false]);
        outlined.stroke_color = Some([10, 10, 10]);
        assert_eq!(split(&black, vec![outlined]).1, [true]);
    }

    #[test]
    fn contrast_follows_wcag() {
        assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
        assert!((contrast([0, 0, 0], [0, 0, 0]) - 1.0).abs() < 0.01);
    }

    /// A one-page document whose page has `annots` as its `/Annots`.
    fn page_with(annots: impl FnOnce(&mut Document) -> Object) -> (Document, ObjectId) {
        let mut doc = Document::with_version("1.7");
        let annots = annots(&mut doc);
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Annots" => annots,
        });
        (doc, page)
    }

    fn read(doc: &Document, page: ObjectId) -> Vec<Cover> {
        PageCovers::read(doc, page, 1, &OffLayers::read(doc)).covers
    }

    fn nums(values: &[f32]) -> Object {
        Object::Array(values.iter().map(|&v| Object::Real(v)).collect())
    }

    #[test]
    fn marks_are_read_by_their_rules() {
        let (doc, page) = page_with(|doc| {
            let entries = vec![
                // A redaction counts though hidden; its quads are its area.
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Redact", "F" => 2,
                    "Rect" => nums(&[0.0, 0.0, 500.0, 500.0]),
                    "QuadPoints" => nums(&[10.0, 20.0, 30.0, 20.0, 10.0, 10.0, 30.0, 10.0]),
                },
                // An opaque red square, less its margins.
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Square",
                    "Rect" => nums(&[100.0, 100.0, 200.0, 200.0]),
                    "RD" => nums(&[5.0, 5.0, 5.0, 5.0]),
                    "IC" => nums(&[1.0, 0.0, 0.0]),
                },
                // Not covers: a square with no interior, a hidden square, a
                // translucent square, a highlight with no colour.
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Square",
                    "Rect" => nums(&[0.0, 0.0, 9.0, 9.0]),
                },
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Square", "F" => 32,
                    "Rect" => nums(&[0.0, 0.0, 9.0, 9.0]), "IC" => nums(&[0.0]),
                },
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Square", "CA" => 0.5,
                    "Rect" => nums(&[0.0, 0.0, 9.0, 9.0]), "IC" => nums(&[0.0]),
                },
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Highlight",
                    "Rect" => nums(&[0.0, 0.0, 9.0, 9.0]),
                },
                // A dark highlight in CMYK, by its /Rect.
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Highlight",
                    "Rect" => nums(&[300.0, 300.0, 400.0, 310.0]),
                    "C" => nums(&[0.0, 0.0, 0.0, 1.0]),
                },
            ];
            Object::Array(
                entries
                    .into_iter()
                    .map(|d| Object::Reference(doc.add_object(d)))
                    .collect(),
            )
        });
        let covers = read(&doc, page);
        assert_eq!(
            covers,
            [
                Cover {
                    area: [10.0, 10.0, 30.0, 20.0],
                    hides: Hides::All
                },
                Cover {
                    area: [105.0, 105.0, 195.0, 195.0],
                    hides: Hides::All
                },
                Cover {
                    area: [300.0, 300.0, 400.0, 310.0],
                    hides: Hides::LowContrast([0, 0, 0])
                },
            ]
        );
    }

    #[test]
    fn a_square_s_margins_are_left_top_right_bottom() {
        let (doc, page) = page_with(|doc| {
            let square = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Square",
                "Rect" => nums(&[100.0, 100.0, 200.0, 200.0]),
                "RD" => nums(&[1.0, 2.0, 3.0, 40.0]),
                "IC" => nums(&[0.0]),
            });
            Object::Array(vec![Object::Reference(square)])
        });
        assert_eq!(
            read(&doc, page),
            [Cover {
                area: [101.0, 140.0, 197.0, 198.0],
                hides: Hides::All
            }]
        );
    }

    #[test]
    fn malformed_annots_keep_the_text_and_valid_entries_apply() {
        let (doc, page) = page_with(|_| Object::Integer(7));
        assert!(read(&doc, page).is_empty());
        let (doc, page) = page_with(|doc| {
            let redact = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Redact",
                "Rect" => nums(&[1.0, 1.0, 2.0, 2.0]),
            });
            Object::Array(vec![
                Object::Reference((9999, 0)),
                Object::Integer(3),
                Object::Reference(redact),
            ])
        });
        assert_eq!(read(&doc, page).len(), 1);
    }
    #[test]
    fn a_run_reading_back_places_its_first_word_on_the_right() {
        // Mirrored: "alpha" paints at x 155..180, "beta" at 130..150,
        // "gamma" at 100..125.
        let page = covers(&[([153.0, 690.0, 182.0, 715.0], Hides::All)]);
        let (items, covered) = split_reading(&page, vec![line()], true);
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["alpha", "beta gamma"]);
        assert_eq!(covered, [true, false]);
        assert_eq!((items[0].x, items[0].width), (155.0, 25.0));
        assert_eq!((items[1].x, items[1].width), (100.0, 50.0));
    }

    #[test]
    fn an_unmeasured_run_is_judged_whole_by_a_wide_box() {
        // A TJ that moved the pen back: no width, glyphs painted beside x.
        let mut back = run("secret", 100.0, 0.0);
        back.height = 10.0;
        let beside = covers(&[([120.0, 690.0, 140.0, 715.0], Hides::All)]);
        assert_eq!(split(&beside, vec![back.clone()]).1, [true]);
        // Far from where it could have painted: kept.
        let far = covers(&[([300.0, 690.0, 340.0, 715.0], Hides::All)]);
        assert_eq!(split(&far, vec![back.clone()]).1, [false]);
        // Narrower than any glyphs could be: unmeasured too.
        back.width = 3.0;
        let left = covers(&[([60.0, 690.0, 80.0, 715.0], Hides::All)]);
        assert_eq!(split(&left, vec![back]).1, [true]);
    }

    #[test]
    fn the_first_uncovered_piece_keeps_the_runs_coverage() {
        let page = covers(&[([98.0, 690.0, 127.0, 715.0], Hides::All)]);
        let mut items = vec![line()];
        let mut clips = vec![None];
        let mut replaced = vec![false];
        let mut coverage: ItemCoverage = vec![vec![Default::default()]];
        let mut runs = vec![ShownRun::default()];
        let covered = split_covered_words(
            &page,
            &mut items,
            &mut clips,
            &mut replaced,
            &mut coverage,
            &mut runs,
            &ItemGlyphs::new(),
        );
        assert_eq!(covered, [true, false]);
        assert!(coverage[0].is_empty());
        assert_eq!(coverage[1].len(), 1);
    }

    #[test]
    fn a_form_field_under_a_mark_is_covered() {
        let mut field = run("fieldvalue", 100.0, 100.0);
        field.y = 600.0;
        field.height = 20.0;
        let over = covers(&[([95.0, 595.0, 205.0, 625.0], Hides::All)]);
        assert!(over.covers_field(&field));
        let beside = covers(&[([95.0, 595.0, 140.0, 625.0], Hides::All)]);
        assert!(!beside.covers_field(&field));
        let yellow = covers(&[(
            [95.0, 595.0, 205.0, 625.0],
            Hides::LowContrast([255, 255, 0]),
        )]);
        assert!(!yellow.covers_field(&field));
    }

    fn redact_at(doc: &mut Document, x: f32) -> Object {
        Object::Reference(doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Redact",
            "Rect" => nums(&[x, 10.0, x + 1.0, 11.0]),
        }))
    }

    #[test]
    fn a_page_past_the_reading_bounds_is_covered_whole() {
        // More cover boxes than are held.
        let (doc, page) = page_with(|doc| {
            Object::Array(
                (0..=MAX_COVER_BOXES)
                    .map(|i| redact_at(doc, i as f32))
                    .collect(),
            )
        });
        assert_eq!(read(&doc, page), PageCovers::whole_page().covers);
        // A redaction past the entries read.
        let (doc, page) = page_with(|doc| {
            let link = doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link" });
            let mut entries = vec![Object::Reference(link); MAX_ANNOTS_PER_PAGE];
            entries.push(redact_at(doc, 1.0));
            Object::Array(entries)
        });
        assert_eq!(read(&doc, page), PageCovers::whole_page().covers);
        // Links past them leave the page as it is.
        let (doc, page) = page_with(|doc| {
            let link = doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link" });
            Object::Array(vec![Object::Reference(link); MAX_ANNOTS_PER_PAGE + 5])
        });
        assert!(read(&doc, page).is_empty());
    }

    #[test]
    fn a_mark_with_more_quads_than_are_read_covers_its_rect() {
        let (doc, page) = page_with(|doc| {
            let quads: Vec<f32> = (0..=MAX_ANNOTATION_QUADS)
                .flat_map(|_| [10.0, 20.0, 30.0, 20.0, 10.0, 10.0, 30.0, 10.0])
                .collect();
            Object::Array(vec![Object::Reference(doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Redact",
                "Rect" => nums(&[0.0, 0.0, 500.0, 500.0]),
                "QuadPoints" => nums(&quads),
            }))])
        });
        assert_eq!(
            read(&doc, page),
            [Cover {
                area: [0.0, 0.0, 500.0, 500.0],
                hides: Hides::All
            }]
        );
    }
}
