# Rust 版 PotPlayer 净室功能研究

日期：2026-12-29。需求（Zane 原话）：Rust 版、反应快、需要它的所有功能。

## 净室约束与方法

- 只用公开资料：官网域名信息、公开功能页、公开快捷键文档、公开评测/百科。
- 未下载、未运行、未反编译 PotPlayer；未复制其代码/logo/文本资产；未碰用户 PC 文件。
- 本文件是功能面清单（做什么），不是原实现说明。界面文案、图标、皮肤须自创。
- 注意：官网已由 potplayer.daum.net 迁至 potplayer.tv（多家公开来源一致）；旧域名不再解析。最新公开版本信息约 261021 / 1.7.23165（2026-10-21）。功能随版本增减，下表标注新近项。

## 功能清单

### 1. 播放 / 格式（18 项）

1. 本地音视频文件播放，内置解码、无需另装解码包
2. 视频容器：MP4/M4V、MKV、AVI、MOV/QT、WMV/ASF、FLV、WEBM、TS/M2TS/MTS、MPG/MPEG、VOB/IFO、OGV/OGM、3GP、RM/RMVB、MXF、DIVX、F4V 等
3. 音频格式：MP3、FLAC、WAV、AAC/M4A、OGG/OPUS、WMA、APE、AC3/EAC3、DTS、AIFF、AMR、CDA、DSF 等
4. 视频编码：H.264、HEVC/H.265、VP9、AV1、MPEG-1/2/4、VC-1；新近 APV（2026-01 公开报道）
5. 音频编码：AAC、MP3、FLAC、AC3、DTS、Opus 等
6. 硬件加速：DXVA、NVIDIA CUDA、Intel QuickSync；新近默认 D3D11 视频渲染、MPEG4 DXVA
7. 播放/暂停、停止/关闭播放、上一个/下一个
8. 快进快退多档步进（5 秒/30 秒/1 分/5 分）、逐帧前进/后退、关键帧跳转
9. 跳到指定时间/帧、回起点/中点/结尾前 30 秒
10. 倍速播放（加速/减速/恢复正常/上次速度），变速保调（pitch correction，公开评测提及）
11. A-B 段落重复（设 A/B 点、微调 0.1 秒、开关、设置）
12. 跳过功能（skip setup：跳片头片尾类设置）、场景浏览（按时间间隔/标记）
13. 章节跳转、书签跳转
14. 打开文件/文件夹/URL/剪贴板文件或 URL；FTP/WebDAV/HTTP 打开
15. 网络流：HTTP、RTSP、RTMP、MMS、HLS（m3u8）、DASH（mpd）；本地 HLS/DASH 文件（新近）；YouTube 等在线 URL/播放列表（公开评测提及）
16. 损坏/未下载完文件容忍播放（如 incomplete AVI）
17. 无缝播放（gapless）、播放结束动作可切换
18. 拖放打开、文件关联、命令行打开（通用预期，公开资料未逐项核实，列 unknown）

### 2. 播放列表（12 项）

1. 播放列表面板开关、可分离/停靠侧栏
2. 添加文件/整个文件夹、拖放添加与排序
3. 多专辑/多标签（albums/tabs），自动保存、下次自动加载
4. 收藏夹（当前项/当前文件夹加入收藏）
5. 列表/缩略图两种显示，缩略图多尺寸（含 16:9）
6. 显示项可调：序号、扩展名、时长、图标、字体大小
7. 排序、搜索（新近可自定义搜索方式）
8. 循环/随机等播放顺序（通用；公开资料细节少，列 unknown）
9. 播放列表文件格式：M3U/M3U8、PLS、ASX、WVX/WAX/WMX、CUE、MPLS/MPL、DPL、XSPF
10. 导出/保存播放列表
11. 选中文件送回收站、连同相关文件删除
12. 内置文件浏览器侧栏、文件导航

### 3. 字幕（16 项）

1. 外挂字幕自动加载（同目录同名）、手动加载、重载
2. 内封字幕轨选择/循环切换
3. 格式：SRT、SMI、ASS/SSA（含动画/特效标签）、SUB/IDX（VobSub）、SUP/蓝光字幕、SAA；SMI Ruby 注音
4. 双字幕（第二字幕轨循环切换）
5. 显示/隐藏字幕
6. 字幕同步微调：±0.5 秒、±5 秒、±50 秒、恢复默认、按上下句对齐
7. 跳到上一句/当前句/下一句字幕位置；当前字幕段自动重复
8. 样式：字体、字号、粗体、颜色、描边、阴影、对齐
9. 位置移动（上下左右）、默认位置、字距/行距调整
10. 浏览/编辑/同步字幕窗口；手动输入字幕
11. 保存字幕（SMI/另存为/同视频文件名）
12. 在线字幕搜索下载（如 OpenSubtitles 类，公开来源提及）
13. libass 渲染（2026-04 公开报道）
14. Whisper 语音生成字幕：离线生成保存、实时生成（2024 末—2025 公开报道）
15. 字幕显示表面选择（视频上/Overlay/VMR/EVR，属旧渲染路径）
16. 编码/乱码处理（通用预期，细节列 unknown）

### 4. 音轨（8 项）

1. 多音轨选择菜单
2. 音轨循环切换
3. 声道选择/左右声道交换
4. 音频同步微调（快/慢/恢复默认）
5. 多声道输出、环绕格式处理
6. AC3/DTS 直通（passthrough）到外置功放
7. 输出设备/声卡选择、多声卡
8. 音频标签/播放信息显示（Tab 全信息、Shift+Tab 简信息）

### 5. 画面（16 项）

1. 全屏（保持比例/拉伸/保持比例拉伸/另一显示器全屏）
2. 窗口尺寸预设：0.5x/1x/1.5x/2x、桌面百分比、最大化、自定义尺寸、最小尺寸
3. 画面比例模式循环、比例循环、适配视频比例
4. 缩放/平移画面（小键盘缩放、横竖拉伸压缩、移动位置）
5. 亮度/对比度/饱和度/色调各 ±1% 调节、色彩控制开关
6. 水平/垂直翻转、屏幕旋转循环
7. 裁剪/扩展画面（Extend/Crop）
8. 去隔行（deinterlacing）模式循环
9. 内置视频变换滤镜循环：柔化、锐化、电平、去块、3D 降噪、临时降噪等
10. 像素着色器（pixel shader）、预缩放/后缩放着色器
11. 渲染器选择（EVR/VMR/Overlay 旧项；新近 D3D11 默认）
12. 视频流选择/循环（多视频轨）
13. 进度条悬停缩略图预览
14. 3D 视频模式：左右并排、上下、页翻转，配 3D 电视/眼镜
15. 360° 视频拖动视角；180° 视频（新近）
16. 无边框/透明度/OSD 显示、置顶循环、控制面板

### 6. 声音（12 项）

1. 音量增减（方向键/滚轮）、静音
2. 主音量/波形音量分层控制与静音（系统层）
3. 均衡器（EQ）开关与预设
4. 内置音频变换滤镜开关
5. 音量标准化（Normalizer）
6. Crystality、降噪、Freeverb 混响、人声消除、人声增强
7. ReplayGain 响度均衡（新近）
8. 音频加速/减速微调（与倍速联动项）
9. WASAPI 音频渲染（新近默认）
10. 环绕声模拟
11. 录制音频
12. 声音增强/增益（audio boost，公开评测提及）

### 7. 截图 / 录制（10 项）

1. 保存当前源帧截图（Ctrl+E）
2. 复制当前源帧到剪贴板（Ctrl+C）
3. 保存/复制当前屏幕帧（含字幕/OSD 层，Ctrl+Alt+E/C）
4. 截图格式 PNG/JPG/BMP、保存目录设置
5. 连续截图（按间隔抓序列帧，Ctrl+G）
6. 生成缩略图拼图（Create thumbnail image）
7. 录制视频片段（Alt+C / K Capture video）
8. 录制流（Ctrl+A、开始/停止流录制）
9. 屏幕捕获打开（Ctrl+S）、捕获区域显示/画中画（广播相关）
10. GIF 制作（公开中文来源提及，细节列 unknown）

### 8. 快捷键（主要默认键，48 行；全部可重绑）

公开快捷键页称：偏好设置 → 通用 → 键盘 → 添加，可自定义。不同版本/语言包默认键可能有差异，下列以公开文档为准，冲突处标注。

| 键 | 功能 |
|---|---|
| Space | 播放/暂停 |
| Enter / Alt+Enter | 全屏（保持比例） |
| Ctrl+Enter | 全屏（拉伸） |
| Left / Right | 后退/前进 5 秒 |
| Ctrl+Left/Right | 后退/前进 30 秒 |
| Shift+Left/Right | 后退/前进 1 分钟 |
| Ctrl+Alt+Left/Right | 后退/前进 5 分钟 |
| Up / Down | 音量增/减 |
| M | 静音 |
| F3 / F2 | 打开文件 / 打开文件夹 |
| Ctrl+U | 打开 URL |
| Ctrl+V | 打开剪贴板文件/URL |
| F5 | 偏好设置（注：个别中文博客误写 F5 截图，以公开快捷键表为准） |
| F6 | 播放列表 |
| F7 | 控制面板 |
| F12 | 文件导航 |
| F1 / Ctrl+F1 | 关于 / 播放与系统信息 |
| F4 | 关闭播放 |
| Alt+F4 | 退出 |
| Page Up / Page Down | 上一个 / 下一个 |
| D / F | 上一帧 / 下一帧 |
| Shift+Ctrl+Left/Right | 上一/下一关键帧 |
| G | 跳到指定时间/帧 |
| Backspace | 回起点 |
| X / C / Z | 减速 / 加速 / 正常或上次速度 |
| [ / ] / \\ | 设 A 点 / 设 B 点 / A-B 重复开关 |
| P / H | 添加书签 / 章节与书签 |
| Shift+Page Up/Down | 上一/下一书签或章节 |
| Home / End | 上一句/下一句字幕位置 |
| L / Alt+L | 选择字幕 / 循环字幕 |
| Alt+O | 加载字幕 |
| Alt+H | 显示/隐藏字幕 |
| , / . / / | 字幕同步 -0.5s / +0.5s / 恢复 |
| A / Alt+A | 选择音轨 / 循环音轨 |
| V / Alt+V | 选择视频流 / 循环视频流 |
| Shift+E | 均衡器开关 |
| Ctrl+E / Ctrl+C | 保存源帧 / 复制源帧 |
| Ctrl+Alt+E | 保存屏幕帧 |
| K / Alt+C | 捕获视频 / 录制视频 |
| Ctrl+A | 录制流 |
| W/E、R/T、Y/U、I/O | 亮度、对比度、饱和度、色调增减 |
| Q | 色彩控制开关 |
| Ctrl+Z / Ctrl+P | 水平翻转 / 垂直翻转 |
| Alt+K | 旋转循环 |
| 1/2/3/4 | 窗口 0.5x/1x/1.5x/2x |
| 5/6/7/8/9/0 | 最大/最大化桌面/最大化屏幕/适配比例/自定义/设自定义尺寸 |
| Ctrl+F5 / Ctrl+F6 | 比例模式循环 / 比例循环 |
| Tab / Shift+Tab | 全信息 OSD / 简信息 |
| Ctrl+T | 置顶循环 |
| Ctrl+D / Ctrl+Alt+D | 打开 DVD / 蓝光 |
| Ctrl+J / Ctrl+W / Ctrl+K | 摄像头设备 / 模拟电视 / 数字电视 |
| F8/F9/F10/F11 | 广播窗口/聊天/管理/开始停止广播 |
| Alt+Insert | 加入收藏 |
| Ctrl+F | 管理滤镜 |
| S / J | 像素着色器 / 3D 模式 |

### 9. 记忆进度（8 项）

1. 自动记住每个文件上次播放位置，下次打开恢复（含在线视频，公开评测提及）
2. 记住最近播放文件（公开来源称最近 200 个）
3. 重新打开当前/上次项（Ctrl+Y）
4. 书签：添加、命名、缩略图显示、书签编辑器（跨视频管理）
5. 章节标记与跳转
6. 播放列表/专辑自动保存恢复
7. 记住窗口位置/尺寸、音量、速度等偏好（通用；逐项列 unknown）
8. 每文件播放配置（per-file profiles，公开评测提及）

### 10. 其他 / 冷门项单列（15 项）

1. 直播广播：广播窗口、聊天窗口、广播管理、开始/停止广播、广播录制
2. 屏幕捕获直播、捕获区域 1/2、画中画 PIP
3. 电视：模拟 TV（WDM）、数字 TV（BDA）、频道管理/切换/录制
4. 摄像头/其他采集设备打开、设备设置
5. DVD 播放与标题菜单、蓝光播放（含受保护碟片，公开来源称）
6. 皮肤系统：更换界面外观/按钮/布局、社区皮肤文件加载
7. 颜色主题、自定义 Logo、透明度
8. OpenCodec 可选扩展解码包
9. 外部滤镜/解码器管理（DirectShow 滤镜管理 Ctrl+F）
10. 多语言界面（33 种语言，维基）
11. 偏好设置全量可调（选项极多是其标志，也被批难找）
12. 快捷键全量可重绑、鼠标动作可配（公开来源称几乎每动作可绑）
13. 插件/扩展（公开资料细节少，列 unknown）
14. ARM64 / x86 / x64 三种 Windows 构建；仅 Windows，无 macOS/Linux 版
15. 免费软件（freeware）；官网未公开许可条款（公开来源指出）

合计：功能条目 115 项（18+12+16+8+16+12+10+8+15），快捷键表 48 行。

## 第一版覆盖 vs 后补（建议）

原则：反应快优先。第一版做高频闭环，后补冷门；“所有功能”是终局清单，不是一次交付。

第一版（可用播放器）：
- 播放/格式：主流容器编码、硬解一条通路、快进多档、逐帧、倍速保调、A-B 重复、打开文件/文件夹/URL/拖放
- 播放列表：面板、添加排序、保存恢复、M3U/M3U8
- 字幕：外挂自动加载、内封切换、SRT/ASS 基础渲染、同步微调、样式基础（字号/位置/显隐）
- 音轨：多音轨切换、声道、音量/静音、输出设备
- 画面：全屏、窗口预设、比例、亮度对比度等四项、翻转旋转、进度条缩略图（可稍后）
- 声音：EQ 基础、标准化
- 截图：源帧保存/复制；录制片段基础
- 快捷键：上表高频键 + 可重绑框架
- 记忆进度：断点恢复、最近播放、书签基础

第二批：
- ASS 特效完整、双字幕、在线字幕、字幕编辑保存
- 滤镜链、像素着色器、去隔行、裁剪、3D/360/180
- 连续截图、缩略图拼图、GIF、流录制、直通、多声道细调、ReplayGain
- 多专辑、缩略图列表、收藏、每文件配置

后补/待 Zane 定做不做：
- 广播直播、电视卡、摄像头采集、DVD/蓝光菜单、皮肤系统、OpenCodec 式扩展、Whisper 字幕生成、外部滤镜管理

技术提示（非结论，列 unknown）：Rust 本体 + 解码后端选型决定格式覆盖与速度；纯 Rust 解码覆盖不了“所有格式”，现实路线是绑定成熟解码库。Windows 优先还是跨平台，待 Zane 定。

## Craft Anything 使用记录

- 工具：Craft Anything v0.7.0，`~/workspace/tools/craft-anything/craft`（AppImage --cli 包装）。
- 先跑 `./craft --help`、`capabilities`、`commands`；再查子命令 help：`core-unknown-add`、`core-investigation-show`、`core-handoff-write`、`core-session-show`、`core-hypothesis-record`、`report`。
- 建项目：`./craft --clean-room --project ~/workspace/projects/rust-potplayer/study.cany core-session-show`，自动创建 `study.cany/`（project.toml、evidence/、unknowns/、journal/、annotations/），analysis_mode=clean-room，evidence_records=0（未打开任何 target，符合净室：没碰 PotPlayer 本体）。
- 记入：1 条 hypothesis（hyp_1，第一版/后补划分主张）+ 10 条 unknown（playback/playlist/subtitles/audio/video/capture/hotkeys/resume/niche/tech，severity=medium，probes=公开资料核对/Zane 确认优先级）。
- 未用 rebuild/chat（需 AI 后端；构建者是小休本人）。
- evidence 为空是预期：Craft 的 evidence 来自打开 target 分析，本任务禁止碰本体；功能清单证据以本文件来源链接为准，unknowns 作为待决清单留在项目里。

## 来源

- 官网域名迁移与版本：https://freeware.club/potplayer ；https://m.aiabus.com/en/post/703.html
- 百科（开发商/平台/语言/版本）：https://en.wikipedia.org/wiki/PotPlayer
- 公开快捷键表（主表）：https://potplayer.multimediaplayer.net/tutorials/shortcuts/
- 快捷键交叉核对：https://tutorialtactic.com/blog/potplayer-shortcuts/ ；https://playersdk.com/blog/potplayer-tips-tricks-windows ；https://gist.github.com/intuited/5dc06c595c522be2fd5249a032446695
- 格式列表/记忆进度/URL 播放：https://www.ghacks.net/2020/12/26/a-look-at-potplayer-in-2020/
- 功能面（硬解/字幕/3D/Whisper/新近项）：https://freeware.club/potplayer ；https://jikefan.com/en/app/potplayer/1.7.23121 ；https://www.techspot.com/downloads/5543-daum-potplayer.html
- 播放列表/书签/缩略图/恢复：https://anturis.com/download-potplayer/ ；https://www.majorgeeks.com/files/details/potplayer.html
- 均衡器/滤镜/皮肤/双字幕：https://www.hkmu.edu.hk/oetools/potplayer/ ；https://appmus.com/software/daum-potplayer ；https://filmora.wondershare.com/video-player/pot-player-review.html
- 中文功能综述（直播流/录制/GIF/皮肤）：https://blog.csdn.net/weixin_42515392/article/details/170640335 ；https://www.zakozako.cc/article/PotPlayer/

注：部分来源为第三方评测而非官网原文，个别细节（如 GIF、最近 200 个、YouTube 列表）已在文中标注来源性质；冲突项（如 F5）已标注取舍。
