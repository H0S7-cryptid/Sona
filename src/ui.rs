mod draw;
mod glass;
mod panel;
mod preferences;

use crate::{
    audio::Microphone,
    input::{modifiers_down, Target},
    settings::{self, Accent, Appearance, Shortcut},
    speech::{Speech, Transcript},
};
use draw::Graphics;
use panel::{Action, Panel, BARS, PAD};
use preferences::Preferences;
use std::{
    mem,
    ptr::{null, null_mut},
    sync::mpsc::{Receiver, TryRecvError},
    time::Instant,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Media::MM_WIM_DATA,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const TRAY: u32 = WM_APP + 1;
const MENU: u32 = WM_APP + 2;
const CANCEL: u32 = WM_APP + 3;
const RESTORE_TRAY: u32 = WM_APP + 4;
const END_EDIT: u32 = WM_APP + 5;
const HIDE_MAIN: u32 = WM_APP + 6;
const RESCALE: u32 = WM_APP + 7;
const MAIN_CLASS: *const u16 = w!("Sona.Preferences.Window");
const TOGGLE_KEY: i32 = 1;
const CANCEL_KEY: i32 = 2;
const OTHER_KEY: i32 = 3;
const WM_MOUSELEAVE: u32 = 0x02a3;
const CLASS: *const u16 = w!("Sona.Dictation.Window");

enum State {
    Hidden,
    Recording {
        target: Target,
        mic: Microphone,
        start: Instant,
        levels: [f32; BARS],
    },
    Processing {
        target: Target,
        start: Instant,
        reply: Receiver<Transcript>,
    },
    Waiting(Target, String, Instant),
    Retry(String),
    Notice(&'static str),
}

struct App {
    window: HWND,
    main: HWND,
    prefs: Preferences,
    prefs_scale: f32,
    appearance: Appearance,
    glass: glass::Glass,
    speech: Speech,
    state: State,
    work_area: RECT,
    scale: f32,
    hover: Action,
    shortcut: Shortcut,
    shortcut_id: i32,
}

impl App {
    fn panel(&self) -> Option<Panel<'_>> {
        Some(match &self.state {
            State::Hidden => return None,
            State::Recording { levels, start, .. } => {
                Panel::Recording(levels, start.elapsed().as_secs())
            }
            State::Processing { start, .. } | State::Waiting(_, _, start) => {
                Panel::Processing(start.elapsed().as_secs_f32())
            }
            State::Retry(_) => Panel::Retry,
            State::Notice(label) => Panel::Notice(label),
        })
    }

    fn redraw(&mut self) {
        let Some(panel) = self.panel() else { return };
        let Some(canvas) = panel.render(self.scale, self.hover, self.appearance) else {
            return;
        };
        let area = self.work_area;
        let x = area.left + (area.right - area.left - canvas.size.cx) / 2;
        self.glass.present(
            self.window,
            &canvas,
            POINT {
                x,
                y: area.bottom - canvas.size.cy,
            },
            self.scale,
            self.appearance,
        );
    }

    fn show(&mut self, state: State) {
        self.state = state;
        self.hover = Action::None;
        unsafe {
            KillTimer(self.window, 1);
            UnregisterHotKey(self.window, CANCEL_KEY);
            match self.state {
                State::Hidden => {
                    ShowWindow(self.window, SW_HIDE);
                    return;
                }
                State::Notice(_) => {
                    SetTimer(self.window, 1, 2600, None);
                }
                _ => {
                    RegisterHotKey(self.window, CANCEL_KEY, MOD_NOREPEAT, VK_ESCAPE as u32);
                    if matches!(self.state, State::Processing { .. } | State::Waiting(..)) {
                        SetTimer(self.window, 1, 32, None);
                    }
                }
            }
            self.redraw();
            ShowWindow(self.window, SW_SHOWNOACTIVATE);
        }
    }

    fn draw_preferences(&mut self, position: Option<POINT>) {
        if unsafe { IsIconic(self.main) } != 0 {
            return;
        }
        let Some(canvas) = self
            .prefs
            .render(self.prefs_scale, self.appearance, self.shortcut)
        else {
            return;
        };
        let point = position.unwrap_or_else(|| {
            let mut rect = RECT::default();
            unsafe {
                GetWindowRect(self.main, &mut rect);
            }
            POINT {
                x: rect.left,
                y: rect.top,
            }
        });
        self.glass
            .present(self.main, &canvas, point, self.prefs_scale, self.appearance);
    }

    fn open_preferences(&mut self) {
        self.prefs.autostart = settings::autostart_enabled();
        self.end_edit();
        let idle = matches!(self.state, State::Hidden | State::Notice(_));
        unsafe {
            let visible = IsWindowVisible(self.main) != 0;
            let position = if visible {
                if IsIconic(self.main) != 0 {
                    ShowWindow(self.main, if idle { SW_RESTORE } else { SW_SHOWNOACTIVATE });
                }
                None
            } else {
                let mut cursor = POINT::default();
                GetCursorPos(&mut cursor);
                let (area, scale) = display(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST));
                self.prefs_scale = preferences::scale_to_fit(area, scale);
                let w = ((preferences::WIDTH + 2 * PAD) as f32 * self.prefs_scale).round() as i32;
                let h = ((preferences::HEIGHT + 2 * PAD) as f32 * self.prefs_scale).round() as i32;
                Some(POINT {
                    x: area.left + (area.right - area.left - w) / 2,
                    y: area.top + (area.bottom - area.top - h) / 2,
                })
            };
            self.draw_preferences(position);
            ShowWindow(self.main, if idle { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if idle {
                SetForegroundWindow(self.main);
                SetFocus(self.main);
            }
        }
    }

    fn end_edit(&mut self) {
        self.prefs.editing = false;
        self.prefs.warning =
            (self.shortcut_id == 0).then_some("Сочетание занято. Выберите другое.");
    }

    fn change_shortcut(&mut self, shortcut: Shortcut) -> Result<(), &'static str> {
        if self.shortcut == shortcut && self.shortcut_id != 0 {
            return Ok(());
        }
        // Keep the old binding alive until Windows accepts and saves the replacement.
        let id = if self.shortcut_id == TOGGLE_KEY {
            OTHER_KEY
        } else {
            TOGGLE_KEY
        };
        if !shortcut.register(self.window, id) {
            return Err("Сочетание недоступно. Попробуйте другое.");
        }
        if !shortcut.save() {
            unsafe {
                UnregisterHotKey(self.window, id);
            }
            return Err("Не удалось сохранить сочетание");
        }
        if self.shortcut_id != 0 {
            unsafe {
                UnregisterHotKey(self.window, self.shortcut_id);
            }
        }
        self.shortcut = shortcut;
        self.shortcut_id = id;
        Ok(())
    }

    fn edit_key(&mut self, key: u16, tray: &mut NOTIFYICONDATAW) {
        match key {
            VK_ESCAPE => self.end_edit(),
            VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN => (),
            _ => match Shortcut::new(settings::held_modifiers(), key) {
                Some(shortcut) => match self.change_shortcut(shortcut) {
                    Ok(()) => {
                        self.end_edit();
                        set_tip(tray, Some(shortcut));
                        unsafe {
                            Shell_NotifyIconW(NIM_MODIFY, tray);
                        }
                    }
                    Err(label) => self.prefs.warning = Some(label),
                },
                None => self.prefs.warning = Some("Используйте сочетание или клавишу F1–F11"),
            },
        }
        self.draw_preferences(None);
    }

    fn preferences_action(&mut self, action: Action) {
        let editing = self.prefs.editing;
        self.end_edit();
        match action {
            Action::Dismiss => {
                self.prefs = Preferences::default();
                unsafe {
                    ShowWindow(self.main, SW_HIDE);
                }
                return;
            }
            Action::Minimize => {
                self.prefs.hover = Action::None;
                self.draw_preferences(None);
                unsafe {
                    ShowWindow(self.main, SW_MINIMIZE);
                }
                return;
            }
            Action::Quit => unsafe {
                PostQuitMessage(0);
            },
            Action::ChangeShortcut if !editing => {
                self.prefs.editing = true;
                self.prefs.warning = None;
            }
            Action::Autostart => {
                let enabled = !self.prefs.autostart;
                match settings::set_autostart(enabled) {
                    Ok(()) => self.prefs.autostart = enabled,
                    Err(message) => self.prefs.warning = Some(message),
                }
            }
            Action::Theme(_) | Action::Glass(_) | Action::Color(_) => {
                let mut next = self.appearance;
                if let Action::Theme(dark) = action {
                    next.dark = dark;
                } else if let Action::Glass(glass) = action {
                    next.glass = glass;
                } else if let Action::Color(accent) = action {
                    next.accent = accent;
                }
                if next != self.appearance {
                    if next.save() {
                        if self.appearance.glass && !next.glass {
                            self.glass.clear();
                        }
                        self.appearance = next;
                        self.redraw();
                    } else {
                        self.prefs.warning = Some("Не удалось сохранить оформление");
                    }
                }
            }
            _ => (),
        }
        self.draw_preferences(None);
    }

    fn preferences_key(&mut self, key: u16) {
        let theme = self.appearance;
        let action = match key {
            VK_ESCAPE => Action::Dismiss,
            VK_TAB => {
                self.prefs
                    .tab(theme, settings::held_modifiers() & MOD_SHIFT != 0);
                self.draw_preferences(None);
                return;
            }
            VK_SPACE | VK_RETURN | VK_LEFT | VK_RIGHT => match self.prefs.focus {
                Action::Theme(_) => Action::Theme(match key {
                    VK_LEFT => false,
                    VK_RIGHT => true,
                    _ => !theme.dark,
                }),
                Action::Glass(_) => Action::Glass(match key {
                    VK_LEFT => false,
                    VK_RIGHT => true,
                    _ => !theme.glass,
                }),
                Action::Color(_) => {
                    let n = Accent::ALL.len();
                    let step = if key == VK_LEFT { n - 1 } else { 1 };
                    Action::Color(Accent::ALL[(theme.accent as usize + step) % n])
                }
                action if matches!(key, VK_SPACE | VK_RETURN) => action,
                _ => return,
            },
            _ => return,
        };
        self.prefs.focus = action;
        self.preferences_action(action);
    }

    fn toggle(&mut self) {
        match self.state {
            State::Recording { .. } => self.stop(),
            State::Processing { .. } | State::Waiting(..) => (),
            State::Retry(_) => self.paste_again(),
            _ => {
                let Some(target) = Target::current().filter(|target| target.window() != self.main)
                else {
                    self.show(State::Notice("Выберите поле ввода"));
                    return;
                };
                (self.work_area, self.scale) = display(unsafe {
                    MonitorFromWindow(target.window(), MONITOR_DEFAULTTONEAREST)
                });
                match Microphone::start(self.window) {
                    Ok(mic) => {
                        self.speech.warm_up();
                        self.show(State::Recording {
                            target,
                            mic,
                            start: Instant::now(),
                            levels: [0.0; BARS],
                        });
                    }
                    Err(label) => self.show(State::Notice(label)),
                }
            }
        }
    }

    fn capture(&mut self, device: usize, address: isize) {
        if let State::Recording { mic, levels, .. } = &mut self.state {
            match mic.on_data(device, address) {
                Ok(Some(level)) => {
                    levels.rotate_left(1);
                    levels[BARS - 1] = level;
                    self.redraw();
                }
                Ok(None) => (),
                Err(label) => self.show(State::Notice(label)),
            }
        }
    }

    fn stop(&mut self) {
        if let State::Recording { target, mic, .. } = mem::replace(&mut self.state, State::Hidden) {
            match mic.finish() {
                Ok(samples) => self.show(State::Processing {
                    target,
                    start: Instant::now(),
                    reply: self.speech.recognize(samples),
                }),
                Err(label) => self.show(State::Notice(label)),
            }
        }
    }

    fn paste_again(&mut self) {
        if let Some(target) = Target::current().filter(|target| target.window() != self.main) {
            if let State::Retry(text) = mem::replace(&mut self.state, State::Hidden) {
                self.insert(target, text);
            }
        }
    }

    fn insert(&mut self, target: Target, text: String) {
        if modifiers_down() {
            self.show(State::Waiting(target, text, Instant::now()));
        } else if target.insert(&text) {
            self.show(State::Hidden);
        } else {
            self.show(State::Retry(text));
        }
    }

    fn tick(&mut self) {
        match &self.state {
            State::Processing { target, reply, .. } => match reply.try_recv() {
                Ok(Ok(text)) => self.insert(*target, text),
                Ok(Err(message)) => self.show(State::Notice(message)),
                Err(TryRecvError::Disconnected) => self.show(State::Notice("Ошибка распознавания")),
                Err(TryRecvError::Empty) => self.redraw(),
            },
            State::Waiting(_, _, start) if !modifiers_down() || start.elapsed().as_secs() >= 2 => {
                if let State::Waiting(target, text, _) =
                    mem::replace(&mut self.state, State::Hidden)
                {
                    if modifiers_down() {
                        self.show(State::Retry(text));
                    } else {
                        self.insert(target, text);
                    }
                }
            }
            State::Waiting(..) => self.redraw(),
            State::Notice(_) => self.show(State::Hidden),
            _ => (),
        }
    }

    fn hit(&self, hwnd: HWND, position: LPARAM) -> Action {
        let main = hwnd == self.main;
        let scale = if main { self.prefs_scale } else { self.scale };
        let x = (position as i16 as f32 / scale) as i32 - PAD;
        let y = ((position >> 16) as i16 as f32 / scale) as i32 - PAD;
        if main {
            preferences::hit(x, y)
        } else {
            self.panel().map_or(Action::None, |p| p.hit(x, y))
        }
    }

    fn mouse(&mut self, hwnd: HWND, position: Option<LPARAM>) {
        let main = hwnd == self.main;
        let action = position.map_or(Action::None, |p| self.hit(hwnd, p));
        // Only redraw the moving reflection while the pointer is over the glass card.
        let mut moved = false;
        if main {
            let light = position
                .filter(|_| self.appearance.glass && action == Action::ChangeShortcut)
                .map(|p| {
                    let x = (p as i16 as f32 / self.prefs_scale) as i32 - PAD;
                    let y = ((p >> 16) as i16 as f32 / self.prefs_scale) as i32 - PAD;
                    (x / 5 * 5, y / 5 * 5)
                });
            moved = light != self.prefs.reflection;
            self.prefs.reflection = light;
        }
        let hover = if main {
            &mut self.prefs.hover
        } else {
            &mut self.hover
        };
        unsafe {
            let cursor = if action == Action::None {
                IDC_ARROW
            } else {
                IDC_HAND
            };
            SetCursor(LoadCursorW(null_mut(), cursor));
            if *hover != action || moved {
                *hover = action;
                TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                });
                if main {
                    self.draw_preferences(None);
                } else {
                    self.redraw();
                }
            }
        }
    }

    fn messages(&mut self, tray: &mut NOTIFYICONDATAW) {
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
            let main = msg.hwnd == self.main;
            // Windows Composition also owns a dispatcher window on this thread.
            if !main && msg.hwnd != self.window {
                unsafe {
                    DispatchMessageW(&msg);
                }
                continue;
            }
            match msg.message {
                WM_HOTKEY if msg.wParam == CANCEL_KEY as usize => self.show(State::Hidden),
                WM_HOTKEY if msg.wParam == self.shortcut_id as usize && self.shortcut_id != 0 => {
                    if self.prefs.editing {
                        self.end_edit();
                        self.draw_preferences(None);
                    } else {
                        self.toggle();
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if main && self.prefs.editing => {
                    if msg.lParam & (1 << 30) == 0 {
                        self.edit_key(msg.wParam as u16, tray);
                    }
                }
                WM_KEYUP | WM_SYSKEYUP if main && self.prefs.editing => self.draw_preferences(None),
                WM_KEYDOWN if main => {
                    if msg.lParam & (1 << 30) == 0 {
                        self.preferences_key(msg.wParam as u16);
                    }
                }
                END_EDIT if self.prefs.editing => {
                    self.end_edit();
                    self.draw_preferences(None);
                }
                HIDE_MAIN => self.preferences_action(Action::Dismiss),
                RESCALE => {
                    let monitor = unsafe { MonitorFromWindow(self.main, MONITOR_DEFAULTTONEAREST) };
                    let (area, scale) = display(monitor);
                    self.prefs_scale = preferences::scale_to_fit(area, scale);
                    self.draw_preferences(None);
                }
                CANCEL => self.show(State::Hidden),
                MM_WIM_DATA => self.capture(msg.wParam, msg.lParam),
                WM_TIMER if msg.wParam == 1 => self.tick(),
                MENU => self.open_preferences(),
                RESTORE_TRAY => unsafe {
                    Shell_NotifyIconW(NIM_ADD, tray);
                },
                WM_MOUSEMOVE => self.mouse(msg.hwnd, Some(msg.lParam)),
                WM_MOUSELEAVE => self.mouse(msg.hwnd, None),
                WM_LBUTTONDOWN if main => {
                    let action = self.hit(msg.hwnd, msg.lParam);
                    let y = ((msg.lParam >> 16) as i16 as f32 / self.prefs_scale) as i32 - PAD;
                    if action == Action::None && (0..70).contains(&y) {
                        unsafe {
                            SendMessageW(
                                self.main,
                                WM_NCLBUTTONDOWN,
                                HTCAPTION as usize,
                                GetMessagePos() as isize,
                            );
                        }
                    } else {
                        self.prefs.focus = Action::None;
                        self.prefs.pressed = action;
                        unsafe {
                            SetCapture(self.main);
                        }
                        self.draw_preferences(None);
                    }
                }
                WM_LBUTTONUP if main => {
                    unsafe {
                        ReleaseCapture();
                    }
                    let pressed = mem::take(&mut self.prefs.pressed);
                    if pressed != Action::None && pressed == self.hit(msg.hwnd, msg.lParam) {
                        self.preferences_action(pressed);
                    } else {
                        self.draw_preferences(None);
                    }
                }
                WM_LBUTTONUP => match self.hit(msg.hwnd, msg.lParam) {
                    Action::Dismiss => self.show(State::Hidden),
                    Action::Stop => self.stop(),
                    Action::Paste => self.paste_again(),
                    _ => (),
                },
                _ => unsafe {
                    DispatchMessageW(&msg);
                },
            }
        }
    }
}

fn display(monitor: HMONITOR) -> (RECT, f32) {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info);
        let (mut x, mut y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (info.rcWork, x as f32 / 96.0)
    }
}

fn set_tip(tray: &mut NOTIFYICONDATAW, shortcut: Option<Shortcut>) {
    let keys = shortcut.map_or_else(
        || "Выберите сочетание".to_owned(),
        |s| s.labels().join(" + "),
    );
    tray.szTip.fill(0);
    for (out, ch) in tray
        .szTip
        .iter_mut()
        .zip(format!("Sona  ·  {keys}").encode_utf16())
    {
        *out = ch;
    }
}

// Keep state in the message loop. Synchronous Win32 callbacks only enqueue work.
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        TRAY if matches!(lp as u32, WM_LBUTTONUP | WM_RBUTTONUP) => {
            PostMessageW(window, MENU, 0, 0);
        }
        WM_POWERBROADCAST if wp == PBT_APMSUSPEND as usize => {
            PostMessageW(window, CANCEL, 0, 0);
            return 1;
        }
        WM_CLOSE => PostQuitMessage(0),
        id if id >= 0xc000 && id == RegisterWindowMessageW(w!("TaskbarCreated")) => {
            PostMessageW(window, RESTORE_TRAY, 0, 0);
        }
        _ => return DefWindowProcW(window, message, wp, lp),
    }
    0
}

// Only the application window can take focus. The dictation indicator never does.
unsafe extern "system" fn main_proc(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_KILLFOCUS => {
            PostMessageW(window, END_EDIT, 0, 0);
        }
        WM_CLOSE => {
            PostMessageW(window, HIDE_MAIN, 0, 0);
        }
        WM_DPICHANGED => {
            let area = *(lp as *const RECT);
            SetWindowPos(
                window,
                null_mut(),
                area.left,
                area.top,
                0,
                0,
                SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            PostMessageW(window, RESCALE, 0, 0);
        }
        _ => return DefWindowProcW(window, message, wp, lp),
    }
    0
}

pub fn run() {
    let startup = std::env::args_os()
        .skip(1)
        .any(|arg| arg == settings::STARTUP_ARG);
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let previous = FindWindowW(CLASS, null());
        if !previous.is_null() {
            if !startup {
                let mut pid = 0;
                GetWindowThreadProcessId(previous, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(previous, MENU, 1, 0);
            }
            return;
        }
        // Inno Setup checks this process-lifetime mutex before updating or uninstalling.
        CreateMutexW(null(), 0, w!("Local\\Sona.Dictation.Running"));
        let Some(_graphics) = Graphics::start() else {
            MessageBoxW(
                null_mut(),
                w!("Не удалось запустить графику Windows."),
                w!("Sona"),
                MB_ICONERROR,
            );
            return;
        };
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, std::ptr::without_provenance(1));
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: icon,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST,
            CLASS,
            w!("Sona"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            MessageBoxW(
                null_mut(),
                w!("Не удалось создать окно."),
                w!("Sona"),
                MB_ICONERROR,
            );
            return;
        }
        let main_class = WNDCLASSW {
            lpfnWndProc: Some(main_proc),
            lpszClassName: MAIN_CLASS,
            ..class
        };
        RegisterClassW(&main_class);
        let main = CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_LAYERED,
            MAIN_CLASS,
            w!("Sona"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if main.is_null() {
            DestroyWindow(window);
            MessageBoxW(
                null_mut(),
                w!("Не удалось создать окно Sona."),
                w!("Sona"),
                MB_ICONERROR,
            );
            return;
        }
        let shortcut = Shortcut::load();
        let registered = shortcut.register(window, TOGGLE_KEY);
        let mut tray = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            hIcon: icon,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        set_tip(&mut tray, registered.then_some(shortcut));
        if Shell_NotifyIconW(NIM_ADD, &tray) != 0 {
            let (work_area, scale) = display(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
            let mut app = App {
                window,
                main,
                prefs: Preferences::default(),
                prefs_scale: scale,
                appearance: Appearance::load(),
                glass: glass::Glass::default(),
                speech: Speech::new(),
                state: State::Hidden,
                work_area,
                scale,
                hover: Action::None,
                shortcut,
                shortcut_id: if registered { TOGGLE_KEY } else { 0 },
            };
            if !startup || !registered {
                app.open_preferences();
            }
            app.messages(&mut tray);
            UnregisterHotKey(window, app.shortcut_id);
            Shell_NotifyIconW(NIM_DELETE, &tray);
        } else {
            MessageBoxW(
                window,
                w!("Не удалось добавить Sona в область уведомлений."),
                w!("Sona"),
                MB_ICONERROR,
            );
        }
        UnregisterHotKey(window, CANCEL_KEY);
        DestroyWindow(main);
        DestroyWindow(window);
    }
}
