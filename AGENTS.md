# app-timer（到点结束）

Windows 小工具：到点自动结束指定进程。Rust + GPUI，单窗口深色界面，关窗缩到托盘继续计时，一个 exe 直接跑。

## 怎么跑

- 开发运行：`cargo run`
- 发布构建：`cargo build --release`，产物在 `target\release\app-timer.exe`
- 本机直连 crates.io 很慢，编译时带镜像参数：

```
cargo --config "source.crates-io.replace-with='rsproxy-sparse'" --config "source.rsproxy-sparse.registry='sparse+https://rsproxy.cn/index/'" build --release
```

## 技术栈

- Rust 2024 edition
- gpui 0.2.2（Zed 的界面框架，GPU 绘制，自己画控件）
- sysinfo 0.40（枚举进程和内存）
- chrono 0.4（本地时间，算“指定时刻”还差多久）
- flume 0.11（托盘线程到界面主线程的事件通道）
- raw-window-handle 0.6（从 GPUI 窗口取 HWND 交给托盘用）
- 构建依赖 embed-resource 3（把 `app.rc` 的图标编进 exe 资源）

## 目录与约定

- `src/main.rs` 是全部代码：`TextField` 输入框、进程快照、计时规则、界面渲染、`mod win`（结束进程 / 管理员提权 / 托盘）
- 结束进程走 Win32 `OpenProcess` + `TerminateProcess`（`mod win` 里手写 extern，没加 windows crate），按 `sysinfo` 的父子关系连子进程一起结束，先子后父；不要改回 `taskkill`，中文 Windows 下它的 stderr 是 GBK，会乱码
- 权限不足（`GetLastError` 返回 5）时日志直说“权限不够”，界面右上角有“管理员模式”按钮，`ShellExecuteW(runas)` 提权重启（退出前先删托盘图标）；启动时用 `IsUserAnAdmin` 判断是不是管理员
- 输入框是自绘单行输入：光标 `caret` 和选区锚点 `anchor` 都是字符串字节下标，移动时用 `clamp_boundary` 贴齐字符边界；鼠标 x 换算字符位置靠 `window.text_system().layout_line` + `closest_index_for_x`，文字起点 x 由渲染时放的透明 `canvas` 量出来存进 `text_origin_x`。文字、选中段、光标必须在同一行 flex 容器里分段渲染，别把光标挪回框外
- 托盘：`win::start_tray` 起独立线程，建隐藏窗口 `AppTimerTrayWindow` 跑 `GetMessageW` 循环；左键 `WM_LBUTTONUP` 显示主窗口，右键 `TrackPopupMenu` 弹“显示主窗口 / 退出”。关窗用 `window.on_window_should_close` 拦截后 `ShowWindow(SW_HIDE)`，所以关窗不退出进程；主窗口 HWND 在 `TimerApp::render` 第一帧通过 `window_handle()` 存进 `MAIN_HWND`；托盘菜单“退出”删图标、发 `TrayEvent::Exit` 给界面线程再 `cx.quit()`
- 图标：`app.rc` 里 `1 ICON "assets/icon.ico"`，`build.rs` 用 `embed-resource` 编译，`assets/make-icon.ps1` 负责重新生成 ico/png；GPUI 的 Windows 窗口图标和托盘图标都按资源 ID 1 加载
- 任务持久化：`Rule` 存的是 `deadline_unix`（Unix 秒），不存 `Instant`；`rules_path()` 指向 `%APPDATA%\app-timer\tasks.txt`（`APPDATA` 缺失时退回 exe 目录），每行 `结束时间戳<TAB>进程名<TAB>标签`，无 serde 依赖；`load_rules()` 启动时读入并跳过坏行，`save_rules()` 在新增、取消、到点移除后整份重写；退出程序不清任务，过期任务由 500ms 心跳在启动后立即补执行
- 界面文案用中文，代码注释用英文
- 颜色集中在文件顶部常量（BG / PANEL / ACCENT 等），换主题只改那一块
- 编译产物不进版本库：`target/`、`dist/` 已忽略

## 当前状态

- v0.3.0：进行中的任务持久化到 `%APPDATA%\app-timer\tasks.txt`，退出/重启后自动恢复并继续倒计时（实测 1 分钟任务在结束程序后重开，日志显示“已恢复 1 个未完成任务”，到点准时结束目标并清空文件）；取消任务同步更新文件；退出期间过期的任务启动后立即补执行；倒计时和指定时刻都按墙上时间保存
- v0.2.0：输入框支持鼠标点选、拖动选中、双击全选、方向键 / Home / End / Delete / Ctrl+A，选中后直接输入替换；新增图标（`assets/icon.ico` 编进 exe 资源 ID 1），窗口和任务栏都显示；窗口标题和界面头部改名为“到点结束”；新增托盘：关窗缩托盘、左键图标恢复窗口、右键菜单“显示主窗口 / 退出”，隐藏后计时照常执行（实测 1 分钟倒计时在托盘状态下准点结束目标进程）
- v0.1.3：修掉“管理员模式”点了没反应——提权后的进程由系统挂起创建，父进程退太快会留下无窗口的僵尸进程；现在提权成功后等 1.5 秒再退出
- v0.1.2：修掉三个实测问题——到点结束失败（改 Win32 结束 + 管理员模式）、指定时刻不能键盘输入（时/分改成数字输入框，保留加减号）、光标停在框最右边（文字和光标放进同一个 flex 容器）
- v0.1.1：进程列表（按内存排序、搜索、同名合并计数）、倒计时、指定时刻、多个任务并行、日志、立即结束
- 已知限制：按进程名结束，同名多实例会一起结束；输入框不支持复制粘贴、撤销和输入法联想；内核级反作弊进程管理员也结束不掉
- 发版流程：提交后打 `v*` 标签并推送，GitHub Actions 自动构建 exe 并发布到 Releases
- 界面截图 `screenshot.png` 是窗口客户区的原尺寸图（1300×850 物理像素，系统 125% 缩放），重拍要先 `SetProcessDPIAware()` 否则会被缩放裁边；窗口带系统标题栏时用 `GetWindowRect` 截整窗能看到标题和图标