use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Controls::EM_REPLACESEL, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    window: HWND,
    field: HWND,
}

impl Target {
    pub fn current() -> Option<Self> {
        unsafe {
            let window = GetForegroundWindow();
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if window.is_null() || GetGUIThreadInfo(0, &mut gui) == 0 || gui.hwndFocus.is_null() {
                return None;
            }
            Some(Self {
                window,
                field: gui.hwndFocus,
            })
        }
    }

    pub fn window(self) -> HWND {
        self.window
    }

    pub fn insert(self, text: &str) -> bool {
        if Self::current() != Some(self) || modifiers_down() {
            return false;
        }
        // Native editors can insert the entire phrase as a single undoable edit.
        if let Some(inserted) = replace_selection(self.field, text) {
            return inserted;
        }
        let events = unicode_events(text);
        if Self::current() != Some(self) || modifiers_down() {
            return false;
        }
        unsafe {
            SendInput(
                events.len() as u32,
                events.as_ptr(),
                size_of::<INPUT>() as i32,
            ) == events.len() as u32
        }
    }
}

fn replace_selection(field: HWND, text: &str) -> Option<bool> {
    let mut name = [0; 64];
    unsafe {
        let len = GetClassNameW(field, name.as_mut_ptr(), name.len() as i32);
        let class = String::from_utf16_lossy(&name[..len as usize]).to_ascii_lowercase();
        if !matches!(
            class.as_str(),
            "edit" | "richedit20w" | "richedit50w" | "richeditd2dpt"
        ) {
            return None;
        }
        if GetWindowLongW(field, GWL_STYLE) & ES_READONLY != 0 {
            return Some(false);
        }
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        Some(
            SendMessageTimeoutW(
                field,
                EM_REPLACESEL,
                1,
                wide.as_ptr() as isize,
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                400,
                std::ptr::null_mut(),
            ) != 0,
        )
    }
}

pub fn modifiers_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        .any(|&key| unsafe { GetAsyncKeyState(key as i32) < 0 })
}

fn unicode_events(text: &str) -> Vec<INPUT> {
    let mut events = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            events.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: unit,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::{
        core::w,
        Win32::UI::Controls::{EM_SETSEL, EM_UNDO},
    };

    #[test]
    fn native_edit_preserves_surrounding_text_and_supports_undo() {
        unsafe {
            let field = CreateWindowExW(
                0,
                w!("EDIT"),
                w!("А...Б"),
                WS_POPUP,
                0,
                0,
                300,
                30,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!field.is_null());
            let read = || {
                let mut buf = [0; 128];
                let len = GetWindowTextW(field, buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16_lossy(&buf[..len as usize])
            };
            SendMessageW(field, EM_SETSEL, 1, 4);
            assert_eq!(replace_selection(field, "Фраза"), Some(true));
            assert_eq!(read(), "АФразаБ");
            SendMessageW(field, EM_UNDO, 0, 0);
            assert_eq!(read(), "А...Б");
            DestroyWindow(field);
        }
    }

    #[test]
    fn keyboard_events_preserve_cyrillic_and_surrogate_pairs() {
        let text = "Привет, мир! 🎙";
        let events = unicode_events(text);
        assert_eq!(events.len(), text.encode_utf16().count() * 2);
        for (pair, unit) in events.chunks_exact(2).zip(text.encode_utf16()) {
            let [down, up] = unsafe { [pair[0].Anonymous.ki, pair[1].Anonymous.ki] };
            assert_eq!(down.wScan, unit);
            assert_eq!(up.wScan, unit);
            assert_eq!(down.dwFlags, KEYEVENTF_UNICODE);
            assert_eq!(up.dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }
    }
}
