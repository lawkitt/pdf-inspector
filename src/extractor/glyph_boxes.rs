//! Where the glyphs of a run lie across the page, so that annotation covers
//! place its characters by their own advances (lawkitt/mdoc#1863): in a
//! proportional run (`WWWWWWWW 1234 iiiiiiiiiiii`) an equal share of the
//! run's width puts the digits where the `W`s are, and a mark drawn tight
//! over the digits misses them.
//!
//! A glyph's advance is the one the run's width already sums
//! (`compute_string_width_ts`): its width from the font's metrics times the
//! `Tf` size, plus the character spacing, plus the word spacing after a
//! single-byte space code, along the run's matrix and horizontal scaling.
//! Its box spans what it paints: its width, or its advance when its width
//! is zero (a space, a combining mark set with character spacing), from a
//! quarter of its em under its baseline to an em over it, as runs are
//! judged. A run whose font carries no width metrics records none, and its
//! characters keep their equal share; under an ActualText span such a show
//! records its codes' equal shares of its estimated advance instead
//! ([`estimate_glyphs`]), so every glyph the span paints is placed.
//!
//! Recorded only on a page with a covering mark, and decoded code by code
//! on a copy of the CMap decisions, so the text extracted is the same as on
//! any other page.

use std::collections::{HashMap, HashSet};

use lopdf::{Object, StringFormat};

use super::text_paint::RunPaint;
use crate::text_utils::expand_ligatures;
use crate::types::FontWidthInfo;

/// One glyph of a run: the text its code decodes to (empty when it is not
/// decoded, as under an ActualText span), the box of page space it paints,
/// and, under an ActualText span, whose shows may differ, its own paint.
/// The box is a quarter em under the baseline to an em over it in page y,
/// as an upright run is judged, or the same turned over for a glyph that
/// hangs under its baseline; a run set at another angle is judged along
/// its own baseline instead, from `baseline` and `up`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GlyphBox {
    pub(crate) text: String,
    pub(crate) left: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
    pub(crate) top: f32,
    /// Page x and y of the pen where the glyph starts and ends painting.
    pub(crate) baseline: [[f32; 2]; 2],
    /// The em in page units, as rendered along the matrix's y axis.
    pub(crate) em: f32,
    /// The em across the baseline, towards the side the glyph stands on,
    /// as `run_geometry` places a run's box: perpendicular to the
    /// baseline, as long as the y axis reaches across it.
    pub(crate) up: [f32; 2],
    /// `em` and `up` at the `Tf` size, when the font's scale shrank them:
    /// the whole font's `/FontBBox` says nothing of one glyph's own `d1`
    /// box, which may stand taller.
    pub(crate) nominal: Option<(f32, [f32; 2])>,
    pub(crate) paint: Option<RunPaint>,
    /// Whether the glyph surely stands on the side of `up`: not when its
    /// font is not upright ([`GlyphStand::upright`]).
    pub(crate) side_known: bool,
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

/// How a font's glyphs stand against its `Tf` size: a Type3 font's matrix
/// may scale them far from the em (`fonts::build_type3_scales`) and turn
/// them over (`fonts::build_type3_y_flips`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlyphStand {
    /// The em a glyph is judged at per unit of `Tf` size: the rendered em
    /// where a Type3 font's renders smaller, else the nominal one.
    pub(crate) scale: f32,
    /// Whether the font's matrix turns its glyphs over.
    pub(crate) flipped: bool,
    /// Whether the font's glyphs surely stand upright on a horizontal
    /// baseline, on the side the text matrix and size say: a font
    /// `fonts::build_upright_fonts` keeps, with no embedded program. Not
    /// so for an embedded program (its own `/FontMatrix` may turn its
    /// glyphs over, its outlines may lie under the baseline), a font with a
    /// `/FontMatrix` of its own, a vertical font, a descriptor or
    /// `/FontBBox` that cannot be read, a `/FontBBox` whose top is at most a
    /// quarter em, or a Type3 font (lawkitt/pdf-inspector#36).
    pub(crate) upright: bool,
}

impl GlyphStand {
    /// An upright font that renders its glyphs at the `Tf` size.
    #[cfg(test)]
    pub(crate) const PLAIN: GlyphStand = GlyphStand {
        scale: 1.0,
        flipped: false,
        upright: true,
    };

    /// How the glyphs of the font named `font` stand, from the Type3 fonts'
    /// `scales` and `flips` and the `upright` fonts.
    ///
    /// The scale comes from the whole font's `/FontBBox`, so a glyph may
    /// render smaller or larger than it says: one that says larger than
    /// the nominal em is judged at the nominal em, as before the scale, and
    /// one that says smaller is held at either em (lawkitt/pdf-inspector#36).
    /// A font not known to be upright is judged on both sides.
    pub(crate) fn of(
        font: &str,
        scales: &HashMap<String, f32>,
        flips: &HashSet<String>,
        upright: &HashSet<String>,
    ) -> GlyphStand {
        GlyphStand {
            scale: scales.get(font).copied().unwrap_or(1.0).min(1.0),
            flipped: flips.contains(font),
            upright: upright.contains(font),
        }
    }
}

/// Where a show's pen moves across the page, in the units of its run's
/// width.
#[derive(Clone, Copy)]
struct Baseline {
    /// Page x and y of the pen before the show's first glyph.
    origin: [f32; 2],
    /// Page x and y per unscaled text-space unit of advance: the horizontal
    /// scaling times the run matrix's `a` and `b`.
    step: [f32; 2],
    /// The em in page units: the rendered size along the matrix's y axis.
    em: f32,
    /// The em across the baseline, towards where the glyphs stand.
    up: [f32; 2],
    /// `em` and `up` at the `Tf` size, when the font's scale shrinks them.
    nominal: Option<(f32, [f32; 2])>,
    paint: Option<RunPaint>,
    side_known: bool,
}

impl Baseline {
    fn new(
        size: f32,
        stand: GlyphStand,
        combined: &[f32; 6],
        horizontal_scale: f32,
        paint: Option<RunPaint>,
    ) -> Self {
        let step = [
            horizontal_scale * combined[0],
            horizontal_scale * combined[1],
        ];
        // A negative size turns the glyphs around, and so does the font's
        // matrix: both turn them back.
        let turned = (size < 0.0) != stand.flipped;
        let stand_at = |scale: f32| {
            let rendered = size.abs() * scale.abs();
            let side = if turned { -rendered } else { rendered };
            (
                rendered * combined[2].hypot(combined[3]),
                glyph_up(step, [combined[2], combined[3]], side),
            )
        };
        let (em, up) = stand_at(stand.scale);
        Baseline {
            origin: [combined[4], combined[5]],
            step,
            em,
            up,
            nominal: (stand.scale.abs() < 1.0).then(|| stand_at(1.0)),
            paint,
            side_known: stand.upright,
        }
    }

    /// The box of a glyph painting `from..to` along the pen.
    fn glyph(&self, text: String, from: f32, to: f32) -> GlyphBox {
        let at = |pen: f32| {
            [
                self.origin[0] + pen * self.step[0],
                self.origin[1] + pen * self.step[1],
            ]
        };
        let (a, b) = (at(from), at(to));
        let [bottom, top] = page_extent([a, b], self.em, self.up);
        GlyphBox {
            text,
            left: a[0].min(b[0]),
            right: a[0].max(b[0]),
            bottom,
            top,
            baseline: [a, b],
            em: self.em,
            up: self.up,
            nominal: self.nominal,
            paint: self.paint,
            side_known: self.side_known,
        }
    }
}

/// Page y from a quarter `em` under a glyph's `baseline` to an `em` over
/// it, turned over when `up` points down the page.
fn page_extent([a, b]: [[f32; 2]; 2], em: f32, up: [f32; 2]) -> [f32; 2] {
    let (under, over) = if up[1] < 0.0 {
        (em, 0.25 * em)
    } else {
        (0.25 * em, em)
    };
    [a[1].min(b[1]) - under, a[1].max(b[1]) + over]
}

impl GlyphBox {
    /// The glyph at its `Tf` size, when its font's scale shrank it.
    pub(crate) fn at_nominal(&self) -> Option<GlyphBox> {
        let (em, up) = self.nominal?;
        let [bottom, top] = page_extent(self.baseline, em, up);
        Some(GlyphBox {
            bottom,
            top,
            em,
            up,
            nominal: None,
            ..self.clone()
        })
    }
}

/// The em across a baseline that steps by `step`, towards the side the
/// glyphs stand on, for a matrix whose y axis is `y_axis` and a rendered
/// size of `size` (see `run_geometry`): perpendicular to the baseline, the
/// side the y axis points to (the other one for a negative size, which
/// turns the glyphs around), as long as `size` times what the y axis
/// reaches across it. A baseline that goes nowhere takes the y axis itself,
/// turned around for a negative size (lawkitt/pdf-inspector#36).
fn glyph_up(step: [f32; 2], y_axis: [f32; 2], size: f32) -> [f32; 2] {
    let length = step[0].hypot(step[1]);
    if length.is_nan() || length <= f32::EPSILON {
        return [size * y_axis[0], size * y_axis[1]];
    }
    let across = [-step[1] / length, step[0] / length];
    let reach = y_axis[0] * across[0] + y_axis[1] * across[1];
    let reach = if reach.abs() > f32::EPSILON {
        reach
    } else {
        y_axis[0].hypot(y_axis[1])
    };
    let side = if size < 0.0 { -1.0 } else { 1.0 };
    let em = side * size.abs() * reach;
    [em * across[0], em * across[1]]
}

/// The pen of one show operator.
#[derive(Clone, Copy)]
pub(crate) struct GlyphPen<'a> {
    font: &'a FontWidthInfo,
    size: f32,
    char_spacing: f32,
    word_spacing: f32,
    line: Baseline,
}

impl<'a> GlyphPen<'a> {
    /// The pen of a run shown with `font` at `size`, its glyphs standing as
    /// `stand` says, with `Tc` and `Tw` of `spacing`, through `combined`
    /// (the text matrix, its rise applied, times the CTM) and
    /// `horizontal_scale`; `None` for a font written top to bottom only (a
    /// `-V` CMap of Adobe's), whose glyphs advance down the page. A font
    /// that may be written either way (see
    /// [`crate::types::VerticalMetrics::horizontal_too`]) keeps its pen, as a
    /// font written left to right. The glyphs advance by `size` and stand
    /// as tall as they render.
    pub(crate) fn new(
        font: &'a FontWidthInfo,
        size: f32,
        stand: GlyphStand,
        spacing: [f32; 2],
        combined: &[f32; 6],
        horizontal_scale: f32,
    ) -> Option<Self> {
        font.vertical
            .as_ref()
            .is_none_or(|vertical| vertical.horizontal_too)
            .then(|| Self::across(font, size, stand, spacing, combined, horizontal_scale))
    }

    /// The pen of [`GlyphPen::new`], laid out left to right whichever way
    /// `font` is written.
    fn across(
        font: &'a FontWidthInfo,
        size: f32,
        stand: GlyphStand,
        [char_spacing, word_spacing]: [f32; 2],
        combined: &[f32; 6],
        horizontal_scale: f32,
    ) -> Self {
        GlyphPen {
            font,
            size,
            char_spacing,
            word_spacing,
            line: Baseline::new(size, stand, combined, horizontal_scale, None),
        }
    }

    /// The pen with each glyph's box carrying `paint`.
    pub(crate) fn painted(mut self, paint: RunPaint) -> Self {
        self.line.paint = Some(paint);
        self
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
            // Word spacing applies to the single-byte code 32 only, never
            // to a two-byte code (ISO 32000-1, 9.3.3).
            let (key, space) = if self.font.is_cid {
                (u16::from_be_bytes([code[0], code[1]]), false)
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
            let text = decode
                .as_mut()
                .and_then(|decode| {
                    decode(&Object::String(code.to_vec(), StringFormat::Literal))
                        .map(|(text, _)| expand_ligatures(&text))
                })
                .unwrap_or_default();
            out.push(self.line.glyph(text, pen, pen + paints));
            pen += advance;
        }
    }
}

/// Append the boxes of the `codes` glyphs `raw` paints under an ActualText
/// span, each in `paint`: measured when `font` has width metrics, down the
/// page from `offset` (see [`vertical_glyphs`]) when it may be written top
/// to bottom, and left to right as well when that is in doubt, else an
/// equal share of `advance_ts`, the show's estimated advance (see
/// [`estimate_glyphs`]). `spacing` is `Tc` and `Tw`; the glyphs stand at
/// `size` as `stand` says.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_span_show(
    font: Option<&FontWidthInfo>,
    raw: &[u8],
    codes: usize,
    advance_ts: f32,
    (size, stand): (f32, GlyphStand),
    spacing: [f32; 2],
    combined: &[f32; 6],
    horizontal_scale: f32,
    paint: RunPaint,
    offset: [f32; 2],
    out: &mut Vec<GlyphBox>,
) {
    if let Some(font) = font.filter(|font| font.vertical.is_some()) {
        let line = ((size, stand), combined, horizontal_scale, paint);
        vertical_glyphs(font, raw, line, (offset, spacing[0]), out);
        if font
            .vertical
            .as_ref()
            .is_some_and(|vertical| vertical.horizontal_too)
        {
            let pen = GlyphPen::across(font, size, stand, spacing, combined, horizontal_scale);
            pen.painted(paint).measure(raw, 0.0, None, out);
        }
        return;
    }
    match font
        .and_then(|font| GlyphPen::new(font, size, stand, spacing, combined, horizontal_scale))
    {
        Some(pen) => pen.painted(paint).measure(raw, 0.0, None, out),
        None => estimate_glyphs(
            codes,
            advance_ts,
            (size, stand),
            combined,
            horizontal_scale,
            paint,
            out,
        ),
    }
}

/// Where text written top to bottom has carried the pen, from one show to
/// the next, so a span's glyphs lie where a viewer draws them
/// (lawkitt/pdf-inspector#36). The text matrix moves along x after each
/// show, as for any font, so the run's other measures keep their place;
/// this keeps how far that leaves it from where a viewer's pen stands,
/// down the page, for the text matrix it was left at. A `BT`, `Td`, `TD`,
/// `Tm`, `T*`, `'` or `"` starts afresh (see [`VerticalPen::restart`]), as
/// does any other text matrix.
#[derive(Debug, Default)]
pub(crate) struct VerticalPen {
    left_at: Option<([f32; 6], [f32; 2])>,
}

impl VerticalPen {
    /// The text-space offset from `text_matrix`'s origin to where a font
    /// written top to bottom paints its next glyph.
    pub(crate) fn offset(&self, text_matrix: &[f32; 6]) -> [f32; 2] {
        match self.left_at {
            Some((at, offset)) if at == *text_matrix => offset,
            _ => [0.0, 0.0],
        }
    }

    /// Note a show in `font` that moved the text matrix from `before` to
    /// `after`, `across` along x (text space, scaled), while a viewer's pen
    /// moved `down` (text space; see [`vertical_advance_ts`]). A font
    /// written left to right moves both alike.
    /// Start afresh at the text matrix's origin: the text position was set.
    pub(crate) fn restart(&mut self) {
        self.left_at = None;
    }

    /// Note a show of `raw` in `font` at `size` with `char_spacing` that
    /// moved the text matrix from `before` to `after`, `across` along x
    /// (text space, scaled); see [`VerticalPen::moved`].
    pub(crate) fn shown(
        &mut self,
        (font, raw): (Option<&FontWidthInfo>, Option<&[u8]>),
        (size, char_spacing): (f32, f32),
        moved: (&[f32; 6], &[f32; 6]),
        across: f32,
    ) {
        let down = match (font, raw) {
            (Some(font), Some(raw)) => vertical_advance_ts(font, raw, size, char_spacing),
            _ => 0.0,
        };
        self.moved(font, moved, across, down);
    }

    pub(crate) fn moved(
        &mut self,
        font: Option<&FontWidthInfo>,
        (before, after): (&[f32; 6], &[f32; 6]),
        across: f32,
        down: f32,
    ) {
        let [x, y] = self.offset(before);
        let offset = match font.is_some_and(|font| font.vertical.is_some()) {
            true => [x - across, y - down],
            false => [x, y],
        };
        self.left_at = Some((*after, offset));
    }
}

/// How far `raw` moves the pen down the page in `font` written top to
/// bottom at `size`, less `char_spacing` a glyph: text space, unscaled.
pub(crate) fn vertical_advance_ts(
    font: &FontWidthInfo,
    raw: &[u8],
    size: f32,
    char_spacing: f32,
) -> f32 {
    vertical_advances(font, raw, size)
        .map(|(_, down)| down - char_spacing)
        .sum()
}

/// The code of each glyph `raw` shows in `font` and its advance down the
/// page at `size` (`/W2`, `/DW2`), text space; none when `font` is
/// written left to right.
fn vertical_advances<'a>(
    font: &'a FontWidthInfo,
    raw: &'a [u8],
    size: f32,
) -> impl Iterator<Item = (u16, f32)> + 'a {
    let code_len = if font.is_cid { 2 } else { 1 };
    font.vertical.iter().flat_map(move |vertical| {
        raw.chunks_exact(code_len).map(move |code| {
            let key = match *code {
                [high, low] => u16::from_be_bytes([high, low]),
                [byte] => u16::from(byte),
                _ => 0,
            };
            let advance = vertical
                .advances
                .get(&key)
                .copied()
                .unwrap_or(vertical.default_advance);
            (key, advance * font.units_scale * size)
        })
    })
}

/// Append the boxes of the glyphs `raw` shows in `font`, written top to
/// bottom, at `size` through `combined` and `horizontal_scale`, carrying
/// `paint`: from `offset`, the text-space offset from `combined`'s origin
/// where the span's earlier shows left the pen (see [`VerticalPen`]), the
/// pen steps down the page by each glyph's advance (`/W2`, `/DW2`) less
/// `char_spacing`, and each glyph fills a cell as wide as its width, or the
/// em when it has none, centred on the pen, and as tall as its advance
/// (lawkitt/pdf-inspector#36). Each is judged on both sides of a baseline
/// set so its box centres on that cell.
fn vertical_glyphs(
    font: &FontWidthInfo,
    raw: &[u8],
    ((size, stand), combined, horizontal_scale, paint): (
        (f32, GlyphStand),
        &[f32; 6],
        f32,
        RunPaint,
    ),
    ([across_from, down_from], char_spacing): ([f32; 2], f32),
    out: &mut Vec<GlyphBox>,
) {
    let stand = GlyphStand {
        upright: false,
        ..stand
    };
    // Text space down the page from `combined`'s origin, unscaled.
    let mut pen = -down_from;
    for (key, down) in vertical_advances(font, raw, size) {
        let width = f32::from(font.widths.get(&key).copied().unwrap_or(font.default_width))
            * font.units_scale
            * size;
        let across = if width != 0.0 { width } else { size };
        // A judged box reaches a quarter em under its baseline and an em
        // over it: its middle is 0.375 em over the baseline.
        let baseline = -(pen + 0.5 * down) - 0.375 * size;
        let left = across_from - 0.5 * across * horizontal_scale;
        let mut cell = *combined;
        cell[4] += left * combined[0] + baseline * combined[2];
        cell[5] += left * combined[1] + baseline * combined[3];
        let line = Baseline::new(size, stand, &cell, horizontal_scale, Some(paint));
        out.push(line.glyph(String::new(), 0.0, across));
        pen += down - char_spacing;
    }
}

/// Append the boxes of `codes` glyphs a show paints with no width metrics
/// for its font: each an equal share of the
/// show's estimated advance `advance_ts` (text space, unscaled) through
/// `combined` and `horizontal_scale`, carrying `paint`. Under an ActualText
/// span, so that a mark over such a glyph still takes the replacement.
pub(crate) fn estimate_glyphs(
    codes: usize,
    advance_ts: f32,
    (size, stand): (f32, GlyphStand),
    combined: &[f32; 6],
    horizontal_scale: f32,
    paint: RunPaint,
    out: &mut Vec<GlyphBox>,
) {
    let line = Baseline::new(size, stand, combined, horizontal_scale, Some(paint));
    let share = advance_ts / codes.max(1) as f32;
    for i in 0..codes {
        let from = i as f32 * share;
        out.push(line.glyph(String::new(), from, from + share));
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
            vertical: None,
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
        let pen =
            GlyphPen::new(&font, 10.0, GlyphStand::PLAIN, [1.0, 2.0], &combined, 1.0).unwrap();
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
        let pen =
            GlyphPen::new(&font, 10.0, GlyphStand::PLAIN, [0.0, 0.0], &combined, 1.0).unwrap();
        let boxes = boxes_of(b"Wi", pen);
        assert!((boxes[0].left - 190.56).abs() < 1e-3 && boxes[0].right == 200.0);
        assert!((boxes[1].left - 188.34).abs() < 1e-3);
        // A quarter em under the baseline to an em over it.
        assert!(boxes[0].bottom == 697.5 && boxes[0].top == 710.0);
    }

    #[test]
    fn a_glyph_stands_across_its_baseline_on_the_y_axis_side() {
        let font = helvetica_ish();
        let up = |combined: [f32; 6], size: f32, scale: f32| {
            let pen = GlyphPen::new(&font, size, GlyphStand::PLAIN, [0.0, 0.0], &combined, scale)
                .unwrap();
            boxes_of(b"W", pen)[0].up
        };
        // Upright, mirrored by `Tz` or the matrix: over the baseline.
        assert_eq!(up([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 10.0, 1.0), [0.0, 10.0]);
        assert_eq!(up([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 10.0, -1.0), [0.0, 10.0]);
        assert_eq!(up([-1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 10.0, 1.0), [0.0, 10.0]);
        // Up the page: to the left of it; a negative size turns it around.
        assert_eq!(up([0.0, 1.0, -1.0, 0.0, 0.0, 0.0], 10.0, 1.0), [-10.0, 0.0]);
        assert_eq!(up([0.0, 1.0, -1.0, 0.0, 0.0, 0.0], -10.0, 1.0), [10.0, 0.0]);
        // Sheared: across the baseline, as far as the y axis reaches.
        assert_eq!(up([0.0, 1.0, 1.0, 0.25, 0.0, 0.0], 10.0, 1.0), [10.0, 0.0]);
    }

    #[test]
    fn a_two_byte_code_32_takes_no_word_spacing() {
        let mut font = helvetica_ish();
        font.is_cid = true;
        font.widths = [(32u16, 250u16), (65, 500)].into_iter().collect();
        let combined = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let pen =
            GlyphPen::new(&font, 10.0, GlyphStand::PLAIN, [0.0, 5.0], &combined, 1.0).unwrap();
        let mut out = Vec::new();
        pen.measure(&[0, 32, 0, 65], 0.0, None, &mut out);
        // The space paints 2.5 and the A starts right after it.
        assert!((out[1].left - 2.5).abs() < 1e-3);
    }

    #[test]
    fn a_show_with_no_metrics_shares_its_estimated_advance() {
        let paint = RunPaint {
            fill_color: Some([255, 0, 0]),
            stroke_color: None,
            render_mode: 0,
        };
        // Two lines apart: the second show's boxes sit on its own baseline.
        let mut out = Vec::new();
        estimate_glyphs(
            4,
            20.0,
            (10.0, GlyphStand::PLAIN),
            &[1.0, 0.0, 0.0, 1.0, 50.0, 670.0],
            1.0,
            paint,
            &mut out,
        );
        assert_eq!(out.len(), 4);
        assert!(out[3].left == 65.0 && out[3].right == 70.0);
        assert!(out[0].bottom == 667.5 && out[0].top == 680.0);
        assert_eq!(out[2].paint, Some(paint));
    }

    fn glyph(text: &str, left: f32, right: f32) -> GlyphBox {
        GlyphBox {
            text: text.into(),
            left,
            right,
            bottom: 0.0,
            top: 10.0,
            baseline: [[left, 0.0], [right, 0.0]],
            em: 10.0,
            up: [0.0, 10.0],
            paint: None,
            side_known: true,
            nominal: None,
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
