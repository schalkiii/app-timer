#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    cell::Cell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use chrono::{Local, Timelike};
use gpui::{
    AnyElement, App, Application, Bounds, Context, CursorStyle, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Render, Rgba, SharedString, Task, TextRun, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, canvas, div, font, hsla, prelude::*,
    px, rgb, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sysinfo::{ProcessesToUpdate, System};

const APP_NAME: &str = "到点结束";

const BG: u32 = 0x0D1015;
const PANEL: u32 = 0x151A22;
const PANEL_SOFT: u32 = 0x11161D;
const BORDER: u32 = 0x232B37;
const TEXT: u32 = 0xE9EDF4;
const MUTED: u32 = 0x8A93A5;
const ACCENT: u32 = 0x4C8DFF;
const ACCENT_SOFT: u32 = 0x1B2942;
const DANGER: u32 = 0xF87171;

fn c(v: u32) -> Rgba {
    rgb(v)
}

// ---------------------------------------------------------------------------
// Minimal Win32 bindings: terminate a process by pid, relaunch elevated, and
// run a notification-area (tray) icon on a dedicated message-loop thread.
// Keeping the calls local avoids decoding console output, which on a Chinese
// Windows is GBK and used to come back as mojibake.
// ---------------------------------------------------------------------------

mod win {
    #![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

    use super::APP_NAME;
    use std::{
        ffi::c_void,
        sync::{
            Mutex,
            atomic::{AtomicBool, AtomicIsize, Ordering},
        },
    };

    pub const PROCESS_TERMINATE: u32 = 0x0001;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        pub fn TerminateProcess(handle: *mut c_void, exit_code: u32) -> i32;
        pub fn CloseHandle(handle: *mut c_void) -> i32;
        pub fn GetLastError() -> u32;
        pub fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        pub fn ShellExecuteW(
            hwnd: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
        pub fn IsUserAnAdmin() -> i32;
        fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconDataW) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(class: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: *mut c_void,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn PostQuitMessage(exit_code: i32);
        fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn CreatePopupMenu() -> *mut c_void;
        fn AppendMenuW(menu: *mut c_void, flags: u32, item: usize, text: *const u16) -> i32;
        fn TrackPopupMenu(
            menu: *mut c_void,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            hwnd: *mut c_void,
            rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(menu: *mut c_void) -> i32;
        fn GetCursorPos(point: *mut Point) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn LoadImageW(
            instance: *mut c_void,
            name: *const u16,
            kind: u32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> *mut c_void;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    const WM_DESTROY: u32 = 0x0002;
    const WM_NULL: u32 = 0x0000;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_TRAY: u32 = 0x8000 + 1; // WM_APP + 1

    const NIM_ADD: u32 = 0;
    const NIM_MODIFY: u32 = 1;
    const NIM_DELETE: u32 = 2;
    const NIF_MESSAGE: u32 = 0x1;
    const NIF_ICON: u32 = 0x2;
    const NIF_TIP: u32 = 0x4;
    const NIF_INFO: u32 = 0x10;
    const NIIF_INFO: u32 = 0x1;

    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    const MF_STRING: u32 = 0;
    const MF_SEPARATOR: u32 = 0x800;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_BOTTOMALIGN: u32 = 0x0020;
    const TPM_RETURNCMD: u32 = 0x0100;

    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x8000;
    const LR_DEFAULTSIZE: u32 = 0x0040;
    const SM_CXSMICON: i32 = 49;
    const SM_CYSMICON: i32 = 50;
    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;

    const ID_SHOW: u32 = 1;
    const ID_EXIT: u32 = 2;
    const TRAY_UID: u32 = 1;

    #[derive(Clone, Copy, Debug)]
    pub enum TrayEvent {
        Exit,
    }

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cbSize: u32,
        hWnd: *mut c_void,
        uID: u32,
        uFlags: u32,
        uCallbackMessage: u32,
        hIcon: *mut c_void,
        szTip: [u16; 128],
        dwState: u32,
        dwStateMask: u32,
        szInfo: [u16; 256],
        uVersion: u32,
        szInfoTitle: [u16; 64],
        dwInfoFlags: u32,
        guidItem: Guid,
        hBalloonIcon: *mut c_void,
    }

    impl NotifyIconDataW {
        fn new(hwnd: *mut c_void) -> Self {
            let mut data: Self = unsafe { std::mem::zeroed() };
            data.cbSize = std::mem::size_of::<Self>() as u32;
            data.hWnd = hwnd;
            data.uID = TRAY_UID;
            data
        }
    }

    #[repr(C)]
    struct WndClassExW {
        cbSize: u32,
        style: u32,
        lpfnWndProc: Option<unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize>,
        cbClsExtra: i32,
        cbWndExtra: i32,
        hInstance: *mut c_void,
        hIcon: *mut c_void,
        hCursor: *mut c_void,
        hbrBackground: *mut c_void,
        lpszMenuName: *const u16,
        lpszClassName: *const u16,
        hIconSm: *mut c_void,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        wParam: usize,
        lParam: isize,
        time: u32,
        pt: Point,
        private: u32,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
    static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
    static ICON_ADDED: AtomicBool = AtomicBool::new(false);
    static MINIMIZED_TIP_SHOWN: AtomicBool = AtomicBool::new(false);
    static TRAY_TX: Mutex<Option<flume::Sender<TrayEvent>>> = Mutex::new(None);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn set_main_hwnd(hwnd: isize) {
        MAIN_HWND.store(hwnd, Ordering::SeqCst);
    }

    pub fn hide_main_window() {
        let raw = MAIN_HWND.load(Ordering::SeqCst);
        if raw != 0 {
            unsafe { ShowWindow(raw as *mut c_void, SW_HIDE) };
        }
    }

    /// Start the tray icon thread. Menu actions that need app state (quit) are
    /// sent back through `tx`.
    pub fn start_tray(tx: flume::Sender<TrayEvent>) {
        if let Ok(mut guard) = TRAY_TX.lock() {
            *guard = Some(tx);
        }
        std::thread::spawn(|| unsafe { tray_thread() });
    }

    unsafe fn tray_thread() {
        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("AppTimerTrayWindow");
        let mut class: WndClassExW = std::mem::zeroed();
        class.cbSize = std::mem::size_of::<WndClassExW>() as u32;
        class.lpfnWndProc = Some(tray_wndproc);
        class.hInstance = instance;
        class.lpszClassName = class_name.as_ptr();
        RegisterClassExW(&class);

        let title = wide(APP_NAME);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }
        TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);

        // Icon resource id 1 comes from app.rc / assets/icon.ico.
        let icon_name = 1 as *const u16;
        let mut icon = LoadImageW(
            instance,
            icon_name,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        if icon.is_null() {
            icon = LoadImageW(instance, icon_name, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED);
        }

        let mut data = NotifyIconDataW::new(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = icon;
        for (i, unit) in wide(APP_NAME).into_iter().take(128).enumerate() {
            data.szTip[i] = unit;
        }
        if Shell_NotifyIconW(NIM_ADD, &mut data) != 0 {
            ICON_ADDED.store(true, Ordering::SeqCst);
        }

        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe extern "system" fn tray_wndproc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        match msg {
            WM_TRAY => {
                match (lparam & 0xFFFF) as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => show_main_window(),
                    WM_RBUTTONUP => show_tray_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn show_tray_menu(hwnd: *mut c_void) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let show = wide("显示主窗口");
        let exit = wide("退出");
        AppendMenuW(menu, MF_STRING, ID_SHOW as usize, show.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, ID_EXIT as usize, exit.as_ptr());

        let mut pt = Point { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        // MSDN: post a benign message so the menu dismisses cleanly.
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        match cmd as u32 {
            ID_SHOW => show_main_window(),
            ID_EXIT => exit_from_tray(),
            _ => {}
        }
    }

    unsafe fn show_main_window() {
        let raw = MAIN_HWND.load(Ordering::SeqCst);
        if raw == 0 {
            return;
        }
        let hwnd = raw as *mut c_void;
        let cmd = if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW };
        ShowWindow(hwnd, cmd);
        SetForegroundWindow(hwnd);
    }

    unsafe fn exit_from_tray() {
        remove_tray_icon();
        PostQuitMessage(0);
        if let Ok(guard) = TRAY_TX.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(TrayEvent::Exit);
            }
        }
    }

    pub fn remove_tray_icon() {
        let raw = TRAY_HWND.load(Ordering::SeqCst);
        if raw == 0 || !ICON_ADDED.swap(false, Ordering::SeqCst) {
            return;
        }
        let mut data = NotifyIconDataW::new(raw as *mut c_void);
        unsafe { Shell_NotifyIconW(NIM_DELETE, &mut data) };
    }

    pub fn tray_set_tip(tip: &str) {
        let raw = TRAY_HWND.load(Ordering::SeqCst);
        if raw == 0 || !ICON_ADDED.load(Ordering::SeqCst) {
            return;
        }
        let mut data = NotifyIconDataW::new(raw as *mut c_void);
        data.uFlags = NIF_TIP;
        for (i, unit) in wide(tip).into_iter().take(128).enumerate() {
            data.szTip[i] = unit;
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut data) };
    }

    /// One-time balloon the first time the window is tucked into the tray.
    pub fn notify_minimized_once() {
        if MINIMIZED_TIP_SHOWN.swap(true, Ordering::SeqCst) {
            return;
        }
        let raw = TRAY_HWND.load(Ordering::SeqCst);
        if raw == 0 || !ICON_ADDED.load(Ordering::SeqCst) {
            return;
        }
        let mut data = NotifyIconDataW::new(raw as *mut c_void);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        for (i, unit) in wide(APP_NAME).into_iter().take(64).enumerate() {
            data.szInfoTitle[i] = unit;
        }
        let info = wide("窗口已收起到托盘，计时仍在后台运行。右键托盘图标可以退出。");
        for (i, unit) in info.into_iter().take(256).enumerate() {
            data.szInfo[i] = unit;
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut data) };
    }
}

fn terminate_pid(pid: u32) -> Result<(), u32> {
    unsafe {
        let handle = win::OpenProcess(win::PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            return Err(win::GetLastError());
        }
        let ok = win::TerminateProcess(handle, 1);
        let error = if ok == 0 { Some(win::GetLastError()) } else { None };
        win::CloseHandle(handle);
        match error {
            Some(code) => Err(code),
            None => Ok(()),
        }
    }
}

fn is_admin() -> bool {
    unsafe { win::IsUserAnAdmin() != 0 }
}

fn relaunch_as_admin() -> bool {
    use std::os::windows::ffi::OsStrExt;

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let file: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        win::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    result as isize > 32
}

// ---------------------------------------------------------------------------
// Single line text field. Keyboard input is handled directly from key events,
// which keeps the widget small and predictable on Windows.
// ---------------------------------------------------------------------------

const FIELD_FONT_SIZE: f32 = 14.0;
const FIELD_FONT_FAMILY: &str = "Microsoft YaHei UI";

struct TextField {
    focus_handle: FocusHandle,
    content: String,
    /// Caret position as a byte index into `content`.
    caret: usize,
    /// Fixed end of a selection while dragging, also a byte index.
    anchor: Option<usize>,
    dragging: bool,
    /// Left edge of the text run, measured during paint so mouse events can be
    /// mapped back to a character index.
    text_origin_x: Rc<Cell<Pixels>>,
    placeholder: SharedString,
    digits_only: bool,
    max_len: usize,
    compact: bool,
}

impl TextField {
    fn new(
        placeholder: impl Into<SharedString>,
        digits_only: bool,
        max_len: usize,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            caret: 0,
            anchor: None,
            dragging: false,
            text_origin_x: Rc::new(Cell::new(px(0.))),
            placeholder: placeholder.into(),
            digits_only,
            max_len,
            compact,
        }
    }

    fn preset(mut self, text: &str) -> Self {
        self.content = text.to_string();
        self.caret = self.content.len();
        self
    }

    fn text(&self) -> &str {
        &self.content
    }

    fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.caret = self.content.len();
        self.anchor = None;
        self.dragging = false;
        cx.notify();
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        let start = anchor.min(self.caret).min(self.content.len());
        let end = anchor.max(self.caret).min(self.content.len());
        if start < end {
            Some((start, end))
        } else {
            None
        }
    }

    fn clamp_boundary(&self, index: usize) -> usize {
        let mut index = index.min(self.content.len());
        while index > 0 && !self.content.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    fn prev_boundary(&self, index: usize) -> usize {
        self.content[..index]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_boundary(&self, index: usize) -> usize {
        self.content[index..]
            .char_indices()
            .nth(1)
            .map(|(i, _)| index + i)
            .unwrap_or(self.content.len())
    }

    fn delete_selection(&mut self) -> bool {
        if let Some((start, end)) = self.selection() {
            self.content.replace_range(start..end, "");
            self.caret = start;
            self.anchor = None;
            true
        } else {
            false
        }
    }

    fn select_all(&mut self) {
        if self.content.is_empty() {
            self.caret = 0;
            self.anchor = None;
        } else {
            self.anchor = Some(0);
            self.caret = self.content.len();
        }
    }

    /// Insert text at the caret, replacing the selection if there is one.
    fn insert_text(&mut self, text: &str) -> bool {
        self.delete_selection();
        let caret = self.clamp_boundary(self.caret);
        let remaining = self.max_len.saturating_sub(self.content.chars().count());
        if remaining == 0 {
            return false;
        }
        let mut taken = String::new();
        for ch in text.chars().take(remaining) {
            taken.push(ch);
        }
        if taken.is_empty() {
            return false;
        }
        self.content.insert_str(caret, &taken);
        self.caret = caret + taken.len();
        self.anchor = None;
        true
    }

    fn move_caret(&mut self, target: usize, extend: bool) {
        let target = self.clamp_boundary(target);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = target;
    }

    /// Map a window x coordinate to the nearest character boundary.
    fn index_from_x(&self, x: Pixels, window: &Window) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let local = x - self.text_origin_x.get();
        let run = TextRun {
            len: self.content.len(),
            font: font(FIELD_FONT_FAMILY),
            color: hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let layout = window.text_system().layout_line(
            &self.content,
            px(FIELD_FONT_SIZE),
            &[run],
            None,
        );
        self.clamp_boundary(layout.closest_index_for_x(local))
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        if event.click_count >= 2 {
            self.select_all();
            self.dragging = false;
        } else {
            let index = self.index_from_x(event.position.x, window);
            self.caret = index;
            self.anchor = Some(index);
            self.dragging = true;
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.finish_drag(cx);
            return;
        }
        let index = self.index_from_x(event.position.x, window);
        if index != self.caret {
            self.caret = index;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.finish_drag(cx);
        }
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        self.dragging = false;
        if self.selection().is_none() {
            self.anchor = None;
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let shift = keystroke.modifiers.shift;
        let control = keystroke.modifiers.control;
        let mut changed = false;

        match keystroke.key.as_str() {
            "backspace" => {
                if !self.delete_selection() && self.caret > 0 {
                    let prev = self.prev_boundary(self.caret);
                    self.content.replace_range(prev..self.caret, "");
                    self.caret = prev;
                }
                changed = true;
                cx.stop_propagation();
            }
            "delete" => {
                if !self.delete_selection() && self.caret < self.content.len() {
                    let next = self.next_boundary(self.caret);
                    self.content.replace_range(self.caret..next, "");
                }
                changed = true;
                cx.stop_propagation();
            }
            "left" => {
                let target = match self.selection() {
                    Some((start, _)) if !shift => start,
                    _ => self.prev_boundary(self.clamp_boundary(self.caret)),
                };
                self.move_caret(target, shift);
                changed = true;
                cx.stop_propagation();
            }
            "right" => {
                let target = match self.selection() {
                    Some((_, end)) if !shift => end,
                    _ => self.next_boundary(self.clamp_boundary(self.caret)),
                };
                self.move_caret(target, shift);
                changed = true;
                cx.stop_propagation();
            }
            "home" => {
                self.move_caret(0, shift);
                changed = true;
                cx.stop_propagation();
            }
            "end" => {
                let end = self.content.len();
                self.move_caret(end, shift);
                changed = true;
                cx.stop_propagation();
            }
            "escape" => {
                self.content.clear();
                self.caret = 0;
                self.anchor = None;
                changed = true;
                cx.stop_propagation();
            }
            "a" if control => {
                self.select_all();
                changed = true;
                cx.stop_propagation();
            }
            _ => {
                if let Some(chars) = keystroke.key_char.as_ref() {
                    if control {
                        return;
                    }
                    let acceptable = if self.digits_only {
                        chars.chars().all(|ch| ch.is_ascii_digit())
                    } else {
                        !chars.chars().any(|ch| ch.is_control())
                    };
                    if acceptable && self.insert_text(chars) {
                        changed = true;
                        cx.stop_propagation();
                    }
                }
            }
        }

        if changed {
            cx.notify();
        }
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let empty = self.content.is_empty();
        let height = if self.compact { px(30.) } else { px(34.) };
        let padding_px: f32 = if self.compact { 8. } else { 12. };
        let padding = px(padding_px);
        let radius = if self.compact { px(6.) } else { px(8.) };

        let mut parts: Vec<AnyElement> = Vec::new();
        if empty {
            if focused {
                parts.push(caret_bar().into_any_element());
            }
            parts.push(
                div()
                    .text_sm()
                    .text_color(c(MUTED))
                    .child(self.placeholder.clone())
                    .into_any_element(),
            );
        } else if let Some((start, end)) = self.selection() {
            let start = self.clamp_boundary(start);
            let end = self.clamp_boundary(end);
            if start > 0 {
                parts.push(text_piece(&self.content[..start], c(TEXT)).into_any_element());
            }
            let (bg, fg) = if focused {
                (c(ACCENT), rgb(0xFFFFFF))
            } else {
                (c(ACCENT_SOFT), c(TEXT))
            };
            parts.push(
                div()
                    .text_sm()
                    .whitespace_nowrap()
                    .text_color(fg)
                    .bg(bg)
                    .rounded(px(2.))
                    .child(SharedString::from(self.content[start..end].to_string()))
                    .into_any_element(),
            );
            if end < self.content.len() {
                parts.push(text_piece(&self.content[end..], c(TEXT)).into_any_element());
            }
        } else {
            let caret = self.clamp_boundary(self.caret);
            if caret > 0 {
                parts.push(text_piece(&self.content[..caret], c(TEXT)).into_any_element());
            }
            if focused {
                parts.push(caret_bar().into_any_element());
            }
            if caret < self.content.len() {
                parts.push(text_piece(&self.content[caret..], c(TEXT)).into_any_element());
            }
        }

        // Measure where the text starts so mouse x can be turned into a caret index.
        let origin = self.text_origin_x.clone();
        let bounds_probe = canvas(
            move |bounds, _, _| {
                origin.set(bounds.left() + px(padding_px));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full();

        // Text, selection and caret share one flex container, otherwise the
        // caret gets pushed all the way to the right edge of the box.
        let row = div()
            .flex()
            .items_center()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .children(parts);

        div()
            .relative()
            .flex()
            .items_center()
            .h(height)
            .w_full()
            .px(padding)
            .rounded(radius)
            .bg(c(PANEL))
            .border_1()
            .border_color(if focused { c(ACCENT) } else { c(BORDER) })
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus_handle)
            .child(bounds_probe)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(row)
    }
}

fn text_piece(text: &str, color: Rgba) -> impl IntoElement {
    div()
        .text_sm()
        .whitespace_nowrap()
        .text_color(color)
        .child(SharedString::from(text.to_string()))
}

fn caret_bar() -> impl IntoElement {
    div()
        .flex_shrink_0()
        .mx(px(0.5))
        .w(px(1.5))
        .h(px(15.))
        .rounded_full()
        .bg(c(ACCENT))
}

// ---------------------------------------------------------------------------
// Process snapshot / kill helpers
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ProcRow {
    name: String,
    count: usize,
    mem: u64,
}

fn skip_process(name: &str) -> bool {
    matches!(
        name,
        "system idle process"
            | "system"
            | "registry"
            | "memory compression"
            | "secure system"
            | "msmpeng.exe"
    )
}

fn snapshot_processes() -> Vec<ProcRow> {
    let Ok(mut sys) = System::new_all() else {
        return Vec::new();
    };
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let own_pid = std::process::id();
    let mut grouped: HashMap<String, (usize, u64)> = HashMap::new();

    for (pid, process) in sys.processes() {
        if pid.as_u32() == own_pid {
            continue;
        }
        let name = process.name().to_string_lossy().to_lowercase();
        if name.trim().is_empty() || skip_process(&name) {
            continue;
        }
        let entry = grouped.entry(name).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += process.memory();
    }

    let mut rows: Vec<ProcRow> = grouped
        .into_iter()
        .map(|(name, (count, mem))| ProcRow { name, count, mem })
        .collect();
    rows.sort_by(|a, b| b.mem.cmp(&a.mem));
    rows
}

fn kill_by_name(name: &str) -> String {
    let Ok(mut sys) = System::new_all() else {
        return "读不到进程列表，没能结束".to_string();
    };
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, process) in sys.processes() {
        if let Some(parent) = process.parent() {
            children.entry(parent.as_u32()).or_default().push(pid.as_u32());
        }
    }

    let roots: Vec<u32> = sys
        .processes()
        .iter()
        .filter(|(_, process)| process.name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|(pid, _)| pid.as_u32())
        .collect();

    if roots.is_empty() {
        return format!("{name} 已经不在运行了");
    }

    // Include child processes, and kill them before their parents.
    let mut targets = roots.clone();
    let mut stack = roots;
    while let Some(pid) = stack.pop() {
        if let Some(kids) = children.get(&pid) {
            for &kid in kids {
                if !targets.contains(&kid) {
                    targets.push(kid);
                    stack.push(kid);
                }
            }
        }
    }
    targets.reverse();

    let (mut done, mut denied, mut blocked) = (0u32, 0u32, 0u32);
    for pid in targets {
        match terminate_pid(pid) {
            Ok(()) => done += 1,
            Err(5) => denied += 1, // ERROR_ACCESS_DENIED
            Err(_) => blocked += 1,
        }
    }

    if done > 0 && denied == 0 && blocked == 0 {
        return format!("已结束 {name}（{done} 个进程）");
    }
    if denied > 0 {
        let prefix = if done > 0 {
            format!("已结束 {done} 个，还有 {denied} 个")
        } else {
            format!("{name} 的 {denied} 个进程")
        };
        return format!("{prefix}拒绝访问：权限不够。点右上角“管理员模式”重启后再试");
    }
    format!("结束 {name} 失败：{blocked} 个进程受保护，系统不让结束")
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Countdown,
    AtTime,
}

#[derive(Clone)]
struct Rule {
    id: u64,
    target: String,
    /// Deadline as Unix seconds, so pending rules survive app restarts.
    deadline_unix: i64,
    label: String,
}

fn rules_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("APPDATA") {
        return PathBuf::from(dir).join("app-timer").join("tasks.txt");
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
        .join("app-timer-tasks.txt")
}

fn save_rules(rules: &[Rule]) -> Result<(), String> {
    let path = rules_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let mut text = String::new();
    for rule in rules {
        text.push_str(&format!(
            "{}\t{}\t{}\n",
            rule.deadline_unix, rule.target, rule.label
        ));
    }
    std::fs::write(&path, text).map_err(|err| err.to_string())
}

fn load_rules() -> Vec<Rule> {
    let Ok(text) = std::fs::read_to_string(rules_path()) else {
        return Vec::new();
    };
    let mut rules = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(deadline), Some(target), Some(label)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(deadline_unix) = deadline.trim().parse::<i64>() else {
            continue;
        };
        let target = target.trim();
        if target.is_empty() {
            continue;
        }
        let id = rules.len() as u64 + 1;
        rules.push(Rule {
            id,
            target: target.to_string(),
            deadline_unix,
            label: label.to_string(),
        });
    }
    rules
}

struct TimerApp {
    filter: Entity<TextField>,
    minutes: Entity<TextField>,
    hour: Entity<TextField>,
    minute: Entity<TextField>,
    procs: Vec<ProcRow>,
    selected: Option<String>,
    mode: Mode,
    rules: Vec<Rule>,
    logs: Vec<String>,
    next_id: u64,
    admin: bool,
    close_hooked: bool,
    hwnd_synced: bool,
    last_tip: Option<usize>,
    _ticker: Task<()>,
    _tray_task: Task<()>,
}

impl TimerApp {
    fn new(cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextField::new("搜索进程名，比如 chrome.exe", false, 48, false, cx));
        let minutes = cx.new(|cx| TextField::new("分钟数", true, 4, false, cx).preset("10"));
        let hour = cx.new(|cx| TextField::new("18", true, 2, true, cx).preset("18"));
        let minute = cx.new(|cx| TextField::new("00", true, 2, true, cx).preset("00"));

        cx.observe(&filter, |_, _, cx| cx.notify()).detach();
        cx.observe(&hour, |_, _, cx| cx.notify()).detach();
        cx.observe(&minute, |_, _, cx| cx.notify()).detach();

        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    this.check_deadlines(cx);
                    let count = this.rules.len();
                    if this.last_tip != Some(count) {
                        this.last_tip = Some(count);
                        win::tray_set_tip(&tray_tip(count));
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });

        let (tray_tx, tray_rx) = flume::unbounded::<win::TrayEvent>();
        win::start_tray(tray_tx);
        let tray_task = cx.spawn(async move |this, cx| {
            while let Ok(event) = tray_rx.recv_async().await {
                match event {
                    win::TrayEvent::Exit => {
                        let _ = this.update(cx, |this, cx| {
                            this.push_log("已从托盘退出".to_string());
                            cx.quit();
                        });
                        break;
                    }
                }
            }
        });

        let restored = load_rules();
        let next_id = restored.iter().map(|rule| rule.id).max().unwrap_or(0) + 1;
        let mut logs = vec!["就绪：选中左边一个进程，设定时间后点开始".to_string()];
        if !restored.is_empty() {
            let stamp = Local::now().format("%H:%M:%S");
            logs.insert(0, format!("{stamp}  已恢复 {} 个未完成任务", restored.len()));
        }

        Self {
            filter,
            minutes,
            hour,
            minute,
            procs: snapshot_processes(),
            selected: None,
            mode: Mode::Countdown,
            rules: restored,
            logs,
            next_id,
            admin: is_admin(),
            close_hooked: false,
            hwnd_synced: false,
            last_tip: None,
            _ticker: ticker,
            _tray_task: tray_task,
        }
    }

    fn read_number(&self, field: &Entity<TextField>, cx: &App) -> u32 {
        field
            .read(cx)
            .text()
            .trim()
            .parse::<u32>()
            .unwrap_or(0)
    }

    fn bump(&mut self, field: &Entity<TextField>, delta: i64, modulo: u32, cx: &mut App) {
        let current = self.read_number(field, cx) as i64;
        let next = ((current + delta).rem_euclid(modulo as i64)) as u32;
        field.update(cx, |field, cx| field.set_text(format!("{next:02}"), cx));
    }

    fn push_log(&mut self, message: String) {
        let stamp = Local::now().format("%H:%M:%S");
        self.logs.insert(0, format!("{stamp}  {message}"));
        self.logs.truncate(60);
    }

    fn persist_rules(&mut self) {
        if let Err(err) = save_rules(&self.rules) {
            self.push_log(format!("保存任务失败：{err}"));
        }
    }

    fn check_deadlines(&mut self, cx: &mut Context<Self>) {
        let now = Local::now().timestamp();
        let due: Vec<Rule> = self
            .rules
            .iter()
            .filter(|rule| rule.deadline_unix <= now)
            .cloned()
            .collect();
        if due.is_empty() {
            return;
        }
        self.rules.retain(|rule| rule.deadline_unix > now);
        self.persist_rules();

        for rule in due {
            self.push_log(format!("时间到，开始结束 {}", rule.target));
            let target = rule.target.clone();
            cx.spawn(async move |this, cx| {
                let message = cx
                    .background_executor()
                    .spawn(async move { kill_by_name(&target) })
                    .await;
                this.update(cx, |this, cx| {
                    this.push_log(message);
                    this.reload_procs();
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    fn start_rule(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.selected.clone() else {
            self.push_log("还没选程序".to_string());
            cx.notify();
            return;
        };

        let (deadline_unix, label) = match self.mode {
            Mode::Countdown => {
                let text = self.minutes.read(cx).text().trim().to_string();
                let minutes: u64 = text.parse().unwrap_or(0);
                if minutes == 0 {
                    self.push_log("分钟数要大于 0".to_string());
                    cx.notify();
                    return;
                }
                (
                    Local::now().timestamp() + (minutes * 60) as i64,
                    format!("{minutes} 分钟后"),
                )
            }
            Mode::AtTime => {
                let hour = self.read_number(&self.hour, cx).min(23);
                let minute = self.read_number(&self.minute, cx).min(59);
                self.hour
                    .update(cx, |field, cx| field.set_text(format!("{hour:02}"), cx));
                self.minute
                    .update(cx, |field, cx| field.set_text(format!("{minute:02}"), cx));

                let now = Local::now();
                let now_secs = (now.hour() * 3600 + now.minute() * 60 + now.second()) as i64;
                let target_secs = (hour * 3600 + minute * 60) as i64;
                let mut delta = target_secs - now_secs;
                if delta <= 0 {
                    delta += 86_400;
                }
                (
                    now.timestamp() + delta,
                    format!("{hour:02}:{minute:02} 结束"),
                )
            }
        };

        let id = self.next_id;
        self.next_id += 1;
        self.push_log(format!("已排期：{label} → {target}"));
        self.rules.push(Rule {
            id,
            target,
            deadline_unix,
            label,
        });
        self.persist_rules();
        cx.notify();
    }

    fn kill_now(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.selected.clone() else {
            self.push_log("还没选程序".to_string());
            cx.notify();
            return;
        };
        self.push_log(format!("手动结束 {target}"));
        cx.spawn(async move |this, cx| {
            let message = cx
                .background_executor()
                .spawn(async move { kill_by_name(&target) })
                .await;
            this.update(cx, |this, cx| {
                this.push_log(message);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload_procs();
        self.push_log(format!("进程列表已刷新，共 {} 个", self.procs.len()));
        cx.notify();
    }

    fn reload_procs(&mut self) {
        self.procs = snapshot_processes();
        if let Some(selected) = self.selected.clone() {
            if !self.procs.iter().any(|row| row.name == selected) {
                self.selected = None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

fn tray_tip(count: usize) -> String {
    if count == 0 {
        APP_NAME.to_string()
    } else {
        format!("{APP_NAME} · {count} 个任务在计时")
    }
}

impl Render for TimerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.hwnd_synced {
            if let Ok(handle) = window.window_handle() {
                if let RawWindowHandle::Win32(raw) = handle.as_raw() {
                    win::set_main_hwnd(raw.hwnd.get());
                    self.hwnd_synced = true;
                }
            }
        }
        if !self.close_hooked {
            self.close_hooked = true;
            let weak = cx.entity().downgrade();
            window.on_window_should_close(cx, move |_window, cx| {
                win::hide_main_window();
                win::notify_minimized_once();
                let _ = weak.update(cx, |this, cx| {
                    this.push_log("窗口已收起到托盘，右键托盘图标可以退出".to_string());
                    cx.notify();
                });
                false
            });
        }

        let query = self.filter.read(cx).text().trim().to_lowercase();
        let visible: Vec<ProcRow> = self
            .procs
            .iter()
            .filter(|row| query.is_empty() || row.name.contains(&query))
            .cloned()
            .collect();

        let selected = self.selected.clone();
        let now_unix = Local::now().timestamp();

        let rows: Vec<_> = visible.into_iter().map(|row| {
            let is_selected = selected.as_deref() == Some(row.name.as_str());
            let name_for_click = row.name.clone();
            let mem_text = if row.mem == 0 {
                "—".to_string()
            } else {
                format!("{:.0} MB", row.mem as f64 / 1_048_576.0)
            };
            let count_text = if row.count > 1 {
                format!("×{}", row.count)
            } else {
                String::new()
            };

            div()
                .id(SharedString::from(format!("proc-{}", row.name)))
                .flex()
                .items_center()
                .justify_between()
                .h(px(34.))
                .px_3()
                .rounded(px(6.))
                .cursor_pointer()
                .bg(if is_selected { c(ACCENT_SOFT) } else { c(PANEL_SOFT) })
                .border_1()
                .border_color(if is_selected { c(ACCENT) } else { c(PANEL_SOFT) })
                .hover(|style| style.border_color(c(BORDER)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = Some(name_for_click.clone());
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_hidden()
                        .child(
                            div()
                                .text_sm()
                                .text_color(c(TEXT))
                                .child(SharedString::from(row.name.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(MUTED))
                                .child(SharedString::from(count_text)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(MUTED))
                        .child(SharedString::from(mem_text)),
                )
        })
        .collect::<Vec<_>>();

        let rules = self.rules.clone();
        let rule_rows = rules.into_iter().map(|rule| {
            let remaining = (rule.deadline_unix - now_unix).max(0) as u64;
            let countdown = if remaining >= 3600 {
                format!(
                    "{}:{:02}:{:02}",
                    remaining / 3600,
                    (remaining % 3600) / 60,
                    remaining % 60
                )
            } else {
                format!("{:02}:{:02}", remaining / 60, remaining % 60)
            };
            let id = rule.id;
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .rounded(px(8.))
                .bg(c(PANEL_SOFT))
                .border_1()
                .border_color(c(BORDER))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .text_color(c(TEXT))
                                .child(SharedString::from(rule.target.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(MUTED))
                                .child(SharedString::from(rule.label.clone())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(ACCENT))
                                .child(SharedString::from(countdown)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("cancel-{id}")))
                                .text_xs()
                                .text_color(c(MUTED))
                                .cursor_pointer()
                                .hover(|style| style.text_color(c(DANGER)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.rules.retain(|rule| rule.id != id);
                                    this.persist_rules();
                                    cx.notify();
                                }))
                                .child("取消"),
                        ),
                )
        })
        .collect::<Vec<_>>();

        let log_rows = self.logs.iter().take(8).cloned().map(|line| {
            div()
                .text_xs()
                .text_color(c(MUTED))
                .child(SharedString::from(line))
        });

        let selected_label = self
            .selected
            .clone()
            .unwrap_or_else(|| "未选择程序".to_string());
        let has_selection = self.selected.is_some();
        let mode = self.mode;
        let empty_rules = self.rules.is_empty();
        let admin = self.admin;

        div()
            .flex()
            .size_full()
            .bg(c(BG))
            .text_color(c(TEXT))
            .font_family("Microsoft YaHei UI")
            .child(
                // left: process picker
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .p(px(20.))
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_xl()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(APP_NAME),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(MUTED))
                                            .child("到点自动结束选中的进程，支持倒计时和指定时刻"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(MUTED))
                                            .child(SharedString::from(format!(
                                                "{} 个进程",
                                                self.procs.len()
                                            ))),
                                    )
                                    .child(
                                        div()
                                            .id("refresh-procs")
                                            .px_3()
                                            .py_1()
                                            .rounded(px(8.))
                                            .bg(c(PANEL))
                                            .border_1()
                                            .border_color(c(BORDER))
                                            .text_xs()
                                            .cursor_pointer()
                                            .hover(|style| style.bg(c(PANEL_SOFT)))
                                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                                            .child("刷新"),
                                    )
                                    .child(if admin {
                                        div()
                                            .px_2()
                                            .py_1()
                                            .text_xs()
                                            .text_color(c(ACCENT))
                                            .child("管理员")
                                            .into_any_element()
                                    } else {
                                        div()
                                            .id("elevate")
                                            .px_3()
                                            .py_1()
                                            .rounded(px(8.))
                                            .bg(c(PANEL))
                                            .border_1()
                                            .border_color(c(BORDER))
                                            .text_xs()
                                            .cursor_pointer()
                                            .hover(|style| style.bg(c(ACCENT_SOFT)))
                                            .on_click(cx.listener(|_, _, _, _| {
                                                if relaunch_as_admin() {
                                                    // The elevated process starts suspended and is
                                                    // resumed by the elevation broker. Exiting too
                                                    // early leaves it suspended with no window.
                                                    win::remove_tray_icon();
                                                    std::thread::sleep(Duration::from_millis(1500));
                                                    std::process::exit(0);
                                                }
                                            }))
                                            .child("管理员模式")
                                            .into_any_element()
                                    }),
                            ),
                    )
                    .child(self.filter.clone())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .id("proc-list")
                            .overflow_y_scroll()
                            .gap(px(4.))
                            .pr_1()
                            .children(rows),
                    ),
            )
            .child(
                // right: timer panel
                div()
                    .flex()
                    .flex_col()
                    .w(px(380.))
                    .h_full()
                    .bg(c(PANEL))
                    .border_l_1()
                    .border_color(c(BORDER))
                    .p(px(20.))
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_xs().text_color(c(MUTED)).child("目标程序"))
                            .child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .rounded(px(8.))
                                    .bg(c(PANEL_SOFT))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .text_sm()
                                    .text_color(if has_selection { c(TEXT) } else { c(MUTED) })
                                    .overflow_hidden()
                                    .child(SharedString::from(selected_label)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .p(px(3.))
                            .rounded(px(9.))
                            .bg(c(PANEL_SOFT))
                            .child(mode_button("倒计时", mode == Mode::Countdown, Mode::Countdown, cx))
                            .child(mode_button("指定时刻", mode == Mode::AtTime, Mode::AtTime, cx)),
                    )
                    .child(if mode == Mode::Countdown {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_xs().text_color(c(MUTED)).child("多少分钟后结束"))
                            .child(self.minutes.clone())
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .children([5u64, 10, 15, 30, 60].into_iter().map(|value| {
                                        div()
                                            .id(SharedString::from(format!("preset-{value}")))
                                            .px_2()
                                            .py_1()
                                            .rounded(px(6.))
                                            .bg(c(PANEL_SOFT))
                                            .border_1()
                                            .border_color(c(BORDER))
                                            .text_xs()
                                            .cursor_pointer()
                                            .hover(|style| style.bg(c(ACCENT_SOFT)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let text = value.to_string();
                                                this.minutes.update(cx, |field, cx| {
                                                    field.set_text(text, cx)
                                                });
                                            }))
                                            .child(SharedString::from(format!("{value} 分钟")))
                                    })),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_xs().text_color(c(MUTED)).child("到几点结束"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(stepper(
                                        "hour",
                                        self.hour.clone(),
                                        cx.listener(|this, _, _, cx| {
                                            let field = this.hour.clone();
                                            this.bump(&field, -1, 24, cx);
                                        }),
                                        cx.listener(|this, _, _, cx| {
                                            let field = this.hour.clone();
                                            this.bump(&field, 1, 24, cx);
                                        }),
                                    ))
                                    .child(div().text_lg().text_color(c(MUTED)).child(":"))
                                    .child(stepper(
                                        "minute",
                                        self.minute.clone(),
                                        cx.listener(|this, _, _, cx| {
                                            let field = this.minute.clone();
                                            this.bump(&field, -5, 60, cx);
                                        }),
                                        cx.listener(|this, _, _, cx| {
                                            let field = this.minute.clone();
                                            this.bump(&field, 5, 60, cx);
                                        }),
                                    )),
                            )
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("start-rule")
                                    .flex_1()
                                    .py_2()
                                    .rounded(px(9.))
                                    .bg(if has_selection { c(ACCENT) } else { c(ACCENT_SOFT) })
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .cursor_pointer()
                                    .flex()
                                    .justify_center()
                                    .hover(|style| style.opacity(0.9))
                                    .on_click(cx.listener(|this, _, _, cx| this.start_rule(cx)))
                                    .child("开始计时"),
                            )
                            .child(
                                div()
                                    .id("kill-now")
                                    .px_3()
                                    .py_2()
                                    .rounded(px(9.))
                                    .bg(c(PANEL_SOFT))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .text_sm()
                                    .text_color(c(MUTED))
                                    .cursor_pointer()
                                    .hover(|style| style.text_color(c(DANGER)))
                                    .on_click(cx.listener(|this, _, _, cx| this.kill_now(cx)))
                                    .child("立即结束"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_xs().text_color(c(MUTED)).child("进行中"))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .children(rule_rows)
                                    .when(empty_rules, |this| {
                                        this.child(
                                            div().text_xs().text_color(c(MUTED)).child("暂无任务"),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h(px(0.))
                            .gap_1()
                            .child(div().text_xs().text_color(c(MUTED)).child("日志"))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .overflow_hidden()
                                    .children(log_rows),
                            ),
                    ),
            )
    }
}

fn mode_button(
    label: &'static str,
    active: bool,
    mode: Mode,
    cx: &mut Context<TimerApp>,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("mode-{label}")))
        .flex_1()
        .py_1()
        .rounded(px(7.))
        .text_xs()
        .flex()
        .justify_center()
        .cursor_pointer()
        .bg(if active { c(ACCENT_SOFT) } else { c(PANEL_SOFT) })
        .text_color(if active { c(TEXT) } else { c(MUTED) })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.mode = mode;
            cx.notify();
        }))
        .child(label)
}

fn stepper(
    name: &'static str,
    field: Entity<TextField>,
    down: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    up: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded(px(8.))
        .bg(c(PANEL_SOFT))
        .border_1()
        .border_color(c(BORDER))
        .child(
            div()
                .id(SharedString::from(format!("{name}-down")))
                .w(px(18.))
                .flex()
                .justify_center()
                .text_sm()
                .text_color(c(MUTED))
                .cursor_pointer()
                .hover(|style| style.text_color(c(TEXT)))
                .on_click(down)
                .child("-"),
        )
        .child(div().w(px(40.)).child(field))
        .child(
            div()
                .id(SharedString::from(format!("{name}-up")))
                .w(px(18.))
                .flex()
                .justify_center()
                .text_sm()
                .text_color(c(MUTED))
                .cursor_pointer()
                .hover(|style| style.text_color(c(TEXT)))
                .on_click(up)
                .child("+"),
        )
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1040.), px(680.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(560.))),
                window_background: WindowBackgroundAppearance::Opaque,
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from(APP_NAME)),
                    appears_transparent: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(TimerApp::new),
        )
        .unwrap();
        cx.activate(true);
    });
}
