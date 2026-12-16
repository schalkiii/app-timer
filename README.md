# 到点结束

![release](https://github.com/schalkiii/app-timer/actions/workflows/release.yml/badge.svg)

Windows 上的小工具：挑一个正在跑的程序，设个时间，到点自动把它结束掉。用 Rust + GPUI 写的，界面是深色单窗口，没有安装包，一个 exe 直接跑；关掉窗口会缩到右下角托盘继续计时。

![界面](screenshot.png)

## 下载

到 [Releases](https://github.com/schalkiii/app-timer/releases) 下最新的 `app-timer.exe`，双击就能用，不用安装。想自己编就看下面的“自己改和重新编译”。

## 怎么用

1. 打开 `app-timer.exe`（自己编的话在 `target\release\app-timer.exe`）。
2. 左边列表里点一下要结束的程序。列表按内存占用从大到小排，同一个程序开了多个窗口会显示 `×3` 这样的数量，内存是加起来的总和。进程多的时候在上面搜索框里打几个字母就能筛出来。
3. 右边选模式：
   - **倒计时**：填分钟数，或者点 5 / 10 / 15 / 30 / 60 分钟的快捷按钮。
   - **指定时刻**：时和分都可以直接敲数字，也可以点旁边的加减号微调。如果填的时间今天已经过了，会自动算到明天这个点。
4. 输入框的操作：鼠标点一下定位光标，按住拖动可以选中一段（选中的内容会变蓝），双击选中整个框里的内容，这时直接敲新内容就会替换掉选中的部分。方向键、Delete、Home、End、Ctrl+A 也都能用。
5. 点“开始计时”。任务会出现在“进行中”里，带实时倒计时，点“取消”可以撤掉。
6. 到点后程序直接调 Windows 接口结束目标进程，结果写进下面的日志。多个任务可以同时挂着。
7. 关窗口不等于退出：点右上角 × 会把窗口收起到任务栏右下角的托盘，程序还在后台，挂着的计时任务照常执行。单击托盘图标重新打开窗口；右键托盘图标可以选“显示主窗口”或“退出”，只有“退出”才会真正结束程序。
8. 进行中的任务会自动保存到 `%APPDATA%\app-timer\tasks.txt`，退出程序或者重启电脑后再打开，“进行中”里的任务会自动恢复，日志里会写“已恢复 N 个未完成任务”。要是退出期间已经过了设定的时间，下次打开时会马上补执行并记日志；任务到点执行完或手动点“取消”后，才会从文件里删掉。

“立即结束”是不等时间、马上结束当前选中的程序。

如果日志提示“拒绝访问：权限不够”，说明目标程序权限比本工具高（游戏、反作弊、系统服务都这样）。点右上角“管理员模式”，系统弹 UAC 确认后会以管理员身份重开一个窗口，再操作一次即可。

## 实现要点

- 进程列表来自 `sysinfo`，按进程名小写合并，跳过 System、Registry 这类系统进程，也跳过自己。读不到内存的受保护进程显示 `—`。
- 结束进程不走 `taskkill`，直接调 Win32 的 `OpenProcess` + `TerminateProcess`：按 `sysinfo` 的父子关系收集同名进程和它们的子进程，先子后父一起结束。这样不用解析命令行输出，也就不会在中文 Windows 上遇到 GBK 乱码。
- 失败时用 `GetLastError` 区分原因：`5` 是拒绝访问，日志会直说“权限不够”，并提示用右上角的“管理员模式”重启（`ShellExecuteW` 走 `runas`，会弹 UAC）。提权出来的进程由系统挂起创建、再由提权服务恢复，所以旧实例会等 1.5 秒再退出，否则新窗口可能永远不显示。
- 计时是一个 500 毫秒的异步心跳，在后台线程里跑，到点才回主线程刷新界面。
- 进行中的任务用 Unix 秒时间戳保存到 `%APPDATA%\app-timer\tasks.txt`（每行 `结束时间戳<TAB>进程名<TAB>标签`，UTF-8），有任务变动（新增、取消、到点移除）就整份重写；启动时读回来，跳过坏行并重新编号，所以关掉程序或重启电脑都不会丢任务。`APPDATA` 读不到时退回到 exe 同目录的 `app-timer-tasks.txt`。
- 结束成功或失败后会自动重新扫一遍进程列表，被结束的程序会从列表里消失。
- 输入框是自绘的单行输入：保存光标和选区锚点（字符串字节下标，移动时贴齐字符边界），用 `window.text_system().layout_line` 量出文字宽度，再把鼠标的 x 坐标换算成最近的字符位置，拖动即可选中；文字、选中段和光标拆成同一行 flex 容器里的几段分别着色。渲染时还会放一个透明 `canvas` 量出文字起点的 x 坐标，鼠标点击才能换算回字符下标。
- 窗口标题栏、暗色配色、圆角卡片都是 GPUI 自己画的，没有用系统控件。窗口和任务栏图标来自 exe 资源 ID 1：`app.rc` 里写 `1 ICON "assets/icon.ico"`，`build.rs` 用 `embed-resource` 在编译时编进去，GPUI 在 Windows 上默认就按资源 ID 1 加载窗口图标。
- 托盘用 Win32 `Shell_NotifyIconW` 实现：一个独立线程创建隐藏窗口 `AppTimerTrayWindow` 并跑消息循环，左键回调显示主窗口，右键用 `TrackPopupMenu` 弹出“显示主窗口 / 退出”。关闭窗口时用 GPUI 的 `window.on_window_should_close` 拦下默认关闭，改成 `ShowWindow(SW_HIDE)` 隐藏窗口，所以进程和计时都还在；主窗口句柄在第一帧从 `window_handle()` 拿到后存进静态变量给托盘线程用。托盘图标同样取 exe 里的图标 ID 1。
- 图标由 `assets/make-icon.ps1` 用 .NET 的 GDI+ 画出来：蓝底圆角方块 + 白色时钟 + 右下角深色叉号角标，按 16 到 256 像素分别绘制后打包进 `assets/icon.ico`。

## 自己改和重新编译

运行依赖是 `gpui`、`sysinfo`、`chrono`、`flume`（托盘线程给界面线程传事件）和 `raw-window-handle`（从 GPUI 窗口取窗口句柄），构建依赖 `embed-resource`（把图标资源编进 exe）。当前机器直连 crates.io 很慢，编译时用 rsproxy 镜像：

```
cargo --config "source.crates-io.replace-with='rsproxy-sparse'" --config "source.rsproxy-sparse.registry='sparse+https://rsproxy.cn/index/'" build --release
```

产物在 `target\release\app-timer.exe`。调试构建会带一个控制台窗口用来看日志，release 构建已经设成不弹控制台。

发版不用手动编：提交后打一个 `v` 开头的标签推上去，GitHub Actions 会在 Windows 机器上编译，把 exe 和说明传到 Releases。

```
git tag v0.3.0
git push origin v0.3.0
```

## 目前的限制

- 只按进程名结束，不做单实例选择：选了 `chrome.exe` 就是所有 chrome 进程一起结束。
- 输入框是简版实现：支持点选、拖动选中、双击全选、方向键 / Home / End / Delete / Ctrl+A 和输入替换，但不支持复制粘贴、撤销和输入法联想。
- 托盘图标第一次出现时可能收在右下角的“^”折叠区里，把它拖到任务栏上就会一直显示。
- 结束权限比本工具高的进程（游戏、反作弊、系统服务）会失败，日志提示“拒绝访问”，需要点右上角“管理员模式”重启；个别带内核级保护的进程即使管理员也结束不掉。

## 目录

```
app-timer/
├── .github/workflows/release.yml   # 打标签自动构建 Release
├── Cargo.toml
├── Cargo.lock
├── README.md
├── AGENTS.md                        # 给接手的人/AI 看的项目约定
├── LICENSE
├── app.rc                           # exe 资源：图标（资源 ID 1）
├── build.rs                         # 编译 app.rc 并链进 exe
├── screenshot.png
├── assets/
│   ├── icon.ico                     # 多尺寸图标（16–256 像素）
│   ├── icon.png                     # 256 像素预览图
│   └── make-icon.ps1                # 图标生成脚本
└── src/
    └── main.rs      # 全部代码，约 1850 行
```

## 许可证

MIT