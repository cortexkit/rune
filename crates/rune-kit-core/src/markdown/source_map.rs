//! Drawn-to-source UTF-8 byte offset lookup for selectable [`Markdown`] documents.

use std::ops::Range;
use std::rc::Rc;

use super::cache::doc_cached_for_render;
use super::parser::{BlockMap, SpanMap};
use super::{Block, Dialect, Inline, InputTransform, find::inline_isolate_marks};

/// Callback supplied to [`Markdown::copy_source_with`](super::Markdown::copy_source_with).
pub(super) type CopySourceWithFn =
    Rc<dyn Fn(&rune::TextSelection, &MarkdownSourceMap) -> Option<String>>;

/// Maps drawn UTF-8 byte offsets of selectable texts rendered by [`Markdown`](super::Markdown)
/// back to byte offsets in the original Markdown source.
///
/// Paths passed to [`Self::source_offset`] and [`Self::source_range`] are relative to the
/// `Markdown` root element, matching [`SelectedText::path`](rune::SelectedText::path) inside
/// [`Markdown::copy_source_with`](super::Markdown::copy_source_with) or an `El::selection_copy`
/// handler attached to the `Markdown` root (for example `"b1"` or `"b2/i0/#1/b0"`).
#[derive(Clone, Debug, Default)]
pub struct MarkdownSourceMap {
    maps: Rc<Vec<BlockMap>>,
    blocks: Option<Rc<Vec<Block>>>,
    names: Vec<String>,
    chunked: bool,
    windowed: bool,
}

impl MarkdownSourceMap {
    /// Builds a source map for `src` using the default [`Dialect`], sharing the parse cache with
    /// [`Markdown`](super::Markdown).
    pub fn new(src: &str) -> Self {
        Self::new_with(src, Dialect::new())
    }

    /// Builds a source map for `src` parsed under `dialect`, sharing the parse cache with
    /// [`Markdown`](super::Markdown).
    pub fn new_with(src: &str, dialect: Dialect) -> Self {
        Self::new_impl(src, dialect, None)
    }

    /// Builds a source map for `src` parsed under `dialect` with `transform`, sharing the parse
    /// cache with [`Markdown`](super::Markdown). Returned offsets index the original
    /// un-transformed `src`.
    pub fn new_with_transform(src: &str, dialect: Dialect, transform: &InputTransform) -> Self {
        Self::new_impl(src, dialect, Some(transform))
    }

    fn new_impl(src: &str, dialect: Dialect, transform: Option<&InputTransform>) -> Self {
        let ((blocks, _, _, _, maps), _) = doc_cached_for_render(src, dialect, transform, false);
        Self {
            maps,
            blocks: Some(blocks),
            names: Vec::new(),
            chunked: false,
            windowed: false,
        }
    }

    pub(super) fn from_parts(
        maps: Rc<Vec<BlockMap>>,
        blocks: Option<Rc<Vec<Block>>>,
        names: Vec<String>,
        chunked: bool,
        windowed: bool,
    ) -> Self {
        Self { maps, blocks, names, chunked, windowed }
    }

    /// Maps a drawn UTF-8 byte offset inside the selectable text at `path` (relative to the
    /// `Markdown` root) to a byte offset in the original Markdown source.
    ///
    /// At a hidden-syntax boundary (or unmapped inline-code padding), `end == false` snaps forward
    /// to the next drawn character's first source byte and `end == true` snaps backward to just
    /// past the previous drawn character's last source byte. Inside an indivisible unit (an
    /// escape, entity, [`InputTransform`] replacement, inline math, HTML, or image alt text),
    /// `end == false` returns the unit's start byte and `end == true` returns its end byte.
    ///
    /// Returns `None` when `path` does not name a mapped Markdown text or when that text has no
    /// mapped source bytes. Whole-document diff lines containing tabs are not mapped: their drawn
    /// byte offsets depend on whether the selected code font expands tabs into padding.
    pub fn source_offset(&self, path: &str, drawn_offset: usize, end: bool) -> Option<usize> {
        let map = self.span_map_for(path)?;
        map.source_offset(drawn_offset, end)
    }

    /// Maps a non-empty drawn UTF-8 byte `range` inside the selectable text at `path` to its
    /// source byte range (`source_offset(path, range.start, false)..source_offset(path, range.end, true)`).
    ///
    /// Returns `None` when `range` is empty, `path` is unmapped, or `range` covers only unmapped
    /// padding bytes.
    pub fn source_range(&self, path: &str, range: Range<usize>) -> Option<Range<usize>> {
        if range.start >= range.end {
            return None;
        }
        let map = self.span_map_for(path)?;
        let start = map.source_offset(range.start, false)?;
        let end = map.source_offset(range.end, true)?;
        (start < end).then_some(start..end)
    }

    /// Maps the first and last selected texts of `sel` (whose paths are relative to the `Markdown`
    /// root) to the enclosing source byte range `start..end`.
    ///
    /// Returns `None` when nothing in `sel` is selected or either endpoint cannot be mapped.
    pub fn selection_range(&self, sel: &rune::TextSelection) -> Option<Range<usize>> {
        let mut selected = sel.texts().iter().filter(|t| t.is_selected());
        let first = selected.next()?;
        let last = selected.next_back().unwrap_or(first);
        let start = self.source_offset(first.path(), first.range().start, false)?;
        let end = self.source_offset(last.path(), last.range().end, true)?;
        (start <= end).then_some(start..end)
    }

    fn span_map_for(&self, path: &str) -> Option<LeafMap<'_>> {
        let rel = if self.windowed || self.names.is_empty() {
            path.strip_prefix("vblocks/").unwrap_or(path)
        } else {
            path
        };
        let (block_idx, rest) = if !self.names.is_empty() && !self.chunked {
            let (idx, key) = self
                .names
                .iter()
                .enumerate()
                .filter(|(_, k)| {
                    rel == k.as_str()
                        || rel.strip_prefix(k.as_str()).is_some_and(|r| r.starts_with('/'))
                })
                .max_by_key(|(_, k)| k.len())?;
            let tail = rel.strip_prefix(key.as_str()).unwrap_or("");
            (idx, tail.strip_prefix('/').unwrap_or(tail))
        } else {
            let stripped = strip_chunk_prefix(rel);
            let (head, tail) = stripped.split_once('/').unwrap_or((stripped, ""));
            (parse_prefixed_index(head, 'b')?, tail)
        };
        let block = self.blocks.as_ref().and_then(|b| b.get(block_idx));
        resolve_block_map(self.maps.get(block_idx)?, block, rest)
    }
}

fn parse_prefixed_index(seg: &str, prefix: char) -> Option<usize> {
    seg.strip_prefix(prefix)?.parse().ok()
}

fn strip_chunk_prefix(path: &str) -> &str {
    let Some((g, rest)) = path.split_once('/') else { return path };
    if parse_prefixed_index(g, 'g').is_none() {
        return path;
    }
    let Some((c, tail)) = rest.split_once('/') else { return path };
    if parse_prefixed_index(c, 'c').is_none() {
        return path;
    }
    tail
}

enum LeafMap<'a> {
    Plain(&'a SpanMap),
    Inline(&'a SpanMap, &'a Inline),
    DiffLine(&'a SpanMap, Range<usize>),
}

impl LeafMap<'_> {
    fn source_offset(&self, mut offset: usize, end: bool) -> Option<usize> {
        let spans = match self {
            Self::Plain(spans) => *spans,
            Self::Inline(spans, inline) => {
                // The authored map predates the outer El::isolate marks, which are three bytes
                // each. The parser's inner code padding is already accounted for by its spans.
                for insert in inline_isolate_marks(inline) {
                    offset -= offset.saturating_sub(insert as usize).min(3);
                }
                spans
            }
            Self::DiffLine(spans, line) => {
                offset = line.start + offset.min(line.len());
                spans
            }
        };
        span_source_offset(spans, offset, end)
    }
}

fn resolve_block_map<'a>(
    mut cur: &'a BlockMap,
    mut block: Option<&'a Block>,
    rest: &str,
) -> Option<LeafMap<'a>> {
    let mut segs = rest.split('/').filter(|s| !s.is_empty());
    loop {
        match cur {
            BlockMap::Inline(m) => return Some(match block {
                Some(Block::Para(inline) | Block::Heading(_, inline)) => LeafMap::Inline(m, inline),
                _ => LeafMap::Plain(m),
            }),
            BlockMap::Diff { map, .. } => {
                let Some(Block::Diff(code)) = block else { return Some(LeafMap::Plain(map)); };
                let wanted = segs.find_map(|s| parse_prefixed_index(s, 'l'))?;
                let mut start = 0;
                for (n, line) in code.split('\n').enumerate() {
                    if n == wanted {
                        let line = line.strip_suffix('\r').unwrap_or(line);
                        // Tab expansion depends on the code font; a path and offset alone do not
                        // tell us whether this particular line was expanded.
                        return (!line.is_empty() && !line.contains('\t'))
                            .then_some(LeafMap::DiffLine(map, start..start + line.len()));
                    }
                    start += line.len() + 1;
                }
                return None;
            }
            BlockMap::Code(m) | BlockMap::DeepTail { map: m, .. } => return Some(LeafMap::Plain(m)),
            BlockMap::Quote(children, _) => {
                let idx = segs.find_map(|s| parse_prefixed_index(s, 'b'))?;
                cur = children.get(idx)?;
                block = match block { Some(Block::Quote(children)) => children.get(idx), _ => None };
            }
            BlockMap::List(items) => {
                let item_idx = segs.find_map(|s| parse_prefixed_index(s, 'i'))?;
                let blk_idx = segs.find_map(|s| parse_prefixed_index(s, 'b'))?;
                cur = items.get(item_idx)?.get(blk_idx)?;
                block = match block {
                    Some(Block::List { items, .. }) => items.get(item_idx)?.get(blk_idx),
                    _ => None,
                };
            }
            BlockMap::Table(table) => {
                let (row_maps, row) = loop {
                    let seg = segs.next()?;
                    if seg == "th" {
                        break (&table.head, None);
                    }
                    if let Some(r) = parse_prefixed_index(seg, 'r') {
                        break (table.rows.get(r)?, Some(r));
                    }
                };
                let col_idx = segs.find_map(|s| parse_prefixed_index(s, 'c'))?;
                let map = row_maps.get(col_idx)?;
                let Some(Block::Table(table)) = block else { return Some(LeafMap::Plain(map)); };
                let cells = match row { Some(row) => table.rows.get(row)?, None => &table.head };
                return Some(LeafMap::Inline(map, cells.get(col_idx)?));
            }
            BlockMap::None => return None,
        }
    }
}

fn span_source_offset(map: &SpanMap, mut drawn_offset: usize, end: bool) -> Option<usize> {
    if map.0.is_empty() {
        return None;
    }
    for &(a, b) in map.images().iter().chain(map.replacements()) {
        let (a, b) = (a as usize, b as usize);
        if a < drawn_offset && drawn_offset < b {
            drawn_offset = if end { b } else { a };
            break;
        }
    }
    if !end {
        if let Some(&(_, backslash)) = map.escapes().iter().find(|&&(out, _)| out as usize == drawn_offset) {
            return Some(backslash as usize);
        }
        let idx = map.0.partition_point(|e| (e.out_end as usize) <= drawn_offset);
        let Some(e) = map.0.get(idx) else {
            return map.0.last().map(|last| last.src_end as usize);
        };
        let out_start = e.out_start as usize;
        if drawn_offset <= out_start || e.src_len() != e.out_len() {
            Some(e.src_start as usize)
        } else {
            Some(e.src_start as usize + (drawn_offset - out_start))
        }
    } else {
        let idx = map.0.partition_point(|e| (e.out_start as usize) < drawn_offset);
        let Some(e) = idx.checked_sub(1).and_then(|k| map.0.get(k)) else {
            return map.0.first().map(|first| first.src_start as usize);
        };
        let out_end = e.out_end as usize;
        if drawn_offset >= out_end || e.src_len() != e.out_len() {
            Some(e.src_end as usize)
        } else {
            Some(e.src_start as usize + (drawn_offset - e.out_start as usize))
        }
    }
}
