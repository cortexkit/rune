//! A shaped run that Parley splits into several glyph runs must not take symbol spacing from
//! its own clusters walked twice: the layout stays as wide as the glyphs it draws.

use parley::PositionedLayoutItem;
use rune_core::tok::TextStyle;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::{Color, Ink, Span, TextSystem};

/// How far, in device px, the layout's width reaches past the end of its last glyph set at the
/// font's own advance, and how many glyph runs share one shaped run on some line.
fn trailing_gap_and_split(layout: &parley::Layout<Ink>) -> (f32, usize) {
    let mut end = 0.0f32;
    let mut most_shared = 0usize;
    for line in layout.lines() {
        let mut last_run = None;
        let mut shared = 0usize;
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
            let run = gr.run();
            shared = if last_run.replace(run.index()) == Some(run.index()) { shared + 1 } else { 1 };
            most_shared = most_shared.max(shared);
            let font = run.font();
            let font_ref = FontRef::from_index(font.data.as_ref(), font.index).unwrap();
            let coords: Vec<NormalizedCoord> =
                run.normalized_coords().iter().map(|c| NormalizedCoord::from_bits(c.to_bits())).collect();
            let metrics = font_ref.glyph_metrics(Size::new(run.font_size()), LocationRef::new(&coords));
            let mut pen = gr.offset();
            for g in gr.glyphs() {
                let natural = metrics.advance_width(GlyphId::new(g.id)).unwrap_or(g.advance);
                end = end.max(pen + natural);
                pen += g.advance;
            }
        }
    }
    (layout.full_width() - end, most_shared)
}

/// An underlined span after an arrow splits the one run the text shapes as into glyph runs at
/// the span's edge, with no font fallback involved; a keyboard symbol routed to the font the rest
/// of the text already uses does the same (the macOS test below).
#[test]
fn a_shaped_run_split_into_glyph_runs_ends_at_its_last_glyph() {
    let inter = crate::fonts::default_fonts::DEFAULT_FONTS[0];
    let mut ts = TextSystem::new_local(&[inter], ("Inter", "Inter"));
    let style = TextStyle::new(10.5, 400.0);
    let key = [Span::new(3, 4).underline(Color::BLACK)];
    let range = [Span::new(3, 8).underline(Color::BLACK)];
    let cases: [(&str, &[Span]); 2] = [("→K", &key), ("→1–9", &range)];
    for scale in [1.0f32, 2.0] {
        for (text, spans) in cases {
            let layout = ts.layout_rich(text, spans, style, scale, None);
            let (gap, shared) = trailing_gap_and_split(&layout);
            assert!(shared >= 2, "{text:?} at {scale}x should shape as one run split into glyph runs");
            assert!(
                gap.abs() < 0.05,
                "{text:?} at {scale}x lays out {gap} px wider than its glyphs (width {} px)",
                layout.full_width()
            );
            let plain = ts.layout_rich(text, &[], style, scale, None);
            assert!(
                (layout.full_width() - plain.full_width()).abs() < 1e-3,
                "an underline changed {text:?}'s width at {scale}x: {} vs {} px",
                layout.full_width(),
                plain.full_width()
            );
        }
    }
}

/// The case seen in an app on macOS: the system UI font, whose keyboard symbol fallback is the
/// system font again, so `⌘` and the digits share one shaped run.
#[cfg(target_os = "macos")]
#[test]
fn keyboard_shortcut_in_the_system_font_ends_at_its_last_glyph() {
    let mut ts = TextSystem::new(&[], ("SF Pro Text", "ui-monospace"));
    let style = TextStyle::new(10.5, 400.0);
    for scale in [1.0f32, 2.0] {
        for text in ["⌘1–9", "⌘K"] {
            let layout = ts.layout_rich(text, &[], style, scale, None);
            let (gap, _) = trailing_gap_and_split(&layout);
            // The system font's `trak` table may space each glyph by a fraction of a pixel.
            assert!(
                gap.abs() < 0.5,
                "{text:?} at {scale}x lays out {gap} px wider than its glyphs (width {} px)",
                layout.full_width()
            );
        }
    }
}
