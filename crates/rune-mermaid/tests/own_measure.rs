//! Diagrams laid out and written as SVG with a caller's own [`Measure`], as an app without the
//! text engine does: `cargo test -p rune-mermaid --no-default-features --test own_measure`.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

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

/// Says to stop after `left` questions.
struct Counted {
    left: Cell<usize>,
    asked: Cell<usize>,
    measured_after: Cell<bool>,
}

impl Counted {
    fn new(left: usize) -> Rc<Self> {
        Rc::new(Counted {
            left: Cell::new(left),
            asked: Cell::new(0),
            measured_after: Cell::new(false),
        })
    }
}

impl Measure for Counted {
    fn measure(
        &self,
        text: &str,
        style: TextStyle,
        spans: &[(Range<usize>, TextStyle)],
        max_width: Option<f32>,
    ) -> Lines {
        self.measured_after
            .set(self.measured_after.get() || self.asked.get() > self.left.get());
        Fixed(7.0).measure(text, style, spans, max_width)
    }

    fn go_on(&self) -> bool {
        self.asked.set(self.asked.get() + 1);
        self.asked.get() <= self.left.get()
    }
}

/// One of each kind of diagram, with every step of its layout in play.
const KINDS: [&str; 17] = [
    "flowchart LR\n  A[Start] -->|yes| B{Paid?}\n  A --> C\n  C -->|a label that is long enough to wrap| B\n  subgraph S[Store]\n    B --> D[(Stock)]\n  end\n  A --> D",
    "sequenceDiagram\n  participant A as Alice\n  loop daily\n    A->>+Bob: Hello\n    Note over Bob: Thinking\n    Bob-->>-A: Goodbye\n  end",
    "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Active : start\n  state Active {\n    a --> b\n    --\n    c --> d\n  }\n  note right of Idle : waits",
    "classDiagram\n  class A {\n    +int x\n    +run() void\n  }\n  A <|-- B : extends\n  A --> C",
    "erDiagram\n  A ||--o{ B : has\n  A {\n    string id PK \"the key\"\n  }",
    "gantt\n  dateFormat YYYY-MM-DD\n  excludes weekends\n  section One\n  a :a1, 2024-01-01, 3d\n  b :after a1, 5d",
    "pie title Pets\n  \"Cats\" : 60\n  \"Dogs\" : 40",
    "mindmap\n  root\n    one\n      deep\n    two",
    "timeline\n  section Early\n  2020 : a thing : another\n  2021 : more",
    "journey\n  section Go\n  Walk: 3: me, you\n  Run: 5: me",
    "gitGraph\n  commit id: \"one\"\n  branch dev\n  commit tag: \"v1\"\n  checkout main\n  merge dev",
    "quadrantChart\n  x-axis low --> high\n  quadrant-1 Good\n  a: [0.3, 0.6]",
    "xychart-beta\n  x-axis [a, b, c]\n  y-axis \"n\" 0 --> 10\n  bar [1, 5, 9]\n  line [2, 4, 8]",
    "sankey-beta\na,b,3\nb,c,2\na,c,1",
    "block-beta\n  columns 2\n  A B\n  block\n    C\n  end\n  A -- \"x\" --> B",
    "requirementDiagram\n  requirement r {\n    id: 1\n    text: fast\n  }\n  element e {\n    type: test\n  }\n  e - satisfies -> r",
    "C4Context\n  Person(a, \"Alice\", \"A user\")\n  Boundary(b, \"Bank\") {\n    System(s, \"Core\")\n  }\n  Rel(a, s, \"uses\", \"https\")",
];

#[test]
fn a_no_stops_every_kind_of_diagram_wherever_it_comes() {
    let style = DiagramStyle::neutral(false);
    for src in KINDS {
        let all = Counted::new(usize::MAX);
        assert!(
            try_render_svg_with(src, &style, all.clone()).is_ok(),
            "{src}"
        );
        let questions = all.asked.get();
        assert!(questions > 5, "{questions} questions for {src}");
        for n in 0..questions {
            let measure = Counted::new(n);
            assert_eq!(
                try_render_svg_with(src, &style, measure.clone()),
                Err(MermaidError::Stopped),
                "no after {n} for {src}"
            );
            assert_eq!(
                measure.asked.get(),
                n + 1,
                "asked again after a no, for {src}"
            );
            assert!(
                !measure.measured_after.get(),
                "measured after a no, for {src}"
            );
        }
        // The next build starts afresh.
        assert!(try_render_svg_with(src, &style, Counted::new(usize::MAX)).is_ok());
    }
}

/// How long `src` takes to lay out and write, and the longest its [`Measure`] waited for a question.
fn timed(src: &str) -> (Duration, Duration) {
    struct Clock(Cell<Instant>, Cell<Duration>);
    impl Measure for Clock {
        fn measure(
            &self,
            text: &str,
            style: TextStyle,
            spans: &[(Range<usize>, TextStyle)],
            max_width: Option<f32>,
        ) -> Lines {
            let lines = Fixed(7.0).measure(text, style, spans, max_width);
            self.0.set(now());
            lines
        }

        fn go_on(&self) -> bool {
            self.1
                .set(self.1.get().max(self.0.replace(now()).elapsed()));
            true
        }
    }
    let start = now();
    let clock = Rc::new(Clock(Cell::new(start), Cell::default()));
    try_render_svg_with(src, &DiagramStyle::neutral(false), clock.clone()).expect("draws");
    clock.go_on();
    (start.elapsed(), clock.1.get())
}

/// Sources where comparing each thing with every other takes seconds. The bounds are ten times and
/// more what these take now, for a slow or busy machine.
#[test]
fn hostile_sources_draw_quickly_and_keep_asking() {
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
        let (total, wait) = timed(&src);
        assert!(total < Duration::from_secs(1), "{what}: {total:?}");
        assert!(
            wait < Duration::from_millis(200),
            "{what}: {wait:?} without a question"
        );
    }
}
