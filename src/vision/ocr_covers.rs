//! Words OCR reads under a covering annotation, left out as native
//! extraction leaves them out.
//!
//! Native extraction drops the words an unapplied `/Redact`, an opaque
//! filled `/Square` or a dark `/Highlight` covers (`annotation_covers`). A
//! page routed to OCR is read from its rendering instead, and the rendering
//! does not always hide them: highlights are left out of OCR renders with
//! the other comment markup (`comment_annotations`), and a `/Redact` without
//! an appearance stream draws nothing. [`mask_covered`] paints each mark's
//! area over in the bitmap before the engine sees it, so nothing under a
//! mark is read, even a word the recognizer joins to an uncovered one in a
//! single token (`Account:1234`, the mark on `1234`; lawkitt/mdoc#1850).
//! [`drop_covered_words`] then holds every recognized span to the word rule
//! as well, word by word, before the spans reach fusion, the repeat
//! evidence or the retained recognition: a glyph that reaches past a mark's
//! edge is read from what is left of it, and a word half under a mark
//! leaves whole, as native extraction leaves it.

use crate::extractor::PageCovers;
use crate::text_utils::is_rtl_text;
use crate::TextItem;

use super::{ImagePoint, ImageQuad, OcrSpan, RenderPixelFormat, RenderedPage};

/// A box a mark painted over counts as print under it when at least this
/// share of its pixels stands this far from the paper.
const PRINT_SHARE: f32 = 0.01;

/// How far, in luminance levels (0 to 255), a pixel stands from the paper
/// to count as print under a mark.
const PRINT_STEP: u32 = 64;

/// The most pixels of one box [`paper_of`] reads.
const MAX_PAPER_SAMPLES: usize = 65_536;

/// Marks whose boxes together would paint more than this many times the
/// bitmap's pixels paint it over whole instead, once.
const MAX_MASK_COVERAGE: usize = 4;

/// Paints over in `rendered`, before it is recognized, the box of every
/// mark of `covers` that hides what lies under it
/// ([`PageCovers::hiding_boxes`]; a highlight by the ink the render shows
/// under its box, [`ink_of`], as the render leaves highlights out), and
/// returns how many stretches of print it painted over: boxes with print
/// under them that overlap or touch count once. Each box is painted in the
/// colour of the paper under it, its pixels' median, so the engine finds
/// blank paper where the mark lies; a box is mapped to the bitmap through
/// the render's transform and grown to whole pixels, so a glyph only part
/// under a mark keeps only its uncovered part. Every box is measured before
/// any is painted. Boxes that would together paint the bitmap over more
/// than [`MAX_MASK_COVERAGE`] times paint it over whole, once, as a page
/// with more marks than are read is covered whole.
pub(crate) fn mask_covered(rendered: &mut RenderedPage, covers: &PageCovers) -> u32 {
    let mut boxes: Vec<[usize; 4]> = covers
        .hiding_boxes(|area| {
            pixel_box(area, rendered).map_or([0, 0, 0], |b| ink_of(rendered, &quad_of(b)))
        })
        .into_iter()
        .filter_map(|area| pixel_box(area, rendered))
        .collect();
    let (width, height) = (rendered.width() as usize, rendered.height() as usize);
    let painted = boxes.iter().fold(0usize, |sum, [x0, y0, x1, y1]| {
        sum.saturating_add((x1 - x0).saturating_mul(y1 - y0))
    });
    if painted
        > width
            .saturating_mul(height)
            .saturating_mul(MAX_MASK_COVERAGE)
    {
        boxes = vec![[0, 0, width, height]];
    }
    let measured: Vec<([u8; 3], bool)> = boxes.iter().map(|&b| paper_of(rendered, b)).collect();
    for (&[x0, y0, x1, y1], &(paper, _)) in boxes.iter().zip(&measured) {
        rendered.fill(x0, y0, x1, y1, paper);
    }
    let printed: Vec<[usize; 4]> = boxes
        .iter()
        .zip(&measured)
        .filter(|(_, &(_, print))| print)
        .map(|(&b, _)| b)
        .collect();
    stretches_of(&printed)
}

/// How many groups `boxes` fall into, boxes that overlap or touch joined.
fn stretches_of(boxes: &[[usize; 4]]) -> u32 {
    let mut group: Vec<usize> = (0..boxes.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let ([a0, b0, a1, b1], [c0, d0, c1, d1]) = (boxes[i], boxes[j]);
            if a0 <= c1 && c0 <= a1 && b0 <= d1 && d0 <= b1 {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[ri] = rj;
            }
        }
    }
    let roots = (0..boxes.len())
        .filter(|&i| root(&mut group, i) == i)
        .count();
    u32::try_from(roots).unwrap_or(u32::MAX)
}

/// The pixels `[x0, y0, x1, y1]` (`x1`, `y1` past the last) of `rendered`
/// the page-space box `area` falls on, grown to whole pixels and clipped to
/// the bitmap; `None` when none are.
fn pixel_box(area: [f32; 4], rendered: &RenderedPage) -> Option<[usize; 4]> {
    let transform = rendered.transform();
    let [x0, y0, x1, y1] = area.map(f64::from);
    let (mut left, mut top, mut right, mut bottom) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let (px, py) = transform.page_to_pixel(x, y);
        left = left.min(px);
        top = top.min(py);
        right = right.max(px);
        bottom = bottom.max(py);
    }
    let clamp = |v: f64, end: u32| {
        if v.is_nan() {
            0
        } else {
            v.clamp(0.0, f64::from(end)) as usize
        }
    };
    let (left, right) = (
        clamp(left.floor(), rendered.width()),
        clamp(right.ceil(), rendered.width()),
    );
    let (top, bottom) = (
        clamp(top.floor(), rendered.height()),
        clamp(bottom.ceil(), rendered.height()),
    );
    (left < right && top < bottom).then_some([left, top, right, bottom])
}

/// The pixel box `b` as a quad, top left first, clockwise.
fn quad_of([x0, y0, x1, y1]: [usize; 4]) -> ImageQuad {
    let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    ImageQuad::new([
        ImagePoint::new(x0, y0),
        ImagePoint::new(x1, y0),
        ImagePoint::new(x1, y1),
        ImagePoint::new(x0, y1),
    ])
}

/// The paper's colour in the pixel box `b` of `rendered`, the median of
/// its sampled pixels by brightness, and whether there is print on it: at
/// least [`PRINT_SHARE`] of the samples [`PRINT_STEP`] or more from the
/// paper. At most [`MAX_PAPER_SAMPLES`] pixels are read, on a grid whose
/// rows each start one pixel further across, so a box sampled sparsely
/// does not step over print set at the grid's spacing. White without print
/// when the render has no pixels there.
fn paper_of(rendered: &RenderedPage, [x0, y0, x1, y1]: [usize; 4]) -> ([u8; 3], bool) {
    let step = (((x1 - x0) * (y1 - y0)) as f64 / MAX_PAPER_SAMPLES as f64)
        .sqrt()
        .ceil()
        .max(1.0) as usize;
    let format = rendered.format();
    let size = format.bytes_per_pixel();
    let pixels = rendered.pixels();
    let mut samples = Vec::new();
    for (row, y) in (y0..y1).step_by(step).enumerate() {
        for x in (x0 + row % step..x1).step_by(step) {
            let at = y * rendered.stride() + x * size;
            let Some(pixel) = pixels.get(at..at + size) else {
                continue;
            };
            samples.push(match format {
                RenderPixelFormat::Gray8 => [pixel[0]; 3],
                RenderPixelFormat::Rgb8 | RenderPixelFormat::Rgba8 => {
                    [pixel[0], pixel[1], pixel[2]]
                }
            });
        }
    }
    if samples.is_empty() {
        return ([255; 3], false);
    }
    let brightness =
        |c: [u8; 3]| (299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2])) / 1000;
    let middle = samples.len() / 2;
    let paper = *samples
        .select_nth_unstable_by_key(middle, |&c| brightness(c))
        .1;
    let level = brightness(paper);
    let print = samples
        .iter()
        .filter(|&&c| brightness(c).abs_diff(level) >= PRINT_STEP)
        .count();
    (
        paper,
        print > 0 && print as f32 >= PRINT_SHARE * samples.len() as f32,
    )
}

/// Removes from `spans` the words `covers` hides, splitting a span around
/// them, and returns how many stretches it removed: covered words with no
/// kept word between them, in the spans' order, count once.
///
/// A span's polygon is not split by the engine, so each word's box is
/// estimated from its share of the span's characters along the polygon's
/// top and bottom edges (from the first point to the second, and from the
/// fourth to the third; reversed for right-to-left text), then mapped to the
/// page's user space through the render's transform. A span read from a
/// region standing on its end is cut down its long edges instead (see
/// [`reading_quad`]). A highlight hides a word whose ink, read from the
/// render under its box ([`ink_of`]), is within contrast 3 of its colour;
/// the render leaves highlights out, so it shows the ink as printed. A kept
/// part of a span keeps its text exactly as recognized, its polygon cut the
/// same way.
pub(crate) fn drop_covered_words(
    spans: &mut Vec<OcrSpan>,
    covers: &PageCovers,
    rendered: &RenderedPage,
) -> u32 {
    let mut stretches = 0u32;
    let mut in_stretch = false;
    let mut kept = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        let words = word_ranges(&span.text);
        if words.is_empty() {
            kept.push(span);
            continue;
        }
        let (quad, sideways) = reading_quad(&span);
        let total = span.text.chars().count() as f32;
        let rtl = is_rtl_text(std::iter::once(span.text.as_str()));
        let share = |start: usize, end: usize| {
            let (a, b) = (start as f32 / total, end as f32 / total);
            if rtl {
                (1.0 - b, 1.0 - a)
            } else {
                (a, b)
            }
        };
        let covered: Vec<bool> = words
            .iter()
            .map(|word| {
                let (a, b) = share(word.chars.0, word.chars.1);
                let part = cut(&quad, a, b);
                covers.covers_ocr_word_in(page_box(&part, rendered), || ink_of(rendered, &part))
            })
            .collect();
        if !covered.contains(&true) {
            in_stretch = false;
            kept.push(span);
            continue;
        }
        let mut index = 0;
        while index < words.len() {
            let run_covered = covered[index];
            let first = index;
            while index < words.len() && covered[index] == run_covered {
                index += 1;
            }
            let last = index - 1;
            if run_covered {
                if !in_stretch {
                    stretches = stretches.saturating_add(1);
                }
                in_stretch = true;
                continue;
            }
            in_stretch = false;
            let (a, b) = share(words[first].chars.0, words[last].chars.1);
            let part = cut(&quad, a, b);
            let polygon = if sideways {
                // Back from reading order to top left, top right, bottom
                // right, bottom left.
                let [tr, br, bl, tl] = part.points;
                ImageQuad::new([tl, tr, br, bl])
            } else {
                part
            };
            kept.push(OcrSpan {
                text: span.text[words[first].bytes.0..words[last].bytes.1].to_string(),
                polygon,
                confidence: span.confidence,
                orientation_degrees: span.orientation_degrees,
            });
        }
    }
    *spans = kept;
    stretches
}

/// Removes from `items`, the words PDFium recovered from the page's text
/// layer (its box in the page's user space), what `covers` hides, and
/// returns how many stretches it removed, counted as [`drop_covered_words`]
/// counts them. The layer's colours are not read, so its text is taken as
/// black.
///
/// An item is cut at whitespace only, so two runs shown with nothing
/// between them (`(Account:) Tj (1234) Tj`) come as one, where native
/// extraction judges each run's words alone. An item a mark covers as a
/// word leaves whole; otherwise each character whose box a mark covers as
/// a word leaves, and the item is split around it. `char_spans`, when it
/// has an entry per item, gives each character's left and right edges as
/// PDFium measured them, and is kept in step with `items`; for an item it
/// does not measure, each character takes an equal share of the item's box
/// (placed from the right for right-to-left text). This is stricter than
/// native extraction for a word partly under a mark, and only ever drops
/// characters under one.
pub(crate) fn drop_covered_items(
    items: &mut Vec<TextItem>,
    char_spans: &mut Vec<Vec<[f32; 2]>>,
    covers: &PageCovers,
) -> u32 {
    let measured_items = char_spans.len() == items.len();
    let mut spans_of = std::mem::take(char_spans).into_iter();
    let mut stretches = 0u32;
    let mut in_stretch = false;
    let mut kept = Vec::with_capacity(items.len());
    let mut kept_spans = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        let spans = spans_of.next().unwrap_or_default();
        let chars: Vec<char> = item.text.chars().collect();
        let whole = [item.x, item.y, item.x + item.width, item.y + item.height];
        let measured = !chars.is_empty() && spans.len() == chars.len();
        let n = chars.len() as f32;
        let rtl = is_rtl_text(std::iter::once(item.text.as_str()));
        // The left and right edges of characters `start..end`.
        let extent = |start: usize, end: usize| -> (f32, f32) {
            if measured {
                spans[start..end]
                    .iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(left, right), span| {
                        (left.min(span[0]), right.max(span[1]))
                    })
            } else {
                let (a, b) = (start as f32 / n, end as f32 / n);
                let (a, b) = if rtl { (1.0 - b, 1.0 - a) } else { (a, b) };
                (item.x + item.width * a, item.x + item.width * b)
            }
        };
        let covered: Vec<bool> = if chars.is_empty() || covers.covers_ocr_word(whole) {
            vec![covers.covers_ocr_word(whole); chars.len().max(1)]
        } else {
            (0..chars.len())
                .map(|i| {
                    let (left, right) = extent(i, i + 1);
                    covers.covers_ocr_word([left, item.y, right, item.y + item.height])
                })
                .collect()
        };
        if !covered.contains(&true) {
            in_stretch = false;
            kept.push(item);
            kept_spans.push(spans);
            continue;
        }
        let mut index = 0;
        while index < covered.len() {
            let run_covered = covered[index];
            let first = index;
            while index < covered.len() && covered[index] == run_covered {
                index += 1;
            }
            if run_covered {
                if !in_stretch {
                    stretches = stretches.saturating_add(1);
                }
                in_stretch = true;
                continue;
            }
            in_stretch = false;
            let (left, right) = extent(first, index);
            kept.push(TextItem {
                text: chars[first..index].iter().collect(),
                x: left,
                width: right - left,
                ..item.clone()
            });
            kept_spans.push(if measured {
                spans[first..index].to_vec()
            } else {
                Vec::new()
            });
        }
    }
    *items = kept;
    if measured_items {
        *char_spans = kept_spans;
    }
    stretches
}

/// The most samples of a word's box [`ink_of`] reads.
const MAX_INK_SAMPLES: usize = 4_096;

/// The colour a word is printed in, read from the render under `quad`. The
/// box's median brightness is the paper's, as a word's strokes cover less
/// of its box than the paper between them; the ink is the median, by how
/// far each stands from the paper, of the pixels at least half as far from
/// it as the furthest, so a speck or a rule of another colour in the box
/// does not decide it. Light print on a dark ground is read as well as dark
/// on light. Black when the render has no pixels there (its bitmap
/// released, or the box off the page).
fn ink_of(rendered: &RenderedPage, quad: &ImageQuad) -> [u8; 3] {
    const BLACK: [u8; 3] = [0, 0, 0];
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for point in quad.points {
        x0 = x0.min(point.x);
        y0 = y0.min(point.y);
        x1 = x1.max(point.x);
        y1 = y1.max(point.y);
    }
    let clamp = |v: f32, end: u32| {
        if v.is_finite() {
            v.clamp(0.0, end as f32) as usize
        } else {
            0
        }
    };
    let (x0, x1) = (
        clamp(x0.floor(), rendered.width()),
        clamp(x1.ceil(), rendered.width()),
    );
    let (y0, y1) = (
        clamp(y0.floor(), rendered.height()),
        clamp(y1.ceil(), rendered.height()),
    );
    if x0 >= x1 || y0 >= y1 {
        return BLACK;
    }
    let step = (((x1 - x0) * (y1 - y0)) as f64 / MAX_INK_SAMPLES as f64)
        .sqrt()
        .ceil()
        .max(1.0) as usize;
    let format = rendered.format();
    let size = format.bytes_per_pixel();
    let pixels = rendered.pixels();
    let mut samples = Vec::new();
    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let at = y * rendered.stride() + x * size;
            let Some(pixel) = pixels.get(at..at + size) else {
                continue;
            };
            samples.push(match format {
                RenderPixelFormat::Gray8 => [pixel[0]; 3],
                RenderPixelFormat::Rgb8 | RenderPixelFormat::Rgba8 => {
                    [pixel[0], pixel[1], pixel[2]]
                }
            });
        }
    }
    if samples.is_empty() {
        return BLACK;
    }
    let brightness =
        |c: [u8; 3]| 299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2]);
    let mut levels: Vec<u32> = samples.iter().map(|&c| brightness(c)).collect();
    let middle = levels.len() / 2;
    let paper = *levels.select_nth_unstable(middle).1;
    let furthest = samples
        .iter()
        .map(|&c| brightness(c).abs_diff(paper))
        .max()
        .unwrap_or(0);
    let mut ink: Vec<(u32, [u8; 3])> = samples
        .into_iter()
        .map(|c| (brightness(c).abs_diff(paper), c))
        .filter(|&(away, _)| away * 2 >= furthest)
        .collect();
    if ink.is_empty() {
        return BLACK;
    }
    let middle = ink.len() / 2;
    ink.select_nth_unstable_by_key(middle, |&(away, _)| away)
        .1
         .1
}

/// `span`'s polygon with its points in reading order, the edge from the
/// first to the second running along the text's upper side, and whether
/// the span stands on its end.
///
/// The corners are ordered as oar-ocr orders them for the region's crop,
/// on the page as it was read: a page read turned upright
/// (`orientation_degrees` set) has its points turned back first, as the
/// crops were cut from the turned page. oar-ocr reads a region whose crop
/// is at least 1.5 times as tall as it is wide turned a quarter turn
/// anticlockwise (`rotate270` in its `get_rotate_crop_image`), so its text
/// runs down the region from the top, the upper side of its letters on the
/// right; that holds for a line across a turned page too.
fn reading_quad(span: &OcrSpan) -> (ImageQuad, bool) {
    // The quarter turns clockwise the page was read turned
    // (`orientation_degrees` is the turn back, see `vision::oar`).
    let turns = span.orientation_degrees.map_or(0, |degrees| {
        (4 - (degrees / 90.0).round() as i32).rem_euclid(4)
    });
    // The points on the turned page, up to a shift, which ordering ignores.
    let read = span.polygon.points.map(|p| match turns {
        1 => ImagePoint::new(-p.y, p.x),
        2 => ImagePoint::new(-p.x, -p.y),
        3 => ImagePoint::new(p.y, -p.x),
        _ => p,
    });
    let mut sorted = [0usize, 1, 2, 3];
    sorted.sort_by(|&a, &b| {
        read[a]
            .x
            .partial_cmp(&read[b].x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let upper = |a: usize, b: usize| {
        if read[b].y < read[a].y {
            (b, a)
        } else {
            (a, b)
        }
    };
    let (tl, bl) = upper(sorted[0], sorted[1]);
    let (tr, br) = upper(sorted[2], sorted[3]);
    let distance = |a: usize, b: usize| (read[a].x - read[b].x).hypot(read[a].y - read[b].y);
    let width = distance(tl, tr).max(distance(br, bl));
    let height = distance(tl, bl).max(distance(tr, br));
    let points = span.polygon.points;
    if height >= width * 1.5 {
        (
            ImageQuad::new([points[tr], points[br], points[bl], points[tl]]),
            true,
        )
    } else {
        (
            ImageQuad::new([points[tl], points[tr], points[br], points[bl]]),
            false,
        )
    }
}

/// One whitespace-separated word: its byte range and its character range
/// in the span's text.
struct WordRange {
    bytes: (usize, usize),
    chars: (usize, usize),
}

fn word_ranges(text: &str) -> Vec<WordRange> {
    let mut words = Vec::new();
    let mut start: Option<(usize, usize)> = None;
    let mut chars = 0usize;
    for (byte, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some((b, c)) = start.take() {
                words.push(WordRange {
                    bytes: (b, byte),
                    chars: (c, chars),
                });
            }
        } else if start.is_none() {
            start = Some((byte, chars));
        }
        chars += 1;
    }
    if let Some((b, c)) = start {
        words.push(WordRange {
            bytes: (b, text.len()),
            chars: (c, chars),
        });
    }
    words
}

/// The part of `quad` between fractions `a` and `b` of its length, taken
/// along the edge from point 0 to point 1 and the edge from point 3 to
/// point 2.
fn cut(quad: &ImageQuad, a: f32, b: f32) -> ImageQuad {
    let [p0, p1, p2, p3] = quad.points;
    let lerp = |from: ImagePoint, to: ImagePoint, t: f32| {
        ImagePoint::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
    };
    ImageQuad::new([
        lerp(p0, p1, a),
        lerp(p0, p1, b),
        lerp(p3, p2, b),
        lerp(p3, p2, a),
    ])
}

/// The axis-aligned box of `quad` in the page's user space, as
/// `[left, bottom, right, top]`.
fn page_box(quad: &ImageQuad, rendered: &RenderedPage) -> [f32; 4] {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for point in quad.points {
        let page = rendered.pixel_to_page(f64::from(point.x), f64::from(point.y));
        bounds[0] = bounds[0].min(page.x);
        bounds[1] = bounds[1].min(page.y);
        bounds[2] = bounds[2].max(page.x);
        bounds[3] = bounds[3].max(page.y);
    }
    bounds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision::{PageTransform, RenderPixelFormat};

    /// A 600 x 800 pt page rendered at 300 x 400 px: one pixel is two
    /// points, and pixel `y` grows down from the page's top.
    /// Black print fills every fourth column of pixels on white paper.
    fn rendered() -> RenderedPage {
        rendered_in([0, 0, 0], 0.0..300.0)
    }

    /// As [`rendered`], with the print `ink` between pixels `inked` across
    /// and black elsewhere.
    fn rendered_in(ink: [u8; 3], inked: std::ops::Range<f32>) -> RenderedPage {
        let transform =
            PageTransform::from_corners(300, 400, (0.0, 800.0), (600.0, 800.0), (0.0, 0.0))
                .unwrap();
        let mut pixels = vec![255; 900 * 400];
        for y in 0..400 {
            for x in (1..300).step_by(4) {
                let colour = if inked.contains(&(x as f32)) {
                    ink
                } else {
                    [0, 0, 0]
                };
                pixels[y * 900 + x * 3..y * 900 + x * 3 + 3].copy_from_slice(&colour);
            }
        }
        RenderedPage::new(
            1,
            600.0,
            800.0,
            300,
            400,
            900,
            RenderPixelFormat::Rgb8,
            pixels,
            transform,
        )
        .unwrap()
    }

    /// A span of `text` at 10 px a character from pixel `x`, 10 px tall
    /// from pixel `y`.
    fn span(text: &str, x: f32, y: f32) -> OcrSpan {
        let right = x + 10.0 * text.chars().count() as f32;
        OcrSpan {
            text: text.to_string(),
            polygon: ImageQuad::new([
                ImagePoint::new(x, y),
                ImagePoint::new(right, y),
                ImagePoint::new(right, y + 10.0),
                ImagePoint::new(x, y + 10.0),
            ]),
            confidence: 0.9,
            orientation_degrees: None,
        }
    }

    /// The page-space box of pixels `x0..x1` across `y..y + 10`.
    fn area(x0: f32, x1: f32, y: f32) -> [f32; 4] {
        [
            x0 * 2.0,
            800.0 - (y + 10.0) * 2.0,
            x1 * 2.0,
            800.0 - y * 2.0,
        ]
    }

    fn texts(spans: &[OcrSpan]) -> Vec<&str> {
        spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn a_covered_word_leaves_its_span_split_around_it() {
        // "secret" is characters 5..11 of the span, pixels 60..120.
        let covers = PageCovers::for_test(&[(area(60.0, 120.0, 10.0), None)]);
        let mut spans = vec![span("lead secret  tail", 10.0, 10.0)];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 1);
        assert_eq!(texts(&spans), ["lead", "tail"]);
        assert_eq!(spans[0].polygon.points[0], ImagePoint::new(10.0, 10.0));
        assert_eq!(spans[0].polygon.points[2], ImagePoint::new(50.0, 20.0));
        assert_eq!(spans[1].polygon.points[0], ImagePoint::new(140.0, 10.0));
        assert_eq!(spans[1].polygon.points[2], ImagePoint::new(180.0, 20.0));
        assert!(spans.iter().all(|span| span.confidence == 0.9));
    }

    #[test]
    fn kept_words_between_parts_keep_their_spacing() {
        let covers = PageCovers::for_test(&[(area(10.0, 50.0, 10.0), None)]);
        let mut spans = vec![span("gone a  b", 10.0, 10.0)];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 1);
        assert_eq!(texts(&spans), ["a  b"]);
    }

    #[test]
    fn a_word_under_less_than_half_a_mark_stays() {
        // "secret" spans pixels 60..120; the mark holds 29 of its 60.
        let covers = PageCovers::for_test(&[(area(91.0, 130.0, 10.0), None)]);
        let mut spans = vec![span("lead secret tail", 10.0, 10.0)];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 0);
        assert_eq!(texts(&spans), ["lead secret tail"]);
    }

    #[test]
    fn covered_words_with_nothing_kept_between_count_once() {
        // Two whole lines under one mark, then a kept line, then a third
        // covered line: two stretches.
        let covers = PageCovers::for_test(&[
            ([0.0, 700.0, 600.0, 800.0], None),
            (area(0.0, 300.0, 100.0), None),
        ]);
        let mut spans = vec![
            span("first line", 10.0, 10.0),
            span("second line", 10.0, 30.0),
            span("kept", 10.0, 70.0),
            span("third", 10.0, 100.0),
            span("   ", 10.0, 120.0),
        ];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 2);
        assert_eq!(texts(&spans), ["kept", "   "]);
    }

    #[test]
    fn a_light_highlight_keeps_its_words_and_a_dark_one_does_not() {
        let mut spans = vec![span("lead word tail", 10.0, 10.0)];
        let light = PageCovers::for_test(&[(area(60.0, 100.0, 10.0), Some([255, 255, 0]))]);
        assert_eq!(drop_covered_words(&mut spans, &light, &rendered()), 0);
        assert_eq!(texts(&spans), ["lead word tail"]);
        let dark = PageCovers::for_test(&[(area(60.0, 100.0, 10.0), Some([0, 0, 128]))]);
        assert_eq!(drop_covered_words(&mut spans, &dark, &rendered()), 1);
        assert_eq!(texts(&spans), ["lead", "tail"]);
    }

    #[test]
    fn a_highlight_is_judged_against_the_ink_the_render_shows() {
        // A mid-grey highlight is well apart from black but close to red.
        let grey = PageCovers::for_test(&[(area(10.0, 150.0, 10.0), Some([128, 128, 128]))]);
        let mut spans = vec![span("black red", 10.0, 10.0)];
        let render = rendered_in([200, 30, 30], 60.0..100.0);
        assert_eq!(drop_covered_words(&mut spans, &grey, &render), 1);
        assert_eq!(texts(&spans), ["black"]);

        // A 9 x 3 px page on `ground`, with `marks` painted on it.
        let ink = |ground: u8, marks: &[(usize, [u8; 3])]| {
            let mut pixels = vec![ground; 3 * 9 * 3];
            for &(at, colour) in marks {
                pixels[3 * at..3 * at + 3].copy_from_slice(&colour);
            }
            let transform =
                PageTransform::from_corners(9, 3, (0.0, 3.0), (9.0, 3.0), (0.0, 0.0)).unwrap();
            let page = RenderedPage::new(
                1,
                9.0,
                3.0,
                9,
                3,
                27,
                RenderPixelFormat::Rgb8,
                pixels,
                transform,
            )
            .unwrap();
            let quad = ImageQuad::new([
                ImagePoint::new(0.0, 0.0),
                ImagePoint::new(9.0, 0.0),
                ImagePoint::new(9.0, 3.0),
                ImagePoint::new(0.0, 3.0),
            ]);
            ink_of(&page, &quad)
        };
        // White print on a dark ground is read as white, not as the ground.
        assert_eq!(ink(0, &[(13, [255, 255, 255])]), [255, 255, 255]);
        // Grey print with a black speck in its box is read as grey.
        let grey = [64, 64, 64];
        let marks = [
            (1, grey),
            (2, grey),
            (10, grey),
            (11, grey),
            (19, grey),
            (20, grey),
            (5, [0, 0, 0]),
        ];
        assert_eq!(ink(255, &marks), grey);
    }

    #[test]
    fn right_to_left_words_are_placed_from_the_right() {
        // The first word read is the rightmost: pixels 70..110 of 10..110.
        let covers = PageCovers::for_test(&[(area(70.0, 110.0, 10.0), None)]);
        let mut spans = vec![span("אבגד הוזח", 10.0, 10.0)];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 1);
        assert_eq!(texts(&spans), ["הוזח"]);
        let [left, right, ..] = spans[0].polygon.points;
        assert!((left.x - 10.0).abs() < 1e-3 && (right.x - 50.0).abs() < 1e-3);
    }

    #[test]
    fn a_span_standing_on_its_end_is_cut_down_its_length() {
        // "aaa bbb ccc" read down pixels 100..400 of a region 20 px wide:
        // "bbb" is characters 4..7, pixels 209..291, points 218..382 up.
        let covers = PageCovers::for_test(&[([190.0, 200.0, 250.0, 400.0], None)]);
        let tall = |text: &str| OcrSpan {
            text: text.to_string(),
            polygon: ImageQuad::new([
                ImagePoint::new(100.0, 100.0),
                ImagePoint::new(120.0, 100.0),
                ImagePoint::new(120.0, 400.0),
                ImagePoint::new(100.0, 400.0),
            ]),
            confidence: 0.9,
            orientation_degrees: None,
        };
        let mut spans = vec![tall("aaa bbb ccc")];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 1);
        assert_eq!(texts(&spans), ["aaa", "ccc"]);
        let [tl, tr, br, bl] = spans[0].polygon.points;
        assert_eq!(
            (tl, tr),
            (ImagePoint::new(100.0, 100.0), ImagePoint::new(120.0, 100.0))
        );
        assert!((br.y - 100.0 - 300.0 * 3.0 / 11.0).abs() < 1e-3 && br.x == 120.0);
        assert!((bl.y - br.y).abs() < 1e-3 && bl.x == 100.0);
        // Read from a page turned upright, the same points are a level
        // line on the turned page, read along its length as well.
        let mut spans = vec![OcrSpan {
            orientation_degrees: Some(90.0),
            ..tall("aaa bbb ccc")
        }];
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 1);
        assert_eq!(texts(&spans), ["aaa", "ccc"]);
    }

    #[test]
    fn a_line_across_a_turned_page_is_cut_down_its_length() {
        // A page read turned three quarter turns clockwise (90 degrees
        // back): a line level on the page as rendered stands on its end on
        // the turned page, and oar-ocr gives its corners as that crop's,
        // turned back. "aaa bbb ccc" runs from pixel 300 to pixel 0 across
        // pixels 100..120 down; "bbb" is at pixels 191..109.
        let mut spans = vec![OcrSpan {
            text: "aaa bbb ccc".to_string(),
            polygon: ImageQuad::new([
                ImagePoint::new(300.0, 100.0),
                ImagePoint::new(300.0, 120.0),
                ImagePoint::new(0.0, 120.0),
                ImagePoint::new(0.0, 100.0),
            ]),
            confidence: 0.9,
            orientation_degrees: Some(90.0),
        }];
        let covers = PageCovers::for_test(&[([200.0, 555.0, 400.0, 605.0], None)]);
        assert_eq!(drop_covered_words(&mut spans, &covers, &rendered()), 1);
        assert_eq!(texts(&spans), ["aaa", "ccc"]);
        let xs = |span: &OcrSpan| {
            let x = span.polygon.points.map(|p| p.x);
            (
                x.iter().copied().fold(f32::MAX, f32::min),
                x.iter().copied().fold(f32::MIN, f32::max),
            )
        };
        let (aaa, ccc) = (xs(&spans[0]), xs(&spans[1]));
        assert!((aaa.0 - 300.0 * 8.0 / 11.0).abs() < 1e-3 && aaa.1 == 300.0);
        assert!(ccc.0 == 0.0 && (ccc.1 - 300.0 * 3.0 / 11.0).abs() < 1e-3);
    }

    /// A word PDFium recovered from a text layer, on the line at y 700.
    fn recovered(text: &str, x: f32, width: f32) -> TextItem {
        TextItem {
            text: text.to_string(),
            x,
            y: 700.0,
            width,
            height: 10.0,
            font: "PDFium native text".to_string(),
            font_tag: String::new(),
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
            render_mode: None,
            is_underline: false,
            is_strikeout: false,
            layout_strikeout: false,
            rotation: 0.0,
            advance_known: true,
            item_type: crate::types::ItemType::Text,
            mcid: None,
            baseline_shift: 0.0,
        }
    }

    #[test]
    fn recovered_words_under_a_mark_leave_and_count_by_stretch() {
        let word = |text: &str, x: f32| recovered(text, x, 30.0);
        let covers = PageCovers::for_test(&[([95.0, 695.0, 175.0, 715.0], None)]);
        let mut items = vec![
            word("lead", 50.0),
            word("one", 100.0),
            word("two", 140.0),
            word("tail", 200.0),
        ];
        assert_eq!(drop_covered_items(&mut items, &mut Vec::new(), &covers), 1);
        let kept: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(kept, ["lead", "tail"]);
    }

    #[test]
    fn a_recovered_item_is_split_around_the_characters_under_a_mark() {
        // Two runs shown with nothing between them come as one item, ten
        // points a character; the mark holds the number only.
        let covers = PageCovers::for_test(&[([178.0, 695.0, 222.0, 715.0], None)]);
        let mut items = vec![recovered("Account:1234", 100.0, 120.0)];
        assert_eq!(drop_covered_items(&mut items, &mut Vec::new(), &covers), 1);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Account:");
        assert_eq!((items[0].x.round(), items[0].width.round()), (100.0, 80.0));

        // A mark over the middle keeps both ends, each where it was.
        let covers = PageCovers::for_test(&[([138.0, 695.0, 182.0, 715.0], None)]);
        let mut items = vec![recovered("abcdefghijkl", 100.0, 120.0)];
        assert_eq!(drop_covered_items(&mut items, &mut Vec::new(), &covers), 1);
        let kept: Vec<_> = items
            .iter()
            .map(|item| (item.text.as_str(), item.x.round(), item.width.round()))
            .collect();
        assert_eq!(kept, [("abcd", 100.0, 40.0), ("ijkl", 180.0, 40.0)]);

        // Right-to-left text is placed from the right: its first
        // characters are under a mark over the item's right end.
        let covers = PageCovers::for_test(&[([178.0, 695.0, 222.0, 715.0], None)]);
        let mut items = vec![recovered("אבגדהוזחטיכל", 100.0, 120.0)];
        assert_eq!(drop_covered_items(&mut items, &mut Vec::new(), &covers), 1);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "הוזחטיכל");
        assert_eq!((items[0].x.round(), items[0].width.round()), (100.0, 80.0));
    }

    #[test]
    fn a_recovered_item_is_split_at_the_characters_pdfium_measured() {
        // Two wide capitals and two narrow letters; the mark holds the
        // narrow ones only, which equal shares would place half outside it.
        let covers = PageCovers::for_test(&[([79.0, 695.0, 101.0, 715.0], None)]);
        let mut items = vec![recovered("WWii", 0.0, 100.0)];
        let mut spans = vec![vec![[0.0, 40.0], [40.0, 80.0], [80.0, 90.0], [90.0, 100.0]]];
        assert_eq!(drop_covered_items(&mut items, &mut spans, &covers), 1);
        let kept: Vec<_> = items
            .iter()
            .map(|item| (item.text.as_str(), item.x, item.width))
            .collect();
        assert_eq!(kept, [("WW", 0.0, 80.0)]);
        assert_eq!(spans, [vec![[0.0, 40.0], [40.0, 80.0]]]);
    }

    #[test]
    fn word_ranges_track_bytes_and_characters() {
        let words = word_ranges("  ab  вгд e ");
        let spans: Vec<_> = words.iter().map(|w| (w.bytes, w.chars)).collect();
        assert_eq!(
            spans,
            vec![((2, 4), (2, 4)), ((6, 12), (6, 9)), ((13, 14), (10, 11))]
        );
    }

    #[test]
    fn cut_takes_a_share_of_both_long_edges() {
        let quad = ImageQuad::new([
            ImagePoint::new(0.0, 0.0),
            ImagePoint::new(100.0, 0.0),
            ImagePoint::new(100.0, 10.0),
            ImagePoint::new(0.0, 10.0),
        ]);
        let part = cut(&quad, 0.25, 0.5);
        assert_eq!(
            part.points,
            [
                ImagePoint::new(25.0, 0.0),
                ImagePoint::new(50.0, 0.0),
                ImagePoint::new(50.0, 10.0),
                ImagePoint::new(25.0, 10.0),
            ]
        );
    }

    /// The pixel at `x`, `y` of `rendered`.
    fn pixel(rendered: &RenderedPage, x: usize, y: usize) -> [u8; 3] {
        let at = y * rendered.stride() + x * 3;
        rendered.pixels()[at..at + 3].try_into().unwrap()
    }

    #[test]
    fn masking_paints_a_mark_s_box_as_paper_and_counts_the_print_under_it() {
        let mut page = rendered();
        let covers = PageCovers::for_test(&[(area(40.0, 80.0, 10.0), None)]);
        assert_eq!(mask_covered(&mut page, &covers), 1);
        // Column 41 was print; under the mark it is paper now, and print
        // beside and below the mark stays.
        assert_eq!(pixel(&page, 41, 15), [255; 3]);
        assert_eq!(pixel(&page, 33, 15), [0; 3]);
        assert_eq!(pixel(&page, 41, 25), [0; 3]);
        // Nothing is left to read there: masking again counts nothing.
        assert_eq!(mask_covered(&mut page, &covers), 0);
    }

    #[test]
    fn marks_that_touch_mask_one_stretch() {
        let mut page = rendered();
        let covers = PageCovers::for_test(&[
            (area(40.0, 80.0, 10.0), None),
            (area(80.0, 120.0, 10.0), None),
            (area(200.0, 240.0, 10.0), None),
        ]);
        assert_eq!(mask_covered(&mut page, &covers), 2);
    }

    #[test]
    fn a_highlight_masks_only_ink_of_low_contrast() {
        let mut page = rendered();
        let covers = PageCovers::for_test(&[(area(40.0, 80.0, 10.0), Some([255, 255, 0]))]);
        assert_eq!(mask_covered(&mut page, &covers), 0);
        assert_eq!(pixel(&page, 41, 15), [0; 3]);
        let covers = PageCovers::for_test(&[(area(40.0, 80.0, 10.0), Some([0, 0, 80]))]);
        assert_eq!(mask_covered(&mut page, &covers), 1);
        assert_eq!(pixel(&page, 41, 15), [255; 3]);
    }

    #[test]
    fn a_mark_past_the_page_masks_what_is_on_it() {
        let mut page = rendered();
        let covers = PageCovers::for_test(&[([-1.0e30, -1.0e30, 1.0e30, 1.0e30], None)]);
        assert_eq!(mask_covered(&mut page, &covers), 1);
        assert!(page.pixels().iter().all(|&v| v == 255));
    }
}
