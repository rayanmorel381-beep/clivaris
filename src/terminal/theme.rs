use super::screen::Color;
use omnifile::desktop::json::document::{self, Value};
use std::io;

#[derive(Clone, Debug)]
pub struct Theme {
    name: String,
    stops: [Color; 6],
    background: Color,
    foreground: Color,
    muted: Color,
    accent: Color,
    cyan: Color,
    success: Color,
    warning: Color,
    error: Color,
}

impl Theme {
    pub fn names() -> impl Iterator<Item = &'static str> {
        catalog().iter().map(|theme| theme.name.as_str())
    }

    pub fn named(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("default") || name.eq_ignore_ascii_case("Spectre Nocturne") {
            return Some(Self::spectre());
        }
        catalog()
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .cloned()
    }

    pub(crate) fn black_background(&mut self) {
        self.background = Color::Rgb(0, 0, 0);
    }
    pub fn name(&self) -> &str {
        &self.name
    }

    fn from_stops(name: &str, stops: [Color; 6]) -> Self {
        let white = Color::Rgb(255, 255, 255);
        let base = Color::Rgb(10, 11, 17);
        let accent = stops[3].mix(white, 0.30);
        Self {
            name: name.into(),
            stops,
            background: base.mix(stops[1], 0.10),
            foreground: white.mix(stops[3], 0.10),
            muted: base.mix(white, 0.62).mix(stops[3], 0.16),
            accent,
            cyan: stops[4].mix(white, 0.48),
            success: Color::Rgb(101, 221, 157),
            warning: Color::Rgb(255, 198, 103),
            error: Color::Rgb(255, 121, 139),
        }
    }

    pub fn startup() -> io::Result<Self> {
        if let Some(theme) = Self::selected()? {
            return Ok(theme);
        }
        if let Some(path) = preference() {
            match std::fs::read_to_string(path) {
                Ok(name) => {
                    if let Some(theme) = Self::named(name.trim()) {
                        return Ok(theme);
                    }
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                Err(_) => {}
            }
        }
        Ok(Self::spectre())
    }

    fn spectre() -> Self {
        Self::from_stops(
            "Spectre Nocturne",
            [
                Color::Rgb(175, 41, 61),
                Color::Rgb(194, 114, 48),
                Color::Rgb(127, 165, 65),
                Color::Rgb(19, 155, 154),
                Color::Rgb(56, 97, 187),
                Color::Rgb(124, 59, 176),
            ],
        )
    }

    pub(crate) fn remember(key: &str, name: &str) -> io::Result<()> {
        let path = preference()
            .map(|p| p.with_file_name(key))
            .ok_or_else(|| io::Error::other("Configuration directory unavailable"))?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        let temp = path.with_extension(crate::platform::id());
        std::fs::write(&temp, name)?;
        std::fs::rename(temp, path)
    }

    pub(crate) fn gradient(&self, x: usize, width: usize) -> Color {
        let t = (x as f32 * 5.0 / (width.saturating_sub(1).max(1) as f32)).min(5.0);
        let k = (t as usize).min(4);
        self.stops[k].mix(self.stops[k + 1], t - k as f32)
    }

    pub fn from_json(bytes: &[u8]) -> io::Result<Self> {
        let data: Value<_> = document::from_slice(bytes, std::alloc::System).map_err(io::Error::other)?;
        let read = |key: &str| {
            let invalid = || {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Expected #RRGGBB for {key}"),
                )
            };
            let hex = data
                .get(key)
                .and_then(Value::as_str)
                .and_then(|s| s.strip_prefix('#'))
                .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(invalid)?;
            let n = u32::from_str_radix(hex, 16).map_err(|_| invalid())?;
            Ok::<Color, io::Error>(Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
        };
        Ok(Self {
            name: "Custom".into(),
            stops: [
                read("accent")?,
                read("warning")?,
                read("success")?,
                read("cyan").unwrap_or(read("accent")?),
                read("foreground")?,
                read("accent")?,
            ],
            background: read("background")?,
            foreground: read("foreground")?,
            muted: read("muted")?,
            accent: read("accent")?,
            cyan: read(if data.get("cyan").is_some() {
                "cyan"
            } else {
                "accent"
            })?,
            success: read("success")?,
            warning: read("warning")?,
            error: read("error")?,
        })
    }

    pub(super) fn selected() -> io::Result<Option<Self>> {
        match std::env::var_os("CLIVARIS_THEME") {
            None => Ok(None),
            Some(name) if name == "copper" => {
                Self::from_json(include_bytes!("../../assets/brand/copper.json")).map(Some)
            }
            Some(name) if name == "psyche" => {
                Self::from_json(include_bytes!("../../assets/brand/psyche.json")).map(Some)
            }
            Some(path) => match path.to_str().and_then(Self::named) {
                Some(theme) => Ok(Some(theme)),
                None => Self::from_json(&std::fs::read(path)?).map(Some),
            },
        }
    }

    pub(super) fn map(&self, color: Color, background: bool) -> Color {
        use crate::ui::{C_ADD, C_DEL, C_WARN};
        match color {
            Color::Reset if background => self.background,
            Color::Reset | Color::White => self.foreground,
            Color::Black => self.background,
            Color::DarkGray => self.muted,
            Color::Cyan => self.cyan,
            Color::Magenta => self.accent,
            Color::Green | C_ADD => self.success,
            C_DEL => self.error,
            C_WARN => self.warning,
            Color::Rgb(45, 40, 60) => self.background.mix(self.accent, 0.22),
            Color::Rgb(70, 70, 85) | Color::Rgb(90, 90, 110) => self.muted,
            other => other,
        }
    }
}

#[test]
fn copper_palette_is_valid() {
    let source = include_str!("../../assets/brand/copper.json");
    let theme = Theme::from_json(source.as_bytes()).unwrap();
    assert_eq!(theme.map(Color::Reset, true), Color::Rgb(21, 22, 25));
    assert_eq!(theme.map(Color::Magenta, false), Color::Rgb(255, 139, 69));
    assert!(Theme::from_json(source.replace("#151619", "#00x").as_bytes()).is_err());
}
impl Color {
    pub(crate) fn mix(self, other: Self, amount: f32) -> Self {
        match (self, other) {
            (Self::Rgb(r, g, b), Self::Rgb(x, y, z)) => {
                let blend =
                    |a: u8, b: u8| (a as f32 * (1.0 - amount) + b as f32 * amount).round() as u8;
                Self::Rgb(blend(r, x), blend(g, y), blend(b, z))
            }
            _ => self,
        }
    }
}

fn preference() -> Option<std::path::PathBuf> {
    crate::platform::config_dir().map(|dir| dir.join("clivaris/theme"))
}

fn catalog() -> &'static [Theme] {
    static THEMES: std::sync::OnceLock<Vec<Theme>> = std::sync::OnceLock::new();
    THEMES.get_or_init(|| {
        let mut themes = Vec::new();
        for bytes in [
            include_bytes!("../../assets/brand/themes/palettes.json").as_slice(),
            include_bytes!("../../assets/brand/themes/palettes-02.json").as_slice(),
        ] {
            let rows: Value<_> = document::from_slice(bytes, std::alloc::System).expect("Invalid built-in palette file");
            for row in rows.as_array().unwrap() {
                let fields = row.as_array().unwrap();
                let name = fields[0].as_str().unwrap();
                let stops = fields[1]
                    .as_str()
                    .unwrap()
                    .split_ascii_whitespace()
                    .map(|hex| {
                        let value = u32::from_str_radix(hex, 16).unwrap();
                        Color::Rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
                    })
                    .collect::<Vec<_>>()
                    .try_into()
                    .expect("Six colors required");
                themes.push(Theme::from_stops(name, stops));
            }
        }
        themes
    })
}
