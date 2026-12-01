use rune::{Cx, El, Env, Runtime, col, text};
use rune_kit::{Kit, Menu, MenuItem, root};
use serde_json::Value;

use super::support::find;

fn view(_: &(), _: &mut Cx<()>) -> El {
    let k = Kit::neutral(true);
    let mut layer = Vec::new();
    let trigger = Menu::new("sort")
        .trigger(text("Sort"))
        .item(MenuItem::new("Name").key("by-name").radio(true))
        .item(MenuItem::new("Date").key("by-date").radio(false))
        .item(MenuItem::new("Descending").key("descending").checked(true))
        .open(true)
        .build(&k, &mut layer);
    root(col().child(trigger), layer)
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| node(child, key))
}

#[test]
fn radio_menu_items_expose_their_role_and_checked_state() {
    let mut rt = Runtime::new((), view, (480.0, 320.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    for (key, role, native_role, state) in [
        ("by-name", "menuitemradio", "menu-item-radio", "checked"),
        ("by-date", "menuitemradio", "menu-item-radio", "unchecked"),
        ("descending", "menuitemcheckbox", "menu-item-check-box", "checked"),
    ] {
        assert_eq!(find(&rt, key).role, role, "{key}");
        let item = node(&tree, key).unwrap_or_else(|| panic!("no accessibility node {key}: {tree}"));
        assert_eq!(item["role"], native_role, "{key}");
        assert!(
            item["states"].as_array().is_some_and(|states| states.iter().any(|value| value == state)),
            "{key}: {item}"
        );
    }
}
