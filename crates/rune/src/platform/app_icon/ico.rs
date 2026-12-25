//! Select the ICO's own images before handing them to the PNG/DIB decoder.

use std::cmp::Reverse;

pub(super) const SIGNATURE: [u8; 4] = [0, 0, 1, 0];
const HEADER: usize = 6;
const ENTRY: usize = 16;
const INVALID: &str = "invalid ICO directory";

pub(super) fn images(bytes: &[u8], small: u32, large: u32) -> Result<(image::RgbaImage, Option<image::RgbaImage>), String> {
    let count = u16::from_le_bytes(bytes.get(4..HEADER).and_then(|b| b.try_into().ok()).ok_or(INVALID)?);
    let end = HEADER + usize::from(count) * ENTRY;
    let dir = bytes.get(HEADER..end).ok_or(INVALID)?;
    let mut best_small = None;
    let mut best_large = None;
    for entry in dir.as_chunks::<ENTRY>().0 {
        let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let len = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let payload = offset.checked_add(len).and_then(|end| bytes.get(offset..end)).ok_or(INVALID)?;
        if offset < end || payload.is_empty() {
            return Err(INVALID.into());
        }
        let dimension = |n| if n == 0 { 256 } else { u32::from(n) };
        let w = dimension(entry[0]);
        let h = dimension(entry[1]);
        let bpp = u16::from_le_bytes([entry[6], entry[7]]);
        for (size, best) in [(small, &mut best_small), (large, &mut best_large)] {
            // Prefer a source that can be scaled down. If none can, use the largest available.
            let rank = (w.min(h) < size, w.min(h).abs_diff(size), w.max(h).abs_diff(size), Reverse(bpp));
            if best.as_ref().is_none_or(|(prev, _, _, _)| rank < *prev) {
                *best = Some((rank, offset, entry, payload));
            }
        }
    }

    let (_, a_offset, a, a_payload) = best_small.ok_or(INVALID)?;
    let (_, b_offset, b, b_payload) = best_large.ok_or(INVALID)?;
    let a_image = decode(a, a_payload)?;
    let b_image = if a_offset == b_offset && a == b { None } else { Some(decode(b, b_payload)?) };
    Ok((a_image, b_image))
}

fn decode(entry: &[u8; ENTRY], payload: &[u8]) -> Result<image::RgbaImage, String> {
    // The image decoder picks one entry itself. Give it only the selected entry so it can
    // decode both PNGs and Windows bitmaps, including the ICO transparency mask.
    let mut single = Vec::with_capacity(HEADER + ENTRY + payload.len());
    single.extend_from_slice(&SIGNATURE);
    single.extend_from_slice(&1u16.to_le_bytes());
    single.extend_from_slice(&entry[..12]);
    single.extend_from_slice(&((HEADER + ENTRY) as u32).to_le_bytes());
    single.extend_from_slice(payload);
    image::load_from_memory_with_format(&single, image::ImageFormat::Ico)
        .map(image::DynamicImage::into_rgba8)
        .map_err(|e| e.to_string())
}
