use rune::{Cx, El, Env, Runtime, col, text};
use rune_kit::{Kit, Menu, MenuItem, root};

use super::support::{find, find_all};

const NOTE: &str = "Choose how files are sorted in this view. The order you choose here applies only to this folder.";

fn view(standard: &bool, _: &mut Cx<bool>) -> El {
    let k = Kit::neutral(true);
    let mut layer = Vec::new();
    let mut menu = Menu::new("sort")
        .trigger(text("Sort"))
        .open(true)
        .group_label("Order")
        .group_label(NOTE)
        .item(MenuItem::new("Name"));
    if *standard {
        menu = menu.standard();
    }
    let trigger = menu.build(&k, &mut layer);
    root(col().w_full().h_full().padding(16.0).child(trigger), layer)
}

#[test]
fn menu_group_labels_wrap_and_grow_without_changing_short_rows() {
    for (standard, short_height, line_height, pad_x, pad_y) in
        [(false, 28.0, 12.0, 12.0, 0.0), (true, 26.0, 18.0, 8.0, 4.0)]
    {
        let mut rt = Runtime::new(standard, view, (226.0, 360.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let short = find(&rt, "label0");
        assert_eq!(short.rect[3], short_height, "standard={standard}");

        let long = find(&rt, "label1");
        let [x, y, w, h] = long.rect;
        let prefix = format!("{}/", long.path);
        let note = find_all(&rt, |e| e.path.starts_with(&prefix) && e.text.as_deref() == Some(NOTE))
            .pop()
            .expect("the group label text");
        let [tx, ty, tw, th] = note.rect;
        assert!(h > short_height, "standard={standard}: long row is {h} points high");
        assert!(note.text_size.unwrap()[1] > 2.0 * line_height, "standard={standard}: {note:?}");
        assert!(tx >= x + pad_x && tx + tw <= x + w - pad_x, "the text fits inside the row's horizontal padding");
        assert!(ty >= y + pad_y && ty + th <= y + h - pad_y, "the text fits inside the row's vertical padding");
        assert_eq!(note.visible, note.rect, "the scroll viewport leaves the whole note visible");
    }
}
