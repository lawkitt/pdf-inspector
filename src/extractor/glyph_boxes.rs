//! Where the glyphs of a run lie across the page, so that annotation covers
//! place its characters by their own advances (lawkitt/mdoc#1863): in a
//! proportional run (`WWWWWWWW 1234 iiiiiiiiiiii`) an equal share of the
//! run's width puts the digits where the `W`s are, and a mark drawn tight
//! over the digits misses them.
//!
//! A glyph's advance is the one the run's width already sums
//! (`compute_string_width_ts`): its width from the font's metrics times the
//! `Tf` size, plus the character spacing, plus the word spacing after a
//! space code, along the run's matrix and horizontal scaling. Its box spans
//! what it paints: its width, or its advance when its width is zero (a
//! space, a combining mark set with character spacing). A run whose font
//! carries no width metrics records none, and its characters keep their
//! equal share.
//!
//! Recorded only on a page with a covering mark, and decoded code by code
//! on a copy of the CMap decisions, so the text extracted is the same as on
//! any other page.

use std::collections::HashMap;

use lopdf::{Object, StringFormat};

use crate::text_utils::expand_ligatures;
use crate::types::FontWidthInfo;

/// One glyph of a run: the text its code decodes to (empty when it is not
/// decoded, as under an ActualText span) and the stretch of page x it
/// paints.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GlyphBox {
    pub(crate) text: String,
    pub(crate) left: f32,
    pub(crate) right: f32,
}

/// The glyph boxes of the items that carry them, by item index.
pub(crate) type ItemGlyphs = HashMap<usize, Vec<GlyphBox>>;

/// Rebase `glyphs`, recorded for items of their own, onto a caller's items
/// after `base` others.
pub(crate) fn append_glyphs(into: &mut ItemGlyphs, glyphs: ItemGlyphs, base: usize) {
    into.extend(
        glyphs
            .into_iter()
            .map(|(index, boxes)| (index + base, boxes)),
    );
}

/// Decodes one code to its text (and whether legacy symbol cleanup changed
/// a character, which glyph boxes ignore).
pub(crate) type DecodeCode<'d> = dyn FnMut(&Object) -> Option<(String, bool)> + 'd;

/// The pen of one show operator, in the units of its run's width.
#[derive(Clone, Copy)]
pub(crate) struct GlyphPen<'a> {
    font: &'a FontWidthInfo,
    size: f32,
    char_spacing: f32,
    word_spacing: f32,
    /// Page x of the pen before the operator's first glyph.
    origin_x: f32,
    /// Page x per unscaled text-space unit of advance: the horizontal
    /// scaling times the run matrix's `a`.
    step: f32,
}

impl<'a> GlyphPen<'a> {
    /// The pen of a run shown with `font` at `size` through `combined` (the
    /// text matrix, its rise applied, times the CTM) and `horizontal_scale`;
    /// `None` for a font written top to bottom, whose glyphs advance down
    /// the page.
    pub(crate) fn new(
        font: &'a FontWidthInfo,
        size: f32,
        char_spacing: f32,
        word_spacing: f32,
        combined: &[f32; 6],
        horizontal_scale: f32,
    ) -> Option<Self> {
        (font.wmode == 0).then_some(GlyphPen {
            font,
            size,
            char_spacing,
            word_spacing,
            origin_x: combined[4],
            step: horizontal_scale * combined[0],
        })
    }

    /// Append the boxes of the glyphs `raw` shows from `start_ts` (text
    /// space, unscaled) into the run, each decoded by `decode` when given.
    pub(crate) fn measure(
        &self,
        raw: &[u8],
        start_ts: f32,
        mut decode: Option<&mut DecodeCode<'_>>,
        out: &mut Vec<GlyphBox>,
    ) {
        let code_len = if self.font.is_cid { 2 } else { 1 };
        let mut pen = start_ts;
        for code in raw.chunks_exact(code_len) {
            let (key, space) = if self.font.is_cid {
                let cid = u16::from_be_bytes([code[0], code[1]]);
                (cid, cid == 32)
            } else {
                (u16::from(code[0]), code[0] == b' ')
            };
            let width = f32::from(
                self.font
                    .widths
                    .get(&key)
                    .copied()
                    .unwrap_or(self.font.default_width),
            ) * self.font.units_scale
                * self.size;
            let advance = width + self.char_spacing + if space { self.word_spacing } else { 0.0 };
            let paints = if width != 0.0 { width } else { advance };
            let (a, b) = (
                self.origin_x + pen * self.step,
                self.origin_x + (pen + paints) * self.step,
            );
            let text = decode
                .as_mut()
                .and_then(|decode| {
                    decode(&Object::String(code.to_vec(), StringFormat::Literal))
                        .map(|(text, _)| expand_ligatures(&text))
                })
                .unwrap_or_default();
            out.push(GlyphBox {
                text,
                left: a.min(b),
                right: a.max(b),
            });
            pen += advance;
        }
    }
}

/// Where each character of `text` lies across the page, from the boxes of
/// the glyphs it was decoded from: a glyph's characters share its box, and
/// whitespace added since (a word gap read from the spacing, a word space
/// handed on by the next run) takes no room. `None` when `text` is not the
/// glyphs' text, in their order or reversed (a right-to-left run read back
/// into logical order), with whitespace added or dropped.
pub(crate) fn char_boxes(text: &str, glyphs: &[GlyphBox]) -> Option<Vec<[f32; 2]>> {
    let mut decoded: Vec<(char, [f32; 2])> = Vec::new();
    for glyph in glyphs {
        let count = glyph.text.chars().count();
        let share = (glyph.right - glyph.left) / count.max(1) as f32;
        for (i, c) in glyph.text.chars().enumerate() {
            let left = glyph.left + i as f32 * share;
            decoded.push((c, [left, left + share]));
        }
    }
    let text: Vec<char> = text.chars().collect();
    align(&text, decoded.iter().copied()).or_else(|| align(&text, decoded.iter().rev().copied()))
}

fn align(text: &[char], decoded: impl Iterator<Item = (char, [f32; 2])>) -> Option<Vec<[f32; 2]>> {
    let mut decoded = decoded.peekable();
    let mut boxes: Vec<[f32; 2]> = Vec::with_capacity(text.len());
    for &c in text {
        loop {
            match decoded.peek() {
                Some(&(d, place)) if d == c => {
                    boxes.push(place);
                    decoded.next();
                    break;
                }
                _ if c.is_whitespace() => {
                    let at = boxes
                        .last()
                        .map(|b| b[1])
                        .or_else(|| decoded.peek().map(|&(_, b)| b[0]))?;
                    boxes.push([at, at]);
                    break;
                }
                Some(&(d, _)) if d.is_whitespace() => {
                    decoded.next();
                }
                _ => return None,
            }
        }
    }
    decoded.all(|(d, _)| d.is_whitespace()).then_some(boxes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn helvetica_ish() -> FontWidthInfo {
        let widths = [(b'W', 944u16), (b'i', 222), (b' ', 278), (b'1', 556)]
            .into_iter()
            .map(|(code, width)| (u16::from(code), width))
            .collect();
        FontWidthInfo {
            widths,
            default_width: 500,
            space_width: 278,
            is_cid: false,
            units_scale: 0.001,
            wmode: 0,
        }
    }

    fn boxes_of(raw: &[u8], pen: GlyphPen<'_>) -> Vec<GlyphBox> {
        let mut decode = |code: &Object| match code {
            Object::String(bytes, _) => Some((String::from_utf8_lossy(bytes).into_owned(), false)),
            _ => None,
        };
        let mut out = Vec::new();
        pen.measure(raw, 0.0, Some(&mut decode), &mut out);
        out
    }

    #[test]
    fn glyphs_take_their_own_advances_with_the_spacing_after_them() {
        let font = helvetica_ish();
        let combined = [1.0, 0.0, 0.0, 1.0, 100.0, 700.0];
        let pen = GlyphPen::new(&font, 10.0, 1.0, 2.0, &combined, 1.0).unwrap();
        let boxes = boxes_of(b"Wi 1", pen);
        let spans: Vec<(&str, f32, f32)> = boxes
            .iter()
            .map(|g| (g.text.as_str(), g.left, g.right))
            .collect();
        // W: 9.44 wide, then 1 of Tc; i: 2.22, then 1; the space 2.78,
        // then 1 and 2 of Tw; 1: 5.56.
        let expected = [
            ("W", 100.0, 109.44),
            ("i", 110.44, 112.66),
            (" ", 113.66, 116.44),
            ("1", 119.44, 125.0),
        ];
        for ((text, left, right), (t, l, r)) in spans.into_iter().zip(expected) {
            assert_eq!(text, t);
            assert!(
                (left - l).abs() < 1e-3 && (right - r).abs() < 1e-3,
                "{text}"
            );
        }
    }

    #[test]
    fn a_mirrored_pen_places_glyphs_towards_minus_x() {
        let font = helvetica_ish();
        let combined = [-1.0, 0.0, 0.0, 1.0, 200.0, 700.0];
        let pen = GlyphPen::new(&font, 10.0, 0.0, 0.0, &combined, 1.0).unwrap();
        let boxes = boxes_of(b"Wi", pen);
        assert!((boxes[0].left - 190.56).abs() < 1e-3 && boxes[0].right == 200.0);
        assert!((boxes[1].left - 188.34).abs() < 1e-3);
    }

    fn glyph(text: &str, left: f32, right: f32) -> GlyphBox {
        GlyphBox {
            text: text.into(),
            left,
            right,
        }
    }

    #[test]
    fn characters_follow_their_glyphs_through_added_whitespace() {
        let glyphs = [glyph("ab", 0.0, 10.0), glyph("c", 12.0, 14.0)];
        assert_eq!(
            char_boxes("ab c ", &glyphs),
            Some(vec![
                [0.0, 5.0],
                [5.0, 10.0],
                [10.0, 10.0],
                [12.0, 14.0],
                [14.0, 14.0]
            ])
        );
        // Read back into logical order.
        assert_eq!(
            char_boxes("cba", &glyphs),
            Some(vec![[12.0, 14.0], [5.0, 10.0], [0.0, 5.0]])
        );
        // Not the glyphs' text: no places.
        assert_eq!(char_boxes("abd", &glyphs), None);
        assert_eq!(char_boxes("ab", &glyphs), None);
    }
}
