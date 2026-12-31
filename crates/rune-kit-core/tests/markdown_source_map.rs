#![cfg(feature = "markdown")]

use std::ops::Range;

use rune::{Env, Runtime};
use rune_kit_core::markdown::{Dialect, InputEdit, InputTransform, Markdown, MarkdownSourceMap, MarkdownStyle};

fn selection_source(
    source: &'static str,
    transform: Option<InputTransform>,
    leaf_fragment: &str,
    shown: &str,
) -> Option<Range<usize>> {
    let map = match &transform {
        Some(transform) => MarkdownSourceMap::new_with_transform(source, Dialect::new(), transform),
        None => MarkdownSourceMap::new(source),
    };
    let mut rt = Runtime::new(
        (source, transform),
        |&(source, ref transform), _| {
            let mut md = Markdown::new(source).selectable(true);
            if let Some(transform) = transform {
                md = md.input_transform(transform.clone());
            }
            md.render(&MarkdownStyle::neutral(true)).key("reader")
        },
        (480.0, 600.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let elements = rt.elements();
    let root = elements.iter().find(|e| e.key.as_deref() == Some("reader")).unwrap();
    let prefix = format!("{}/", root.path);
    let item = elements
        .iter()
        .find(|e| e.path.contains(leaf_fragment) && e.text.as_ref().is_some_and(|text| text.contains(shown)))
        .unwrap_or_else(|| panic!("no {shown:?} under {leaf_fragment:?}"));
    let start = item.text.as_ref().unwrap().find(shown).unwrap();
    let path = item.path.clone();
    rt.update(|_, tx| tx.select_text(path, start..start + shown.len()));
    rt.frame(1.0 / 60.0);
    let selection = rt.selection()?;
    let selected = selection.texts().iter().find(|piece| piece.is_selected())?;
    map.source_range(selected.path().strip_prefix(&prefix).unwrap(), selected.range())
}

#[test]
fn inline_code_selection_skips_bidi_marks_and_padding() {
    let source = "Say `cargo test` then stop";
    assert_eq!(selection_source(source, None, "reader/", "cargo"), Some(5..10));
    assert_eq!(selection_source(source, None, "reader/", "\u{202f}"), None);
}

#[test]
fn diff_selection_starts_at_the_selected_lines_source() {
    let source = "Run `cargo` here.\n\n```\nold\nword\n```\n\n```diff\n-old\n+new\n```";
    assert_eq!(selection_source(source, None, "/l0/", "old"), Some(46..49));
    assert_eq!(selection_source(source, None, "/l1/", "new"), Some(51..54));
}

#[test]
fn partial_selection_maps_to_the_whole_equal_length_replacement() {
    let source = "First **@abc** and \\*";
    let rename =
        InputTransform::new(|raw| raw.find("@abc").map(|at| InputEdit::new(at..at + 4, "Name")).into_iter().collect());
    assert_eq!(selection_source(source, Some(rename.clone()), "reader/", "am"), Some(8..12));
    assert_eq!(selection_source(source, Some(rename), "reader/", "*"), Some(19..21));
}
