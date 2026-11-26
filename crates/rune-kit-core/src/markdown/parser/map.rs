//! Source-to-rendered byte mappings parallel to [`Block`] and inline code spans.

use std::mem::size_of;

use super::super::*;

/// Packed source-to-rendered UTF-8 byte range pair (`16 B` vs `32 B` for
/// `(Range<usize>, Range<usize>)` on 64-bit targets).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::markdown) struct SpanMapEntry {
    pub(in crate::markdown) src_start: u32,
    pub(in crate::markdown) src_end: u32,
    pub(in crate::markdown) out_start: u32,
    pub(in crate::markdown) out_end: u32,
}

const _: () = assert!(size_of::<SpanMapEntry>() == 16);

impl SpanMapEntry {
    /// Packs `src` and `out` into `u32` byte offsets, returning `None` if either range is empty
    /// or any endpoint exceeds `u32::MAX`.
    #[inline]
    pub(in crate::markdown) fn new(src: Range<usize>, out: Range<usize>) -> Option<Self> {
        if src.start >= src.end || out.start >= out.end {
            return None;
        }
        Some(Self {
            src_start: u32::try_from(src.start).ok()?,
            src_end: u32::try_from(src.end).ok()?,
            out_start: u32::try_from(out.start).ok()?,
            out_end: u32::try_from(out.end).ok()?,
        })
    }

    #[inline]
    pub(in crate::markdown) fn src(&self) -> Range<usize> {
        self.src_start as usize..self.src_end as usize
    }

    #[inline]
    pub(in crate::markdown) fn out(&self) -> Range<usize> {
        self.out_start as usize..self.out_end as usize
    }

    #[inline]
    pub(in crate::markdown) fn src_len(&self) -> u32 {
        self.src_end - self.src_start
    }

    #[inline]
    pub(in crate::markdown) fn out_len(&self) -> u32 {
        self.out_end - self.out_start
    }
}

/// Maps source UTF-8 byte ranges to rendered text UTF-8 byte ranges, plus any inline-image
/// alt-text byte ranges in the rendered text (empty for almost all blocks).
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::markdown) struct SpanMap(
    pub(in crate::markdown) Vec<SpanMapEntry>,
    Option<Box<SpanMapExtras>>,
);

#[derive(Clone, Debug, Default, PartialEq)]
struct SpanMapExtras {
    images: Box<[(u32, u32)]>,
    // Selection uses the full authored range for an escape or replacement, even for a partial hit.
    atomic: Vec<SpanMapEntry>,
}

impl SpanMap {
    pub(in crate::markdown) fn push(&mut self, src: Range<usize>, out: Range<usize>) {
        let Some(entry) = SpanMapEntry::new(src, out) else {
            return;
        };
        if let Some(last) = self.0.last_mut()
            && last.src_end == entry.src_start
            && last.out_end == entry.out_start
            && last.src_len() == last.out_len()
            && entry.src_len() == entry.out_len()
        {
            last.src_end = entry.src_end;
            last.out_end = entry.out_end;
            return;
        }
        if self.0.is_empty() {
            // Most plain blocks hold a single contiguous span; avoid Vec's default 4-slot (64 B) alloc.
            self.0.reserve_exact(1);
        }
        self.0.push(entry);
    }

    /// Appends an entry without coalescing into the preceding span (used at edit boundaries).
    pub(in crate::markdown) fn push_raw(&mut self, src: Range<usize>, out: Range<usize>) {
        if let Some(entry) = SpanMapEntry::new(src, out) {
            self.0.push(entry);
        }
    }

    pub(in crate::markdown) fn set_images(&mut self, images: &[(usize, usize)]) {
        if images.is_empty() {
            if let Some(extras) = &mut self.1 { extras.images = Box::new([]); }
            return;
        }
        let packed: Vec<(u32, u32)> = images
            .iter()
            .filter_map(|&(a, b)| {
                let (a, b) = (u32::try_from(a).ok()?, u32::try_from(b).ok()?);
                (a < b).then_some((a, b))
            })
            .collect();
        self.1.get_or_insert_with(Default::default).images = packed.into_boxed_slice();
    }

    pub(in crate::markdown) fn images(&self) -> &[(u32, u32)] {
        self.1.as_deref().map_or(&[], |e| &e.images)
    }

    pub(in crate::markdown) fn copy_images_from(&mut self, other: &Self) {
        if !other.images().is_empty() {
            self.1.get_or_insert_with(Default::default).images = other.images().into();
        }
    }

    pub(in crate::markdown) fn atomic(&self) -> &[SpanMapEntry] {
        self.1.as_deref().map_or(&[], |e| &e.atomic)
    }

    pub(in crate::markdown) fn push_atomic(&mut self, src: Range<usize>, out: Range<usize>) {
        if let Some(entry) = SpanMapEntry::new(src, out) {
            self.1.get_or_insert_with(Default::default).atomic.push(entry);
        }
    }

    pub(in crate::markdown) fn sort_atomic(&mut self) {
        if let Some(extras) = &mut self.1 {
            extras.atomic.sort_unstable_by_key(|e| (e.out_end, e.out_start));
        }
    }

    pub(in crate::markdown) fn source_entries_mut(&mut self) -> impl Iterator<Item = &mut SpanMapEntry> {
        self.0.iter_mut().chain(self.1.iter_mut().flat_map(|e| e.atomic.iter_mut()))
    }

    #[inline]
    pub(in crate::markdown) fn heap_bytes(&self) -> usize {
        self.0.capacity() * size_of::<SpanMapEntry>() + self.1.as_ref().map_or(0, |e| {
            size_of::<SpanMapExtras>() + e.atomic.capacity() * size_of::<SpanMapEntry>() + std::mem::size_of_val(&*e.images)
        })
    }

    #[cfg(test)]
    pub(in crate::markdown) fn from_ranges(entries: Vec<(Range<usize>, Range<usize>)>) -> Self {
        let packed = entries.into_iter().filter_map(|(s, o)| SpanMapEntry::new(s, o)).collect();
        Self(packed, None)
    }

    pub(super) fn push_text(&mut self, src: &str, range: Range<usize>, text: &str, out: usize) {
        // The parser reports escaped punctuation starting after the backslash. Keep the
        // escape with that character, not with the other characters in its text event.
        if text.as_bytes().first().is_some_and(u8::is_ascii_punctuation)
            && src.get(range.clone()) == Some(text)
            && src.as_bytes()[..range.start].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1
        {
            self.push_atomic(range.start - 1..range.start + 1, out..out + 1);
        } else if !text.is_empty() && range.len() == text.len() && src.get(range.clone()) != Some(text) {
            self.push_atomic(range.clone(), out..out + text.len());
        }
        self.push(range, out..out + text.len());
    }

    pub(in crate::markdown) fn truncate_out(&mut self, len: usize) {
        let len = u32::try_from(len).unwrap_or(u32::MAX);
        self.0.retain_mut(|e| {
            if e.out_start >= len {
                return false;
            }
            if e.out_end > len {
                let cut = e.out_end - len;
                if e.src_len() == e.out_len() {
                    e.src_end = e.src_end.saturating_sub(cut);
                }
                e.out_end = len;
            }
            e.src_start < e.src_end && e.out_start < e.out_end
        });
        if let Some(extras) = &mut self.1 {
            let kept: Vec<(u32, u32)> = extras.images
                .iter()
                .filter_map(|&(a, b)| {
                    let (a, b) = (a.min(len), b.min(len));
                    (a < b).then_some((a, b))
                })
                .collect();
            extras.images = kept.into_boxed_slice();
            extras.atomic.retain_mut(|e| {
                e.out_end = e.out_end.min(len);
                e.out_start < e.out_end
            });
        }
    }

    pub(in crate::markdown) fn shift_src(&mut self, offset: usize) {
        if offset == 0 {
            return;
        }
        let Ok(delta) = u32::try_from(offset) else {
            self.0.clear();
            if let Some(extras) = &mut self.1 { extras.atomic.clear(); }
            return;
        };
        let shift = |e: &mut SpanMapEntry| {
            let (Some(start), Some(end)) = (e.src_start.checked_add(delta), e.src_end.checked_add(delta)) else {
                return false;
            };
            e.src_start = start;
            e.src_end = end;
            true
        };
        self.0.retain_mut(shift);
        if let Some(extras) = &mut self.1 {
            extras.atomic.retain_mut(shift);
        }
    }
}

/// Boxed table cell source maps kept out of line from [`BlockMap`] so non-table blocks avoid
/// paying for two `Vec` headers.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::markdown) struct TableMap {
    pub(in crate::markdown) head: Vec<SpanMap>,
    pub(in crate::markdown) rows: Vec<Vec<SpanMap>>,
}

/// Source-to-rendered byte mappings parallel to [`Block`], kept beside `Block` so `Block` keeps
/// its shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::markdown) enum BlockMap {
    Inline(SpanMap),
    Code(SpanMap),
    Diff { open: bool, map: SpanMap },
    DeepTail { lines: u32, map: SpanMap },
    List(Vec<Vec<BlockMap>>),
    Quote(Vec<BlockMap>),
    Table(Box<TableMap>),
    #[default]
    None,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<BlockMap>() <= 48);

impl BlockMap {
    pub(in crate::markdown) fn table(head: Vec<SpanMap>, rows: Vec<Vec<SpanMap>>) -> Self {
        Self::Table(Box::new(TableMap { head, rows }))
    }

    pub(in crate::markdown) fn shift_src(mut self, offset: usize) -> Self {
        if offset == 0 {
            return self;
        }
        match &mut self {
            BlockMap::Inline(m) | BlockMap::Code(m) | BlockMap::Diff { map: m, .. } | BlockMap::DeepTail { map: m, .. } => m.shift_src(offset),
            BlockMap::List(items) => {
                for item in items {
                    for b in item {
                        *b = std::mem::take(b).shift_src(offset);
                    }
                }
            }
            BlockMap::Quote(inner) => {
                for b in inner {
                    *b = std::mem::take(b).shift_src(offset);
                }
            }
            BlockMap::Table(table) => {
                for m in &mut table.head {
                    m.shift_src(offset);
                }
                for row in &mut table.rows {
                    for m in row {
                        m.shift_src(offset);
                    }
                }
            }
            BlockMap::None => {}
        }
        self
    }
}

/// Source byte range of the inner code text inside a backtick code span `src[range]`.
pub(super) fn code_span_content_range(src: &str, range: Range<usize>, rendered: &str) -> Range<usize> {
    let Some(raw) = src.get(range.clone()) else { return range };
    let open = raw.bytes().take_while(|&b| b == b'`').count();
    let close = raw[open..].bytes().rev().take_while(|&b| b == b'`').count();
    let mut start = range.start + open;
    let mut end = range.end.saturating_sub(close);
    if !rendered.bytes().all(|b| b == b' ')
        && src.as_bytes().get(start).is_some_and(|b| matches!(b, b' ' | b'\r' | b'\n'))
        && src.as_bytes().get(end.saturating_sub(1)).is_some_and(|b| matches!(b, b' ' | b'\r' | b'\n'))
    {
        start += 1;
        end -= 1;
    }
    if start < end { start..end } else { range }
}

/// Code spans normalize newlines and omit continuation-line container prefixes. Map the
/// actual surviving characters, not a ratio of the source and displayed byte lengths.
pub(super) fn map_code_span(src: &str, range: Range<usize>, rendered: &str, offset: usize, map: &mut SpanMap) {
    if &src[range.clone()] == rendered {
        map.push(range, offset..offset + rendered.len());
        return;
    }
    let mut out = 0;
    let mut at = range.start;
    for line in src[range].split_inclusive(['\r', '\n']) {
        let body = line.trim_end_matches(['\r', '\n']);
        let remaining = &rendered[out..];
        let matched = body.char_indices().find_map(|(skip, _)| {
            let mut chars = body[skip..].char_indices().peekable();
            let mut consumed = 0;
            let mut pairs = Vec::new();
            while let Some((i, mut c)) = chars.next() {
                let mut end = i + c.len_utf8();
                if c == '\\' && chars.peek().is_some_and(|(_, c)| *c == '|') && remaining[consumed..].starts_with('|') {
                    let (j, next) = chars.next().unwrap();
                    c = next;
                    end = j + c.len_utf8();
                }
                if !remaining[consumed..].starts_with(c) { return None; }
                pairs.push((at + skip + i..at + skip + end, offset + out + consumed..offset + out + consumed + c.len_utf8()));
                consumed += c.len_utf8();
            }
            Some((consumed, pairs))
        });
        if let Some((consumed, pairs)) = matched {
            for (src, dest) in pairs { map.push(src, dest); }
            out += consumed;
        }
        if line.ends_with(['\r', '\n']) && rendered[out..].starts_with(' ') {
            map.push(at + body.len()..at + line.len(), offset + out..offset + out + 1);
            out += 1;
        }
        at += line.len();
    }
}
