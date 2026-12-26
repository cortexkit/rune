//! [`Markdown::table_frame_with`]: which tables it's given, where what it returns stands, and that
//! the memo never skips it.

use std::cell::RefCell;
use std::rc::Rc;

use rune::runtime::ElementInfo;
use rune::{Cx, Env, Runtime, col};

use super::super::memo::{block_builds, reset_block_builds};
use super::super::*;
use crate::{Kit, ScrollBar, ScrollBarStyle};

/// Four columns that a 300 point column can't show even at their narrowest.
const WIDE: &str = concat!(
    "| Characteristics | Characteristics | Characteristics | Characteristics |\n",
    "|---|---|---|---|\n",
    "| Representation | Representation | Representation | Representation |\n",
);
const NARROW: &str = "| Who | Role |\n|---|---|\n| Ada | Writer |\n";

type Seen = Rc<RefCell<Vec<(usize, bool)>>>;

struct Page {
    doc: String,
    style: MarkdownStyle,
    streaming: bool,
    label: &'static str,
    seen: Seen,
}

/// Each table's viewport in a frame of its own with a bar that always shows, and focusable while
/// the table overflows.
fn view(page: &Page, _: &mut Cx<Page>) -> El {
    let bar = ScrollBarStyle::from_kit(&Kit::neutral(true)).horizontal().always_visible();
    let (seen, label) = (page.seen.clone(), page.label);
    let md = Markdown::new(page.doc.as_str())
        .scroll_wide(true)
        .streaming(page.streaming)
        .selectable(true)
        .table_frame_with(move |viewport, table| {
            seen.borrow_mut().push((table.index, table.overflows));
            let viewport = viewport.focusable(table.overflows).label(label).scroll_bar_styled(bar);
            col().key(format!("table-{}", table.index)).w_full().child(viewport)
        });
    // The window stretches the outermost element, so the column stands inside one.
    col().child(col().w(300.0).child(md.render(&page.style).key("md")))
}

fn page(doc: &str, style: MarkdownStyle, streaming: bool) -> (Runtime<Page>, Seen) {
    let seen = Seen::default();
    let page = Page { doc: doc.to_owned(), style, streaming, label: "Table", seen: seen.clone() };
    let mut rt = Runtime::new(page, view, (400.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    (rt, seen)
}

/// The viewports' tables in the order they were last built in.
fn given(seen: &Seen) -> Vec<(usize, bool)> {
    std::mem::take(&mut *seen.borrow_mut())
}

fn by_path<S>(rt: &Runtime<S>, end: &str) -> ElementInfo {
    let mut all = rt.elements().into_iter();
    all.find(|e| e.path.ends_with(end)).unwrap_or_else(|| panic!("nothing at {end:?}"))
}

fn style() -> MarkdownStyle {
    MarkdownStyle::neutral(true).text_width(300.0).table_full_width(true)
}

#[test]
fn every_table_is_given_in_order_with_whether_it_overflows() {
    let quoted: String = NARROW.lines().map(|line| format!("> {line}\n")).collect();
    let listed: String = WIDE.lines().map(|line| format!("  {line}\n")).collect();
    let doc = format!("Before.\n\n{WIDE}\n{quoted}\n- Item\n\n{listed}\nAfter.\n");
    let (_, seen) = page(&doc, style(), false);
    assert_eq!(given(&seen), [(0, true), (1, false), (2, true)]);
    // Without the text's width nothing says whether a table fits.
    let (_, seen) = page(&doc, MarkdownStyle::neutral(true), false);
    assert_eq!(given(&seen), [(0, false), (1, false), (2, false)]);
}

#[test]
fn the_frame_stands_inside_the_outline_and_scrolls_the_table_alone() {
    let (mut rt, _) = page(WIDE, style(), false);
    let (table, framed) = (by_path(&rt, "/b0"), by_path(&rt, "/table-0"));
    assert_eq!(table.role, "table");
    assert!(framed.path.starts_with(&format!("{}/", table.path)), "{} in {}", framed.path, table.path);
    let viewport = by_path(&rt, "/scroll");
    assert!(viewport.focusable && viewport.rect[2] <= 300.5, "{viewport:?}");
    assert!(!by_path(&page(NARROW, style(), false).0, "/scroll").focusable, "a table that fits");

    let row = by_path(&rt, "/r0");
    assert!(row.rect[2] > 301.0, "the row is wider than the text: {row:?}");
    rt.wheel_xy(100.0, row.rect[1] + 8.0, -60.0, 0.0);
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    assert!((by_path(&rt, "/r0").rect[0] - (row.rect[0] - 60.0)).abs() < 1.0);
    assert_eq!(by_path(&rt, "/b0").rect, table.rect, "the outline stays");
}

#[test]
fn the_frame_replaces_the_styles_own_bar() {
    let bar = |rt: &Runtime<Page>| {
        let all = rt.elements();
        all.iter().filter(|e| e.path.contains("scroll-scroll-area") && e.path.ends_with("/thumb")).count()
    };
    let ink = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    let (plain, _) = page(WIDE, style(), false);
    let (with_bar, _) = page(WIDE, style().table_scroll_bar(ink, ink), false);
    assert_eq!(bar(&with_bar), bar(&plain), "one bar, the app's");
}

#[test]
fn the_memo_never_skips_the_frame_and_keeps_the_blocks_beside_it() {
    let doc = format!("Before.\n\n{WIDE}\nAfter.\n");
    for streaming in [false, true] {
        let (mut rt, seen) = page(&doc, style(), streaming);
        assert_eq!(given(&seen), [(0, true)]);
        reset_block_builds();
        rt.update(|page, _| page.label = "Prices");
        rt.frame(0.0);
        assert_eq!(given(&seen), [(0, true)], "streaming {streaming}");
        assert_eq!(by_path(&rt, "/scroll").label.as_deref(), Some("Prices"));
        assert_eq!(block_builds(), 0, "rows and paragraphs came from the memo, streaming {streaming}");
    }
}

#[test]
fn a_long_streams_tables_keep_their_numbers_while_it_grows() {
    // More blocks than one chunk of a stream's memo holds, with a table in every second chunk.
    let mut doc = String::new();
    for at in 0..200 {
        doc.push_str(&if at % 64 == 1 { format!("{WIDE}\n") } else { format!("Paragraph {at}.\n\n") });
    }
    let (mut rt, seen) = page(&doc, style(), true);
    let all = [(0, true), (1, true), (2, true), (3, true)];
    assert_eq!(given(&seen), all);
    for word in ["The ", "end ", "comes."] {
        rt.update(|page, _| page.doc.push_str(word));
        rt.frame(1.0 / 60.0);
        assert_eq!(given(&seen), all, "after {word:?}");
    }
}

#[test]
fn a_document_without_the_hook_is_built_as_before() {
    fn plain((): &(), _: &mut Cx<()>) -> El {
        let md = Markdown::new(WIDE).scroll_wide(true).render(&style()).key("md");
        col().child(col().w(300.0).child(md))
    }
    let mut rt = Runtime::new((), plain, (400.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (table, viewport) = (by_path(&rt, "/b0"), by_path(&rt, "/scroll"));
    assert_eq!(viewport.path, format!("{}/scroll", table.path));
    assert!(!viewport.focusable);
}

/// The role of each part right inside the first element with `role` that a screen reader is told of.
fn roles_in(node: &serde_json::Value, role: &str) -> Option<Vec<String>> {
    let parts = node["children"].as_array().map_or(&[][..], Vec::as_slice);
    if node["role"] == role {
        return Some(parts.iter().map(|part| part["role"].as_str().unwrap_or_default().to_owned()).collect());
    }
    parts.iter().find_map(|part| roles_in(part, role))
}

#[test]
fn only_the_viewport_stands_between_a_table_and_its_rows_for_a_screen_reader() {
    fn view(doc: &&'static str, _: &mut Cx<&'static str>) -> El {
        let md = Markdown::new(*doc).scroll_wide(true).table_frame_with(|viewport, table| {
            viewport.role(if table.overflows { "rowgroup" } else { "none" })
        });
        col().child(col().w(300.0).child(md.render(&style())))
    }
    let tree = |doc| {
        let mut rt = Runtime::new(doc, view, (400.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.accessibility_json()
    };
    let wide = tree(WIDE);
    assert_eq!(roles_in(&wide, "table").unwrap(), ["row-group"]);
    assert_eq!(roles_in(&wide, "row-group").unwrap(), ["row", "row"]);
    assert_eq!(roles_in(&tree(NARROW), "table").unwrap(), ["row", "row"]);
}
