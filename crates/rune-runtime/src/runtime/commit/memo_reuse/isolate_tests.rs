use crate::memo::{MemoVerifyMode, region_warnings, verify::guard_region_verify};
use crate::text::Span;
use crate::{Cx, Direction, El, Env, Runtime, col, region, rich, text};

const MARKED: &str = "Run \u{2066}npm\u{2069} now";

#[derive(Clone, Copy)]
enum Change {
    None,
    Range,
    Direction,
    Word,
    Span,
}

struct State {
    counter: u32,
    rich: bool,
    id: &'static str,
    change: Change,
}

fn runtime(id: &'static str, rich_text: bool) -> Runtime<State> {
    fn view(s: &State, _: &mut Cx<State>) -> El {
        col().child(text(s.counter.to_string())).child(region(s.id, || {
            let content = if matches!(s.change, Change::Word) { "Run npx now" } else { "Run npm now" };
            let label = if s.rich {
                let command = Span::new(4, 7);
                let command = if matches!(s.change, Change::Span) { command.italic() } else { command.bold() };
                rich(content, vec![Span::new(0, 3).bold(), command])
            } else {
                text(content)
            };
            let range = if matches!(s.change, Change::Range) { 0..3 } else { 4..7 };
            let dir = if matches!(s.change, Change::Direction) { Direction::Rtl } else { Direction::Ltr };
            label.isolate(range, dir)
        }))
    }

    Runtime::new(
        State { counter: 0, rich: rich_text, id, change: Change::None },
        view,
        (240.0, 140.0),
        Env::new(false, 1.0),
    )
}

fn assert_mounted_text(rt: &Runtime<State>) {
    let tree = &rt.core().tree;
    let i = tree.find_slot(|n| n.key.as_deref() == Some(rt.state.id)).expect("mounted region");
    assert_eq!(tree.node(i).text().unwrap().content.as_str(), MARKED);
}

fn warnings_for(id: &str) -> Vec<String> {
    let prefix = format!("rune: region {id:?} ");
    region_warnings().into_iter().filter(|warning| warning.starts_with(&prefix)).collect()
}

#[test]
fn memo_region_isolate_keeps_one_pair_of_marks_without_warning() {
    let _verify = guard_region_verify(MemoVerifyMode::WARN);
    for (id, rich_text) in [("plain-isolate", false), ("rich-isolate", true)] {
        let mut rt = runtime(id, rich_text);
        rt.frame(0.0);
        assert_mounted_text(&rt);
        let builds = rt.core().commit.memo_builds();
        for _ in 0..2 {
            rt.update(|s, _| s.counter += 1);
            rt.frame(0.0);
            assert_mounted_text(&rt);
        }
        assert_eq!(rt.core().commit.memo_builds(), builds, "the region must be reused");
        let warnings = warnings_for(id);
        assert!(warnings.is_empty(), "unchanged text in {id}: {warnings:?}");
    }
}

#[test]
fn memo_region_isolate_still_warns_on_real_changes() {
    let _verify = guard_region_verify(MemoVerifyMode::WARN);
    for (id, change) in [
        ("isolate-range-change", Change::Range),
        ("isolate-direction-change", Change::Direction),
        ("isolate-word-change", Change::Word),
        ("isolate-span-change", Change::Span),
    ] {
        let mut rt = runtime(id, true);
        rt.frame(0.0);
        assert_mounted_text(&rt);
        rt.update(|s, _| { s.change = change; s.counter += 1; });
        rt.frame(0.0);
        assert_mounted_text(&rt);
        assert_eq!(warnings_for(id).len(), 1, "untracked change in {id} must warn");
    }
}
