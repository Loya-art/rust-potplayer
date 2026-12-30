# RustPotPlayer

Rust 写的轻量播放器：egui 深色界面 + mpv 播放引擎，**单窗口**，
用法对齐 PotPlayer。做它的原因：PotPlayer 反应慢。界面和逻辑是 Rust 原生程序，
解码交给 mpv（格式覆盖和硬解都强），不从零写解码器。

功能面按公开资料净室整理，见 `STUDY.md`。原创实现，不含 PotPlayer 的代码、logo 或资产。

## 怎么用（免安装包）

双击 `RustPotPlayer.exe`，把视频拖进窗口就能播。mpv.exe 要和它在同一文件夹。
也可以把视频文件拖到 exe 图标上打开（命令行传文件），或右键视频「打开方式」选它。

- 单击画面 播放/暂停，双击 全屏，右键 菜单，滚轮 音量
- 右侧播放列表 F6 开关，双击列表项播放；底部控制条：进度/音量/倍速/截图/全屏
- 全屏时鼠标静止约 2.5 秒，控制条和播放列表自动隐藏、画面占满；动一下鼠标或移到画面底部就回来。暂停、拖进度、菜单打开时不隐藏；非全屏常显（v2.1）
- 快捷键对齐 PotPlayer：空格、←/→ ±5s（Ctrl 30s、Shift 1min）、↑/↓ 音量、
  Enter 全屏、F3 打开、F6 列表、F4 停止、PageUp/Down 上/下个、D/F 逐帧、
  X/C/Z 变速、[ ] \ A-B 循环、, . / 字幕同步、Alt+O 加载字幕、Alt+H 字幕开关、
  Ctrl+U 打开网址、G 跳时间、Ctrl+E 截图、Tab 信息、M 静音、Esc 退出全屏
- 字幕文件拖进来直接加载；同目录字幕自动加载；播一半关掉下次恢复进度
- 截图存 `图片\RustPotPlayer`

## 响应速度实测（VM，2026-12-30）

mpv v0.39 静态构建 + 1280x720 h264 测试视频，`tests/perf_test.py` 跑 5 次取中位数：

| 操作 | 中位数 |
|---|---|
| mpv 启动 → IPC 就绪 | 25 ms |
| 打开文件 → file-loaded | 34 ms |
| seek 到 15s → 完成 | 0.3 ms |
| 倍速/暂停切换 → 确认 | ≤0.5 ms |
| 属性查询往返 | 0.2 ms |

GUI 冒烟（Xvfb 里真开窗口、命令行传视频）：mpv 嵌入启动、file-loaded 约 200–300ms
（debug 构建 + 软件渲染环境；Windows release + 硬解只会更快，但未实机验证）。
截图见 `testdata/gui-smoke.png`，脚本 `tests/gui_smoke.sh`。

## 架构（单窗口怎么做的）

- 主窗口 egui 绘制底部控制条和右侧播放列表；中央视频区是一个原生子窗口
  （Windows HWND / X11 Window），mpv 用 `--wid` 把画面嵌进去，随窗口缩放/列表开关自动调整。
- 视频区鼠标键盘事件由 mpv 收到：播放类动作（空格、方向键、单击暂停、滚轮音量等）
  在 mpv Lua 脚本里即时执行；界面类动作（右键菜单、双击全屏、F6 列表、打开文件等）
  经 `user-data/rust-potplayer` 属性桥回主程序。注意：`--input-default-bindings=no`
  会连脚本绑定一起禁用，必须用 `mp.add_forced_key_binding`（已踩坑验证）。
- 右键菜单是独立置顶小窗口，避免被视频子窗口盖住（子窗口永远在 egui 绘制层之上，
  所以 egui 弹窗/下拉不能压在视频区上，这是 --wid 方案的固有限制）。
- mpv 子进程 + JSON IPC（Unix socket / Windows 命名管道），200ms 轮询状态，
  进度每 5 秒落盘到 `%APPDATA%\rust-potplayer\state.json`（Linux: ~/.config）。

## 已知缺口（诚实版）

- Windows 未实机验证：--wid 嵌入、命名管道 IPC、Lua 桥都按官方协议写，
  Linux X11 上已实测单窗口出画；Windows 第一次跑如有问题把现象发给小休。
- 还没做：双字幕、滤镜/着色器面板、连续截图、录制、播放列表排序/搜索、
  皮肤、直播/电视卡/蓝光、Whisper 实时字幕。完整清单见 STUDY.md。

## 开发

```
cargo check && cargo test
cargo build --release                                   # Linux
cargo xwin build --release --target x86_64-pc-windows-msvc   # Windows 交叉编译
python3 tests/perf_test.py                              # 响应实测（需 mpv/ffmpeg）
bash tests/gui_smoke.sh                                 # Xvfb GUI 冒烟+截图
```

Linux 运行需要 mpv 在 PATH（或同目录）和 libxkbcommon-x11。
