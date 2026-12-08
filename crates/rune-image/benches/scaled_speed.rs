//! Timed scaled loads on generated pictures: a long text-heavy screenshot PNG (3440 x 15850), a
//! 12 MP photo JPEG (4032 x 3024), and 8000 x 8000 versions of both, each scaled to fit 1000 and
//! 2000 px. Every stage runs three times and the middle time is printed, with the scaled result's
//! difference from the all-`f64` area filter the scaled load used before its `f32` kernel.
//!
//! `cargo bench -p rune-image --bench scaled_speed [-- only=<case text>] [-- runs=<n>] [-- sizes]`
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use rune_core::time::now;
use rune_image::{ImageCache, ImageLimits};

/// xorshift64*: a small deterministic generator so every run draws the same pictures.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `0..n`.
    fn below(&mut self, n: u32) -> u32 {
        (((self.next() >> 32) * u64::from(n)) >> 32) as u32
    }

    /// Uniform in `0.0..1.0`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Anti-aliased glyph coverage masks, `GLYPH_H` rows tall, each built from two to four strokes
/// between letter-like anchor points so text edges carry the grey ramps real text has.
const GLYPH_H: usize = 24;

struct Glyph {
    w: usize,
    mask: Vec<u8>,
}

fn glyph_masks(rng: &mut Rng) -> Vec<Glyph> {
    (0..96)
        .map(|_| {
            let w = 10 + rng.below(9) as usize;
            let tall = rng.below(3) == 0;
            let top = if tall { 1.0 } else { 7.0 };
            let ys = [top, (top + 19.0) / 2.0, 19.0];
            let xs = [1.5, w as f32 / 2.0, w as f32 - 2.5];
            let strokes: Vec<[f32; 4]> = (0..2 + rng.below(3))
                .map(|_| {
                    let a = (xs[rng.below(3) as usize], ys[rng.below(3) as usize]);
                    let b = (xs[rng.below(3) as usize], ys[rng.below(3) as usize]);
                    [a.0, a.1, b.0, b.1]
                })
                .collect();
            let mut mask = vec![0u8; w * GLYPH_H];
            for y in 0..GLYPH_H {
                for x in 0..w {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dist = strokes
                        .iter()
                        .map(|s| segment_distance(px, py, *s))
                        .fold(f32::INFINITY, f32::min);
                    // A 2.4 px stroke with a one-pixel anti-aliased edge.
                    let cover = (1.7 - dist).clamp(0.0, 1.0);
                    mask[y * w + x] = (cover * 255.0).round() as u8;
                }
            }
            Glyph { w, mask }
        })
        .collect()
}

fn segment_distance(px: f32, py: f32, [ax, ay, bx, by]: [f32; 4]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (cx, cy) = (ax + t * dx - px, ay + t * dy - py);
    (cx * cx + cy * cy).sqrt()
}

/// Glyph shapes and a vocabulary of words spelled with them.
struct Font {
    glyphs: Vec<Glyph>,
    words: Vec<Vec<usize>>,
}

impl Font {
    fn new(rng: &mut Rng) -> Self {
        let glyphs = glyph_masks(rng);
        let words = (0..400)
            .map(|_| {
                (0..1 + rng.below(9))
                    .map(|_| rng.below(glyphs.len() as u32) as usize)
                    .collect()
            })
            .collect();
        Self { glyphs, words }
    }
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn fill(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3]) {
        for y in y0..y1.min(self.h) {
            for x in x0..x1.min(self.w) {
                let i = (y * self.w + x) * 4;
                self.px[i..i + 3].copy_from_slice(&c);
            }
        }
    }

    /// Composites `fg` over the canvas with 8-bit `cover`, as a text renderer does in sRGB.
    fn blend(&mut self, x: usize, y: usize, fg: [u8; 3], cover: u8) {
        if cover == 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = (y * self.w + x) * 4;
        let a = u32::from(cover);
        for (dst, &src) in self.px[i..i + 3].iter_mut().zip(&fg) {
            *dst = ((u32::from(*dst) * (255 - a) + u32::from(src) * a + 127) / 255) as u8;
        }
    }

    /// Writes words from `x0` until `x1` with the glyph box's top at `y`. Words come from a fixed
    /// vocabulary, the first ones far more often, so words repeat the way they do in real text.
    fn text_line(
        &mut self,
        font: &Font,
        rng: &mut Rng,
        x0: usize,
        x1: usize,
        y: usize,
        fg: [u8; 3],
    ) {
        let mut x = x0;
        loop {
            let rank = rng.below(font.words.len() as u32) + 1;
            let word = &font.words[rng.below(rank) as usize];
            let width: usize = word.iter().map(|&g| font.glyphs[g].w + 1).sum();
            if x + width > x1 {
                break;
            }
            for &g in word {
                let g = &font.glyphs[g];
                for gy in 0..GLYPH_H {
                    for gx in 0..g.w {
                        self.blend(x + gx, y + gy, fg, g.mask[gy * g.w + gx]);
                    }
                }
                x += g.w + 1;
            }
            x += 9;
        }
    }

    /// A photo shown inside the page: smooth colour ramps, as a downscaled photo looks.
    fn photo_block(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, rng: &mut Rng) {
        let base = [
            rng.below(200) as f32,
            rng.below(200) as f32,
            rng.below(200) as f32,
        ];
        for y in y0..y1.min(self.h) {
            for x in x0..x1.min(self.w) {
                let t = (x - x0) as f32 / (x1 - x0) as f32;
                let s = (y - y0) as f32 / (y1 - y0) as f32;
                let i = (y * self.w + x) * 4;
                for (c, &b) in base.iter().enumerate() {
                    let v =
                        b + 50.0 * (t * 3.1 + c as f32).sin() * s + 12.0 * (x as f32 * 0.07).sin();
                    self.px[i + c] = v.clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// An opaque RGBA screenshot of a long text-heavy page at 2x: a sidebar of items, paragraphs of
/// anti-aliased text with links, code blocks, button rows and the odd photo.
fn screenshot_rgba(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let font = Font::new(&mut rng);
    let mut c = Canvas {
        w: w as usize,
        h: h as usize,
        px: vec![255; w as usize * h as usize * 4],
    };
    let sidebar = (c.w / 6).min(560);
    c.fill(0, 0, sidebar, c.h, [243, 243, 245]);
    c.fill(sidebar, 0, sidebar + 2, c.h, [222, 222, 226]);
    // The sidebar's list ends after a screenful; a long capture scrolls on past it.
    let mut y = 40;
    while y + 40 < c.h.min(2400) {
        let end = sidebar.saturating_sub(40 + rng.below(160) as usize);
        c.text_line(&font, &mut rng, 40, end, y, [60, 60, 67]);
        y += 64;
    }
    // A reading column 1500 px wide (750 pt at 2x), as a document or chat window lays out text.
    let left = sidebar + 80;
    let right = (left + 1500).min(c.w.saturating_sub(80));
    let mut y = 60;
    while y + 700 < c.h {
        match rng.below(12) {
            0 => {
                let lines = 4 + rng.below(12) as usize;
                c.fill(left, y, right, y + lines * 34 + 32, [246, 248, 250]);
                let palette = [
                    [36, 41, 47],
                    [207, 34, 46],
                    [5, 80, 174],
                    [17, 99, 41],
                    [130, 80, 223],
                ];
                for line in 0..lines {
                    let indent = 24 + 32 * rng.below(4) as usize;
                    let fg = palette[rng.below(palette.len() as u32) as usize];
                    let end = right.saturating_sub(24 + rng.below(800) as usize);
                    c.text_line(&font, &mut rng, left + indent, end, y + 16 + line * 34, fg);
                }
                y += lines * 34 + 72;
            }
            1 => {
                let bh = 300 + rng.below(300) as usize;
                let bw = (right - left).min(600 + rng.below(800) as usize);
                c.photo_block(left, y, left + bw, y + bh, &mut rng);
                y += bh + 40;
            }
            2 => {
                let mut x = left;
                for _ in 0..1 + rng.below(4) {
                    let bw = 160 + rng.below(160) as usize;
                    c.fill(x, y, x + bw, y + 56, [0, 102, 204]);
                    c.text_line(
                        &font,
                        &mut rng,
                        x + 24,
                        x + bw - 24,
                        y + 16,
                        [255, 255, 255],
                    );
                    x += bw + 24;
                }
                y += 96;
            }
            _ => {
                let lines = 3 + rng.below(6) as usize;
                for line in 0..lines {
                    let end = if line + 1 == lines {
                        left + (right - left) / 3
                    } else {
                        right
                    };
                    let fg = if rng.below(9) == 0 {
                        [0, 102, 204]
                    } else {
                        [29, 29, 31]
                    };
                    c.text_line(&font, &mut rng, left, end, y + line * 40, fg);
                }
                y += lines * 40 + 56;
            }
        }
    }
    c.px
}

/// Bilinear value noise in `0.0..1.0` with grid cells `cell` pixels wide.
struct ValueNoise {
    cols: usize,
    cell: f32,
    grid: Vec<f32>,
}

impl ValueNoise {
    fn new(w: u32, h: u32, cell: u32, rng: &mut Rng) -> Self {
        let cols = (w / cell + 2) as usize;
        let rows = (h / cell + 2) as usize;
        Self {
            cols,
            cell: cell as f32,
            grid: (0..cols * rows).map(|_| rng.unit()).collect(),
        }
    }

    fn at(&self, x: u32, y: u32) -> f32 {
        let (fx, fy) = (x as f32 / self.cell, y as f32 / self.cell);
        let (ix, iy) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let (tx, ty) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let g = |cx: usize, cy: usize| self.grid[cy * self.cols + cx];
        let top = g(ix, iy) + (g(ix + 1, iy) - g(ix, iy)) * tx;
        let bottom = g(ix, iy + 1) + (g(ix + 1, iy + 1) - g(ix, iy + 1)) * tx;
        top + (bottom - top) * ty
    }
}

/// An RGB photo: a sky-to-ground gradient, colour fields and textures at four scales, and sensor
/// noise, so it compresses like a camera picture.
fn photo_rgb(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let colour: Vec<ValueNoise> = (0..3)
        .map(|_| ValueNoise::new(w, h, 480, &mut rng))
        .collect();
    let mid = ValueNoise::new(w, h, 90, &mut rng);
    let fine = ValueNoise::new(w, h, 14, &mut rng);
    let grain = ValueNoise::new(w, h, 3, &mut rng);
    let mut out = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h {
        let sky = y as f32 / h as f32;
        let base = [150.0 - 80.0 * sky, 170.0 - 70.0 * sky, 210.0 - 130.0 * sky];
        for x in 0..w {
            let texture = 40.0 * mid.at(x, y) + 24.0 * fine.at(x, y) + 30.0 * grain.at(x, y) - 47.0;
            for (c, field) in colour.iter().enumerate() {
                let noise = (rng.next() & 15) as f32 - 7.5;
                let v = base[c] + 90.0 * field.at(x, y) - 45.0 + texture + noise;
                out.push(v.clamp(0.0, 255.0) as u8);
            }
        }
    }
    out
}

fn encode_png_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png data");
    writer.finish().expect("png finish");
    out
}

fn encode_jpeg_rgb(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    enc.encode(rgb, w, h, image::ExtendedColorType::Rgb8)
        .expect("jpeg encode");
    out
}

/// How many times each stage runs; `-- runs=<n>` overrides the default of three.
static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);

/// The middle time of `RUNS` runs of `run`.
fn middle(mut run: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS.load(std::sync::atomic::Ordering::Relaxed))
        .map(|_| {
            let start = now();
            run();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[times.len() / 2]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// Decodes every PNG row the way the scaled path reads them, without resampling.
fn png_rows_only(bytes: &[u8]) {
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: usize::MAX });
    decoder.set_ignore_text_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().expect("png info");
    let width = reader.info().width;
    let mut row = vec![0; reader.output_line_size(width).expect("row size")];
    while reader.read_row(&mut row).expect("png row").is_some() {}
    std::hint::black_box(&row);
}

/// The reduced-size `jpeg-decoder` output (DCT scaling: the decoder drops the higher frequencies
/// of each 8x8 block) that the scaled path picks for `target`: the smallest of 1/8,
/// 1/4 and 1/2 that still covers it, or full size.
fn jpeg_dct_scaled(bytes: &[u8], target: (u32, u32)) -> (u32, u32, Vec<u8>) {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    decoder.read_info().expect("jpeg info");
    let info = decoder.info().expect("jpeg info");
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    let eighths = [1u32, 2, 4]
        .into_iter()
        .find(|&s| (w * s).div_ceil(8) >= target.0 && (h * s).div_ceil(8) >= target.1)
        .unwrap_or(8);
    let (dw, dh) = decoder
        .scale(
            (w * eighths).div_ceil(8) as u16,
            (h * eighths).div_ceil(8) as u16,
        )
        .expect("jpeg scale");
    (
        u32::from(dw),
        u32::from(dh),
        decoder.decode().expect("jpeg decode"),
    )
}

/// A scaled load through a fresh cache (the cache is content-addressed, so a reused one would
/// answer from memory), timed up to the decoded image being ready.
fn scaled_load(bytes: &Arc<[u8]>, max_px: u32) -> rune_image::Image {
    let cache = ImageCache::new(Arc::new(|| {}));
    let limits = ImageLimits::new().with_max_source_side(16_384);
    let image = cache.load_scaled_with_limits(bytes.clone(), max_px as f32, 1.0, limits);
    image.wait().expect("scaled load");
    image
}

/// sRGB tables built as `rune-image` builds its own: the linear value of each byte, and the linear
/// thresholds at which encoding rounds up to the next byte.
struct Srgb {
    decode: [f32; 256],
    up: [f32; 256],
}

impl Srgb {
    fn new() -> Self {
        let decode = std::array::from_fn(|i| rune_core::color::srgb_decode(i as f32 / 255.0));
        let mut up: [f32; 256] =
            std::array::from_fn(|k| rune_core::color::srgb_decode((k as f32 + 0.5) / 255.0));
        up[255] = f32::INFINITY;
        Self { decode, up }
    }

    fn encode(&self, v: f64) -> u8 {
        self.up
            .partition_point(|&t| t <= (v as f32).clamp(0.0, 1.0)) as u8
    }
}

/// The area filter the scaled load used before its `f32` kernel: every source pixel's weight is its
/// `f64` overlap with the output pixel, RGB premultiplied by alpha in linear light, the result
/// straight-alpha sRGB RGBA8. `channels` is 3 (RGB8) or 4 (RGBA8).
fn reference_area_f64(
    srgb: &Srgb,
    (w, h): (u32, u32),
    src: &[u8],
    channels: usize,
    (nw, nh): (u32, u32),
) -> Vec<u8> {
    let (wf, nwf, hf, nhf) = (f64::from(w), f64::from(nw), f64::from(h), f64::from(nh));
    let spans: Vec<(f64, f64)> = (0..nw)
        .map(|x| {
            let x0 = (f64::from(x) * wf / nwf).min(wf);
            let x1 = if x + 1 == nw {
                wf
            } else {
                (f64::from(x + 1) * wf / nwf).min(wf)
            };
            (x0, x1)
        })
        .collect();
    let mut out = Vec::with_capacity(nw as usize * nh as usize * 4);
    let mut row_sum = vec![[0.0f64; 4]; nw as usize];
    for y in 0..nh {
        row_sum.fill([0.0; 4]);
        let y0 = (f64::from(y) * hf / nhf).min(hf);
        let y1 = if y + 1 == nh {
            hf
        } else {
            (f64::from(y + 1) * hf / nhf).min(hf)
        };
        for sy in y0.floor() as u32..(y1.ceil() as u32).min(h) {
            let wy = (f64::from(sy + 1).min(y1) - f64::from(sy).max(y0)).max(0.0);
            let row = &src[sy as usize * w as usize * channels..][..w as usize * channels];
            for (&(x0, x1), acc) in spans.iter().zip(&mut row_sum) {
                for sx in x0.floor() as u32..(x1.ceil() as u32).min(w) {
                    let wx = (f64::from(sx + 1).min(x1) - f64::from(sx).max(x0)).max(0.0);
                    let p = &row[sx as usize * channels..][..channels];
                    let alpha = if channels == 4 {
                        f64::from(f32::from(p[3]) / 255.0)
                    } else {
                        1.0
                    };
                    let aw = alpha * wx * wy;
                    for c in 0..3 {
                        acc[c] += f64::from(srgb.decode[p[c] as usize]) * aw;
                    }
                    acc[3] += aw;
                }
            }
        }
        let y_span = (y1 - y0).max(f64::EPSILON);
        for (&(x0, x1), sum) in spans.iter().zip(&row_sum) {
            let a = if channels == 3 {
                255
            } else {
                (((sum[3] / ((x1 - x0).max(f64::EPSILON) * y_span)) as f32).clamp(0.0, 1.0) * 255.0)
                    .round() as u8
            };
            if a == 0 || sum[3] <= 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let inv = 1.0 / sum[3];
                out.extend_from_slice(&[
                    srgb.encode(sum[0] * inv),
                    srgb.encode(sum[1] * inv),
                    srgb.encode(sum[2] * inv),
                    a,
                ]);
            }
        }
    }
    out
}

/// Per-byte `(max, mean)` absolute difference between two equal-length pixel buffers.
fn diff_stats(a: &[u8], b: &[u8]) -> (u8, f64) {
    assert_eq!(a.len(), b.len());
    let mut max = 0u8;
    let mut sum = 0u64;
    for (&x, &y) in a.iter().zip(b) {
        let d = x.abs_diff(y);
        max = max.max(d);
        sum += u64::from(d);
    }
    (max, sum as f64 / a.len().max(1) as f64)
}

/// Mean absolute difference between horizontally and vertically adjacent RGB values: falls when a
/// filter blurs edges, so a sharper or softer result than the reference shows up as a ratio != 1.
fn edge_energy(w: u32, h: u32, rgba: &[u8]) -> f64 {
    let (w, h) = (w as usize, h as usize);
    let mut sum = 0u64;
    let mut n = 0u64;
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            for c in 0..3 {
                if x + 1 < w {
                    sum += u64::from(rgba[i + c].abs_diff(rgba[i + 4 + c]));
                    n += 1;
                }
                if y + 1 < h {
                    sum += u64::from(rgba[i + c].abs_diff(rgba[i + w * 4 + c]));
                    n += 1;
                }
            }
        }
    }
    sum as f64 / n.max(1) as f64
}

enum Kind {
    ScreenshotPng,
    PhotoJpeg,
}

fn main() {
    let cases = [
        ("screenshot png", 3440u32, 15850u32, Kind::ScreenshotPng),
        ("photo jpeg", 4032, 3024, Kind::PhotoJpeg),
        ("screenshot png", 8000, 8000, Kind::ScreenshotPng),
        ("photo jpeg", 8000, 8000, Kind::PhotoJpeg),
    ];
    let srgb = Srgb::new();
    // `-- sizes` only draws and encodes the pictures, to check how they compress; `-- only=<text>`
    // runs the cases whose name and size contain `<text>`, such as `only=4032`.
    let sizes_only = std::env::args().any(|a| a == "sizes");
    let only = std::env::args().find_map(|a| a.strip_prefix("only=").map(str::to_owned));
    if let Some(runs) = std::env::args().find_map(|a| {
        a.strip_prefix("runs=")
            .and_then(|n| n.parse::<usize>().ok())
    }) {
        RUNS.store(runs.max(1), std::sync::atomic::Ordering::Relaxed);
    }
    println!(
        "threads available: {}",
        std::thread::available_parallelism().map_or(0, std::num::NonZeroUsize::get)
    );
    for (seed, (name, w, h, kind)) in cases.into_iter().enumerate() {
        if only
            .as_ref()
            .is_some_and(|only| !format!("{name} {w}x{h}").contains(only.as_str()))
        {
            continue;
        }
        let (raw, bytes) = match kind {
            Kind::ScreenshotPng => {
                let rgba = screenshot_rgba(w, h, seed as u64);
                let png = encode_png_rgba(w, h, &rgba);
                (rgba, png)
            }
            Kind::PhotoJpeg => {
                let rgb = photo_rgb(w, h, seed as u64);
                let jpeg = encode_jpeg_rgb(w, h, &rgb);
                (rgb, jpeg)
            }
        };
        let bytes: Arc<[u8]> = Arc::from(bytes);
        println!(
            "\n{name} {w}x{h}: {:.2} MB encoded",
            bytes.len() as f64 / 1e6
        );
        if sizes_only {
            continue;
        }
        match kind {
            Kind::ScreenshotPng => {
                let t = middle(|| png_rows_only(&bytes));
                println!("  png rows alone: {:.1} ms", ms(t));
            }
            Kind::PhotoJpeg => {
                let t = middle(|| {
                    std::hint::black_box(
                        image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
                            .expect("zune"),
                    );
                });
                println!("  zune-jpeg full decode (image crate): {:.1} ms", ms(t));
            }
        }
        for max_px in [1000u32, 2000] {
            let (tw, th) = rune_image::scaled_dimensions(w, h, max_px);
            let frame = scaled_load(&bytes, max_px).frame_rgba(0).expect("frame 0");
            let (got_w, got_h, got) = (frame.width, frame.height, frame.rgba);
            assert_eq!((got_w, got_h), (tw, th));
            let t_load = middle(|| {
                std::hint::black_box(scaled_load(&bytes, max_px));
            });
            // The resampler alone, over the buffer the scaled path resamples: the decoded PNG, or
            // the DCT-scaled JPEG. `downsample_rgba` takes its input by value, so the time of the
            // copy it is handed is measured on its own and taken off.
            let (src_w, src_h, rgba, reference) = match kind {
                Kind::ScreenshotPng => {
                    let reference = reference_area_f64(&srgb, (w, h), &raw, 4, (tw, th));
                    (w, h, raw.clone(), reference)
                }
                Kind::PhotoJpeg => {
                    let (dw, dh, dct) = jpeg_dct_scaled(&bytes, (tw, th));
                    let t_dct = middle(|| {
                        std::hint::black_box(jpeg_dct_scaled(&bytes, (tw, th)));
                    });
                    println!(
                        "  @{max_px}: jpeg-decoder DCT-scaled to {dw}x{dh}: {:.1} ms",
                        ms(t_dct)
                    );
                    let reference = reference_area_f64(&srgb, (dw, dh), &dct, 3, (tw, th));
                    let rgba = dct
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1], p[2], 255])
                        .collect();
                    (dw, dh, rgba, reference)
                }
            };
            let resample = if src_w.max(src_h) > 8192 {
                // `downsample_rgba` refuses sources over 8192 px a side; the scaled load streams them.
                "n/a".to_string()
            } else {
                let t_copy = middle(|| {
                    std::hint::black_box(rgba.clone());
                });
                let t_copy_resample = middle(|| {
                    std::hint::black_box(
                        rune_image::downsample_rgba(src_w, src_h, rgba.clone(), tw, th)
                            .expect("resample"),
                    );
                });
                format!("{:.1} ms", ms(t_copy_resample.saturating_sub(t_copy)))
            };
            let (max, mean) = diff_stats(&got, &reference);
            let sharp = edge_energy(tw, th, &got) / edge_energy(tw, th, &reference);
            // What the scaled load does after resampling: hash, mip chain, cache bookkeeping,
            // timed through `ImageCache::rgba` on the output (which also hashes the output).
            let t_mips = middle(|| {
                let cache = ImageCache::new(Arc::new(|| {}));
                let image = cache.rgba(tw, th, got.clone());
                image.wait().expect("rgba");
            });
            println!(
                "  @{max_px} -> {tw}x{th}: scaled load {:.1} ms | RGBA resampler alone {resample} | output mip chain {:.1} ms | vs f64 filter: max {max}, mean {mean:.5}, edge energy ratio {sharp:.4}",
                ms(t_load),
                ms(t_mips),
            );
        }
    }
}
