//! Linear-light area resampling for downscaled loads, fed one source row at a time.
//!
//! Every output pixel is the exact area average of the source pixels under it, taken in linear
//! light with RGB premultiplied by alpha, so shrinking keeps the brightness of fine detail such as
//! text (averaging sRGB bytes instead would make dark text bolder and light text thinner). The
//! filter is separable and runs down before across: each source row is added into one running sum
//! per source column with that row's single vertical weight, and the across-row taps run once per
//! finished output row, on those sums. The work per source pixel is then a table lookup, a
//! multiply and an add per channel in one straight loop, with no per-pixel weight and no branch,
//! and memory stays one row of sums plus the output.
//!
//! Sums are `f32`. Even an output row that gathers thousands of source rows stays far under one
//! 8-bit step of rounding; the tests sum 16 000 rows of one colour and get that colour back.

use crate::mips::{srgb_linear_table, srgb_tables};
use crate::{ImageError, MAX_SIDE};

/// Separable row-by-row linear-light area resampler.
///
/// Consumes source rows in order (`0..src_h`) and emits straight-alpha sRGB RGBA8 output rows
/// (`0..dst_h`), holding one row of per-column sums plus the `dst_w × dst_h × 4` output.
pub(crate) struct RowDownsampler {
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    /// Fed RGB rows with no alpha: three sums per source column. Otherwise four: RGB
    /// premultiplied by alpha, and alpha.
    opaque: bool,
    /// Horizontal taps per output column: the most any column needs, the others padded with zero
    /// weights, so the per-pixel loop has one fixed length.
    taps: usize,
    /// Per output column, the first source column it covers.
    col_first: Vec<u32>,
    /// Per output column, its width in source pixels (the exact sum of its weights).
    col_width: Vec<f32>,
    /// `taps` weights per output column, for source columns `col_first..col_first + taps`.
    weights: Vec<f32>,
    /// Per source column, the vertically weighted linear-light sums of the rows fed so far into
    /// the output row being built. `taps` more columns at the end stay zero, for the padded taps
    /// of the last output columns to read.
    sums: Vec<f32>,
    /// One straddling row's linear light, per source column, before its vertical weights.
    lin: Vec<f32>,
    /// The vertical weights of the rows in `sums`, added in the same order as each column's alpha
    /// sum, so an opaque picture divides by exactly what a fully opaque RGBA one would.
    row_weight: f32,
    /// `alpha_weight[a]`: straight alpha byte `a` as a fraction of one, times the current row's
    /// vertical weight. Entry 255 is the weight itself, so an opaque RGBA pixel adds exactly what
    /// the same RGB pixel adds.
    alpha_weight: [f32; 256],
    out: Vec<u8>,
    rows_fed: u32,
    cur_y: u32,
}

impl RowDownsampler {
    pub(crate) fn new(
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        opaque: bool,
    ) -> Result<Self, ImageError> {
        if src_w == 0
            || src_h == 0
            || dst_w == 0
            || dst_h == 0
            || dst_w > MAX_SIDE
            || dst_h > MAX_SIDE
        {
            return Err(ImageError(
                "image dimensions are invalid for scaling".into(),
            ));
        }
        let out_bytes = (dst_w as usize)
            .checked_mul(dst_h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| ImageError("scaled output buffer size overflow".into()))?;
        let mut out = Vec::new();
        out.try_reserve_exact(out_bytes)
            .map_err(|_| ImageError("image exceeds pixel budget".into()))?;
        let stride = if opaque { 3 } else { 4 };
        let (wf, nwf) = (f64::from(src_w), f64::from(dst_w));
        let spans: Vec<(f64, f64, u32, u32)> = (0..dst_w)
            .map(|x| {
                let x0 = (f64::from(x) * wf / nwf).min(wf);
                let x1 = if x + 1 == dst_w {
                    wf
                } else {
                    (f64::from(x + 1) * wf / nwf).min(wf)
                };
                (x0, x1, x0.floor() as u32, (x1.ceil() as u32).min(src_w))
            })
            .collect();
        let taps = spans
            .iter()
            .map(|&(_, _, first, end)| (end - first) as usize)
            .max()
            .unwrap_or(1);
        let mut weights = Vec::with_capacity(dst_w as usize * taps);
        for &(x0, x1, first, end) in &spans {
            for sx in first..first + taps as u32 {
                let w = if sx < end {
                    (f64::from(sx + 1).min(x1) - f64::from(sx).max(x0)).max(0.0)
                } else {
                    0.0
                };
                weights.push(w as f32);
            }
        }
        let sums_len = (src_w as usize + taps) * stride;
        let mut sums = Vec::new();
        sums.try_reserve_exact(sums_len)
            .map_err(|_| ImageError("image exceeds pixel budget".into()))?;
        sums.resize(sums_len, 0.0);
        Ok(Self {
            src_w,
            src_h,
            dst_w,
            dst_h,
            opaque,
            taps,
            col_first: spans.iter().map(|s| s.2).collect(),
            col_width: spans.iter().map(|s| (s.1 - s.0) as f32).collect(),
            weights,
            lin: sums.clone(),
            sums,
            row_weight: 0.0,
            alpha_weight: [0.0; 256],
            out,
            rows_fed: 0,
            cur_y: 0,
        })
    }

    /// Feeds one opaque sRGB RGB8 source row (`src_w * 3` bytes).
    pub(crate) fn push_rgb_row(&mut self, row: &[u8]) -> Result<(), ImageError> {
        if self.rows_fed >= self.src_h || row.len() != self.src_w as usize * 3 {
            return Err(ImageError("RGB row length or count mismatch".into()));
        }
        self.push(
            row,
            if self.opaque {
                [add_rgb::<true>, add_rgb::<false>]
            } else {
                [add_rgb_with_alpha::<true>, add_rgb_with_alpha::<false>]
            },
        );
        Ok(())
    }

    /// Feeds one straight-alpha sRGB RGBA8 source row (`src_w * 4` bytes). A downsampler made
    /// `opaque` keeps no alpha sums, so it takes RGB rows only.
    pub(crate) fn push_rgba_row(&mut self, row: &[u8]) -> Result<(), ImageError> {
        if self.opaque {
            return Err(ImageError("RGBA row fed to an opaque downsampler".into()));
        }
        if self.rows_fed >= self.src_h || row.len() != self.src_w as usize * 4 {
            return Err(ImageError("RGBA row length or count mismatch".into()));
        }
        self.push(row, [add_rgba::<true>, add_rgba::<false>]);
        Ok(())
    }

    /// Adds source row `rows_fed` into every output row it overlaps (one, or two when it straddles
    /// an output row's edge), emitting each output row once its last source row is in.
    ///
    /// A row that straddles an edge has its linear light taken once into `lin`, then added to
    /// both output rows with their weights; when the shrink is under 2x, as after a JPEG decoded
    /// at reduced size, nearly every row straddles.
    fn push(&mut self, row: &[u8], kernel: [Kernel; 2]) {
        let [add, store] = kernel;
        let lut = srgb_linear_table();
        let sy = self.rows_fed;
        self.rows_fed += 1;
        let (sy0, sy1) = (f64::from(sy), f64::from(sy + 1));
        let (hf, nhf) = (f64::from(self.src_h), f64::from(self.dst_h));
        let mut lin_ready = false;
        while self.cur_y < self.dst_h {
            let y0 = (f64::from(self.cur_y) * hf / nhf).min(hf);
            let y1 = if self.cur_y + 1 == self.dst_h {
                hf
            } else {
                (f64::from(self.cur_y + 1) * hf / nhf).min(hf)
            };
            if y0 >= sy1 {
                break;
            }
            let wy = (sy1.min(y1) - sy0.max(y0)).max(0.0) as f32;
            let completes = y1 <= sy1 || self.rows_fed == self.src_h;
            if wy > 0.0 {
                if !lin_ready && completes && y1 < sy1 {
                    self.set_alpha_weight(1.0);
                    store(&mut self.lin, row, 1.0, lut, &self.alpha_weight);
                    lin_ready = true;
                }
                if lin_ready {
                    for (s, &l) in self.sums.iter_mut().zip(&self.lin) {
                        *s += l * wy;
                    }
                } else {
                    self.set_alpha_weight(wy);
                    add(&mut self.sums, row, wy, lut, &self.alpha_weight);
                }
                self.row_weight += wy;
            }
            if completes {
                self.emit_row((y1 - y0) as f32);
                self.sums.fill(0.0);
                self.row_weight = 0.0;
                self.cur_y += 1;
            } else {
                break;
            }
        }
    }

    fn set_alpha_weight(&mut self, wy: f32) {
        if !self.opaque && self.alpha_weight[255] != wy {
            self.alpha_weight = std::array::from_fn(|a| a as f32 / 255.0 * wy);
            self.alpha_weight[255] = wy;
        }
    }

    /// Runs the horizontal taps over the column sums and appends one straight-alpha output row.
    fn emit_row(&mut self, y_span: f32) {
        let srgb = srgb_tables();
        let start = self.out.len();
        self.out.resize(start + self.dst_w as usize * 4, 0);
        let out = self.out[start..].as_chunks_mut::<4>().0;
        let taps = self.taps;
        let columns = self
            .col_first
            .iter()
            .zip(&self.col_width)
            .zip(self.weights.chunks_exact(taps));
        if self.opaque {
            let sums = self.sums.as_chunks::<3>().0;
            let row_weight = self.row_weight;
            for (px, ((&first, _), weights)) in out.iter_mut().zip(columns) {
                let mut s = [0.0f32; 4];
                for (p, &wx) in sums[first as usize..first as usize + taps]
                    .iter()
                    .zip(weights)
                {
                    s[0] += p[0] * wx;
                    s[1] += p[1] * wx;
                    s[2] += p[2] * wx;
                    s[3] += row_weight * wx;
                }
                let inv = if s[3] > 0.0 { 1.0 / s[3] } else { 0.0 };
                *px = [
                    srgb.encode_opaque(s[0] * inv),
                    srgb.encode_opaque(s[1] * inv),
                    srgb.encode_opaque(s[2] * inv),
                    255,
                ];
            }
        } else {
            let sums = self.sums.as_chunks::<4>().0;
            let y_span = y_span.max(f32::EPSILON);
            for (px, ((&first, &width), weights)) in out.iter_mut().zip(columns) {
                let mut s = [0.0f32; 4];
                for (p, &wx) in sums[first as usize..first as usize + taps]
                    .iter()
                    .zip(weights)
                {
                    s[0] += p[0] * wx;
                    s[1] += p[1] * wx;
                    s[2] += p[2] * wx;
                    s[3] += p[3] * wx;
                }
                // Rounds half up, as `f32::round` does on this non-negative value, without the
                // library call `round` costs on targets that lack a rounding instruction.
                let a = ((s[3] / (width.max(f32::EPSILON) * y_span)).clamp(0.0, 1.0) * 255.0 + 0.5)
                    as u8;
                *px = if a == 0 || s[3] <= 0.0 {
                    [0, 0, 0, 0]
                } else {
                    let inv = 1.0 / s[3];
                    [
                        srgb.encode_opaque(s[0] * inv),
                        srgb.encode_opaque(s[1] * inv),
                        srgb.encode_opaque(s[2] * inv),
                        a,
                    ]
                };
            }
        }
    }

    pub(crate) fn finish(self) -> Result<(u32, u32, Vec<u8>), ImageError> {
        let expected = self.dst_w as usize * self.dst_h as usize * 4;
        if self.rows_fed != self.src_h || self.cur_y != self.dst_h || self.out.len() != expected {
            return Err(ImageError(
                "incomplete image rows during scaled decode".into(),
            ));
        }
        Ok((self.dst_w, self.dst_h, self.out))
    }
}

/// Adds one source row into the column sums with vertical weight `wy`, or with `ADD` false
/// overwrites them: `lut` maps an sRGB byte to linear light, `alpha_weight` a straight alpha byte
/// to its share of `wy`.
type Kernel =
    fn(sums: &mut [f32], row: &[u8], wy: f32, lut: &[f32; 256], alpha_weight: &[f32; 256]);

#[inline(always)]
fn put<const ADD: bool>(sum: &mut f32, v: f32) {
    *sum = if ADD { *sum + v } else { v };
}

/// RGB8 into three sums per column.
fn add_rgb<const ADD: bool>(
    sums: &mut [f32],
    row: &[u8],
    wy: f32,
    lut: &[f32; 256],
    _: &[f32; 256],
) {
    for (s, &b) in sums.iter_mut().zip(row) {
        put::<ADD>(s, lut[usize::from(b)] * wy);
    }
}

/// RGB8 into four sums per column, as fully opaque pixels.
fn add_rgb_with_alpha<const ADD: bool>(
    sums: &mut [f32],
    row: &[u8],
    wy: f32,
    lut: &[f32; 256],
    _: &[f32; 256],
) {
    for (s, p) in sums
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(row.as_chunks::<3>().0)
    {
        put::<ADD>(&mut s[0], lut[usize::from(p[0])] * wy);
        put::<ADD>(&mut s[1], lut[usize::from(p[1])] * wy);
        put::<ADD>(&mut s[2], lut[usize::from(p[2])] * wy);
        put::<ADD>(&mut s[3], wy);
    }
}

/// Straight-alpha RGBA8 into four sums per column: RGB premultiplied by alpha in linear light.
fn add_rgba<const ADD: bool>(
    sums: &mut [f32],
    row: &[u8],
    _: f32,
    lut: &[f32; 256],
    alpha_weight: &[f32; 256],
) {
    for (s, p) in sums
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(row.as_chunks::<4>().0)
    {
        let aw = alpha_weight[usize::from(p[3])];
        put::<ADD>(&mut s[0], lut[usize::from(p[0])] * aw);
        put::<ADD>(&mut s[1], lut[usize::from(p[1])] * aw);
        put::<ADD>(&mut s[2], lut[usize::from(p[2])] * aw);
        put::<ADD>(&mut s[3], aw);
    }
}

/// Area-resamples a whole straight-alpha RGBA8 buffer, or an opaque RGB8 one when `opaque`, from
/// `(w × h)` to `(nw × nh)`, returning straight-alpha sRGB RGBA8.
pub(crate) fn downsample_buffer(
    w: u32,
    h: u32,
    src: &[u8],
    opaque: bool,
    nw: u32,
    nh: u32,
) -> Result<Vec<u8>, ImageError> {
    let mut resampler = RowDownsampler::new(w, h, nw, nh, opaque)?;
    let stride = if opaque { 3 } else { 4 };
    for row in src.chunks_exact(w as usize * stride) {
        if opaque {
            resampler.push_rgb_row(row)?;
        } else {
            resampler.push_rgba_row(row)?;
        }
    }
    Ok(resampler.finish()?.2)
}
