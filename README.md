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
   - **指定时刻**：用加减号调时和分。如果填的时间今天已经过了，会自动算到明天这个点。
4. 点“开始计时”。任务会出现在“进行中”里，带实时倒计时，点“取消”可以撤掉。
5. 到点后程序调用系统命令结束目标进程，结果写进下面的日志。多个任务可以同时挂着。

“立即结束”是不等时间、马上结束当前选中的程序。

## 实现要点

- 进程列表来自 `sysinfo`，按进程名小写合并，跳过 System、Registry 这类系统进程，也跳过自己。
- 结束进程用的是 `taskkill /IM 进程名 /T /F`，在后台线程执行，不卡界面；带 `/T` 会连子进程一起结束。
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
- 搜索框是自己实现的简版输入，只处理退格和普通字符，没有选中、复制粘贴和输入法联想。
- 结束系统级或受保护进程会失败，失败原因会原样写进日志（一般是“拒绝访问”）。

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
    └── main.rs      # 全部代码，约 950 行
```

## 许可证

MIT
