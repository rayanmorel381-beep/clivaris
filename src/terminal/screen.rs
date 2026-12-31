//! Cell grid shared by terminal output and headless tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Reset,
    Black,
    White,
    Cyan,
    Green,
    Magenta,
    DarkGray,
    Rgb(u8, u8, u8),
}
#[derive(Clone, Copy, Default)]
pub struct Style {
    fg: Color,
    bg: Color,
    bold: bool,
}
pub struct Modifier;
impl Modifier {
    pub const BOLD: Self = Self;
}
impl Style {
    pub fn fg(mut self, c: Color) -> Self {
        self.fg = c;
        self
    }
    pub fn bg(mut self, c: Color) -> Self {
        self.bg = c;
        self
    }
    pub fn add_modifier(mut self, Modifier: Modifier) -> Self {
        self.bold = true;
        self
    }
    fn over(self, base: Self) -> Self {
        Self {
            fg: if self.fg == Color::Reset {
                base.fg
            } else {
                self.fg
            },
            bg: if self.bg == Color::Reset {
                base.bg
            } else {
                self.bg
            },
            bold: self.bold || base.bold,
        }
    }
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Cell {
    text: String,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub continuation: bool,
}
impl Cell {
    pub fn symbol(&self) -> &str {
        if self.text.is_empty() {
            " "
        } else {
            &self.text
        }
    }
}
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}
pub struct Margin(u16, u16);
impl Margin {
    pub fn new(x: u16, y: u16) -> Self {
        Self(x, y)
    }
}
impl Rect {
    pub fn inner(self, Margin(x, y): Margin) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            width: self.width.saturating_sub(2 * x),
            height: self.height.saturating_sub(2 * y),
        }
    }
}
#[derive(Default)]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}
pub enum Constraint {
    Length(u16),
    Min(u16),
    Percentage(u16),
}
#[derive(Default)]
pub struct Layout {
    direction: Direction,
    parts: Vec<Constraint>,
}
impl Layout {
    pub fn direction(mut self, d: Direction) -> Self {
        self.direction = d;
        self
    }
    pub fn constraints<const N: usize>(mut self, c: [Constraint; N]) -> Self {
        self.parts = c.into();
        self
    }
    pub fn split(self, r: Rect) -> Vec<Rect> {
        let vertical = matches!(self.direction, Direction::Vertical);
        let total = if vertical { r.height } else { r.width };
        let mut free = total;
        let mut sizes = vec![0; self.parts.len()];
        for pass in 0..2 {
            for (i, c) in self.parts.iter().enumerate() {
                let n = match c {
                    Constraint::Min(n) if pass == 0 => *n,
                    Constraint::Length(n) if pass == 1 => *n,
                    Constraint::Percentage(n) if pass == 1 => {
                        ((total as u32 * *n as u32 + 50) / 100) as u16
                    }
                    _ => continue,
                };
                sizes[i] = n.min(free);
                free -= sizes[i];
            }
        }
        if let Some(i) = self
            .parts
            .iter()
            .position(|c| matches!(c, Constraint::Min(_)))
            .or_else(|| sizes.len().checked_sub(1))
        {
            sizes[i] += free;
        }
        let mut pos = 0;
        sizes
            .into_iter()
            .map(|size| {
                let piece = if vertical {
                    Rect {
                        y: r.y + pos,
                        height: size,
                        ..r
                    }
                } else {
                    Rect {
                        x: r.x + pos,
                        width: size,
                        ..r
                    }
                };
                pos += size;
                piece
            })
            .collect()
    }
}
#[derive(Clone)]
pub struct Span {
    text: String,
    style: Style,
}
impl Span {
    pub fn styled(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
    pub fn raw(text: impl Into<String>) -> Self {
        Self::styled(text, Style::default())
    }
}
#[derive(Clone)]
pub struct TLine(Vec<Span>);
impl From<Span> for TLine {
    fn from(s: Span) -> Self {
        Self(vec![s])
    }
}
impl From<Vec<Span>> for TLine {
    fn from(s: Vec<Span>) -> Self {
        Self(s)
    }
}
impl From<&str> for TLine {
    fn from(s: &str) -> Self {
        Span::raw(s).into()
    }
}
pub struct Frame {
    pub(crate) logo: Option<super::graphics::Logo>,
    pub(crate) pixels: Option<(u16, u16)>,
    pub(crate) image: Option<super::theme::Theme>,
    pub(crate) theme: Option<super::theme::Theme>,
    area: Rect,
    cells: Vec<Cell>,
}
impl Frame {
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            area: Rect {
                width,
                height,
                ..Rect::default()
            },
            pixels: None,
            logo: None,
            image: None,
            theme: None,
            cells: vec![Cell::default(); width as usize * height as usize],
        }
    }
    pub(crate) fn paint_background(&mut self, colors: &[Color]) {
        for (cell, color) in self.cells.iter_mut().zip(colors) {
            if cell.bg == Color::Reset {
                cell.bg = *color;
            }
        }
    }
    pub(crate) fn highlight(&mut self, a: (u16, u16), b: (u16, u16)) -> String {
        let w = self.area.width as usize;
        if w == 0 || self.cells.is_empty() {
            return String::new();
        }
        let index = |(x, y): (u16, u16)| {
            y.min(self.area.height - 1) as usize * w + x.min(self.area.width - 1) as usize
        };
        let (a, b) = (index(a), index(b));
        let mut start = a.min(b);
        while start % w != 0 && self.cells[start].continuation {
            start -= 1;
        }
        let mut result = String::new();
        for i in start..=a.max(b) {
            if i != start && i % w == 0 {
                result.truncate(result.trim_end_matches(' ').len());
                result.push('\n');
            }
            let cell = &mut self.cells[i];
            cell.fg = Color::Black;
            cell.bg = Color::Cyan;
            if !cell.continuation {
                result.push_str(cell.symbol());
            }
        }
        result.truncate(result.trim_end_matches(' ').len());
        result
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn area(&self) -> Rect {
        self.area
    }
    pub fn draw(&mut self, render: impl FnOnce(&mut Frame)) -> std::io::Result<()> {
        self.cells.fill(Cell::default());
        self.image = None;
        self.logo = None;
        render(self);
        if let Some(theme) = self.theme.take() {
            for cell in &mut self.cells {
                cell.fg = theme.map(cell.fg, false);
                if self.image.is_none() || cell.bg != Color::Reset {
                    cell.bg = theme.map(cell.bg, true);
                }
            }
        }
        Ok(())
    }
    pub fn render_widget(&mut self, w: impl Widget, area: Rect) {
        let area = Rect {
            width: area.width.min(self.area.width.saturating_sub(area.x)),
            height: area.height.min(self.area.height.saturating_sub(area.y)),
            ..area
        };
        if area.width > 0 && area.height > 0 {
            w.paint(self, area);
        }
    }
    pub fn render_stateful_widget(&mut self, mut list: List, area: Rect, state: &mut ListState) {
        list.selected = state.0;
        self.render_widget(list, area);
    }
    pub(crate) fn put(&mut self, x: u16, y: u16, text: &str, style: Style) {
        if x >= self.area.width || y >= self.area.height {
            return;
        }
        let c = &mut self.cells[y as usize * self.area.width as usize + x as usize];
        c.text.clear();
        c.text.push_str(text);
        c.fg = style.fg;
        c.bg = style.bg;
        c.bold = style.bold;
        c.continuation = text.is_empty();
    }
    fn line(&mut self, r: Rect, line: &TLine, base: Style, wrap: bool) -> u16 {
        if r.width == 0 || r.height == 0 {
            return 0;
        }
        let mut units: Vec<(String, u16, Style)> = Vec::new();
        for span in &line.0 {
            for c in span.text.chars().filter(|c| !c.is_control()) {
                let n = width(c);
                if n == 0 {
                    if let Some(last) = units.last_mut() {
                        last.0.push(c);
                    }
                    continue;
                }
                units.push((c.to_string(), n, span.style.over(base)));
            }
        }
        let mut row = 0;
        let mut start = 0;
        while start < units.len() && row < r.height {
            let (mut end, mut used, mut boundary) = (start, 0, None);
            while end < units.len() {
                let (s, n, _) = &units[end];
                if s == " " && used > 0 {
                    boundary = Some(end);
                }
                if used + *n > r.width {
                    break;
                }
                used += *n;
                end += 1;
            }
            let mut next = end;
            if wrap && end < units.len() {
                if let Some(space) = boundary {
                    end = space;
                    next = space + 1;
                    while end > start && units[end - 1].0 == " " {
                        end -= 1;
                    }
                    if end == start {
                        end = space;
                    }
                }
            }
            let mut x = r.x;
            for (s, n, style) in &units[start..end] {
                self.put(x, r.y + row, s, *style);
                if *n == 2 {
                    self.put(x + 1, r.y + row, "", Style::default());
                }
                x += n;
            }
            row += 1;
            if !wrap {
                break;
            }
            start = next.max(start + 1);
        }
        row.max(1)
    }
}
pub(crate) fn width(c: char) -> u16 {
    match c as u32 {
        0x300..=0x36f
        | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff
        | 0x200b..=0x200f
        | 0x202a..=0x202e
        | 0x2060..=0x206f
        | 0xfe00..=0xfe0f
        | 0xfeff => 0,
        0x1100..=0x115f
        | 0x231a..=0x231b
        | 0x2329..=0x232a
        | 0x23f3
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe10..=0xfe19
        | 0xfe30..=0xfe6f
        | 0xff01..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}
pub trait Widget {
    fn paint(self, f: &mut Frame, r: Rect);
}
pub struct Clear;
impl Widget for Clear {
    fn paint(self, f: &mut Frame, r: Rect) {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                f.put(x, y, " ", Style::default());
            }
        }
    }
}
pub struct Borders;
impl Borders {
    pub const ALL: Self = Self;
}
pub enum Alignment {
    Center,
}
#[derive(Default)]
pub struct Block {
    title: String,
    style: Style,
    center: bool,
}
impl Block {
    pub fn borders(self, Borders: Borders) -> Self {
        self
    }
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    pub fn border_style(mut self, s: Style) -> Self {
        self.style = s;
        self
    }
    pub fn title_alignment(mut self, Alignment::Center: Alignment) -> Self {
        self.center = true;
        self
    }
    pub fn inner(&self, r: Rect) -> Rect {
        r.inner(Margin(1, 1))
    }
}
impl Widget for Block {
    fn paint(self, f: &mut Frame, r: Rect) {
        let right = r.x + r.width - 1;
        let bottom = r.y + r.height - 1;
        for y in r.y..=bottom {
            f.put(r.x, y, "│", self.style);
            f.put(right, y, "│", self.style);
        }
        for x in r.x..=right {
            f.put(x, r.y, "─", self.style);
            f.put(x, bottom, "─", self.style);
        }
        for (x, y, c) in [
            (right, bottom, "┘"),
            (r.x, bottom, "└"),
            (right, r.y, "┐"),
            (r.x, r.y, "┌"),
        ] {
            f.put(x, y, c, self.style);
        }
        let w = r.width.saturating_sub(2);
        let offset = if self.center {
            w.saturating_sub(self.title.chars().map(width).sum()) / 2
        } else {
            0
        };
        f.line(
            Rect {
                x: r.x + 1 + offset,
                y: r.y,
                width: w - offset,
                height: 1,
            },
            &TLine::from(self.title.as_str()),
            self.style,
            false,
        );
    }
}
pub struct Wrap {
    pub trim: bool,
}
#[derive(Default)]
pub struct Paragraph {
    lines: Vec<TLine>,
    block: Option<Block>,
    wrap: bool,
    style: Style,
}
impl From<TLine> for Paragraph {
    fn from(line: TLine) -> Self {
        Self::new(vec![line])
    }
}
impl From<Span> for Paragraph {
    fn from(s: Span) -> Self {
        Self::new(TLine::from(s))
    }
}
impl From<Vec<TLine>> for Paragraph {
    fn from(lines: Vec<TLine>) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }
}
impl From<&str> for Paragraph {
    fn from(s: &str) -> Self {
        Self::new(s.lines().map(TLine::from).collect::<Vec<_>>())
    }
}
impl From<String> for Paragraph {
    fn from(s: String) -> Self {
        Self::new(s.as_str())
    }
}
impl Paragraph {
    pub fn new(text: impl Into<Self>) -> Self {
        text.into()
    }
    pub fn block(mut self, b: Block) -> Self {
        self.block = Some(b);
        self
    }
    pub fn wrap(mut self, options: Wrap) -> Self {
        self.wrap = true;
        if options.trim {
            for line in &mut self.lines {
                if let Some(first) = line.0.first_mut() {
                    first.text = first.text.trim_start().into();
                }
            }
        }
        self
    }
    pub fn style(mut self, s: Style) -> Self {
        self.style = s;
        self
    }
}
impl Widget for Paragraph {
    fn paint(self, f: &mut Frame, mut r: Rect) {
        if let Some(b) = self.block {
            let inner = b.inner(r);
            b.paint(f, r);
            r = inner;
        }
        for line in self.lines {
            if r.height == 0 {
                break;
            }
            let count = f.line(r, &line, self.style, self.wrap);
            r.y += count;
            r.height -= count;
        }
    }
}
pub struct ListItem(TLine);
impl ListItem {
    pub fn new(t: impl Into<TLine>) -> Self {
        Self(t.into())
    }
}
#[derive(Default)]
pub struct ListState(Option<usize>);
impl ListState {
    pub fn select(&mut self, i: Option<usize>) {
        self.0 = i;
    }
}
#[derive(Default)]
pub struct List {
    items: Vec<ListItem>,
    block: Block,
    selected: Option<usize>,
    style: Style,
    symbol: String,
}
impl List {
    pub fn new(items: Vec<ListItem>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }
    pub fn block(mut self, b: Block) -> Self {
        self.block = b;
        self
    }
    pub fn highlight_style(mut self, s: Style) -> Self {
        self.style = s;
        self
    }
    pub fn highlight_symbol(mut self, s: &str) -> Self {
        self.symbol = s.into();
        self
    }
}
impl Widget for List {
    fn paint(self, f: &mut Frame, r: Rect) {
        let mut inner = self.block.inner(r);
        self.block.paint(f, r);
        let start = self
            .selected
            .map_or(0, |i| (i + 1).saturating_sub(inner.height as usize));
        for (i, ListItem(mut l)) in self
            .items
            .into_iter()
            .enumerate()
            .skip(start)
            .take(inner.height as usize)
        {
            let selected = Some(i) == self.selected;
            let base = if selected {
                self.style
            } else {
                Style::default()
            };
            if self.selected.is_some() {
                l.0.insert(
                    0,
                    Span::raw(if selected {
                        self.symbol.clone()
                    } else {
                        " ".repeat(self.symbol.chars().count())
                    }),
                );
            }
            if selected {
                for x in inner.x..inner.x + inner.width {
                    f.put(x, inner.y, " ", base);
                }
            }
            f.line(inner, &l, base, false);
            inner.y += 1;
        }
    }
}
