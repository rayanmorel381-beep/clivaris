use crate::{config::Config, ui};
use crate::{
    screen::{Color, Frame},
    terminal::theme::Theme,
    ui::app::App,
};

#[test]
fn palettes_recolor_the_logo_and_terminal_without_changing_content() {
    let cwd = std::env::current_dir().unwrap();
    let params = crate::platform::parameters(&Config::<std::alloc::System>::default(),&[],&cwd,"Clivaris",false);
    let mut app = App::new(cwd, "Clivaris".into());
    app.command_mode = true;
    app.push(ui::app::LineKind::System, "historique");
    let bus = crate::platform::log_bus(4).unwrap();
    let mut frame = Frame::new(80, 24);
    let mut logos = Vec::new();
    let mut borders = Vec::new();
    for name in Theme::names() {
        app.theme = Theme::named(&name.to_lowercase());
        frame
            .draw(|f| ui::draw(f, &mut app, &[], &[], &params, &bus))
            .unwrap();
        let text: String = frame.cells().iter().map(|c| c.symbol()).collect();
        assert!(
            text.contains("historique") && text.contains(name) && text.contains("C l i v a r i s")
        );
        assert!(!text.contains(['▀', '▄']));
        let logo: Vec<_> = frame.cells()[1..16].iter().map(|c| (c.fg, c.bg)).collect();
        assert_eq!(frame.cells()[0].bg, Color::Rgb(0, 0, 0));
        assert!(!logo.is_empty() && !logos.contains(&logo));
        logos.push(logo);
        let border = frame.cells()[3 * 80].fg;
        assert!(!borders.contains(&border));
        borders.push(border);
    }
    assert_eq!(logos.len(), 10);
    let selected = app.theme.as_ref().unwrap().name().to_owned();
    assert!(app
        .theme_command("/theme inconnu")
        .unwrap()
        .contains("Unknown"));
    assert_eq!(app.theme.as_ref().unwrap().name(), selected);
    assert!(app.theme_command("/theme").unwrap().contains("GitHub"));
    assert_eq!(Theme::named("default").unwrap().name(), "Spectre Nocturne");
}
