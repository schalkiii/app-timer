#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use chrono::{Local, Timelike};
use gpui::{
    div, prelude::*, px, rgb, size, App, Application, Bounds, Context, CursorStyle, Entity,
    FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, Render, Rgba, SharedString, Task,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use sysinfo::{ProcessesToUpdate, System};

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
// Minimal Win32 bindings: terminate a process by pid, and relaunch elevated.
// Keeping the calls local avoids decoding console output, which on a Chinese
// Windows is GBK and used to come back as mojibake.
// ---------------------------------------------------------------------------

mod win {
    use std::ffi::c_void;

    pub const PROCESS_TERMINATE: u32 = 0x0001;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        pub fn TerminateProcess(handle: *mut c_void, exit_code: u32) -> i32;
        pub fn CloseHandle(handle: *mut c_void) -> i32;
        pub fn GetLastError() -> u32;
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

struct TextField {
    focus_handle: FocusHandle,
    content: String,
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
            placeholder: placeholder.into(),
            digits_only,
            max_len,
            compact,
        }
    }

    fn text(&self) -> &str {
        &self.content
    }

    fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content = text.into();
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "backspace" => {
                self.content.pop();
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.content.clear();
                cx.notify();
                cx.stop_propagation();
                return;
            }
            _ => {}
        }

        if let Some(chars) = keystroke.key_char.as_ref() {
            let acceptable = if self.digits_only {
                chars.chars().all(|ch| ch.is_ascii_digit())
            } else {
                !chars.chars().any(|ch| ch.is_control())
            };
            if acceptable && self.content.chars().count() < self.max_len {
                self.content.push_str(chars);
                cx.notify();
                cx.stop_propagation();
            }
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
        let padding = if self.compact { px(8.) } else { px(12.) };
        let radius = if self.compact { px(6.) } else { px(8.) };

        let text = div()
            .min_w(px(0.))
            .overflow_hidden()
            .text_sm()
            .text_color(if empty { c(MUTED) } else { c(TEXT) })
            .child(if empty {
                self.placeholder.clone()
            } else {
                SharedString::from(self.content.clone())
            });

        let row = div()
            .flex()
            .items_center()
            .gap(px(1.))
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden();

        // Text and caret share one flex container, otherwise the caret gets
        // pushed all the way to the right edge of the box.
        let row = if focused && empty {
            row.child(caret_bar()).child(text)
        } else if focused {
            row.child(text).child(caret_bar())
        } else {
            row.child(text)
        };

        div()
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::on_key_down))
            .child(row)
    }
}

fn caret_bar() -> impl IntoElement {
    div()
        .flex_shrink_0()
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
    deadline: Instant,
    label: String,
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
    _ticker: Task<()>,
}

impl TimerApp {
    fn new(cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextField::new("搜索进程名，比如 chrome.exe", false, 48, false, cx));
        let minutes = cx.new(|cx| {
            let mut field = TextField::new("分钟数", true, 4, false, cx);
            field.content = "10".to_string();
            field
        });
        let hour = cx.new(|cx| {
            let mut field = TextField::new("18", true, 2, true, cx);
            field.content = "18".to_string();
            field
        });
        let minute = cx.new(|cx| {
            let mut field = TextField::new("00", true, 2, true, cx);
            field.content = "00".to_string();
            field
        });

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
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });

        Self {
            filter,
            minutes,
            hour,
            minute,
            procs: snapshot_processes(),
            selected: None,
            mode: Mode::Countdown,
            rules: Vec::new(),
            logs: vec!["就绪：选中左边一个进程，设定时间后点开始".to_string()],
            next_id: 1,
            admin: is_admin(),
            _ticker: ticker,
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

    fn check_deadlines(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let due: Vec<Rule> = self
            .rules
            .iter()
            .filter(|rule| rule.deadline <= now)
            .cloned()
            .collect();
        if due.is_empty() {
            return;
        }
        self.rules.retain(|rule| rule.deadline > now);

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

        let (deadline, label) = match self.mode {
            Mode::Countdown => {
                let text = self.minutes.read(cx).text().trim().to_string();
                let minutes: u64 = text.parse().unwrap_or(0);
                if minutes == 0 {
                    self.push_log("分钟数要大于 0".to_string());
                    cx.notify();
                    return;
                }
                (
                    Instant::now() + Duration::from_secs(minutes * 60),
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
                    Instant::now() + Duration::from_secs(delta as u64),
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
            deadline,
            label,
        });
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

impl Render for TimerApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.filter.read(cx).text().trim().to_lowercase();
        let visible: Vec<ProcRow> = self
            .procs
            .iter()
            .filter(|row| query.is_empty() || row.name.contains(&query))
            .cloned()
            .collect();

        let selected = self.selected.clone();
        let now = Instant::now();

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
            let remaining = rule.deadline.saturating_duration_since(now).as_secs();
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
                                            .child("定时结束程序"),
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
                    title: Some(SharedString::from("定时结束程序")),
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
