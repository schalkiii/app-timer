#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    collections::HashMap,
    process::Command,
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
// Single line text field. Keyboard input is handled directly from key events,
// which keeps the widget small and predictable on Windows.
// ---------------------------------------------------------------------------

struct TextField {
    focus_handle: FocusHandle,
    content: String,
    placeholder: SharedString,
    digits_only: bool,
}

impl TextField {
    fn new(placeholder: impl Into<SharedString>, digits_only: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: String::new(),
            placeholder: placeholder.into(),
            digits_only,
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
            if acceptable && self.content.chars().count() < 48 {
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

        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(34.))
            .w_full()
            .px_3()
            .rounded(px(8.))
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
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_sm()
                    .text_color(if empty { c(MUTED) } else { c(TEXT) })
                    .child(if empty {
                        self.placeholder.clone()
                    } else {
                        SharedString::from(self.content.clone())
                    }),
            )
            .child(
                div()
                    .w(px(1.5))
                    .h(px(15.))
                    .rounded_full()
                    .bg(if focused { c(ACCENT) } else { c(PANEL) }),
            )
    }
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
    match Command::new("taskkill")
        .args(["/IM", name, "/T", "/F"])
        .output()
    {
        Ok(output) if output.status.success() => format!("已结束 {name}"),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr
                .lines()
                .next()
                .map(|line| line.trim().to_string())
                .filter(|line| !line.is_empty())
                .unwrap_or_else(|| format!("退出码 {:?}", output.status.code()));
            format!("结束 {name} 失败：{detail}")
        }
        Err(err) => format!("调用 taskkill 失败：{err}"),
    }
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
    procs: Vec<ProcRow>,
    selected: Option<String>,
    mode: Mode,
    at_hour: u32,
    at_minute: u32,
    rules: Vec<Rule>,
    logs: Vec<String>,
    next_id: u64,
    _ticker: Task<()>,
}

impl TimerApp {
    fn new(cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextField::new("搜索进程名，比如 chrome.exe", false, cx));
        let minutes = cx.new(|cx| {
            let mut field = TextField::new("分钟数", true, cx);
            field.content = "10".to_string();
            field
        });

        cx.observe(&filter, |_, _, cx| cx.notify()).detach();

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
            procs: snapshot_processes(),
            selected: None,
            mode: Mode::Countdown,
            at_hour: 18,
            at_minute: 0,
            rules: Vec::new(),
            logs: vec!["就绪：选中左边一个进程，设定时间后点开始".to_string()],
            next_id: 1,
            _ticker: ticker,
        }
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
                let now = Local::now();
                let now_secs = (now.hour() * 3600 + now.minute() * 60 + now.second()) as i64;
                let target_secs = (self.at_hour * 3600 + self.at_minute * 60) as i64;
                let mut delta = target_secs - now_secs;
                if delta <= 0 {
                    delta += 86_400;
                }
                (
                    Instant::now() + Duration::from_secs(delta as u64),
                    format!("{:02}:{:02} 结束", self.at_hour, self.at_minute),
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
            let mem_text = format!("{:.0} MB", row.mem as f64 / 1_048_576.0);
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
                                    ),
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
                                        self.at_hour,
                                        cx.listener(|this, _, _, cx| {
                                            this.at_hour = (this.at_hour + 23) % 24;
                                            cx.notify();
                                        }),
                                        cx.listener(|this, _, _, cx| {
                                            this.at_hour = (this.at_hour + 1) % 24;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(div().text_lg().text_color(c(MUTED)).child(":"))
                                    .child(stepper(
                                        "minute",
                                        self.at_minute,
                                        cx.listener(|this, _, _, cx| {
                                            this.at_minute = (this.at_minute + 55) % 60;
                                            cx.notify();
                                        }),
                                        cx.listener(|this, _, _, cx| {
                                            this.at_minute = (this.at_minute + 5) % 60;
                                            cx.notify();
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
    value: u32,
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
        .child(
            div()
                .w(px(30.))
                .flex()
                .justify_center()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT))
                .child(SharedString::from(format!("{value:02}"))),
        )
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
