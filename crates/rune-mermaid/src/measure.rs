//! How big a diagram's texts are and where they break: the one thing layout asks of a text engine.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use rune::TextStyle;

/// Sizes a diagram's texts and breaks them into lines. Rune's text engine does it for
/// [`crate::render_svg`] and the rest; a caller with its own passes one to
/// [`crate::try_render_svg_with`], which draws the lines as answered and breaks no text itself.
pub trait Measure {
    /// `text` set in `style`, except `spans`: the byte ranges set in a style of their own, in
    /// order. They are the code in a label, in the monospace family ([`crate::Family::Mono`]),
    /// and cover all of a label that is code. Lines are `style`'s [`TextStyle::line_px`] high.
    ///
    /// With `max_width` points the text breaks wherever its language lets it so its lines fit;
    /// `None` breaks it only at its own line breaks (`\n`).
    fn measure(
        &self,
        text: &str,
        style: TextStyle,
        spans: &[(Range<usize>, TextStyle)],
        max_width: Option<f32>,
    ) -> Lines;
}

/// A text broken into lines by [`Measure`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    /// The widest line's width and all the lines' height, in points.
    pub size: [f32; 2],
    /// Each line from the top: the bytes of the text it shows, without the line break that ends
    /// it, and its baseline in points from the top of the first line.
    pub lines: Vec<(Range<usize>, f32)>,
}

/// Rune's text engine.
#[cfg(feature = "text-engine")]
struct Engine;

#[cfg(feature = "text-engine")]
impl Measure for Engine {
    fn measure(
        &self,
        text: &str,
        style: TextStyle,
        spans: &[(Range<usize>, TextStyle)],
        max_width: Option<f32>,
    ) -> Lines {
        let size = engine_size(text, style, spans, max_width);
        // `measure_lines` takes one style, so a wrapped label that is all code breaks in its own.
        let style = match spans {
            [(r, code)] if max_width.is_some() && *r == (0..text.len()) => *code,
            _ => style,
        };
        // Two points of slack, as the label's element has, so rounding never breaks a line again.
        Lines {
            size,
            lines: rune::text::measure_lines(text, style, max_width.map(|_| size[0] + 2.0)),
        }
    }
}

#[cfg(feature = "text-engine")]
fn engine_size(
    text: &str,
    style: TextStyle,
    spans: &[(Range<usize>, TextStyle)],
    max_width: Option<f32>,
) -> [f32; 2] {
    let runs: Vec<rune::Span> = spans
        .iter()
        .map(|(r, s)| rune::Span::new(r.start, r.end).mono().size(s.size))
        .collect();
    rune::text::measure(text, &runs, style, max_width).into()
}

thread_local! {
    // The caller's measure for the one synchronous build running, restored on `Drop` by `with`.
    static CALLER: RefCell<Option<Rc<dyn Measure>>> = const { RefCell::new(None) };
}

/// Runs `f`, a build, with its texts measured by `measure`.
pub(crate) fn with<R>(measure: Rc<dyn Measure>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Rc<dyn Measure>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CALLER.set(self.0.take());
        }
    }
    let _restore = Restore(CALLER.replace(Some(measure)));
    f()
}

fn caller() -> Option<Rc<dyn Measure>> {
    // Cloned out, so a measure that draws a diagram itself doesn't find the cell borrowed.
    CALLER.with_borrow(Clone::clone)
}

/// [`Measure::measure`] by the measure [`with`] set, or else Rune's text engine.
pub(crate) fn lines(
    text: &str,
    style: TextStyle,
    spans: &[(Range<usize>, TextStyle)],
    max_width: Option<f32>,
) -> Lines {
    match caller() {
        Some(m) => m.measure(text, style, spans, max_width),
        #[cfg(feature = "text-engine")]
        None => Engine.measure(text, style, spans, max_width),
        #[cfg(not(feature = "text-engine"))]
        None => unreachable!("without the text engine every build runs in `with`"),
    }
}

/// [`lines`]' size alone, which Rune's text engine answers without listing the lines.
pub(crate) fn size(
    text: &str,
    style: TextStyle,
    spans: &[(Range<usize>, TextStyle)],
    max_width: Option<f32>,
) -> [f32; 2] {
    #[cfg(feature = "text-engine")]
    if caller().is_none() {
        return engine_size(text, style, spans, max_width);
    }
    lines(text, style, spans, max_width).size
}
