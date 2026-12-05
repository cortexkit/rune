use rune::render::{KIND_INSET, KIND_RECT, KIND_SHADOW};
use rune::{Color, Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, col};
use rune_kit::{
    CodeEditor, DateField, DateFieldState, DateTimeField, DateTimeFieldState, DateValue, Kit, NumberField,
    NumberFieldState, Select, SelectAppearance, TextArea, TextInput, TimeField, TimeFieldState, root,
};

#[derive(Clone, Copy)]
enum Field {
    Input,
    Area,
    Number,
    Time,
    Code,
    Date,
    DateTime,
    Select,
}

struct App {
    field: Field,
    edit: TextEdit,
    number: NumberFieldState,
    time: TimeFieldState,
    date: DateFieldState,
    date_time: DateTimeFieldState,
    open: bool,
    choice: Option<String>,
}

const RING: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
const CARET: Color = Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };

fn view(s: &App, _: &mut Cx<App>) -> El {
    let mut k = Kit::neutral(true);
    k.c.bg_base = Color::BLACK;
    k.c.hover = Color::WHITE;
    k.c.border_focus = RING;
    k.c.text_base = CARET;
    let mut layers = Vec::new();
    let field = match s.field {
        Field::Input => TextInput::new(&s.edit).on_edit(|s: &mut App| &mut s.edit).build(&k),
        Field::Area => TextArea::new(&s.edit).on_edit(|s: &mut App| &mut s.edit).build(&k),
        Field::Number => NumberField::new(&s.number).on_edit(|s: &mut App| &mut s.number).build(&k),
        Field::Time => TimeField::new(&s.time).key("time").label("Time").on_edit(|s: &mut App| &mut s.time).build(&k),
        Field::Code => CodeEditor::new(&s.edit)
            .label("Code")
            .line_numbers(false)
            .highlight_active_line(false)
            .wrap(true)
            .caret_color(CARET)
            .on_edit(|s: &mut App| &mut s.edit)
            .build(&k),
        Field::Date => DateField::new(&s.date)
            .key("date")
            .label("Date")
            .today(DateValue::new(2026, 4, 15).unwrap())
            .on_edit(|s: &mut App| &mut s.date)
            .build(&k, &mut layers),
        Field::DateTime => DateTimeField::new(&s.date_time)
            .key("date")
            .label("Date and time")
            .today(DateValue::new(2026, 4, 15).unwrap())
            .on_edit(|s: &mut App| &mut s.date_time)
            .build_with_picker(&k, &mut layers),
        Field::Select => Select::new("choice", &["One", "Two"])
            .appearance(SelectAppearance::Field)
            .current(s.choice.as_deref())
            .open(s.open)
            .on_toggle(|s: &mut App| s.open = !s.open)
            .on_close(|s: &mut App| s.open = false)
            .on_choose(|s: &mut App, value, _| {
                s.choice = Some(value.into());
                s.open = false;
            })
            .build(&k, &mut layers),
    };
    root(col().w_full().h_full().padding(24.0).child(field), layers)
}

fn runtime(field: Field) -> Runtime<App> {
    let mut rt = Runtime::new(
        App {
            field,
            edit: TextEdit::new(""),
            number: NumberFieldState::empty(),
            time: TimeFieldState::empty(),
            date: DateFieldState::new(None),
            date_time: DateTimeFieldState::empty(),
            open: false,
            choice: None,
        },
        view,
        (460.0, 420.0),
        Env::new(true, 1.0),
    );
    rt.set_tab_visits_controls(true);
    rt.set_srgb_blend(false);
    rt.frame(0.0);
    rt
}

fn hover(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn assert_chrome(rt: &Runtime<App>, key: &str, from_keys: bool) {
    let focused = rt.elements().into_iter().find(|e| e.focused).expect("field focused");
    assert_eq!(focused.key.as_deref(), Some(key));
    assert_eq!(focused.focus_visible, from_keys);
    assert_eq!(
        rt.instances().iter().any(|i| i.params[1] == KIND_RECT && i.border == RING.premul(1.0)),
        from_keys,
        "{key}: only keyboard focus paints the outline",
    );
    assert_eq!(
        rt.instances().iter().any(|i| [KIND_INSET, KIND_SHADOW].contains(&i.params[1])),
        !from_keys,
        "{key}: only keyboard focus removes the shadow",
    );
    let fill = if from_keys { Color::BLACK } else { Color::WHITE }.premul(1.0);
    assert!(
        rt.instances().iter().any(|i| i.params[1] == KIND_RECT && i.fill == fill),
        "{key}: only keyboard focus suppresses the hover fill"
    );
}

fn assert_tab_chrome(field: Field, key: &str) {
    let mut rt = runtime(field);
    hover(&mut rt, key);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    rt.frame(0.0);
    assert_chrome(&rt, key, true);
}

fn assert_editor_chrome(field: Field) {
    let mut rt = runtime(field);
    hover(&mut rt, "input");
    click(&mut rt, "input");
    assert_chrome(&rt, "input", false);
    assert!(
        rt.instances().iter().any(|i| i.params[1] == KIND_RECT && i.fill == CARET.premul(1.0)),
        "a pointer press still paints the caret"
    );
    assert_tab_chrome(field, "input");
}

#[test]
fn boxed_text_input_only_outlines_keyboard_focus() {
    assert_editor_chrome(Field::Input);
}

#[test]
fn boxed_text_area_only_outlines_keyboard_focus() {
    assert_editor_chrome(Field::Area);
}

#[test]
fn boxed_number_field_only_outlines_keyboard_focus() {
    assert_editor_chrome(Field::Number);
}

#[test]
fn boxed_code_editor_only_outlines_keyboard_focus() {
    assert_editor_chrome(Field::Code);
}

#[test]
fn boxed_time_field_only_outlines_keyboard_focus() {
    let mut rt = runtime(Field::Time);
    hover(&mut rt, "time-hour");
    click(&mut rt, "time-hour");
    assert_chrome(&rt, "time-hour", false);
    assert_tab_chrome(Field::Time, "time-hour");
}

#[test]
fn calendar_returns_focus_without_outline_for_a_mouse_pick_but_with_outline_for_escape() {
    for field in [Field::Date, Field::DateTime] {
        let mut rt = runtime(field);
        click(&mut rt, "date-picker");
        hover(&mut rt, "date-calendar-day-2026-04-18");
        click(&mut rt, "date-calendar-day-2026-04-18");
        let date = match field {
            Field::Date => rt.state.date.value(),
            Field::DateTime => rt.state.date_time.date(),
            _ => unreachable!(),
        };
        assert_eq!(date, DateValue::new(2026, 4, 18));
        hover(&mut rt, "date-picker");
        assert_chrome(&rt, "date-picker", false);

        click(&mut rt, "date-picker");
        assert!(rt.find("date-calendar-grid").is_some());
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(0.0);
        hover(&mut rt, "date-picker");
        assert_chrome(&rt, "date-picker", true);
    }
}

#[test]
fn field_select_only_outlines_keyboard_focus() {
    let mut rt = runtime(Field::Select);
    click(&mut rt, "choice-trigger");
    assert!(rt.state.open);
    hover(&mut rt, "option1");
    click(&mut rt, "option1");
    assert_eq!(rt.state.choice.as_deref(), Some("Two"));
    assert!(!rt.state.open);
    hover(&mut rt, "choice-trigger");
    assert_chrome(&rt, "choice-trigger", false);
    assert_tab_chrome(Field::Select, "choice-trigger");
}
