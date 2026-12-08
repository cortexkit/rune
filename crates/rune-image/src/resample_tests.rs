//! Tests for the area resampler, against a reference that keeps the earlier all-`f64` filter.

use crate::mips::{byte, scaled_dimensions, srgb_decode_f64, srgb_encode_f64};
use crate::resample::{RowDownsampler, downsample_buffer};

/// The area filter as it stood before the `f32` kernel, kept as the quality reference: every
/// source pixel's weight is computed in `f64` from its overlap with the output pixel, RGB is
/// premultiplied by alpha in linear light, and the result is straight-alpha sRGB RGBA8.
/// `channels` is 3 (opaque RGB8) or 4 (straight RGBA8).
fn reference_area_f64(w: u32, h: u32, src: &[u8], channels: usize, nw: u32, nh: u32) -> Vec<u8> {
    assert!(channels == 3 || channels == 4);
    assert_eq!(src.len(), w as usize * h as usize * channels);
    let (wf, nwf) = (f64::from(w), f64::from(nw));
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
    let (hf, nhf) = (f64::from(h), f64::from(nh));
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
            if wy == 0.0 {
                continue;
            }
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
                    acc[0] += srgb_decode_f64(p[0]) * aw;
                    acc[1] += srgb_decode_f64(p[1]) * aw;
                    acc[2] += srgb_decode_f64(p[2]) * aw;
                    acc[3] += aw;
                }
            }
        }
        let y_span = (y1 - y0).max(f64::EPSILON);
        for (&(x0, x1), sum) in spans.iter().zip(&row_sum) {
            if channels == 3 {
                let inv = if sum[3] > 0.0 { 1.0 / sum[3] } else { 0.0 };
                out.extend_from_slice(&[
                    srgb_encode_f64(sum[0] * inv, 255),
                    srgb_encode_f64(sum[1] * inv, 255),
                    srgb_encode_f64(sum[2] * inv, 255),
                    255,
                ]);
                continue;
            }
            let area = (x1 - x0).max(f64::EPSILON) * y_span;
            let a = byte((sum[3] / area) as f32);
            if a == 0 || sum[3] <= 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let inv = 1.0 / sum[3];
                out.extend_from_slice(&[
                    srgb_encode_f64(sum[0] * inv, 255),
                    srgb_encode_f64(sum[1] * inv, 255),
                    srgb_encode_f64(sum[2] * inv, 255),
                    a,
                ]);
            }
        }
    }
    out
}

/// xorshift64, so every run draws the same pictures.
struct Rng(u64);

impl Rng {
    fn byte(&mut self) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u8
    }
}

/// White with rows of small glyph-like marks: one- and two-pixel stems and bars in black, grey
/// and link blue, with a grey anti-aliased edge beside each stem, like text in a screenshot.
/// `channels` is 3 (RGB8) or 4 (opaque RGBA8).
fn text_like(w: u32, h: u32, channels: usize, seed: u64) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut px = vec![255u8; w * h * channels];
    let mut rng = Rng(seed | 1);
    let inks = [[0, 0, 0], [29, 29, 31], [0, 102, 204], [120, 120, 128]];
    let mut set = |x: usize, y: usize, c: [u8; 3]| {
        if x < w && y < h {
            px[(y * w + x) * channels..][..3].copy_from_slice(&c);
        }
    };
    for line_top in (3..h.saturating_sub(12)).step_by(14) {
        let mut x = 3;
        while x + 9 < w {
            let ink = inks[usize::from(rng.byte() % 4)];
            let edge = ink.map(|c| c / 2 + 128);
            let stem = 1 + usize::from(rng.byte() % 2);
            let bar = line_top + usize::from(rng.byte() % 9);
            for y in line_top..line_top + 9 {
                for dx in 0..stem {
                    set(x + dx, y, ink);
                }
                set(x + stem, y, edge);
            }
            for dx in 0..5 {
                set(x + dx, bar, ink);
            }
            x += 6 + usize::from(rng.byte() % 4) + if rng.byte().is_multiple_of(6) { 6 } else { 0 };
        }
    }
    px
}

/// Every byte random: the hardest picture for rounding, with every alpha from 0 to 255.
fn noise(w: u32, h: u32, channels: usize, seed: u64) -> Vec<u8> {
    let mut rng = Rng(seed | 1);
    (0..w as usize * h as usize * channels)
        .map(|_| rng.byte())
        .collect()
}

/// `(max, mean)` absolute difference per byte.
fn diff(a: &[u8], b: &[u8]) -> (u8, f64) {
    assert_eq!(a.len(), b.len());
    let max = a
        .iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0);
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    (max, sum as f64 / a.len().max(1) as f64)
}

#[test]
fn f32_kernel_stays_within_one_step_of_the_f64_filter() {
    // Long screenshot-like, photo-like, under 2x, odd, exact 2x, and one axis unchanged.
    let sizes = [
        (517, 2311, 45, 200),
        (1003, 757, 400, 302),
        (301, 199, 211, 139),
        (37, 23, 11, 7),
        (640, 480, 320, 240),
        (300, 200, 300, 77),
    ];
    for (i, (w, h, nw, nh)) in sizes.into_iter().enumerate() {
        let seed = i as u64 + 1;
        let pictures = [
            ("text RGB", text_like(w, h, 3, seed), 3),
            ("text RGBA", text_like(w, h, 4, seed), 4),
            ("noise RGB", noise(w, h, 3, seed), 3),
            ("noise RGBA", noise(w, h, 4, seed), 4),
        ];
        for (name, src, channels) in pictures {
            let got = downsample_buffer(w, h, &src, channels == 3, nw, nh).unwrap();
            let want = reference_area_f64(w, h, &src, channels, nw, nh);
            let (max, mean) = diff(&got, &want);
            assert!(
                max <= 1,
                "{name} {w}x{h} -> {nw}x{nh}: max difference {max}"
            );
            assert!(
                mean < 0.002,
                "{name} {w}x{h} -> {nw}x{nh}: mean difference {mean}"
            );
        }
    }
}

#[test]
fn a_one_pixel_line_averages_in_linear_light_and_stays_in_its_own_column() {
    // A black line one pixel wide at x = 5 on white, halved: the output column over x = 4..6 is
    // half light in linear terms (sRGB 188; an sRGB-byte average would give 128), and no light
    // leaks from or into the columns beside it, so text keeps its edges.
    let (w, h) = (16u32, 8u32);
    let mut rgb = vec![255u8; (w * h * 3) as usize];
    for y in 0..h as usize {
        rgb[(y * w as usize + 5) * 3..][..3].fill(0);
    }
    let rgba: Vec<u8> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    for out in [
        downsample_buffer(w, h, &rgb, true, 8, 4).unwrap(),
        downsample_buffer(w, h, &rgba, false, 8, 4).unwrap(),
    ] {
        for (i, p) in out.as_chunks::<4>().0.iter().enumerate() {
            let want = if i % 8 == 2 {
                [188, 188, 188, 255]
            } else {
                [255, 255, 255, 255]
            };
            assert_eq!(*p, want, "output pixel {i}");
        }
    }
}

#[test]
fn thousands_of_rows_into_one_keep_the_exact_colour() {
    // f32 sums over 16000 rows must not drift a flat colour off its byte.
    for colour in [[1u8, 7, 30], [128, 200, 254], [255, 0, 90]] {
        let row: Vec<u8> = colour.repeat(700);
        let mut resampler = RowDownsampler::new(700, 16_000, 3, 1, true).unwrap();
        for _ in 0..16_000 {
            resampler.push_rgb_row(&row).unwrap();
        }
        let (_, _, out) = resampler.finish().unwrap();
        for p in out.as_chunks::<4>().0 {
            assert_eq!(*p, [colour[0], colour[1], colour[2], 255]);
        }
    }
}

#[test]
fn an_opaque_downsampler_refuses_rgba_rows_and_counts_rows() {
    let mut resampler = RowDownsampler::new(4, 2, 2, 1, true).unwrap();
    assert!(resampler.push_rgba_row(&[0; 16]).is_err());
    assert!(resampler.push_rgb_row(&[0; 12]).is_ok());
    assert!(resampler.push_rgb_row(&[0; 9]).is_err());
    assert!(resampler.push_rgb_row(&[0; 12]).is_ok());
    assert!(
        resampler.push_rgb_row(&[0; 12]).is_err(),
        "a third row of two"
    );
    assert_eq!(
        resampler.finish().unwrap().2,
        vec![0, 0, 0, 255, 0, 0, 0, 255]
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn encode_png(w: u32, h: u32, src: &[u8], color: png::ColorType) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(src).unwrap();
    writer.finish().unwrap();
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn encode_jpeg(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    enc.encode(rgb, w, h, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn scaled_png_and_jpeg_loads_keep_their_size_and_colour() {
    // A long RGBA screenshot streams through the row resampler.
    let (w, h) = (1203u32, 3001u32);
    let rgba = text_like(w, h, 4, 9);
    let decoded =
        crate::decode_scaled(&encode_png(w, h, &rgba, png::ColorType::Rgba), 500).unwrap();
    let (nw, nh) = scaled_dimensions(w, h, 500);
    let mip = &decoded.mips[0];
    assert_eq!((mip.width, mip.height), (nw, nh));
    let (max, _) = diff(&mip.pixels, &reference_area_f64(w, h, &rgba, 4, nw, nh));
    assert!(
        max <= 1,
        "streamed PNG differs from the f64 filter by {max}"
    );

    // A flat colour comes back exactly, from RGB and grey PNGs alike.
    let flat = [200u8, 30, 90].repeat(900 * 700);
    let decoded =
        crate::decode_scaled(&encode_png(900, 700, &flat, png::ColorType::Rgb), 300).unwrap();
    assert_eq!((decoded.mips[0].width, decoded.mips[0].height), (300, 233));
    assert!(
        decoded.mips[0]
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [200, 30, 90, 255])
    );
    let grey = vec![77u8; 900 * 700];
    let decoded =
        crate::decode_scaled(&encode_png(900, 700, &grey, png::ColorType::Grayscale), 300).unwrap();
    assert!(
        decoded.mips[0]
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [77, 77, 77, 255])
    );

    // A photo decodes at half size (the decoder's DCT scaling, 500 x 375) and resamples to
    // 300 x 225 from there.
    let (w, h) = (1000u32, 750u32);
    let jpeg = encode_jpeg(w, h, &noise(w, h, 3, 4));
    let decoded = crate::decode_scaled(&jpeg, 300).unwrap();
    let mip = &decoded.mips[0];
    assert_eq!((mip.width, mip.height), (300, 225));
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(&jpeg));
    decoder.read_info().unwrap();
    assert_eq!(decoder.scale(500, 375).unwrap(), (500, 375));
    let half = decoder.decode().unwrap();
    let (max, _) = diff(
        &mip.pixels,
        &reference_area_f64(500, 375, &half, 3, 300, 225),
    );
    assert!(max <= 1, "scaled JPEG differs from the f64 filter by {max}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_picture_that_needs_no_shrink_loads_unchanged() {
    // Fitting a box at least as large as the picture never resamples: a scaled load returns the
    // same pixels as a plain load, translucent or opaque, PNG or JPEG.
    let (w, h) = (120u32, 80u32);
    let png = encode_png(w, h, &noise(w, h, 4, 5), png::ColorType::Rgba);
    let jpeg = encode_jpeg(w, h, &text_like(w, h, 3, 6));
    for bytes in [png, jpeg] {
        let full = crate::decode(&bytes).unwrap();
        for max_px in [120, 121, 4000] {
            let scaled = crate::decode_scaled(&bytes, max_px).unwrap();
            assert_eq!((scaled.mips[0].width, scaled.mips[0].height), (w, h));
            assert!(
                scaled.mips[0].pixels == full.mips[0].pixels,
                "max_px {max_px}"
            );
        }
    }
}
