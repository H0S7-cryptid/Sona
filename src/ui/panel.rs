use super::draw::Canvas;
use crate::settings::{Accent, Appearance};

pub const PAD: i32 = 18;
pub const RADIUS: f32 = 24.0;
pub const BARS: usize = 15;
pub const WHITE: u32 = 0xffffffff;
pub const INK: u32 = 0xff161618;

impl Accent {
    // Surface color and its high-contrast variant for dark backgrounds.
    pub fn colors(self) -> (u32, u32) {
        match self {
            Self::Gold => (0xffc3934e, 0xffefc481),
            Self::Coral => (0xffe26e50, 0xffff987e),
            Self::Rose => (0xffd85687, 0xffff8cb8),
            Self::Violet => (0xff8565dc, 0xffb49aff),
            Self::Blue => (0xff397ce3, 0xff82b6ff),
            Self::Jade => (0xff209a81, 0xff60d5b6),
            Self::Burgundy => (0xff821f3b, 0xffe1859e),
            Self::LightBrown => (0xffbc8b67, 0xffe4b491),
            Self::Fir => (0xff194b38, 0xff82bd9c),
            Self::Espresso => (0xff4b2f27, 0xffc29783),
            Self::Mocha => (0xff89583e, 0xffdca279),
            Self::Latte => (0xffd6b58c, 0xffefd2a9),
        }
    }

    // Keep dark pigments richer on larger shapes than on small text and icons.
    pub fn fill_on_dark(self) -> u32 {
        match self {
            Self::Burgundy => 0xffb03b59,
            Self::Fir => 0xff39825e,
            Self::Espresso => 0xff885c49,
            Self::Mocha => 0xffb27750,
            _ => self.colors().1,
        }
    }
}

impl Appearance {
    pub fn tone(self, light: u32, dark: u32) -> u32 {
        if self.dark {
            dark
        } else {
            light
        }
    }

    pub fn accent_color(self) -> u32 {
        let (solid, bright) = self.accent.colors();
        self.tone(solid, bright)
    }

    pub fn tint(self, opacity: u32) -> u32 {
        (self.accent.colors().1 & 0x00ffffff) | (opacity << 24)
    }
}

pub fn surface(width: i32, height: i32, scale: f32, theme: Appearance) -> Option<Canvas> {
    let c = Canvas::new(width + 2 * PAD, height + 2 * PAD, scale)?;
    c.offset(PAD as f32, PAD as f32);
    let (w, h) = (width as f32, height as f32);
    let radius = RADIUS;
    if theme.glass {
        let frame = (0.5, 0.5, w - 1.0, h - 1.0, radius - 0.5);
        let face = if theme.dark {
            [0x961e2024, 0x8a13161a, 0x94191b20]
        } else {
            [0xb0fafcfe, 0x95f4f5f7, 0xa8f7f8fa]
        };
        c.lens(frame, face);
        return Some(c);
    }
    for i in (1..=13).rev() {
        let d = i as f32;
        c.rect(
            -d,
            4.0 - d,
            w + 2.0 * d,
            h + 2.0 * d,
            radius + d,
            ((16 - i) / 2) << 24,
        );
    }
    c.rect(0.0, 0.0, w, h, radius, theme.tone(0xffd9d9db, 0xff48484a));
    c.rect(
        1.0,
        1.0,
        w - 2.0,
        h - 2.0,
        radius - 1.0,
        theme.tone(WHITE, 0xff1c1c1e),
    );
    Some(c)
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    None,
    Dismiss,
    Quit,
    Stop,
    Paste,
    ChangeShortcut,
    Autostart,
    Minimize,
    Theme(bool),
    Glass(bool),
    Color(Accent),
}

pub enum Panel<'a> {
    Recording(&'a [f32; BARS], u64),
    Processing(f32),
    Retry,
    Notice(&'a str),
}

impl Panel<'_> {
    pub fn size(&self) -> (i32, i32) {
        match self {
            Self::Recording(..) => (200, 48),
            Self::Processing(_) => (184, 48),
            Self::Retry => (324, 48),
            Self::Notice(_) => (302, 48),
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Action {
        let (width, height) = self.size();
        if x < 0 || y < 0 || x >= width || y >= height {
            return Action::None;
        }
        match self {
            Self::Notice(_) => Action::Dismiss,
            _ if x >= width - 40 => Action::Dismiss,
            Self::Recording(..) if x < 46 => Action::Stop,
            Self::Retry if x >= 187 => Action::Paste,
            _ => Action::None,
        }
    }

    pub fn render(&self, scale: f32, hover: Action, theme: Appearance) -> Option<Canvas> {
        let (width, height) = self.size();
        let c = surface(width, height, scale, theme)?;
        let w = width as f32;
        let ink = theme.tone(INK, WHITE);
        let accent = theme.accent_color();
        match self {
            Self::Recording(levels, seconds) => {
                let active = hover == Action::Stop;
                if theme.glass {
                    c.lens(
                        (8.0, 8.0, 32.0, 32.0, 16.0),
                        [
                            0x74ffffff,
                            theme.tint(if active { 0x70 } else { 0x30 }),
                            0x28ffffff,
                        ],
                    );
                } else {
                    c.rect(
                        8.0,
                        8.0,
                        32.0,
                        32.0,
                        16.0,
                        (accent & 0x00ffffff) | if active { 0x45000000 } else { 0x26000000 },
                    );
                }
                c.rect(18.5, 18.5, 11.0, 11.0, 3.0, accent);
                for (i, &level) in levels.iter().enumerate() {
                    let h = 3.0 + 22.0 * level;
                    c.rect(52.0 + i as f32 * 4.0, 24.0 - h / 2.0, 2.5, h, 1.25, accent);
                }
                let time = format!("{:02}:{:02}", seconds / 60, seconds % 60);
                c.text(&time, 140.0, 23.0, 14.0, true, ink);
            }
            Self::Processing(seconds) => {
                for i in 0..10 {
                    let t = (i as f32 * 0.1 + seconds) * std::f32::consts::TAU;
                    let color = ((35 + 24 * i) << 24) | (accent & 0x00ffffff);
                    c.line(
                        (27.0 + 6.0 * t.cos(), 24.0 + 6.0 * t.sin()),
                        (27.0 + 9.0 * t.cos(), 24.0 + 9.0 * t.sin()),
                        2.0,
                        color,
                    );
                }
                c.text("Распознаю…", 94.0, 23.0, 15.0, true, ink);
            }
            Self::Retry => {
                c.text("Выберите поле ввода", 99.0, 23.0, 14.0, false, ink);
                c.rect(
                    187.0,
                    9.0,
                    94.0,
                    30.0,
                    15.0,
                    if hover == Action::Paste {
                        WHITE
                    } else {
                        theme.accent.colors().1
                    },
                );
                if theme.glass {
                    c.lens(
                        (187.0, 9.0, 94.0, 30.0, 15.0),
                        [0x9cffffff, 0x03ffffff, 0x48ffffff],
                    );
                }
                c.text("Вставить", 234.0, 23.0, 14.0, true, INK);
            }
            Self::Notice(label) => {
                c.text(label, w / 2.0, 23.0, 15.0, true, ink);
                return Some(c);
            }
        }
        close(&c, w - 23.0, 24.0, theme, hover);
        Some(c)
    }
}

pub fn close(c: &Canvas, x: f32, y: f32, theme: Appearance, hover: Action) {
    let color = theme.tone(0xff56565b, 0xffc7c7ca);
    if hover == Action::Dismiss {
        c.rect(
            x - 14.0,
            y - 14.0,
            28.0,
            28.0,
            14.0,
            theme.tone(0xffeeeeef, 0xff39393d),
        );
    }
    c.line((x - 4.5, y - 4.5), (x + 4.5, y + 4.5), 1.6, color);
    c.line((x + 4.5, y - 4.5), (x - 4.5, y + 4.5), 1.6, color);
}
