//! A [`RunLayout`] gives each grapheme the glyphs shaped for it and a caret stop where they are
//! drawn, also when Parley splits the one shaped run the text forms into several glyph runs.

use parley::PositionedLayoutItem;
use rune_core::tok::TextStyle;

use super::RunLayout;
use crate::{Color, Ink, Span, TextSystem};

/// The most glyph runs that share one shaped run on some line of `layout`.
fn most_glyph_runs_per_shaped_run(layout: &parley::Layout<Ink>) -> usize {
    let mut most = 0;
    for line in layout.lines() {
        let (mut last, mut shared) = (None, 0);
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
            let index = gr.run().index();
            shared = if last.replace(index) == Some(index) { shared + 1 } else { 1 };
            most = most.max(shared);
        }
    }
    most
}

/// Each grapheme of `r` as (byte, caret x, [(glyph id, glyph x)]), for comparing and for failure
/// messages.
fn graphemes(r: &RunLayout) -> Vec<(u32, f32, Vec<(u32, f32)>)> {
    r.graphemes
        .windows(2)
        .map(|w| {
            let (byte, x, first) = w[0];
            let glyphs = r.glyphs[first as usize..w[1].2 as usize].iter().map(|g| (g.id, g.x)).collect();
            (byte, x, glyphs)
        })
        .collect()
}

/// The glyph ids `r`'s layout draws, left to right.
fn drawn(r: &RunLayout) -> Vec<u32> {
    let mut ids = Vec::new();
    for line in r.layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
            ids.extend(gr.glyphs().map(|g| g.id));
        }
    }
    ids
}

/// For a left-to-right text whose every char shapes to one glyph: the n-th grapheme of `r` owns
/// exactly the n-th glyph the layout draws, and its caret stop is where that glyph is drawn (to
/// the 1/64 px grid caret stops are kept on).
fn assert_each_grapheme_owns_its_glyph(r: &RunLayout, what: &str) {
    let (gs, ids) = (graphemes(r), drawn(r));
    assert_eq!(gs.len(), ids.len(), "{what}: one glyph per grapheme expected; drawn {ids:?}, graphemes {gs:?}");
    for ((byte, x, glyphs), id) in gs.iter().zip(&ids) {
        let ok = matches!(glyphs.as_slice(), [(g, gx)] if g == id && (gx - x).abs() <= 1.0 / 64.0 + 1e-3);
        assert!(
            ok,
            "{what}: grapheme at byte {byte} (caret x {x}) owns {glyphs:?} as (id, x), not glyph {id}; \
             drawn {ids:?}, all graphemes {gs:?}"
        );
    }
}

/// An underlined span splits the one run "→K" and "→1–9" shape as in Inter into glyph runs at
/// the span's edge; the glyphs after the split still belong to the graphemes they draw.
#[test]
fn each_grapheme_of_a_split_shaped_run_owns_the_glyph_it_draws() {
    let inter = crate::fonts::default_fonts::DEFAULT_FONTS[0];
    let mut ts = TextSystem::new_local(&[inter], ("Inter", "Inter"));
    let style = TextStyle::new(10.5, 400.0);
    let key = [Span::new(3, 4).underline(Color::BLACK)];
    let range = [Span::new(3, 8).underline(Color::BLACK)];
    let cases: [(&str, &[Span]); 2] = [("→K", &key), ("→1–9", &range)];
    for scale in [1.0f32, 2.0] {
        for (text, spans) in cases {
            let layout = ts.layout_rich(text, spans, style, scale, None);
            assert!(
                most_glyph_runs_per_shaped_run(&layout) >= 2,
                "{text:?} at {scale}x should shape as one run split into glyph runs"
            );
            let split = RunLayout::new(layout, text);
            assert_each_grapheme_owns_its_glyph(&split, &format!("{text:?} underlined at {scale}x"));
            // An underline changes neither the glyphs nor where they and the caret stops are.
            let plain = RunLayout::new(ts.layout_rich(text, &[], style, scale, None), text);
            assert_eq!(graphemes(&split), graphemes(&plain), "{text:?} at {scale}x");
        }
    }
}

/// The case seen in an app on macOS: the system UI font, whose keyboard symbol fallback is the
/// system font again, so `⌘` and the digits share one shaped run, which Parley splits into two
/// glyph runs after the `⌘`. This goes through [`TextSystem::run_layout`], as text cells do.
#[cfg(target_os = "macos")]
#[test]
fn each_grapheme_of_a_keyboard_shortcut_in_the_system_font_owns_its_glyph() {
    let mut ts = TextSystem::new(&[], ("SF Pro Text", "ui-monospace"));
    let style = TextStyle::new(10.5, 400.0);
    for scale in [1.0f32, 2.0] {
        for text in ["⌘1–9", "⌘K"] {
            let r = ts.run_layout(&super::Run::new(text), style, scale);
            assert_each_grapheme_owns_its_glyph(&r, &format!("{text:?} at {scale}x"));
        }
    }
}
