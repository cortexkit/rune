//! Diagrams laid out and written as SVG with a caller's own [`Measure`], as an app without the
//! text engine does: `cargo test -p rune-mermaid --no-default-features --test own_measure`.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use rune_core::time::now;
use rune_mermaid::{
    DiagramStyle, Family, Lines, Measure, MermaidError, TextStyle, try_render_svg_bare_with,
    try_render_svg_with,
};

const LINE: f32 = 16.0;

/// Every character `0` points wide and every line 16 high, broken at spaces.
struct Fixed(f32);

impl Measure for Fixed {
    fn measure(
        &self,
        text: &str,
        _: TextStyle,
        _: &[(Range<usize>, TextStyle)],
        max_width: Option<f32>,
    ) -> Lines {
        let width = |r: Range<usize>| self.0 * text[r].trim_end().chars().count() as f32;
        let mut ranges = Vec::new();
        let mut start = 0;
        for line in text.split('\n') {
            let end = start + line.len();
            let mut from = start;
            for (space, _) in line.match_indices(' ') {
                let next = start + space + 1;
                let word = text[next..end].find(' ').map_or(end, |i| next + i);
                if max_width.is_some_and(|max| width(from..word) > max) {
                    ranges.push(from..next);
                    from = next;
                }
            }
            ranges.push(from..end);
            start = end + 1;
        }
        answer(ranges, width)
    }
}

fn answer(ranges: Vec<Range<usize>>, width: impl Fn(Range<usize>) -> f32) -> Lines {
    let size = [
        ranges.iter().cloned().map(width).fold(0.0, f32::max),
        LINE * ranges.len() as f32,
    ];
    Lines {
        size,
        lines: ranges
            .into_iter()
            .enumerate()
            .map(|(i, r)| (r, LINE * i as f32 + 12.0))
            .collect(),
    }
}

fn svg(src: &str, measure: impl Measure + 'static) -> String {
    try_render_svg_with(src, &DiagramStyle::neutral(false), Rc::new(measure)).expect("draws")
}

fn width(svg: &str) -> f32 {
    let (_, rest) = svg.split_once(" width=\"").expect("a width");
    rest.split_once('"')
        .and_then(|(w, _)| w.parse().ok())
        .expect("a number")
}

const FLOWCHART: &str = "---\ntitle: Orders\n---\nflowchart LR\n  A[Start] -->|yes| B{Paid?}\n  subgraph S[Store]\n    B --> C[(Stock)]\n  end";
const SEQUENCE: &str = "sequenceDiagram\n  participant A as Alice\n  A->>Bob: Hello\n  Note over Bob: Thinking\n  Bob-->>A: Goodbye";
const STATE: &str = "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Active : start\n  Active --> [*]";

#[test]
fn every_label_is_in_the_svg_and_wider_text_makes_a_wider_diagram() {
    let cases: [(&str, &[&str]); 3] = [
        (
            FLOWCHART,
            &["Orders", "Start", "yes", "Paid?", "Store", "Stock"],
        ),
        (SEQUENCE, &["Alice", "Bob", "Hello", "Thinking", "Goodbye"]),
        (STATE, &["Idle", "Active", "start"]),
    ];
    for (src, labels) in cases {
        let narrow = svg(src, Fixed(7.0));
        for label in labels {
            assert!(
                narrow.contains(&format!(">{label}</text>")),
                "{label} in {narrow}"
            );
        }
        let wide = svg(src, Fixed(9.0));
        assert!(
            width(&wide) > width(&narrow),
            "{} > {}",
            width(&wide),
            width(&narrow)
        );
    }
}

#[test]
fn a_box_grows_by_what_its_text_does() {
    let src = "flowchart TD\n  A[Hello]";
    let grown = width(&svg(src, Fixed(9.0))) - width(&svg(src, Fixed(7.0)));
    assert!(
        (grown - 5.0 * 2.0).abs() < 0.02,
        "five characters two points wider each: {grown}"
    );
}

#[test]
fn the_bare_svg_has_no_card() {
    let bare = try_render_svg_bare_with(STATE, &DiagramStyle::neutral(false), Rc::new(Fixed(7.0)))
        .expect("draws");
    assert!(
        bare.contains(">Idle</text>") && !bare.contains("<rect "),
        "{bare}"
    );
}

/// Breaks every text after its second character when a width is given, where no spaces are.
struct Pairs;

impl Measure for Pairs {
    fn measure(
        &self,
        text: &str,
        _: TextStyle,
        _: &[(Range<usize>, TextStyle)],
        max_width: Option<f32>,
    ) -> Lines {
        let split = text.char_indices().nth(2).map_or(text.len(), |(i, _)| i);
        let ranges = if max_width.is_some() {
            vec![0..split, split..text.len()]
        } else {
            vec![0..text.len()]
        };
        answer(ranges, |r| 60.0 * text[r].chars().count() as f32)
    }
}

#[test]
fn lines_are_drawn_as_the_caller_broke_them() {
    let svg = svg("flowchart TD\n  A[日本語文章]", Pairs);
    assert!(
        svg.contains(">日本</tspan>") && svg.contains(">語文章</tspan>"),
        "{svg}"
    );
}

/// What a text was measured in, and how wide it might be.
type Call = (
    String,
    TextStyle,
    Vec<(Range<usize>, TextStyle)>,
    Option<f32>,
);

struct Noted(Rc<RefCell<Vec<Call>>>);

impl Measure for Noted {
    fn measure(
        &self,
        text: &str,
        style: TextStyle,
        spans: &[(Range<usize>, TextStyle)],
        max_width: Option<f32>,
    ) -> Lines {
        self.0
            .borrow_mut()
            .push((text.to_owned(), style, spans.to_vec(), max_width));
        Fixed(7.0).measure(text, style, spans, max_width)
    }
}

#[test]
fn code_is_measured_in_the_monospace_face_on_one_line_and_wrapped() {
    let code = "weights = normalize(scores.map(x => x / total), { axis: 1 })";
    let calls = Rc::new(RefCell::new(Vec::new()));
    svg(
        &format!("flowchart TD\n  A[\"{code}\"] --> B[reads `a.toml` first]"),
        Noted(calls.clone()),
    );
    let calls = calls.borrow();
    let of = |text: &str| calls.iter().filter(|c| c.0 == text).collect::<Vec<_>>();

    let whole = of(code);
    assert!(
        whole.iter().any(|c| c.3.is_none()) && whole.iter().any(|c| c.3.is_some()),
        "one line, then wrapped"
    );
    for (_, style, spans, _) in whole {
        assert_eq!(style.family, Family::Sans);
        let [(range, mono)] = &spans[..] else {
            panic!("one span: {spans:?}")
        };
        assert_eq!((range.clone(), mono.family), (0..code.len(), Family::Mono));
    }
    let mixed = of("reads a.toml first");
    assert!(
        !mixed.is_empty() && mixed.iter().all(|c| c.2.len() == 1 && c.2[0].0 == (6..12)),
        "{mixed:?}"
    );
}

struct Broken;

impl Measure for Broken {
    fn measure(
        &self,
        _: &str,
        _: TextStyle,
        _: &[(Range<usize>, TextStyle)],
        _: Option<f32>,
    ) -> Lines {
        panic!("no fonts")
    }
}

#[test]
fn a_measure_that_panics_costs_the_diagram_alone() {
    let style = DiagramStyle::neutral(false);
    assert_eq!(
        try_render_svg_with(STATE, &style, Rc::new(Broken)),
        Err(MermaidError::InternalError)
    );
    assert!(try_render_svg_with(STATE, &style, Rc::new(Fixed(7.0))).is_ok());
}

/// How long `src` takes to lay out and write.
fn timed(src: &str) -> Duration {
    let start = now();
    svg(src, Fixed(7.0));
    start.elapsed()
}

/// Sources where comparing each thing with every other takes seconds. The bounds are ten times and
/// more what these take now, for a slow or busy machine.
#[test]
fn hostile_sources_draw_quickly() {
    let edges = |link: fn(usize) -> String| (0..390).map(link).collect::<String>();
    let labels: String = (0..18)
        .flat_map(|a| (0..18).map(move |b| format!("a{a} -->|{a}.{b}| b{b}\n")))
        .collect();
    for (what, src) in [
        (
            "edges between two nodes",
            format!("flowchart TD\n{}", edges(|i| format!("A-->|x{i}|B\n"))),
        ),
        (
            "the same between two states",
            format!(
                "stateDiagram-v2\n{}",
                edges(|i| format!("A --> B : x{i}\n"))
            ),
        ),
        (
            "the same between two classes",
            format!("classDiagram\n{}", edges(|i| format!("A --> B : x{i}\n"))),
        ),
        (
            "the same between two entities",
            format!("erDiagram\n{}", edges(|i| format!("A ||--o{{ B : x{i}\n"))),
        ),
        (
            "dotted edges",
            format!(
                "requirementDiagram\nelement a {{\n}}\nelement b {{\n}}\n{}",
                edges(|_| "a - traces -> b\n".to_owned())
            ),
        ),
        (
            "all of a layer to all of the next",
            format!("flowchart TD\n{labels}"),
        ),
        (
            "openers without closers",
            format!("flowchart TD\nA{}", "[(".repeat(8_000)),
        ),
        (
            "a label of closers",
            format!("mindmap\nroot\n  A{}", ")".repeat(16_000)),
        ),
    ] {
        let total = timed(&src);
        assert!(total < Duration::from_secs(1), "{what}: {total:?}");
    }
}
