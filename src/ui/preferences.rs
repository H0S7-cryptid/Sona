use super::draw::Canvas;
use super::panel::{close, surface, Action, INK, PAD, WHITE};
use crate::settings::{modifier_labels, Accent, Appearance, Shortcut};
use windows_sys::Win32::Foundation::RECT;

pub const WIDTH: i32 = 456;
pub const HEIGHT: i32 = 573;
const CENTER: f32 = WIDTH as f32 * 0.5;
const SWATCH_LEFT: i32 = 203;
const SWATCH_TOP: i32 = 393;
const SWATCH_WIDTH: i32 = 39;
const SWATCH_HEIGHT: i32 = 36;
const SWATCH_COLUMNS: usize = 6;

pub fn scale_to_fit(area: RECT, scale: f32) -> f32 {
    let width = (area.right - area.left) as f32 / (WIDTH + 2 * PAD) as f32;
    let height = (area.bottom - area.top) as f32 / (HEIGHT + 2 * PAD) as f32;
    scale.min(width).min(height)
}

#[derive(Default)]
pub struct Preferences {
    pub editing: bool,
    pub autostart: bool,
    pub warning: Option<&'static str>,
    pub hover: Action,
    pub pressed: Action,
    pub focus: Action,
    pub reflection: Option<(i32, i32)>,
}

pub fn hit(x: i32, y: i32) -> Action {
    match (x, y) {
        (358..=395, 16..=56) => Action::Minimize,
        (396..=436, 16..=56) => Action::Dismiss,
        (22..=433, 72..=245) => Action::ChangeShortcut,
        (208..=319, 269..=312) => Action::Theme(false),
        (320..=431, 269..=312) => Action::Theme(true),
        (208..=301, 335..=378) => Action::Glass(false),
        (302..=431, 335..=378) => Action::Glass(true),
        (SWATCH_LEFT..=436, SWATCH_TOP..=464) => {
            let column = (x - SWATCH_LEFT) / SWATCH_WIDTH;
            let row = (y - SWATCH_TOP) / SWATCH_HEIGHT;
            Action::Color(Accent::ALL[row as usize * SWATCH_COLUMNS + column as usize])
        }
        (22..=433, 465..=515) => Action::Autostart,
        (344..=435, 527..=566) => Action::Quit,
        _ => Action::None,
    }
}

impl Preferences {
    pub fn tab(&mut self, theme: Appearance, reverse: bool) {
        let controls = [
            Action::ChangeShortcut,
            Action::Theme(theme.dark),
            Action::Glass(theme.glass),
            Action::Color(theme.accent),
            Action::Autostart,
            Action::Quit,
        ];
        let n = controls.len();
        let index = controls.iter().position(|&a| a == self.focus);
        self.focus = controls[if reverse {
            (index.unwrap_or(0) + n - 1) % n
        } else {
            (index.unwrap_or(n - 1) + 1) % n
        }];
    }

    pub fn render(&self, scale: f32, theme: Appearance, shortcut: Shortcut) -> Option<Canvas> {
        let c = surface(WIDTH, HEIGHT, scale, theme)?;
        let ink = theme.tone(INK, 0xfff6f6f7);
        let muted = if theme.glass {
            theme.tone(0xff414652, 0xffd5dae5)
        } else {
            theme.tone(0xff65656b, 0xffb5b5bc)
        };
        let divider = if theme.glass {
            theme.tone(0x21182134, 0x24ffffff)
        } else {
            theme.tone(0xffeaeaec, 0xff343437)
        };
        let hover = theme.tone(0xffefeff1, 0xff363639);
        let accent = theme.accent_color();
        let bright = theme.accent.fill_on_dark();
        let highlight = if self.focus != Action::None {
            self.focus
        } else {
            self.hover
        };
        // Window title and controls.
        if theme.glass {
            c.lens(
                (23.0, 19.0, 35.0, 35.0, 11.0),
                [0xe94b505a, 0xf51b1d25, 0xf52c2c39],
            );
        } else {
            c.rect(23.0, 19.0, 35.0, 35.0, 10.0, theme.tone(INK, 0xff09090a));
        }
        for (i, h) in [7.0, 15.0, 22.0, 12.0, 7.0].into_iter().enumerate() {
            c.rect(29.3 + i as f32 * 5.0, 36.5 - h / 2.0, 2.4, h, 1.2, bright);
        }
        c.label("Sona", 68.0, 35.0, 23.0, true, ink);
        if highlight == Action::Minimize {
            c.rect(363.0, 22.0, 28.0, 28.0, 14.0, hover);
        }
        c.line((371.5, 36.0), (382.5, 36.0), 1.6, muted);
        close(&c, 416.0, 36.0, theme, highlight);

        self.shortcut_card(&c, theme, shortcut, highlight == Action::ChangeShortcut);

        // Align each control with the right edge of the shortcut panel.
        c.rect(62.0, 324.0, 369.0, 1.0, 0.0, divider);
        c.rect(62.0, 389.0, 369.0, 1.0, 0.0, divider);
        c.moon(36.0, 291.0, 8.0, true, muted);
        c.arc((36.0, 291.0), 8.2, (0.0, 360.0), 1.65, muted);
        c.label("Тема", 62.0, 289.5, 16.0, true, ink);
        let track = if theme.glass {
            theme.tone(0x181b2944, 0x44060914)
        } else {
            theme.tone(0xffefeff1, 0xff101011)
        };
        let radius = if theme.glass { 19.0 } else { 11.0 };
        c.rect(208.0, 272.0, 224.0, 38.0, radius, track);
        for dark in [false, true] {
            let x = if dark { 321.0 } else { 211.0 };
            let selected = theme.dark == dark;
            let active = highlight == Action::Theme(dark);
            segment(&c, theme, (x, 275.0, 108.0), selected, active);
            let icon = if selected { accent } else { muted };
            if dark {
                c.moon(x + 23.0, 291.0, 7.0, false, icon);
            } else {
                sun(&c, x + 22.0, 291.0, icon);
            }
            c.text(
                if dark {
                    "Тёмная"
                } else {
                    "Светлая"
                },
                x + 65.0,
                289.5,
                14.0,
                selected,
                if selected { ink } else { muted },
            );
        }

        c.label("Стиль", 62.0, 355.0, 16.0, true, ink);
        for (a, b) in [
            ((27.0, 354.0), (36.0, 349.0)),
            ((36.0, 349.0), (45.0, 354.0)),
            ((27.0, 354.0), (36.0, 359.0)),
            ((36.0, 359.0), (45.0, 354.0)),
            ((27.0, 359.5), (36.0, 364.5)),
            ((36.0, 364.5), (45.0, 359.5)),
        ] {
            c.line(a, b, 1.6, muted);
        }
        c.rect(208.0, 338.0, 224.0, 38.0, radius, track);
        for (glass, x, width, label) in [
            (false, 211.0, 90.0, "Обычный"),
            (true, 303.0, 126.0, "Жидкое стекло"),
        ] {
            let selected = theme.glass == glass;
            segment(
                &c,
                theme,
                (x, 341.0, width),
                selected,
                highlight == Action::Glass(glass),
            );
            c.text(
                label,
                x + width / 2.0,
                355.5,
                14.0,
                selected,
                if selected { ink } else { muted },
            );
        }

        for (x, y) in [(36.0, 424.0), (31.5, 432.0), (40.5, 432.0)] {
            c.arc((x, y), 4.35, (0.0, 360.0), 1.6, muted);
        }
        c.label("Акцентный цвет", 62.0, 427.0, 16.0, true, ink);
        for (i, color) in Accent::ALL.into_iter().enumerate() {
            let column = (i % SWATCH_COLUMNS) as i32;
            let row = (i / SWATCH_COLUMNS) as i32;
            let x = (SWATCH_LEFT + column * SWATCH_WIDTH + SWATCH_WIDTH / 2) as f32;
            let y = (SWATCH_TOP + row * SWATCH_HEIGHT + SWATCH_HEIGHT / 2) as f32;
            let tone = theme.tone(color.colors().0, color.fill_on_dark());
            let selected = color == theme.accent;
            let hovered = highlight == Action::Color(color);
            let r = if self.pressed == Action::Color(color) {
                10.0
            } else if hovered && !selected {
                13.0
            } else {
                11.5
            };
            c.rect(x - r, y - r, r * 2.0, r * 2.0, r, tone);
            if selected {
                c.arc((x, y), 15.0, (0.0, 360.0), 2.0, accent);
                let check = match color {
                    Accent::Burgundy | Accent::Fir | Accent::Espresso | Accent::Mocha => WHITE,
                    Accent::LightBrown | Accent::Latte => INK,
                    _ => theme.tone(WHITE, INK),
                };
                c.line((x - 4.1, y), (x - 1.0, y + 3.0), 2.0, check);
                c.line((x - 1.0, y + 3.0), (x + 4.4, y - 3.0), 2.0, check);
            }
        }

        c.offset(0.0, 65.0);
        for (x, y) in [(27.5, 413.5), (37.0, 413.5), (27.5, 423.0), (37.0, 423.0)] {
            c.rect(x, y, 7.5, 7.5, 1.2, muted);
        }
        c.label("Запуск с Windows", 62.0, 420.5, 16.0, true, ink);
        let active = highlight == Action::Autostart;
        let switch = if self.autostart {
            theme.tone(theme.accent.colors().0, bright)
        } else if active {
            theme.tone(0xffbcbcc2, 0xff69696f)
        } else {
            theme.tone(0xffd4d4d9, 0xff505054)
        };
        c.rect(386.0, 409.0, 45.0, 26.0, 13.0, switch);
        let knob = if self.autostart { 407.5 } else { 388.5 };
        c.rect(knob, 412.5, 21.0, 21.0, 10.5, 0x20000000);
        c.rect(knob, 411.5, 21.0, 21.0, 10.5, WHITE);

        c.rect(24.0, 455.0, 408.0, 1.0, 0.0, divider);
        c.arc((34.0, 480.0), 3.7, (180.0, 180.0), 1.6, muted);
        c.rect(28.0, 480.0, 12.0, 8.5, 2.0, muted);
        c.label("Офлайн  ·  Русский", 49.0, 480.5, 13.5, false, muted);
        if highlight == Action::Quit {
            c.rect(347.0, 466.0, 87.0, 31.0, 9.0, hover);
        }
        c.arc((365.0, 482.0), 6.0, (-49.0, 278.0), 1.55, muted);
        c.line((365.0, 474.6), (365.0, 481.3), 1.6, muted);
        c.text("Выйти", 402.0, 480.5, 14.0, true, muted);
        c.offset(0.0, -65.0);

        let focus_rect = match self.focus {
            Action::ChangeShortcut => Some((19.0, 69.0, 418.0, 180.0, 21.0)),
            Action::Theme(_) => Some((205.0, 269.0, 230.0, 44.0, 14.0)),
            Action::Glass(_) => Some((205.0, 335.0, 230.0, 44.0, 14.0)),
            Action::Color(_) => Some((200.0, 392.0, 239.0, 74.0, 14.0)),
            Action::Autostart => Some((382.0, 470.0, 53.0, 34.0, 17.0)),
            Action::Quit => Some((345.0, 529.0, 91.0, 35.0, 11.0)),
            _ => None,
        };
        if let Some((x, y, w, h, r)) = focus_rect {
            c.outline(x, y, w, h, r, accent);
        }
        Some(c)
    }

    fn shortcut_card(&self, c: &Canvas, theme: Appearance, shortcut: Shortcut, active: bool) {
        let bright = theme.accent.colors().1;
        if theme.glass {
            let card = (22.0, 72.0, 412.0, 174.0, 23.0);
            c.lens(card, [0xc82c2e33, 0xc00d0f14, 0xc2191a1e]);
            if let Some((x, y)) = self.reflection {
                c.glow(card, (x as f32, y as f32), 137.0, 0x15ffffff);
            }
        } else {
            c.rect(
                22.0,
                72.0,
                412.0,
                174.0,
                19.0,
                theme.tone(0xff19191b, 0xff0f0f11),
            );
        }
        c.label(
            if self.editing {
                "Новое сочетание"
            } else {
                "Голосовой ввод"
            },
            43.0,
            100.0,
            17.0,
            true,
            WHITE,
        );
        let tint = if active { 0x32000000 } else { 0x19000000 };
        if theme.glass {
            c.lens(
                (308.0, 87.0, 108.0, 29.0, 14.5),
                [
                    0x30ffffff,
                    if active { 0x26ffffff } else { 0x0affffff },
                    0x1cffffff,
                ],
            );
        } else {
            c.rect(308.0, 87.0, 108.0, 29.0, 9.0, (bright & 0x00ffffff) | tint);
        }
        if self.editing {
            c.text("Отменить", 362.0, 100.0, 13.5, true, bright);
        } else {
            c.line((324.0, 104.0), (331.0, 97.0), 3.0, bright);
            c.line((322.3, 106.0), (324.0, 105.5), 1.45, bright);
            c.line((332.4, 95.6), (333.6, 96.8), 1.5, bright);
            c.text("Изменить", 372.0, 100.0, 13.5, true, bright);
        }
        let keys = if let Some(mask) = self.editing.then(crate::settings::held_modifiers) {
            let mut keys = modifier_labels(mask);
            keys.push("…".to_owned());
            keys
        } else {
            shortcut.labels()
        };
        keycaps(c, &keys, theme, self.reflection);
        let hint = if self.editing {
            "Нажмите новое сочетание  ·  Esc — отмена"
        } else {
            "Нажмите для записи, ещё раз — для вставки."
        };
        c.text(
            self.warning.unwrap_or(hint),
            CENTER,
            215.5,
            14.5,
            false,
            if self.warning.is_some() {
                0xffffad9c
            } else if theme.glass {
                0xfff0f2f7
            } else {
                0xffccccd0
            },
        );
    }
}

fn segment(c: &Canvas, theme: Appearance, frame: (f32, f32, f32), selected: bool, active: bool) {
    let (x, y, w) = frame;
    let radius = if theme.glass { 16.0 } else { 8.5 };
    let fill = if selected {
        theme.tone(WHITE, 0xff404044)
    } else if active {
        theme.tone(0xffe5e5e7, 0xff262629)
    } else {
        theme.tone(0xffefeff1, 0xff101011)
    };
    if selected {
        c.rect(x, y + 1.0, w, 32.0, radius, 0x17000000);
    }
    if theme.glass && selected {
        let colors = if theme.dark {
            [0x4cffffff, 0x28ffffff, 0x39ffffff]
        } else {
            [0xebffffff, 0x99ffffff, 0xc2ffffff]
        };
        c.lens((x, y, w, 32.0, radius), colors);
    } else if !theme.glass || active {
        c.rect(
            x,
            y,
            w,
            32.0,
            radius,
            if theme.glass { 0x33ffffff } else { fill },
        );
    }
}

fn sun(c: &Canvas, x: f32, y: f32, color: u32) {
    c.arc((x, y), 3.6, (0.0, 360.0), 1.55, color);
    for i in 0..8 {
        let (s, co) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        c.line(
            (x + co * 6.2, y + s * 6.2),
            (x + co * 7.7, y + s * 7.7),
            1.45,
            color,
        );
    }
}

fn keycaps(c: &Canvas, keys: &[String], theme: Appearance, reflection: Option<(i32, i32)>) {
    let compact = keys.len() > 3;
    let gap = if compact { 18.0 } else { 25.0 };
    let width_for = |key: &str| {
        let width = match key {
            "Пробел" => 89.0,
            "Ctrl" => 61.0,
            "Alt" => 53.0,
            "Shift" | "Enter" | "Home" => 66.0,
            _ => (key.chars().count() as f32 * 9.0 + 25.0).max(46.0),
        };
        if compact {
            width - 9.0
        } else {
            width
        }
    };
    let total = keys.iter().map(|k| width_for(k)).sum::<f32>() + (keys.len() - 1) as f32 * gap;
    let mut x = CENTER - total / 2.0;
    let bright = theme.accent.fill_on_dark();
    // The waveform makes room for longer user-defined shortcuts.
    let count = ((x - 39.0) / 4.5).clamp(0.0, 28.0) as usize;
    for side in [-1.0, 1.0] {
        for i in 0..count {
            let t = (i + 1) as f32 / (count + 1) as f32;
            let envelope = (std::f32::consts::PI * t).sin();
            let strength = (i as f32 * 1.41 + side * 0.42).sin().abs();
            let h = 3.0 + envelope.powf(1.45) * (9.0 + 38.0 * strength * strength);
            let pos = CENTER + side * (total / 2.0 + 13.0 + i as f32 * 4.5);
            let alpha = (60.0 + 185.0 * envelope) as u32;
            c.rect(
                pos - 1.25,
                160.0 - h / 2.0,
                2.5,
                h,
                1.25,
                (bright & 0x00ffffff) | alpha << 24,
            );
        }
    }
    for (i, key) in keys.iter().enumerate() {
        if i != 0 {
            let plus = x - gap * 0.5;
            c.line((plus - 4.0, 160.0), (plus + 4.0, 160.0), 1.5, 0xff949498);
            c.line((plus, 156.0), (plus, 164.0), 1.5, 0xff949498);
        }
        let w = width_for(key);
        if theme.glass {
            let key = (x, 136.0, w, 46.0, 14.0);
            c.rect(x, 140.0, w, 45.0, 14.0, 0x38040914);
            c.lens(key, [0x59ffffff, 0x21ffffff, 0x30ffffff]);
            if let Some((px, py)) = reflection {
                let dx = px as f32 - (x + w * 0.5);
                if dx.abs() < w * 1.7 {
                    c.glow(
                        key,
                        (x + w * 0.5 + dx * 0.47, 136.0 + (py as f32 - 160.0) * 0.08),
                        w * 0.45,
                        0x38ffffff,
                    );
                }
            }
        } else {
            c.rect(x, 141.0, w, 45.0, 10.0, 0x60000000);
            c.rect(x, 137.0, w, 46.0, 10.0, theme.tone(0xffbababe, 0xff232325));
            c.rect(x, 136.0, w, 44.0, 10.0, theme.tone(WHITE, 0xff626266));
            c.rect(
                x + 1.0,
                137.0,
                w - 2.0,
                42.0,
                9.0,
                theme.tone(0xfff5f5f6, 0xff38383c),
            );
        }
        c.text(
            key,
            x + w / 2.0,
            156.5,
            if compact { 15.0 } else { 17.0 },
            true,
            if theme.glass {
                WHITE
            } else {
                theme.tone(INK, WHITE)
            },
        );
        x += w + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_visits_the_selected_theme_and_color_in_both_directions() {
        let theme = Appearance {
            dark: true,
            accent: Accent::Jade,
            glass: true,
        };
        let mut prefs = Preferences::default();
        for action in [
            Action::ChangeShortcut,
            Action::Theme(true),
            Action::Glass(true),
            Action::Color(Accent::Jade),
            Action::Autostart,
            Action::Quit,
            Action::ChangeShortcut,
        ] {
            prefs.tab(theme, false);
            assert!(prefs.focus == action);
        }
        prefs.tab(theme, true);
        assert!(prefs.focus == Action::Quit);
    }

    #[test]
    fn window_fits_a_small_work_area_at_high_dpi() {
        let area = RECT {
            left: -1366,
            top: 0,
            right: 0,
            bottom: 720,
        };
        let scale = scale_to_fit(area, 1.5);
        assert!(scale > 1.0 && (HEIGHT + 2 * PAD) as f32 * scale <= 720.0);
        assert_eq!(scale_to_fit(area, 1.0), 1.0);
    }

    #[test]
    fn controls_match_their_hit_areas() {
        assert!(hit(42, 36) == Action::None);
        assert!(hit(377, 36) == Action::Minimize);
        assert!(hit(416, 36) == Action::Dismiss);
        assert!(hit(358, 101) == Action::ChangeShortcut);
        assert!(hit(265, 291) == Action::Theme(false));
        assert!(hit(375, 291) == Action::Theme(true));
        assert!(hit(256, 357) == Action::Glass(false));
        assert!(hit(366, 357) == Action::Glass(true));
        for (i, accent) in Accent::ALL.into_iter().enumerate() {
            let x = 222 + (i % 6) as i32 * 39;
            let y = if i < 6 { 411 } else { 447 };
            assert!(hit(x, y) == Action::Color(accent));
        }
        assert!(hit(203, 428) == Action::Color(Accent::Gold));
        assert!(hit(203, 429) == Action::Color(Accent::Burgundy));
        assert!(hit(436, 464) == Action::Color(Accent::Latte));
        assert!(hit(409, 465) == Action::Autostart);
        assert!(hit(409, 487) == Action::Autostart);
        assert!(hit(395, 546) == Action::Quit);
    }
}
