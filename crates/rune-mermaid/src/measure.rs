//! How big a diagram's texts are and where they break: the one thing layout asks of a text engine.

use std::cell::{Cell, RefCell};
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

    /// Whether to go on. Asked again and again while a source is read, laid out and written, never
    /// more than a few milliseconds of the crate's own work apart, so a caller can keep to a time
    /// limit by its own clock. After a `false` it isn't asked again, no more text is measured, and
    /// the diagram ends in [`crate::MermaidError::Stopped`].
    fn go_on(&self) -> bool {
        true
    }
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
    // Whether that caller has said to stop.
    static STOPPED: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f`, a build, with its texts measured by `measure`.
pub(crate) fn with<R>(measure: Rc<dyn Measure>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Rc<dyn Measure>>, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CALLER.set(self.0.take());
            STOPPED.set(self.1);
        }
    }
    let _restore = Restore(CALLER.replace(Some(measure)), STOPPED.replace(false));
    f()
}

/// Asks the caller whether to go on ([`Measure::go_on`]); once it has said no, `true` for the rest
/// of the build, whose steps then end early with whatever they have: its result is dropped.
pub(crate) fn stopped() -> bool {
    if !STOPPED.get() && caller().is_some_and(|m| !m.go_on()) {
        STOPPED.set(true);
    }
    STOPPED.get()
}

fn caller() -> Option<Rc<dyn Measure>> {
    // Cloned out, so a measure that draws a diagram itself doesn't find the cell borrowed.
    CALLER.with_borrow(Clone::clone)
}

/// `items` until the build is [`stopped`], asked every 256 of them: more than a source of an
/// ordinary length has, so a small diagram's parse asks nothing.
pub(crate) fn until_stopped<T>(items: impl Iterator<Item = T>) -> impl Iterator<Item = T> {
    items
        .enumerate()
        .take_while(|(i, _)| i % 256 != 255 || !stopped())
        .map(|(_, item)| item)
}

/// [`Measure::measure`] by the measure [`with`] set, or else Rune's text engine.
pub(crate) fn lines(
    text: &str,
    style: TextStyle,
    spans: &[(Range<usize>, TextStyle)],
    max_width: Option<f32>,
) -> Lines {
    if stopped() {
        return Lines::default();
    }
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
