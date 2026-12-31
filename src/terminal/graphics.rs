use super::{background::sample, screen::Frame};
use std::io::{self, Write};

pub(super) const DELETE: &[u8] = b"\x1b_Ga=d,d=I,i=1129072982,q=2;\x1b\\";
use crate::runtime::platform::BASE64;
pub(super) const DELETE_LOGO: &[u8] = b"\x1b_Ga=d,d=I,i=1129072983,q=2;\x1b\\";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Logo {
    pub name: &'static str,
    pub x: u16,
    pub y: u16,
    pub columns: u16,
    pub rows: u16,
}

impl Logo {
    fn png(self) -> &'static [u8] {
        macro_rules! images {
            ($($name:literal),*) => {match self.name{
                $($name => include_bytes!(concat!("../../assets/brand/themes/Clivaris-", $name, ".png")),)*
                _=>include_bytes!("../../assets/brand/Clivaris-Spectre-Nocturne-symbol.png"),
            }};
        }
        images!(
            "Aurore",
            "Braise",
            "Pulsar",
            "Glacier",
            "Champagne",
            "Titane",
            "Vampire",
            "GitHub",
            "Sombre",
            "Ubuntu"
        )
    }

    fn upload(self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            "\x1b[{};{}H\x1b_Ga=T,f=100,i=1129072983,q=2,C=1,z=1,c={},r={},",
            self.y + 1,
            self.x + 1,
            self.columns,
            self.rows
        )?;
        let mut blocks = self.png().chunks(3072).peekable();
        let mut encoded = [0u8; 4096];
        while let Some(block) = blocks.next() {
            out.write_all(if blocks.peek().is_some() {
                b"m=1;"
            } else {
                b"m=0;"
            })?;
            for (dest, triple) in encoded.chunks_exact_mut(4).zip(block.chunks(3)) {
                let a = usize::from(triple[0]);
                let b = usize::from(triple.get(1).copied().unwrap_or_default());
                let c = usize::from(triple.get(2).copied().unwrap_or_default());
                dest.copy_from_slice(&[
                    BASE64[a >> 2],
                    BASE64[(a & 3) * 16 + (b >> 4)],
                    if triple.len() > 1 {
                        BASE64[(b & 15) * 4 + (c >> 6)]
                    } else {
                        b'='
                    },
                    if triple.len() > 2 {
                        BASE64[c & 63]
                    } else {
                        b'='
                    },
                ]);
            }
            out.write_all(&encoded[..block.len().div_ceil(3) * 4])?;
            out.write_all(b"\x1b\\")?;
            if blocks.peek().is_some() {
                out.write_all(b"\x1b_G")?;
            }
        }
        Ok(())
    }
}

pub(super) fn update(
    out: &mut impl Write,
    previous: Option<&Frame>,
    frame: &Frame,
) -> io::Result<()> {
    update_background(out, previous, frame)?;
    let old = previous.and_then(|p| p.logo);
    if old != frame.logo
        || previous.is_some_and(|p| {
            p.pixels != frame.pixels
                || p.area().width != frame.area().width
                || p.area().height != frame.area().height
        })
    {
        if old.is_some() {
            out.write_all(DELETE_LOGO)?;
        }
        if let Some(logo) = frame.logo {
            logo.upload(out)?;
        }
    }
    Ok(())
}

pub(super) fn resolution(w: u16, h: u16, px: u16, py: u16) -> Option<(u16, u16)> {
    if std::env::var("TERM").as_deref() != Ok("xterm-kitty") || std::env::var_os("TMUX").is_some() {
        return None;
    }
    let width = if px == 0 { w.saturating_mul(10) } else { px };
    let height = if py == 0 { h.saturating_mul(20) } else { py };
    Some((width.min(3840), height.min(2160)))
}

fn update_background(
    out: &mut impl Write,
    previous: Option<&Frame>,
    frame: &Frame,
) -> io::Result<()> {
    if let Some(old) = previous.filter(|p| p.image.is_some()) {
        if old.pixels == frame.pixels
            && old.area().width == frame.area().width
            && old.area().height == frame.area().height
            && old.image.as_ref().map(|t| t.name()) == frame.image.as_ref().map(|t| t.name())
        {
            return Ok(());
        }
        out.write_all(DELETE)?;
    }
    let (Some(theme), Some((w, h))) = (&frame.image, frame.pixels) else {
        return Ok(());
    };
    let count = usize::from(w) * usize::from(h);
    // Only the two neighbouring scanlines contribute to a pixel.
    let xs: Vec<_> = (0..w)
        .map(|x| {
            let n = (f32::from(x) + 0.5) * 256. / f32::from(w);
            (n as usize, n.fract())
        })
        .collect();
    let mut upper = vec![[0.0f32; 3]; xs.len()];
    let mut lower = upper.clone();
    let mut previous_row = None;
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let interpolate = |row: usize, dest: &mut [[f32; 3]]| {
        let samples: [[f32; 3]; 257] =
            std::array::from_fn(|col| sample(theme, col as f32 / 256., row as f32 / 144.));
        for (pixel, &(col, u)) in dest.iter_mut().zip(&xs) {
            *pixel = std::array::from_fn(|i| mix(samples[col][i], samples[col + 1][i], u));
        }
    };
    let mut block = [0u8; 4096];
    write!(
        out,
        "\x1b[H\x1b_Ga=T,f=24,i=1129072982,q=2,C=1,z=-1073741825,s={w},v={h},c={},r={},",
        frame.area().width,
        frame.area().height
    )?;
    let mut index = 0;
    for y in 0..h {
        let t = (f32::from(y) + 0.5) * 144. / f32::from(h);
        let row = t as usize;
        if previous_row != Some(row) {
            if previous_row.is_some_and(|last| last + 1 == row) {
                std::mem::swap(&mut upper, &mut lower);
            } else {
                interpolate(row, &mut upper);
            }
            interpolate(row + 1, &mut lower);
            previous_row = Some(row);
        }
        let v = t.fract();
        for (top, bottom) in upper.iter().zip(&lower) {
            let [r, g, b] = [0, 1, 2].map(|i| mix(top[i], bottom[i], v).round() as usize);
            let pos = (index % 1024) * 4;
            block[pos..pos + 4].copy_from_slice(&[
                BASE64[r >> 2],
                BASE64[(r & 3) * 16 + (g >> 4)],
                BASE64[(g & 15) * 4 + (b >> 6)],
                BASE64[b & 63],
            ]);
            index += 1;
            if pos == 4092 || index == count {
                out.write_all(if index == count { b"m=0;" } else { b"m=1;" })?;
                out.write_all(&block[..pos + 4])?;
                if index < count {
                    out.write_all(b"\x1b\\\x1b_G")?;
                }
            }
        }
    }
    out.write_all(b"\x1b\\")?;
    Ok(())
}

#[test]
fn uploads_only_when_the_image_changes() {
    let mut f = Frame::new(32, 8);
    f.pixels = Some((65, 16));
    f.image = super::theme::Theme::named("Aurore");
    let mut data = Vec::new();
    update(&mut data, None, &f).unwrap();
    let message = String::from_utf8(data).unwrap();
    let (first, last) = message.split_once("\x1b\\\x1b_Gm=0;").unwrap();
    assert_eq!(first.split_once("m=1;").unwrap().1.len(), 4096);
    assert_eq!(last.strip_suffix("\x1b\\").unwrap().len(), 64);
    let mut unchanged = Vec::new();
    update(&mut unchanged, Some(&f), &f).unwrap();
    assert!(unchanged.is_empty());
    update(&mut unchanged, Some(&f), &Frame::new(32, 8)).unwrap();
    assert_eq!(unchanged, DELETE);
}

#[test]
fn background_wire_format_is_stable() {
    // Fingerprints of the original full-frame encoder, including Kitty framing.
    struct Digest(u64);
    impl Write for Digest {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            assert!(data.len() <= 4096);
            self.0 = data.iter().fold(self.0, |acc, &b| {
                (acc ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for (name, w, h, expected) in [
        ("Aurore", 65, 16, 0xd50b913ed1f7089d),
        ("Braise", 1920, 1080, 0x71253dc5f5ded6d4),
        ("Pulsar", 3840, 2160, 0xc741125b488a20c9),
        ("Ubuntu", 1, 1, 0x79b25b4fb12b1558),
        ("Sombre", 32, 32, 0x68cb2b082f512e39),
    ] {
        let mut f = Frame::new(120, 40);
        f.pixels = Some((w, h));
        f.image = Some(super::theme::Theme::named(name).unwrap());
        let mut bytes = Digest(0xcbf29ce484222325);
        update_background(&mut bytes, None, &f).unwrap();
        assert_eq!(bytes.0, expected, "{name} {w}x{h}");
    }
}
