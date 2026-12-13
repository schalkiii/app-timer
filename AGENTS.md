# app-timer

Windows 小工具：到点自动结束指定进程。Rust + GPUI，单窗口深色界面，一个 exe 直接跑。

## 怎么跑

- 开发运行：`cargo run`
- 发布构建：`cargo build --release`，产物在 `target\release\app-timer.exe`
- 本机直连 crates.io 很慢，编译时带镜像参数：

```
cargo --config "source.crates-io.replace-with='rsproxy-sparse'" --config "source.rsproxy-sparse.registry='sparse+https://rsproxy.cn/index/'" build --release
```

## 技术栈

- Rust 2024 edition
- gpui 0.2.2（Zed 的界面框架，GPU 绘制，自己画标题栏和控件）
- sysinfo 0.40（枚举进程和内存）
- chrono 0.4（本地时间，算“指定时刻”还差多久）

## 目录与约定

- `src/main.rs` 是全部代码：`TextField` 输入框、进程快照、计时规则、界面渲染
- 结束进程走 Win32 `OpenProcess` + `TerminateProcess`（`mod win` 里手写 extern，没加 windows crate），按 `sysinfo` 的父子关系连子进程一起结束，先子后父；不要改回 `taskkill`，中文 Windows 下它的 stderr 是 GBK，会乱码
- 权限不足（`GetLastError` 返回 5）时日志直说“权限不够”，界面右上角有“管理员模式”按钮，`ShellExecuteW(runas)` 提权重启；启动时用 `IsUserAnAdmin` 判断是不是管理员
- 界面文案用中文，代码注释用英文
- 颜色集中在文件顶部常量（BG / PANEL / ACCENT 等），换主题只改那一块
- 编译产物不进版本库：`target/`、`dist/` 已忽略

## 当前状态

- v0.1.3：修掉“管理员模式”点了没反应——提权后的进程由系统挂起创建，父进程退太快会留下无窗口的僵尸进程；现在提权成功后等 1.5 秒再退出
- v0.1.2：修掉三个实测问题——到点结束失败（改 Win32 结束 + 管理员模式）、指定时刻不能键盘输入（时/分改成数字输入框，保留加减号）、光标停在框最右边（文字和光标放进同一个 flex 容器）
- v0.1.1：进程列表（按内存排序、搜索、同名合并计数）、倒计时、指定时刻、多个任务并行、日志、立即结束
- 已知限制：按进程名结束，同名多实例会一起结束；没有托盘；输入框不支持选中、复制粘贴和输入法联想；内核级反作弊进程管理员也结束不掉
- 发版流程：提交后打 `v*` 标签并推送，GitHub Actions 自动构建 exe 并发布到 Releases
- 界面截图 `screenshot.png` 是窗口客户区的原尺寸图，重拍要先 `SetProcessDPIAware()` 否则会被缩放裁边
