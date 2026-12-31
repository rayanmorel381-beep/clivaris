use crate::screen::{Color, Frame, Rect, Style};
use crate::terminal::theme::Theme;

pub(super) fn banner(frame: &mut Frame, theme: &Theme, mut area: Rect) -> Rect {
    if area.height < 10 || area.width < 24 {
        return area;
    }
    let large = area.height >= 19 && area.width >= 40;
    let x = area.x + 1;
    let y = area.y;
    let white = Color::Rgb(255, 255, 255);
    if let Some((px, py)) = frame.pixels.filter(|_| {
        large
            && !matches!(
                std::env::var("CLIVARIS_LOGO").as_deref(),
                Ok("off" | "0" | "false")
            )
    }) {
        let ratio = (f32::from(py) * f32::from(frame.area().width))
            / (f32::from(px) * f32::from(frame.area().height));
        let columns = (6. * ratio).round().clamp(4., 15.) as u16;
        frame.logo = Some(crate::terminal::graphics::Logo {
            name: Theme::names()
                .find(|name| *name == theme.name())
                .unwrap_or("Spectre Nocturne"),
            x,
            y,
            columns,
            rows: 6,
        });
    }
    let graphic = frame.logo.is_some();
    let height = if graphic {
        7
    } else if large {
        3
    } else {
        1
    };
    let start = x + frame.logo.map_or(0, |logo| logo.columns + 2);
    let label = if large { "C l i v a r i s" } else { "Clivaris" };
    for (i, c) in label.chars().enumerate() {
        frame.put(
            start + i as u16,
            y + if graphic { 2 } else { 0 },
            &c.to_string(),
            Style::default().fg(theme.gradient(i, label.len()).mix(white, 0.36)),
        );
    }
    let tx = if large { start } else { start + 10 };
    let ty = y + if graphic {
        4
    } else if large {
        1
    } else {
        0
    };
    let name = theme.name();
    if tx + name.chars().count() as u16 <= area.x + area.width {
        for (i, c) in name.chars().enumerate() {
            frame.put(
                tx + i as u16,
                ty,
                &c.to_string(),
                Style::default().fg(Color::Magenta),
            );
        }
    }
    area.y += height;
    area.height -= height;
    area
}
