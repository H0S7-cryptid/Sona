use std::{env, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND},
        System::Registry::*,
        UI::Input::KeyboardAndMouse::*,
    },
};

const SETTINGS: *const u16 = w!("Software\\Sona");
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub const STARTUP_ARG: &str = "--startup";

fn read_dword(key: *const u16, name: *const u16) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS && size == 4).then_some(value)
}

pub fn transparency_enabled() -> bool {
    read_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("EnableTransparency"),
    ) != Some(0)
}

fn write_dword(name: *const u16, value: u32) -> bool {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            name,
            REG_DWORD,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        ) == ERROR_SUCCESS
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Gold,
    Coral,
    Rose,
    Violet,
    Blue,
    Jade,
    Burgundy,
    LightBrown,
    Fir,
    Espresso,
    Mocha,
    Latte,
}

impl Accent {
    pub const ALL: [Self; 12] = [
        Self::Gold,
        Self::Coral,
        Self::Rose,
        Self::Violet,
        Self::Blue,
        Self::Jade,
        Self::Burgundy,
        Self::LightBrown,
        Self::Fir,
        Self::Espresso,
        Self::Mocha,
        Self::Latte,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub dark: bool,
    pub accent: Accent,
    pub glass: bool,
}

impl Appearance {
    // Keep the existing theme bit and accent indices compatible with saved settings.
    const GLASS: u32 = 1 << 8;

    fn decode(value: u32) -> Self {
        Self {
            dark: value & 1 != 0,
            glass: value & Self::GLASS != 0,
            accent: Accent::ALL
                .get(((value & !Self::GLASS) >> 1) as usize)
                .copied()
                .unwrap_or_default(),
        }
    }

    fn encode(self) -> u32 {
        let style = if self.glass { Self::GLASS } else { 0 };
        style | (self.accent as u32) << 1 | u32::from(self.dark)
    }

    pub fn load() -> Self {
        Self::decode(read_dword(SETTINGS, w!("Appearance")).unwrap_or_default())
    }

    pub fn save(self) -> bool {
        write_dword(w!("Appearance"), self.encode())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    modifiers: u32,
    key: u16,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            modifiers: MOD_CONTROL | MOD_ALT,
            key: VK_SPACE,
        }
    }
}

pub fn held_modifiers() -> u32 {
    let mut mask = 0;
    for (key, flag) in [
        (VK_CONTROL, MOD_CONTROL),
        (VK_MENU, MOD_ALT),
        (VK_SHIFT, MOD_SHIFT),
        (VK_LWIN, MOD_WIN),
        (VK_RWIN, MOD_WIN),
    ] {
        if unsafe { GetKeyState(key as i32) } < 0 {
            mask |= flag;
        }
    }
    mask
}

pub fn modifier_labels(mask: u32) -> Vec<String> {
    [
        (MOD_CONTROL, "Ctrl"),
        (MOD_ALT, "Alt"),
        (MOD_SHIFT, "Shift"),
        (MOD_WIN, "Win"),
    ]
    .into_iter()
    .filter(|(flag, _)| mask & flag != 0)
    .map(|(_, label)| label.to_owned())
    .collect()
}

fn key_label(key: u16) -> Option<String> {
    let name = match key {
        VK_A..=VK_Z | VK_0..=VK_9 => return Some((key as u8 as char).to_string()),
        VK_F12 => return None, // Reserved by Windows for the debugger.
        VK_F1..=VK_F24 => return Some(format!("F{}", key - VK_F1 + 1)),
        VK_NUMPAD0..=VK_NUMPAD9 => return Some(format!("Num {}", key - VK_NUMPAD0)),
        VK_SPACE => "Пробел",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_BACK => "Back",
        VK_DELETE => "Del",
        VK_INSERT => "Ins",
        VK_HOME => "Home",
        VK_END => "End",
        VK_PRIOR => "PgUp",
        VK_NEXT => "PgDn",
        VK_LEFT => "←",
        VK_UP => "↑",
        VK_RIGHT => "→",
        VK_DOWN => "↓",
        VK_OEM_PLUS => "=",
        VK_OEM_MINUS => "-",
        VK_OEM_PERIOD => ".",
        VK_OEM_COMMA => ",",
        VK_OEM_1 => ";",
        VK_OEM_2 => "/",
        VK_OEM_3 => "`",
        VK_OEM_4 => "[",
        VK_OEM_5 => "\\",
        VK_OEM_6 => "]",
        VK_OEM_7 => "'",
        _ => return None,
    };
    Some(name.to_owned())
}

impl Shortcut {
    pub fn new(modifiers: u32, key: u16) -> Option<Self> {
        if modifiers & !(MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN) != 0
            || (modifiers == 0 && !(VK_F1..=VK_F24).contains(&key))
        {
            return None;
        }
        key_label(key)?;
        Some(Self { modifiers, key })
    }

    pub fn labels(self) -> Vec<String> {
        let mut labels = modifier_labels(self.modifiers);
        labels.push(key_label(self.key).unwrap());
        labels
    }

    pub fn register(self, window: HWND, id: i32) -> bool {
        unsafe { RegisterHotKey(window, id, self.modifiers | MOD_NOREPEAT, self.key as u32) != 0 }
    }

    pub fn load() -> Self {
        let value = read_dword(SETTINGS, w!("Hotkey")).unwrap_or_default();
        Self::new(value >> 16, value as u16).unwrap_or_default()
    }

    pub fn save(self) -> bool {
        write_dword(w!("Hotkey"), self.modifiers << 16 | self.key as u32)
    }
}

fn startup_command(exe: &Path) -> Vec<u16> {
    // Keep the entire path quoted, including spaces, non-ASCII names and '&'.
    [b'"' as u16]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain(format!("\" {STARTUP_ARG}").encode_utf16())
        .chain([0])
        .collect()
}

pub fn autostart_enabled() -> bool {
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let mut buf = [0u16; 261];
    let mut size = size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            w!("Sona"),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    status == ERROR_SUCCESS && buf[..size as usize / 2] == startup_command(&exe)
}

pub fn set_autostart(enabled: bool) -> Result<(), &'static str> {
    let status = if enabled {
        let exe = env::current_exe().map_err(|_| "Не удалось определить путь к Sona")?;
        let command = startup_command(&exe);
        if command.len() > 261 {
            return Err("Для автозапуска нужен более короткий путь");
        }
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                w!("Sona"),
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Sona")) }
    };
    if status == ERROR_SUCCESS || (!enabled && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err("Не удалось изменить автозапуск")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_round_trips_and_invalid_colors_fall_back_to_gold() {
        assert_eq!(Appearance::decode(0), Appearance::default());
        assert_eq!(Appearance::decode(u32::MAX).accent, Accent::Gold);
        for dark in [false, true] {
            for accent in Accent::ALL {
                let style = Appearance {
                    dark,
                    accent,
                    glass: false,
                };
                assert_eq!(style.encode(), (accent as u32) * 2 + u32::from(dark));
                assert_eq!(Appearance::decode(style.encode()), style);
                let glass = Appearance {
                    glass: true,
                    ..style
                };
                assert_eq!(Appearance::decode(glass.encode()), glass);
            }
        }
    }

    #[test]
    fn shortcut_labels_and_validation() {
        assert_eq!(Shortcut::default().labels(), ["Ctrl", "Alt", "Пробел"]);
        assert_eq!(
            Shortcut::new(MOD_CONTROL | MOD_SHIFT, VK_D)
                .unwrap()
                .labels(),
            ["Ctrl", "Shift", "D"]
        );
        assert_eq!(Shortcut::new(0, VK_F8).unwrap().labels(), ["F8"]);
        for key in [VK_A, VK_SPACE, VK_CONTROL, VK_ESCAPE, VK_F12] {
            assert!(Shortcut::new(0, key).is_none());
        }
        assert!(Shortcut::new(MOD_CONTROL, VK_ESCAPE).is_none());
        assert!(Shortcut::new(MOD_NOREPEAT, VK_D).is_none());
    }

    #[test]
    fn startup_quotes_the_executable_and_requests_tray_mode() {
        let command = startup_command(Path::new(r"C:\Мои файлы & код\Sona.exe"));
        assert_eq!(
            String::from_utf16(&command).unwrap(),
            "\"C:\\Мои файлы & код\\Sona.exe\" --startup\0"
        );
    }
}
