use super::{screen::Color, theme::Theme};
use std::io;

#[derive(Default)]
pub struct Background {
    selection: Selection,
    cache: Option<Canvas>,
}

#[derive(Default)]
enum Selection {
    #[default]
    Black,
    Solid,
    Auto,
    Fixed(Theme),
}

struct Canvas {
    size: (u16, u16),
    name: String,
    colors: Vec<Color>,
}

impl Background {
    pub fn named(name: &str) -> Option<Self> {
        let selection = if name.eq_ignore_ascii_case("noir") || name.eq_ignore_ascii_case("black") {
            Selection::Black
        } else if name.eq_ignore_ascii_case("uni") || name.eq_ignore_ascii_case("solid") {
            Selection::Solid
        } else if name.eq_ignore_ascii_case("auto") {
            Selection::Auto
        } else {
            Selection::Fixed(Theme::named(name)?)
        };
        Some(Self {
            selection,
            cache: None,
        })
    }

    pub(crate) fn black(&self) -> bool {
        matches!(self.selection, Selection::Black)
    }
    pub fn name(&self) -> &str {
        match &self.selection {
            Selection::Black => "black",
            Selection::Solid => "solid",
            Selection::Auto => "auto",
            Selection::Fixed(t) => t.name(),
        }
    }

    pub fn startup() -> io::Result<Self> {
        if let Some(dir) = crate::platform::config_dir() {
            match std::fs::read_to_string(dir.join("clivaris/background")) {
                Ok(name) => return Ok(Self::named(name.trim()).unwrap_or_default()),
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                Err(_) => {}
            }
        }
        Ok(Self::default())
    }

    pub(crate) fn selected<'a>(&'a self, active: &'a Theme) -> Option<&'a Theme> {
        match &self.selection {
            Selection::Black | Selection::Solid => None,
            Selection::Auto => Some(active),
            Selection::Fixed(t) => Some(t),
        }
    }

    pub(crate) fn colors(&mut self, active: &Theme, size: (u16, u16)) -> &[Color] {
        let theme = match &self.selection {
            Selection::Black | Selection::Solid => return &[],
            Selection::Auto => active,
            Selection::Fixed(theme) => theme,
        };
        if !self
            .cache
            .as_ref()
            .is_some_and(|c| c.size == size && c.name == theme.name())
        {
            let (w, h) = size;
            let mut colors = Vec::with_capacity(usize::from(w) * usize::from(h));
            for row in 0..h {
                for col in 0..w {
                    let mut sum = [0.; 3];
                    for i in 0..4 {
                        let x =
                            (f32::from(col) + if i % 2 == 0 { 0.25 } else { 0.75 }) / f32::from(w);
                        let y = (f32::from(row) + if i < 2 { 0.25 } else { 0.75 }) / f32::from(h);
                        for (channel, value) in sum.iter_mut().zip(sample(theme, x, y)) {
                            *channel += value * 0.25;
                        }
                    }
                    let [r, g, b] = sum.map(|v| v.round() as u8);
                    colors.push(Color::Rgb(r, g, b));
                }
            }
            self.cache = Some(Canvas {
                size,
                name: theme.name().into(),
                colors,
            });
        }
        &self.cache.as_ref().unwrap().colors
    }
}

pub(super) fn sample(theme: &Theme, x: f32, y: f32) -> [f32; 3] {
    let (tone, intensity) = pattern(theme.name(), x, y);
    let tone = tone.clamp(0., 1.) * 5.;
    let k = (tone as usize).min(4);
    let rgb = |i| match theme.gradient(i, 6) {
        Color::Rgb(r, g, b) => [r, g, b].map(f32::from),
        _ => unreachable!(),
    };
    let (a, b) = (rgb(k), rgb(k + 1));
    let tint = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * (tone - k as f32));
    let gain = intensity.clamp(0., 1.) * 43. / tint[0].max(tint[1]).max(tint[2]).max(1.);
    [
        7. + gain * tint[0],
        9. + gain * tint[1],
        15. + gain * tint[2],
    ]
}

fn pattern(name: &str, x: f32, y: f32) -> (f32, f32) {
    let glow = |d: f32, width: f32| 1. / (1. + (d / width).powi(2));
    let radius = |cx: f32, cy: f32| ((x - cx) * 1.6).hypot(y - cy);
    match name {
        "Aurore" => {
            let wave = y - 0.33 - 0.16 * (x * 6.3).sin() - 0.05 * (x * 13.).cos();
            (
                0.25 + 0.65 * x,
                0.12 + 0.62 * glow(wave, 0.19) + 0.20 * glow(wave + 0.18, 0.14),
            )
        }
        "Braise" => {
            let edge = y + 0.08 * (x * 7.).cos() + 0.04 * (x * 21.).sin();
            (edge - 0.18, 0.1 + 0.9 * edge.max(0.).powi(4))
        }
        "Pulsar" => {
            let r = radius(0.75, 0.36);
            (
                0.83 - r,
                0.10 + 0.50 * glow(r, 0.34)
                    + 0.47 * glow(r - 0.25, 0.12)
                    + 0.2 * glow(r - 0.46, 0.15),
            )
        }
        "Glacier" => {
            let ridge = 0.5 + 0.5 * ((x * 2.1 + y * 0.85) * std::f32::consts::TAU).cos();
            (0.26 + 0.61 * x, 0.1 + 0.34 * x + 0.42 * ridge)
        }
        "Champagne" => {
            let t = x * 0.8 + y * 0.5;
            (
                t,
                0.14 + 0.56 * glow(t - 0.79, 0.13) + 0.28 * glow(t - 0.61, 0.105),
            )
        }
        "Titane" => {
            let t = x - 0.3 * y;
            (
                0.2 + t,
                0.12 + 0.27 * glow(t - 0.07, 0.17) + 0.43 * glow(t - 0.7, 0.13),
            )
        }
        "Vampire" => {
            let d = radius(0.81, 0.42);
            (
                0.58 + 0.32 * d,
                0.1 + 0.83 * glow(d - 0.34, 0.165) + 0.23 * glow(d - 0.5, 0.2),
            )
        }
        "GitHub" => {
            let wave = y - 0.54 + 0.16 * (5. * x).sin();
            (
                0.85 + 0.1 * x,
                0.08 + 0.58 * x * glow(wave, 0.19) + 0.23 * glow(wave + 0.36, 0.14),
            )
        }
        "Sombre" => (0.12 + 0.85 * x, 0.04 + 0.31 * radius(0.47, 0.4).powi(2)),
        "Ubuntu" => (
            0.12 + 0.85 * x,
            0.17 + 0.7 * glow(radius(0.98, 0.85), 0.58) + 0.47 * glow(radius(0., 0.), 0.48),
        ),
        _ => (x, 0.1 + 0.52 * glow(y - 0.68 + 0.3 * x, 0.23)),
    }
}

#[test]
fn backgrounds_are_distinct_cached_and_independent() {
    let light = Theme::named("Glacier").unwrap();
    let dark = Theme::named("Vampire").unwrap();
    let mut seen = Vec::new();
    for name in Theme::names() {
        let mut bg = Background::named(name).unwrap();
        let pixels = bg.colors(&light, (80, 24)).to_vec();
        assert_eq!(pixels.len(), 1920);
        assert!(pixels.iter().any(|pixel| *pixel != pixels[0]));
        assert!(!seen.contains(&pixels));
        assert_eq!(bg.colors(&dark, (80, 24)), pixels);
        seen.push(pixels);
        assert_eq!(bg.colors(&light, (1, 1)).len(), 1);
    }
    let mut auto = Background::named("auto").unwrap();
    let initial = auto.colors(&light, (80, 24)).to_vec();
    assert_ne!(auto.colors(&dark, (80, 24)), initial);
    assert!(Background::named("uni")
        .unwrap()
        .colors(&dark, (80, 24))
        .is_empty());
}

#[test]
fn backgrounds_preserve_spaces_and_text() {
    use super::screen::{Frame, Paragraph};
    let mut frame = Frame::new(80, 24);
    let theme = Theme::named("Ubuntu").unwrap();
    let mut background = Background::named("auto").unwrap();
    frame.render_widget(Paragraph::new("A"), frame.area());
    frame.paint_background(background.colors(&theme, (80, 24)));
    assert_eq!(frame.cells()[0].symbol(), "A");
    assert!(frame.cells()[1..].iter().all(|cell| cell.symbol() == " "));
}
