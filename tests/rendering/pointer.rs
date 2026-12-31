use super::*;

#[test]
fn full_input_and_panel_hit_areas() {
    let mut c = ctx::<()>(120, 35);
    c.app.command_mode = true;
    c.app.input = "école".into();
    c.draw();
    for y in 32..35 {
        c.app.handle_key(key(KeyCode::Click(119, y)));
        assert_eq!(c.app.cursor, "école".len());
        c.app.handle_key(key(KeyCode::Click(46, y)));
        assert_eq!(c.app.cursor, 0);
        c.app.handle_key(key(KeyCode::Click(50, y)));
        assert_eq!(c.app.cursor, "é".len());
    }
    c.app.handle_key(key(KeyCode::Click(44, 1)));
    assert!(matches!(c.app.view, View::Params));
    c.draw();
    c.app.handle_key(key(KeyCode::Click(75, 31)));
    assert!(matches!(c.app.view, View::Chat));
}

#[test]
fn picker_clicks_use_visible_filtered_rows_and_block_underlying_panels() {
    use crate::ui::app::KeyOutcome;
    let mut c = ctx::<()>(100, 30);
    c.app.modal = Modal::Picker {
        items: vec![("other".into(), "".into()), ("match".into(), "".into())],
        cursor: 0,
        filter: "match".into(),
    };
    c.draw();
    assert!(matches!(c.app.handle_key(key(KeyCode::Enter)), KeyOutcome::PickerPick(1)));
    for x in [16, 44, 83] {
        assert!(matches!(
            c.app.handle_key(key(KeyCode::Click(x, 9))),
            KeyOutcome::PickerPick(1)
        ));
    }
    for (x, y) in [(16, 10), (15, 9), (0, 1)] {
        assert!(matches!(
            c.app.handle_key(key(KeyCode::Click(x, y))),
            KeyOutcome::None
        ));
    }
    assert!(matches!(c.app.view, View::Chat));
}

#[test]
fn command_click_prepares_without_executing() {
    let mut c = ctx::<()>(80, 24);
    c.app.command_mode = true;
    c.app.push(LineKind::System, "/help  /quit");
    c.draw();
    c.app.handle_key(key(KeyCode::Click(12, 1)));
    assert_eq!(c.app.input, "/quit");
    assert!(c.app.prompt_history.is_empty());
}

#[test]
fn help_click_follows_the_displayed_command() {
    let mut c = ctx::<()>(100, 40);
    c.app.view = View::Help;
    c.draw();
    let row = c
        .terminal
        .cells()
        .chunks(100)
        .position(|cells| {
            cells
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
                .contains("/new")
        })
        .expect("visible /new shortcut");
    c.app.handle_key(key(KeyCode::Click(98, row as u16)));
    assert_eq!(c.app.input, "/new");
    assert!(matches!(c.app.view, View::Chat));
}
