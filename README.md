# 定时结束程序

![release](https://github.com/schalkiii/app-timer/actions/workflows/release.yml/badge.svg)

Windows 上的小工具：挑一个正在跑的程序，设个时间，到点自动把它结束掉。用 Rust + GPUI 写的，界面是深色单窗口，没有安装包，一个 exe 直接跑。

![界面](screenshot.png)

## 下载

到 [Releases](https://github.com/schalkiii/app-timer/releases) 下最新的 `app-timer.exe`，双击就能用，不用安装。想自己编就看下面的“自己改和重新编译”。

## 怎么用

1. 打开 `app-timer.exe`（自己编的话在 `target\release\app-timer.exe`）。
2. 左边列表里点一下要结束的程序。列表按内存占用从大到小排，同一个程序开了多个窗口会显示 `×3` 这样的数量，内存是加起来的总和。进程多的时候在上面搜索框里打几个字母就能筛出来。
3. 右边选模式：
   - **倒计时**：填分钟数，或者点 5 / 10 / 15 / 30 / 60 分钟的快捷按钮。
   - **指定时刻**：时和分都可以直接敲数字，也可以点旁边的加减号微调。如果填的时间今天已经过了，会自动算到明天这个点。
4. 点“开始计时”。任务会出现在“进行中”里，带实时倒计时，点“取消”可以撤掉。
5. 到点后程序直接调 Windows 接口结束目标进程，结果写进下面的日志。多个任务可以同时挂着。

“立即结束”是不等时间、马上结束当前选中的程序。

如果日志提示“拒绝访问：权限不够”，说明目标程序权限比本工具高（游戏、反作弊、系统服务都这样）。点右上角“管理员模式”，系统弹 UAC 确认后会以管理员身份重开一个窗口，再操作一次即可。

## 实现要点

- 进程列表来自 `sysinfo`，按进程名小写合并，跳过 System、Registry 这类系统进程，也跳过自己。读不到内存的受保护进程显示 `—`。
- 结束进程不走 `taskkill`，直接调 Win32 的 `OpenProcess` + `TerminateProcess`：按 `sysinfo` 的父子关系收集同名进程和它们的子进程，先子后父一起结束。这样不用解析命令行输出，也就不会在中文 Windows 上遇到 GBK 乱码。
- 失败时用 `GetLastError` 区分原因：`5` 是拒绝访问，日志会直说“权限不够”，并提示用右上角的“管理员模式”重启（`ShellExecuteW` 走 `runas`，会弹 UAC）。提权出来的进程由系统挂起创建、再由提权服务恢复，所以旧实例会等 1.5 秒再退出，否则新窗口可能永远不显示。
- 计时是一个 500 毫秒的异步心跳，在后台线程里跑，到点才回主线程刷新界面。
- 结束成功或失败后会自动重新扫一遍进程列表，被结束的程序会从列表里消失。
- 窗口标题栏、暗色配色、圆角卡片都是 GPUI 自己画的，没有用系统控件。

## 自己改和重新编译

依赖只有 `gpui`、`sysinfo`、`chrono` 三个。当前机器直连 crates.io 很慢，编译时用 rsproxy 镜像：

```
cargo --config "source.crates-io.replace-with='rsproxy-sparse'" --config "source.rsproxy-sparse.registry='sparse+https://rsproxy.cn/index/'" build --release
```

产物在 `target\release\app-timer.exe`。调试构建会带一个控制台窗口用来看日志，release 构建已经设成不弹控制台。

发版不用手动编：提交后打一个 `v` 开头的标签推上去，GitHub Actions 会在 Windows 机器上编译，把 exe 和说明传到 Releases。

```
git tag v0.1.0
git push origin v0.1.0
```

## 目前的限制

- 只按进程名结束，不做单实例选择：选了 `chrome.exe` 就是所有 chrome 进程一起结束。
- 没有托盘图标，关掉窗口就是退出，挂着的任务不会保留。
- 搜索框是自己实现的简版输入，只处理退格和普通字符，没有选中、复制粘贴和输入法联想。时、分两个框只接受数字，最多两位。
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
├── screenshot.png
└── src/
    └── main.rs      # 全部代码，约 1150 行
```

## 许可证

MIT
