//! RustPotPlayer v2.1 — Rust + egui 界面，mpv 播放引擎，单窗口。
//! 视频画面通过 mpv --wid 嵌入主窗口内的子窗口（Windows HWND / X11 Window），
//! 界面与操作按 PotPlayer 习惯：深色、视频占满、底部控制条、右侧播放列表、
//! 右键菜单、双击全屏、拖放、快捷键。原创实现，不含 PotPlayer 代码/资产。
//!
//! 视频区鼠标/键盘事件由 mpv 收到：直接播放类动作在 mpv Lua 脚本里即时执行，
//! 界面类动作（菜单/全屏/播放列表等）经 user-data 属性桥回本程序。
#![cfg_attr(windows, windows_subsystem = "windows")]

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

// ---------- mpv IPC 传输层（Unix socket / Windows 命名管道） ----------
enum IpcStream {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    #[cfg(windows)]
    Pipe(std::fs::File),
}
impl IpcStream {
    fn connect(path: &str) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            Ok(Self::Unix(std::os::unix::net::UnixStream::connect(path)?))
        }
        #[cfg(windows)]
        {
            Ok(Self::Pipe(
                std::fs::OpenOptions::new().read(true).write(true).open(path)?,
            ))
        }
    }
    fn try_clone(&self) -> std::io::Result<Self> {
        #[cfg(unix)]
        match self {
            Self::Unix(s) => Ok(Self::Unix(s.try_clone()?)),
        }
        #[cfg(windows)]
        match self {
            Self::Pipe(f) => Ok(Self::Pipe(f.try_clone()?)),
        }
    }
}
impl Read for IpcStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(unix)]
        match self {
            Self::Unix(s) => s.read(buf),
        }
        #[cfg(windows)]
        match self {
            Self::Pipe(f) => f.read(buf),
        }
    }
}
impl Write for IpcStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        #[cfg(unix)]
        match self {
            Self::Unix(s) => s.write(buf),
        }
        #[cfg(windows)]
        match self {
            Self::Pipe(f) => f.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        #[cfg(unix)]
        match self {
            Self::Unix(s) => s.flush(),
        }
        #[cfg(windows)]
        match self {
            Self::Pipe(f) => f.flush(),
        }
    }
}

// ---------- 视频子窗口（mpv --wid 嵌入目标） ----------
struct VideoHost {
    id: i64, // HWND / X11 Window，传给 mpv --wid
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(all(unix, not(target_os = "macos")))]
    display: *mut std::ffi::c_void,
    rect: (i32, i32, i32, i32),
    visible: bool,
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;
    pub type Hwnd = isize;
    #[repr(C)]
    pub struct WndClassW {
        pub style: u32,
        pub lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
        pub cb_cls_extra: i32,
        pub cb_wnd_extra: i32,
        pub h_instance: isize,
        pub h_icon: isize,
        pub h_cursor: isize,
        pub hbr_background: isize,
        pub lpsz_menu_name: *const u16,
        pub lpsz_class_name: *const u16,
    }
    extern "system" {
        pub fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
        pub fn RegisterClassW(cls: *const WndClassW) -> u16;
        pub fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: Hwnd,
            menu: isize,
            instance: isize,
            param: *mut c_void,
        ) -> Hwnd;
        pub fn MoveWindow(hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
        pub fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
        pub fn GetModuleHandleW(name: *const u16) -> isize;
        pub fn CreateSolidBrush(color: u32) -> isize;
    }
    pub const WS_CHILD: u32 = 0x4000_0000;
    pub const WS_VISIBLE: u32 = 0x1000_0000;
    pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
    pub const SW_HIDE: i32 = 0;
    pub const SW_SHOW: i32 = 5;
}

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use std::ffi::c_void;
    #[link(name = "X11")]
    extern "C" {
        pub fn XInitThreads() -> i32;
        pub fn XOpenDisplay(name: *const u8) -> *mut c_void;
        pub fn XCreateSimpleWindow(
            dpy: *mut c_void,
            parent: u64,
            x: i32,
            y: i32,
            w: u32,
            h: u32,
            border_width: u32,
            border: u64,
            background: u64,
        ) -> u64;
        pub fn XMapWindow(dpy: *mut c_void, win: u64) -> i32;
        pub fn XUnmapWindow(dpy: *mut c_void, win: u64) -> i32;
        pub fn XMoveResizeWindow(dpy: *mut c_void, win: u64, x: i32, y: i32, w: u32, h: u32) -> i32;
        pub fn XFlush(dpy: *mut c_void) -> i32;
    }
}

impl VideoHost {
    fn create(parent: RawWindowHandle) -> Option<Self> {
        #[cfg(windows)]
        {
            if let RawWindowHandle::Win32(h) = parent {
                let parent_hwnd = h.hwnd.get();
                unsafe {
                    let instance = win32::GetModuleHandleW(std::ptr::null());
                    let class_name: Vec<u16> =
                        "RustPotPlayerVideoHost\0".encode_utf16().collect();
                    let cls = win32::WndClassW {
                        style: 0,
                        lpfn_wnd_proc: Some(win32::DefWindowProcW),
                        cb_cls_extra: 0,
                        cb_wnd_extra: 0,
                        h_instance: instance,
                        h_icon: 0,
                        h_cursor: 0,
                        hbr_background: win32::CreateSolidBrush(0), // 黑底
                        lpsz_menu_name: std::ptr::null(),
                        lpsz_class_name: class_name.as_ptr(),
                    };
                    win32::RegisterClassW(&cls); // 重复注册返回 0，无妨
                    let hwnd = win32::CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        std::ptr::null(),
                        win32::WS_CHILD
                            | win32::WS_CLIPSIBLINGS
                            | win32::WS_CLIPCHILDREN,
                        0,
                        0,
                        16,
                        16,
                        parent_hwnd,
                        0,
                        instance,
                        std::ptr::null_mut(),
                    );
                    if hwnd == 0 {
                        return None;
                    }
                    return Some(Self {
                        id: hwnd as i64,
                        hwnd,
                        rect: (0, 0, 16, 16),
                        visible: false,
                    });
                }
            }
            None
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let parent_win = match parent {
                RawWindowHandle::Xlib(h) => h.window,
                RawWindowHandle::Xcb(h) => h.window.get() as u64,
                _ => return None,
            };
            unsafe {
                x11::XInitThreads();
                let dpy = x11::XOpenDisplay(std::ptr::null());
                if dpy.is_null() {
                    return None;
                }
                let win =
                    x11::XCreateSimpleWindow(dpy, parent_win, 0, 0, 16, 16, 0, 0, 0);
                if win == 0 {
                    return None;
                }
                x11::XFlush(dpy);
                Some(Self {
                    id: win as i64,
                    display: dpy,
                    rect: (0, 0, 16, 16),
                    visible: false,
                })
            }
        }
        #[cfg(target_os = "macos")]
        {
            let _ = parent;
            None
        }
    }
    fn set_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let (w, h) = (w.max(1), h.max(1));
        if self.rect == (x, y, w, h) {
            return;
        }
        self.rect = (x, y, w, h);
        #[cfg(windows)]
        unsafe {
            win32::MoveWindow(self.hwnd, x, y, w, h, 1);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        unsafe {
            x11::XMoveResizeWindow(self.display, self.id as u64, x, y, w as u32, h as u32);
            x11::XFlush(self.display);
        }
    }
    fn set_visible(&mut self, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        #[cfg(windows)]
        unsafe {
            win32::ShowWindow(
                self.hwnd,
                if visible { win32::SW_SHOW } else { win32::SW_HIDE },
            );
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        unsafe {
            if visible {
                x11::XMapWindow(self.display, self.id as u64);
            } else {
                x11::XUnmapWindow(self.display, self.id as u64);
            }
            x11::XFlush(self.display);
        }
    }
}

// ---------- mpv Lua 桥（视频区输入 → 界面动作） ----------
const BRIDGE_LUA: &str = r#"
local function act(name)
  mp.set_property_native("user-data/rust-potplayer", {action=name, t=mp.get_time()})
end
local function act_xy(name)
  local x, y = mp.get_mouse_pos()
  mp.set_property_native("user-data/rust-potplayer", {action=name, x=x, y=y, t=mp.get_time()})
end
-- 鼠标（PotPlayer 习惯：单击暂停、双击全屏、右键菜单、滚轮音量）
mp.add_forced_key_binding("MBTN_LEFT", "rpp-click", function() mp.commandv("cycle", "pause") end)
mp.add_forced_key_binding("MBTN_LEFT_DBL", "rpp-dbl", function() act("fullscreen") end)
mp.add_forced_key_binding("MBTN_RIGHT", "rpp-menu", function() act_xy("menu") end)
mp.add_forced_key_binding("WHEEL_UP", "rpp-volup", function() mp.commandv("add", "volume", 5) end)
mp.add_forced_key_binding("WHEEL_DOWN", "rpp-voldown", function() mp.commandv("add", "volume", -5) end)
-- 界面类快捷键桥回主程序
mp.add_forced_key_binding("ENTER", "rpp-enter", function() act("fullscreen") end)
mp.add_forced_key_binding("ESC", "rpp-esc", function() act("esc") end)
mp.add_forced_key_binding("F6", "rpp-playlist", function() act("playlist") end)
mp.add_forced_key_binding("F3", "rpp-open", function() act("open") end)
mp.add_forced_key_binding("PGUP", "rpp-prev", function() act("prev") end)
mp.add_forced_key_binding("PGDWN", "rpp-next", function() act("next") end)
mp.add_forced_key_binding("ctrl+u", "rpp-url", function() act("url") end)
mp.add_forced_key_binding("g", "rpp-goto", function() act("goto") end)
mp.add_forced_key_binding("alt+o", "rpp-subopen", function() act("sub-open") end)
mp.add_forced_key_binding("TAB", "rpp-info", function() act("info") end)

-- 播放类快捷键（视频区焦点时在 mpv 内即时执行，PotPlayer 习惯）
local function bind(key, name, fn) mp.add_forced_key_binding(key, name, fn) end
bind("SPACE", "rpp-space", function() mp.commandv("cycle", "pause") end)
bind("LEFT", "rpp-left", function() mp.commandv("seek", -5, "relative") end)
bind("RIGHT", "rpp-right", function() mp.commandv("seek", 5, "relative") end)
bind("ctrl+LEFT", "rpp-cleft", function() mp.commandv("seek", -30, "relative") end)
bind("ctrl+RIGHT", "rpp-cright", function() mp.commandv("seek", 30, "relative") end)
bind("shift+LEFT", "rpp-sleft", function() mp.commandv("seek", -60, "relative") end)
bind("shift+RIGHT", "rpp-sright", function() mp.commandv("seek", 60, "relative") end)
bind("UP", "rpp-up", function() mp.commandv("add", "volume", 5) end)
bind("DOWN", "rpp-down", function() mp.commandv("add", "volume", -5) end)
bind("m", "rpp-mute", function() mp.commandv("cycle", "mute") end)
bind("d", "rpp-frameb", function() mp.commandv("frame-back-step") end)
bind("f", "rpp-framef", function() mp.commandv("frame-step") end)
bind("x", "rpp-slow", function() mp.commandv("multiply", "speed", 0.9) end)
bind("c", "rpp-fast", function() mp.commandv("multiply", "speed", 1.1) end)
bind("z", "rpp-speed1", function() mp.commandv("set", "speed", 1.0) end)
bind("[", "rpp-aba", function() mp.set_property_number("ab-loop-a", mp.get_property_number("time-pos")) end)
bind("]", "rpp-abb", function() mp.set_property_number("ab-loop-b", mp.get_property_number("time-pos")) end)
bind("\\", "rpp-abclear", function() mp.commandv("set", "ab-loop-a", "no"); mp.commandv("set", "ab-loop-b", "no") end)
bind(",", "rpp-subm", function() mp.commandv("add", "sub-delay", -0.5) end)
bind(".", "rpp-subp", function() mp.commandv("add", "sub-delay", 0.5) end)
bind("/", "rpp-sub0", function() mp.commandv("set", "sub-delay", 0) end)
bind("BS", "rpp-home", function() mp.commandv("seek", 0, "absolute") end)
bind("alt+h", "rpp-subvis", function() mp.commandv("cycle", "sub-visibility") end)
bind("ctrl+e", "rpp-shot", function() mp.commandv("screenshot") end)
bind("F4", "rpp-stop", function() mp.commandv("stop") end)
"#;

fn write_bridge_script() -> Option<PathBuf> {
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("bridge.lua");
    std::fs::write(&p, BRIDGE_LUA).ok()?;
    Some(p)
}

struct Mpv {
    child: Child,
    writer: IpcStream,
    rx: Receiver<Value>,
    next_id: i64,
}
impl Mpv {
    fn spawn(mpv_path: &str, wid: Option<i64>, debug: bool) -> Result<Self, String> {
        let t0 = Instant::now();
        let ipc_path = if cfg!(windows) {
            format!(r"\\.\pipe\rust-potplayer-{}", std::process::id())
        } else {
            format!("/tmp/rust-potplayer-{}.sock", std::process::id())
        };
        #[cfg(unix)]
        let _ = std::fs::remove_file(&ipc_path);
        let shot_dir = screenshot_dir();
        let _ = std::fs::create_dir_all(&shot_dir);
        let mut cmd = Command::new(mpv_path);
        cmd.args([
            "--idle=yes",
            "--force-window=yes",
            "--keep-open=yes",
            "--osc=no",
            "--input-default-bindings=no",
            "--save-position-on-quit=no",
            "--hwdec=auto-safe",
            "--sub-auto=fuzzy",
            &format!("--input-ipc-server={ipc_path}"),
            &format!("--screenshot-directory={}", shot_dir.to_string_lossy()),
            "--screenshot-template=%F-%p",
        ]);
        if let Some(wid) = wid {
            cmd.arg(format!("--wid={wid}"));
        }
        if let Some(script) = write_bridge_script() {
            cmd.arg(format!("--script={}", script.to_string_lossy()));
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动 mpv 失败（{mpv_path}）：{e}"))?;
        let mut stream = None;
        for _ in 0..200 {
            if let Ok(s) = IpcStream::connect(&ipc_path) {
                stream = Some(s);
                break;
            }
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("mpv 启动后立即退出（{status}），检查 mpv 路径/版本"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let stream = stream.ok_or("mpv IPC 连接超时")?;
        if debug {
            eprintln!("[rpp] mpv spawn+ipc ready: {}ms", t0.elapsed().as_millis());
        }
        let reader = stream.try_clone().map_err(|e| e.to_string())?;
        let (tx, rx): (Sender<Value>, Receiver<Value>) = channel();
        std::thread::spawn(move || {
            let mut lines = BufReader::new(reader).lines();
            while let Some(Ok(line)) = lines.next() {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            }
        });
        let mut mpv = Self { child, writer: stream, rx, next_id: 1 };
        // 观察 Lua 桥动作与空闲/路径状态
        mpv.cmd(json!(["observe_property", 9001, "user-data/rust-potplayer"]));
        mpv.cmd(json!(["observe_property", 9002, "idle-active"]));
        mpv.cmd(json!(["observe_property", 9003, "path"]));
        // 视频区鼠标移动（全屏控制条自动隐藏靠它；子窗口盖住 egui，egui 收不到）
        mpv.cmd(json!(["observe_property", 9004, "mouse-pos"]));
        Ok(mpv)
    }
    fn cmd(&mut self, args: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"command": args, "request_id": id}).to_string();
        let _ = writeln!(self.writer, "{msg}");
        let _ = self.writer.flush();
        id
    }
    fn get(&mut self, prop: &str) -> i64 {
        self.cmd(json!(["get_property", prop]))
    }
}
impl Drop for Mpv {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

// ---------- 持久化 ----------
#[derive(Serialize, Deserialize, Default)]
struct Saved {
    mpv_path: String,
    positions: HashMap<String, f64>,
    volume: f64,
    show_playlist: bool,
}
fn state_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("rust-potplayer")
}
fn saved_path() -> PathBuf {
    state_dir().join("state.json")
}
fn screenshot_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Pictures").join("RustPotPlayer"))
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|h| PathBuf::from(h).join("Pictures").join("RustPotPlayer"))
        })
        .unwrap_or_else(|| PathBuf::from("screenshots"))
}
fn default_mpv_path() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["mpv.exe", "mpv"] {
                let p = dir.join(name);
                if p.exists() {
                    return p.to_string_lossy().to_string();
                }
            }
        }
    }
    "mpv".into()
}
fn load_saved() -> Saved {
    let mut s: Saved = std::fs::read_to_string(saved_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Saved {
            mpv_path: default_mpv_path(),
            positions: HashMap::new(),
            volume: 80.0,
            show_playlist: true,
        });
    if s.mpv_path.is_empty() || s.mpv_path == "mpv" || !std::path::Path::new(&s.mpv_path).exists() {
        let d = default_mpv_path();
        if d != "mpv" {
            s.mpv_path = d;
        }
    }
    s
}
fn store_saved(s: &Saved) {
    let p = saved_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(txt) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(p, txt);
    }
}

#[derive(Clone, Default)]
struct Track {
    id: i64,
    kind: String,
    title: String,
    lang: String,
    selected: bool,
}

fn fmt_time(sec: f64) -> String {
    if !sec.is_finite() || sec < 0.0 {
        return "00:00".into();
    }
    let s = sec as i64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
fn parse_time(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    let mut total = 0.0;
    for p in &parts {
        total = total * 60.0 + p.parse::<f64>().ok()?;
    }
    if parts.is_empty() { None } else { Some(total) }
}
const MEDIA_EXTS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "ts", "m2ts", "mpg", "mpeg", "rmvb",
    "mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma",
];
fn is_media(p: &PathBuf) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| MEDIA_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}
fn is_subtitle(p: &PathBuf) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(),
        Some("srt" | "ass" | "ssa" | "vtt" | "smi" | "sub")
    )
}

// ---------- 全屏控制条自动隐藏 ----------
const AUTOHIDE_DELAY: Duration = Duration::from_millis(2500);
/// 控制条/播放列表是否显示：非全屏常显；暂停/拖动/菜单等 hold 时常显；
/// 全屏播放中鼠标静止超过 AUTOHIDE_DELAY 才隐藏。
fn chrome_visible(fullscreen: bool, hold: bool, since_mouse_activity: Duration) -> bool {
    !fullscreen || hold || since_mouse_activity < AUTOHIDE_DELAY
}
/// 鼠标是否算动了（>3 逻辑像素，滤掉抖动；锚点只在算动时更新，慢移也能累积触发）
fn mouse_moved_enough(anchor: egui::Pos2, pos: egui::Pos2) -> bool {
    anchor.distance_sq(pos) > 9.0
}

// ---------- 界面动作 ----------
#[derive(Clone)]
enum UiAction {
    Fullscreen,
    Esc,
    Playlist,
    Open,
    OpenFolder,
    Prev,
    Next,
    Url,
    Goto,
    SubOpen,
    Info,
    Menu(f32, f32), // 视频区内坐标（物理像素）
}

#[derive(Clone)]
enum MenuAction {
    Open,
    OpenFolder,
    Url,
    SubOpen,
    Screenshot,
    Playlist,
    Fullscreen,
    Speed(f64),
    Aspect(String),
    Rotate,
    Aid(i64),
    Sid(i64),
    SubDelay(f64),
    SubVis,
    AbA,
    AbB,
    AbClear,
    Info,
    Close,
}

#[derive(Clone, Default)]
struct MenuSnapshot {
    tracks: Vec<Track>,
    speed: f64,
    show_playlist: bool,
}

fn menu_ui(ui: &mut egui::Ui, snap: &MenuSnapshot, out: &mut Option<MenuAction>) {
    ui.set_min_width(240.0);
    fn item(ui: &mut egui::Ui, out: &mut Option<MenuAction>, label: &str, act: MenuAction) {
        if ui.button(label).clicked() {
            *out = Some(act);
        }
    }
    item(ui, out, "打开文件…  (F3)", MenuAction::Open);
    item(ui, out, "打开文件夹…", MenuAction::OpenFolder);
    item(ui, out, "打开网址…  (Ctrl+U)", MenuAction::Url);
    item(ui, out, "加载字幕…  (Alt+O)", MenuAction::SubOpen);
    ui.separator();
    ui.label("倍速");
    ui.horizontal(|ui| {
        for s in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
            let label = if (snap.speed - s).abs() < 0.01 {
                format!("[{s}]")
            } else {
                format!("{s}")
            };
            if ui.small_button(label).clicked() {
                *out = Some(MenuAction::Speed(s));
            }
        }
    });
    ui.label("画面比例");
    ui.horizontal(|ui| {
        for (label, val) in [("原始", "-1"), ("16:9", "16:9"), ("4:3", "4:3"), ("21:9", "21:9")] {
            if ui.small_button(label).clicked() {
                *out = Some(MenuAction::Aspect(val.into()));
            }
        }
        if ui.small_button("旋转90°").clicked() {
            *out = Some(MenuAction::Rotate);
        }
    });
    let subs: Vec<&Track> = snap.tracks.iter().filter(|t| t.kind == "sub").collect();
    if !subs.is_empty() {
        ui.separator();
        ui.label("字幕轨");
        for t in subs {
            let name = track_name(t);
            if ui.selectable_label(t.selected, name).clicked() {
                *out = Some(MenuAction::Sid(t.id));
            }
        }
        ui.horizontal(|ui| {
            if ui.small_button("字幕-0.5s").clicked() {
                *out = Some(MenuAction::SubDelay(-0.5));
            }
            if ui.small_button("字幕+0.5s").clicked() {
                *out = Some(MenuAction::SubDelay(0.5));
            }
            if ui.small_button("字幕开关").clicked() {
                *out = Some(MenuAction::SubVis);
            }
        });
    }
    let auds: Vec<&Track> = snap.tracks.iter().filter(|t| t.kind == "audio").collect();
    if auds.len() > 1 {
        ui.separator();
        ui.label("音轨");
        for t in auds {
            let name = track_name(t);
            if ui.selectable_label(t.selected, name).clicked() {
                *out = Some(MenuAction::Aid(t.id));
            }
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.small_button("A-B: 设A").clicked() {
            *out = Some(MenuAction::AbA);
        }
        if ui.small_button("设B").clicked() {
            *out = Some(MenuAction::AbB);
        }
        if ui.small_button("清除").clicked() {
            *out = Some(MenuAction::AbClear);
        }
    });
    item(ui, out, "截图  (Ctrl+E)", MenuAction::Screenshot);
    item(ui, out, "播放信息  (Tab)", MenuAction::Info);
    item(
        ui,
        out,
        if snap.show_playlist { "隐藏播放列表  (F6)" } else { "显示播放列表  (F6)" },
        MenuAction::Playlist,
    );
    item(ui, out, "全屏 / 退出全屏  (Enter)", MenuAction::Fullscreen);
    ui.separator();
    item(ui, out, "关闭菜单  (Esc)", MenuAction::Close);
}
fn track_name(t: &Track) -> String {
    let base = if !t.title.is_empty() {
        t.title.clone()
    } else if !t.lang.is_empty() {
        t.lang.clone()
    } else {
        format!("{} {}", t.kind, t.id)
    };
    if t.selected { format!("✓ {base}") } else { base }
}

enum Dialog {
    Url(String),
    Goto(String),
}

// ---------- 应用 ----------
struct App {
    saved: Saved,
    mpv: Option<Mpv>,
    mpv_error: String,
    host: Option<VideoHost>,
    host_tried: bool,
    embedded: bool,
    playlist: Vec<PathBuf>,
    current: Option<usize>,
    initial_files: Vec<PathBuf>,
    paused: bool,
    idle: bool,
    time_pos: f64,
    duration: f64,
    volume: f64,
    muted: bool,
    speed: f64,
    title: String,
    sub_delay: f64,
    rotate: i64,
    ab_a: Option<f64>,
    ab_b: Option<f64>,
    tracks: Vec<Track>,
    vid_w: i64,
    vid_h: i64,
    video_codec: String,
    audio_codec: String,
    fps: f64,
    pending: HashMap<i64, String>,
    last_poll: Instant,
    last_save: Instant,
    seek_drag: Option<f64>,
    status: String,
    show_mpv_settings: bool,
    mpv_path_edit: String,
    resume_pending: Option<f64>,
    show_playlist: bool,
    menu: Option<(egui::Pos2, MenuSnapshot)>,
    dialog: Option<Dialog>,
    video_rect: egui::Rect,
    title_sent: String,
    debug: bool,
    play_started: Option<Instant>,
    last_mouse_activity: Instant,
    mouse_anchor: Option<egui::Pos2>,
    last_egui_mouse: Option<egui::Pos2>,
    pending_mpv_mouse: Option<(f32, f32)>, // 视频区内物理像素坐标，待换算
    was_fullscreen: bool,
    mouse_was_at_bottom: bool,
}

impl App {
    fn new(initial_files: Vec<PathBuf>) -> Self {
        let saved = load_saved();
        let show_playlist = saved.show_playlist;
        Self {
            mpv_path_edit: saved.mpv_path.clone(),
            volume: if saved.volume > 0.0 { saved.volume } else { 80.0 },
            saved,
            mpv: None,
            mpv_error: String::new(),
            host: None,
            host_tried: false,
            embedded: false,
            playlist: Vec::new(),
            current: None,
            initial_files,
            paused: true,
            idle: true,
            time_pos: 0.0,
            duration: 0.0,
            muted: false,
            speed: 1.0,
            title: String::new(),
            sub_delay: 0.0,
            rotate: 0,
            ab_a: None,
            ab_b: None,
            tracks: Vec::new(),
            vid_w: 0,
            vid_h: 0,
            video_codec: String::new(),
            audio_codec: String::new(),
            fps: 0.0,
            pending: HashMap::new(),
            last_poll: Instant::now() - Duration::from_secs(1),
            last_save: Instant::now(),
            seek_drag: None,
            status: "把视频拖进来就能播".into(),
            show_mpv_settings: false,
            resume_pending: None,
            show_playlist,
            menu: None,
            dialog: None,
            video_rect: egui::Rect::ZERO,
            title_sent: String::new(),
            debug: std::env::var_os("RUST_POTPLAYER_DEBUG").is_some(),
            play_started: None,
            last_mouse_activity: Instant::now(),
            mouse_anchor: None,
            last_egui_mouse: None,
            pending_mpv_mouse: None,
            was_fullscreen: false,
            mouse_was_at_bottom: false,
        }
    }
    fn start_mpv(&mut self) {
        let wid = self.host.as_ref().map(|h| h.id);
        match Mpv::spawn(&self.saved.mpv_path, wid, self.debug) {
            Ok(mut m) => {
                m.cmd(json!(["set_property", "volume", self.volume]));
                self.mpv = Some(m);
                self.mpv_error.clear();
                self.embedded = wid.is_some();
                self.status = if self.embedded {
                    "把视频拖进来就能播".into()
                } else {
                    "把视频拖进来就能播（视频窗口未能嵌入）".into()
                };
                if !self.initial_files.is_empty() {
                    let files = std::mem::take(&mut self.initial_files);
                    self.add_files(files, true);
                }
            }
            Err(e) => {
                self.mpv = None;
                self.mpv_error = e;
                self.show_mpv_settings = true;
            }
        }
    }
    fn cmd(&mut self, args: Value) {
        if let Some(m) = &mut self.mpv {
            m.cmd(args);
        }
    }
    fn play_index(&mut self, idx: usize) {
        if idx >= self.playlist.len() {
            return;
        }
        self.current = Some(idx);
        let path = self.playlist[idx].clone();
        self.resume_pending = self
            .saved
            .positions
            .get(&path.to_string_lossy().to_string())
            .copied()
            .filter(|p| *p > 5.0);
        self.ab_a = None;
        self.ab_b = None;
        self.play_started = Some(Instant::now());
        self.cmd(json!(["loadfile", path.to_string_lossy(), "replace"]));
        self.cmd(json!(["set_property", "pause", false]));
        self.status = format!(
            "播放：{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    fn play_url(&mut self, url: &str) {
        self.current = None;
        self.play_started = Some(Instant::now());
        self.cmd(json!(["loadfile", url, "replace"]));
        self.cmd(json!(["set_property", "pause", false]));
        self.status = format!("播放网址：{url}");
    }
    fn add_files(&mut self, files: Vec<PathBuf>, autoplay: bool) {
        let start = self.playlist.len();
        for f in files {
            let f = std::fs::canonicalize(&f).unwrap_or(f);
            if is_media(&f) && !self.playlist.contains(&f) {
                self.playlist.push(f);
            }
        }
        if autoplay && self.playlist.len() > start {
            self.play_index(start);
        }
    }
    fn add_folder(&mut self, dir: PathBuf) {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| is_media(p))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        if files.is_empty() {
            self.status = "这个文件夹里没有可播放的媒体文件".into();
        } else {
            self.add_files(files, true);
        }
    }
    fn open_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("媒体", MEDIA_EXTS)
            .pick_files()
        {
            self.add_files(files, true);
        }
    }
    fn show_info(&mut self) {
        let text = format!(
            "{}\n{}x{}  {}  {:.3} fps\n音频 {}  倍速 {:.2}x  {} / {}",
            if self.title.is_empty() { "（无文件）" } else { &self.title },
            self.vid_w,
            self.vid_h,
            self.video_codec,
            self.fps,
            self.audio_codec,
            self.speed,
            fmt_time(self.time_pos),
            fmt_time(self.duration)
        );
        self.cmd(json!(["show-text", text, 3500]));
    }
    fn snapshot(&self) -> MenuSnapshot {
        MenuSnapshot {
            tracks: self.tracks.clone(),
            speed: self.speed,
            show_playlist: self.show_playlist,
        }
    }
    fn do_menu_action(&mut self, act: MenuAction, ctx: &egui::Context) {
        match act {
            MenuAction::Open => self.open_dialog(),
            MenuAction::OpenFolder => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.add_folder(dir);
                }
            }
            MenuAction::Url => self.dialog = Some(Dialog::Url(String::new())),
            MenuAction::SubOpen => {
                if let Some(f) = rfd::FileDialog::new()
                    .add_filter("字幕", &["srt", "ass", "ssa", "vtt", "smi", "sub"])
                    .pick_file()
                {
                    self.cmd(json!(["sub-add", f.to_string_lossy(), "select"]));
                    self.status = "字幕已加载".into();
                }
            }
            MenuAction::Screenshot => {
                self.cmd(json!(["screenshot"]));
                self.status = format!("已截图到 {}", screenshot_dir().to_string_lossy());
            }
            MenuAction::Playlist => {
                self.last_mouse_activity = Instant::now(); // 全屏隐藏时按 F6 先把界面唤出来
                self.show_playlist = !self.show_playlist;
                self.saved.show_playlist = self.show_playlist;
                store_saved(&self.saved);
            }
            MenuAction::Fullscreen => toggle_fullscreen(ctx),
            MenuAction::Speed(s) => self.cmd(json!(["set_property", "speed", s])),
            MenuAction::Aspect(v) => {
                self.cmd(json!(["set_property", "video-aspect-override", v]))
            }
            MenuAction::Rotate => {
                let next = (self.rotate + 90) % 360;
                self.cmd(json!(["set_property", "video-rotate", next]));
            }
            MenuAction::Aid(id) => self.cmd(json!(["set_property", "aid", id])),
            MenuAction::Sid(id) => self.cmd(json!(["set_property", "sid", id])),
            MenuAction::SubDelay(d) => self.cmd(json!(["add", "sub-delay", d])),
            MenuAction::SubVis => self.cmd(json!(["cycle", "sub-visibility"])),
            MenuAction::AbA => self.cmd(json!(["set_property", "ab-loop-a", self.time_pos])),
            MenuAction::AbB => self.cmd(json!(["set_property", "ab-loop-b", self.time_pos])),
            MenuAction::AbClear => {
                self.cmd(json!(["set_property", "ab-loop-a", "no"]));
                self.cmd(json!(["set_property", "ab-loop-b", "no"]));
            }
            MenuAction::Info => self.show_info(),
            MenuAction::Close => {}
        }
    }
    fn do_ui_action(&mut self, act: UiAction, ctx: &egui::Context) {
        match act {
            UiAction::Fullscreen => {
                self.last_mouse_activity = Instant::now();
                toggle_fullscreen(ctx)
            }
            UiAction::Esc => {
                if self.menu.is_some() {
                    self.menu = None;
                } else if self.dialog.is_some() {
                    self.dialog = None;
                } else if is_fullscreen(ctx) {
                    toggle_fullscreen(ctx);
                }
            }
            UiAction::Playlist => self.do_menu_action(MenuAction::Playlist, ctx),
            UiAction::Open => self.open_dialog(),
            UiAction::OpenFolder => self.do_menu_action(MenuAction::OpenFolder, ctx),
            UiAction::Prev => {
                if let Some(i) = self.current {
                    if i > 0 {
                        self.play_index(i - 1);
                    }
                }
            }
            UiAction::Next => {
                if let Some(i) = self.current {
                    if i + 1 < self.playlist.len() {
                        self.play_index(i + 1);
                    }
                }
            }
            UiAction::Url => self.dialog = Some(Dialog::Url(String::new())),
            UiAction::Goto => self.dialog = Some(Dialog::Goto(String::new())),
            UiAction::SubOpen => self.do_menu_action(MenuAction::SubOpen, ctx),
            UiAction::Info => self.show_info(),
            UiAction::Menu(x, y) => {
                if self.menu.is_some() {
                    self.menu = None;
                } else {
                    // 视频区物理像素坐标 → 屏幕逻辑坐标
                    let ppp = ctx.pixels_per_point();
                    let outer = ctx.input(|i| i.viewport().outer_rect);
                    let origin = outer.map(|r| r.min).unwrap_or(egui::Pos2::ZERO);
                    let pos = origin
                        + egui::vec2(
                            self.video_rect.min.x + x / ppp,
                            self.video_rect.min.y + y / ppp,
                        );
                    self.menu = Some((pos, self.snapshot()));
                }
            }
        }
    }
    /// 收 mpv 消息，返回待执行的界面动作
    fn poll(&mut self) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let mut msgs = Vec::new();
        if let Some(m) = &self.mpv {
            while let Ok(v) = m.rx.try_recv() {
                msgs.push(v);
            }
        }
        for v in msgs {
            if let Some(ev) = v.get("event").and_then(|e| e.as_str()) {
                match ev {
                    "file-loaded" => {
                        if self.debug {
                            if let Some(t) = self.play_started {
                                eprintln!(
                                    "[rpp] loadfile -> file-loaded: {}ms",
                                    t.elapsed().as_millis()
                                );
                            }
                        }
                        if let Some(pos) = self.resume_pending.take() {
                            self.cmd(json!(["seek", pos, "absolute"]));
                            self.status = format!("已恢复到上次进度 {}", fmt_time(pos));
                        }
                    }
                    "end-file" => {
                        let reason = v.get("reason").and_then(|r| r.as_str()).unwrap_or("");
                        if reason == "eof" {
                            if let Some(i) = self.current {
                                if i + 1 < self.playlist.len() {
                                    self.play_index(i + 1);
                                }
                            }
                        }
                    }
                    "property-change" => {
                        let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
                        let data = v.get("data").cloned().unwrap_or(Value::Null);
                        match name {
                            "user-data/rust-potplayer" => {
                                if let Some(a) =
                                    data.get("action").and_then(|a| a.as_str())
                                {
                                    let act = match a {
                                        "fullscreen" => Some(UiAction::Fullscreen),
                                        "esc" => Some(UiAction::Esc),
                                        "playlist" => Some(UiAction::Playlist),
                                        "open" => Some(UiAction::Open),
                                        "prev" => Some(UiAction::Prev),
                                        "next" => Some(UiAction::Next),
                                        "url" => Some(UiAction::Url),
                                        "goto" => Some(UiAction::Goto),
                                        "sub-open" => Some(UiAction::SubOpen),
                                        "info" => Some(UiAction::Info),
                                        "menu" => Some(UiAction::Menu(
                                            data.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0)
                                                as f32,
                                            data.get("y").and_then(|y| y.as_f64()).unwrap_or(0.0)
                                                as f32,
                                        )),
                                        _ => None,
                                    };
                                    if let Some(act) = act {
                                        actions.push(act);
                                    }
                                }
                            }
                            "mouse-pos" => {
                                // 只认 hover 时的坐标；离开视频区（hover=false，
                                // 如移到控制条上）由 egui 那边接管，避免假移动
                                if data.get("hover").and_then(|h| h.as_bool()) == Some(true) {
                                    if let (Some(x), Some(y)) = (
                                        data.get("x").and_then(|x| x.as_f64()),
                                        data.get("y").and_then(|y| y.as_f64()),
                                    ) {
                                        self.pending_mpv_mouse = Some((x as f32, y as f32));
                                    }
                                }
                            }
                            "idle-active" => {
                                self.idle = data.as_bool().unwrap_or(true);
                            }
                            "path" => {
                                // 视频区拖放由 mpv 直接加载时，同步进播放列表
                                if let Some(p) = data.as_str() {
                                    let pb = std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
                                    if is_media(&pb) {
                                        if let Some(i) =
                                            self.playlist.iter().position(|x| x == &pb)
                                        {
                                            self.current = Some(i);
                                        } else if self
                                            .current
                                            .map(|i| self.playlist.get(i) != Some(&pb))
                                            .unwrap_or(true)
                                        {
                                            self.playlist.push(pb);
                                            self.current = Some(self.playlist.len() - 1);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(id) = v.get("request_id").and_then(|i| i.as_i64()) {
                if let Some(prop) = self.pending.remove(&id) {
                    let data = v.get("data").cloned().unwrap_or(Value::Null);
                    match prop.as_str() {
                        "time-pos" => self.time_pos = data.as_f64().unwrap_or(0.0),
                        "duration" => self.duration = data.as_f64().unwrap_or(0.0),
                        "pause" => self.paused = data.as_bool().unwrap_or(true),
                        "volume" => {
                            if let Some(x) = data.as_f64() {
                                self.volume = x;
                            }
                        }
                        "mute" => self.muted = data.as_bool().unwrap_or(false),
                        "speed" => self.speed = data.as_f64().unwrap_or(1.0),
                        "media-title" => {
                            self.title = data.as_str().unwrap_or_default().to_string()
                        }
                        "sub-delay" => self.sub_delay = data.as_f64().unwrap_or(0.0),
                        "video-rotate" => self.rotate = data.as_i64().unwrap_or(0),
                        "ab-loop-a" => self.ab_a = data.as_f64(),
                        "ab-loop-b" => self.ab_b = data.as_f64(),
                        "width" => self.vid_w = data.as_i64().unwrap_or(0),
                        "height" => self.vid_h = data.as_i64().unwrap_or(0),
                        "video-codec" => {
                            self.video_codec = data.as_str().unwrap_or_default().into()
                        }
                        "audio-codec" => {
                            self.audio_codec = data.as_str().unwrap_or_default().into()
                        }
                        "container-fps" => self.fps = data.as_f64().unwrap_or(0.0),
                        "track-list" => {
                            self.tracks = data
                                .as_array()
                                .map(|arr| {
                                    arr.iter()
                                        .map(|t| Track {
                                            id: t.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
                                            kind: t
                                                .get("type")
                                                .and_then(|x| x.as_str())
                                                .unwrap_or_default()
                                                .into(),
                                            title: t
                                                .get("title")
                                                .and_then(|x| x.as_str())
                                                .unwrap_or_default()
                                                .into(),
                                            lang: t
                                                .get("lang")
                                                .and_then(|x| x.as_str())
                                                .unwrap_or_default()
                                                .into(),
                                            selected: t
                                                .get("selected")
                                                .and_then(|x| x.as_bool())
                                                .unwrap_or(false),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                        }
                        _ => {}
                    }
                }
            }
        }
        if self.last_poll.elapsed() > Duration::from_millis(200) {
            self.last_poll = Instant::now();
            let props = [
                "time-pos", "duration", "pause", "volume", "mute", "speed", "media-title",
                "sub-delay", "video-rotate", "ab-loop-a", "ab-loop-b", "track-list", "width",
                "height", "video-codec", "audio-codec", "container-fps",
            ];
            if let Some(m) = &mut self.mpv {
                for p in props {
                    let id = m.get(p);
                    self.pending.insert(id, p.to_string());
                }
            }
        }
        if self.last_save.elapsed() > Duration::from_secs(5) {
            self.last_save = Instant::now();
            if let Some(i) = self.current {
                if self.time_pos > 5.0
                    && (self.duration <= 0.0 || self.time_pos < self.duration - 10.0)
                {
                    if let Some(p) = self.playlist.get(i) {
                        let key = p.to_string_lossy().to_string();
                        self.saved.positions.insert(key, self.time_pos);
                    }
                }
            }
            self.saved.volume = self.volume;
            store_saved(&self.saved);
        }
        actions
    }
}

fn is_fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}
fn toggle_fullscreen(ctx: &egui::Context) {
    let fs = is_fullscreen(ctx);
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // 首帧：拿到主窗口句柄 → 建视频子窗口 → 启动 mpv 嵌入
        if !self.host_tried {
            self.host_tried = true;
            if let Ok(handle) = frame.window_handle() {
                self.host = VideoHost::create(handle.as_raw());
            }
            self.start_mpv();
        }
        for act in self.poll() {
            self.do_ui_action(act, ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(100));

        // 全屏自动隐藏：汇总两路鼠标（egui 区 + mpv 视频区）到主窗口逻辑坐标。
        // 只处理"新到达"的坐标：egui 的 hover_pos 在鼠标进入视频子窗口后会停在旧值，
        // 若每帧拿它和锚点比会假触发；同理 mpv 坐标只在 property-change 时处理。
        // 视频区坐标换算用上一帧 video_rect（原点在控制条显隐时不变，静止鼠标
        // 换算结果不变，不会因界面显隐本身触发假移动、来回闪烁）。
        let fullscreen = is_fullscreen(ctx);
        if fullscreen && !self.was_fullscreen {
            self.last_mouse_activity = Instant::now(); // 刚进全屏先亮 2.5 秒
        }
        self.was_fullscreen = fullscreen;
        let ppp = ctx.pixels_per_point();
        let mut mouse_candidates: Vec<egui::Pos2> = Vec::new();
        if let Some((x, y)) = self.pending_mpv_mouse.take() {
            mouse_candidates.push(
                self.video_rect.min + egui::vec2(x / ppp, y / ppp),
            );
        }
        let egui_mouse = ctx.input(|i| i.pointer.hover_pos());
        if egui_mouse != self.last_egui_mouse {
            self.last_egui_mouse = egui_mouse;
            if let Some(pos) = egui_mouse {
                mouse_candidates.push(pos);
            }
        }
        let screen_h = ctx.screen_rect().height();
        for pos in mouse_candidates {
            let moved = self
                .mouse_anchor
                .map(|a| mouse_moved_enough(a, pos))
                .unwrap_or(true);
            // 从别处移进画面底部区域也算唤醒（哪怕只挪了一点）；
            // 但鼠标本来就停在底部时不算——否则控制条隐藏、视频区扩张到
            // 鼠标底下触发的坐标事件会把界面又唤醒，来回闪烁。
            let at_bottom = pos.y >= screen_h - 90.0;
            let entered_bottom = at_bottom && !self.mouse_was_at_bottom;
            self.mouse_was_at_bottom = at_bottom;
            if moved || entered_bottom {
                self.mouse_anchor = Some(pos);
                self.last_mouse_activity = Instant::now();
            }
        }
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        let hold = self.paused
            || self.idle
            || self.seek_drag.is_some()
            || pointer_down
            || self.menu.is_some()
            || self.dialog.is_some()
            || self.show_mpv_settings
            || ctx.is_context_menu_open();
        if hold || !fullscreen {
            // hold/非全屏期间持续刷新：解除后还有完整 2.5 秒，不会瞬间消失
            self.last_mouse_activity = Instant::now();
        }
        let chrome = chrome_visible(
            fullscreen,
            hold,
            self.last_mouse_activity.elapsed(),
        );

        // 窗口标题跟随文件
        let want_title = if self.title.is_empty() {
            "RustPotPlayer".to_string()
        } else {
            format!("{} - RustPotPlayer", self.title)
        };
        if want_title != self.title_sent {
            self.title_sent = want_title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(want_title));
        }

        // 拖放（落在界面区时；落在视频区由 mpv 直接加载并经 path 同步）
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect()
        });
        if !dropped.is_empty() {
            let (subs, media): (Vec<_>, Vec<_>) =
                dropped.into_iter().partition(is_subtitle);
            for s in subs {
                self.cmd(json!(["sub-add", s.to_string_lossy(), "select"]));
                self.status = "字幕已加载".into();
            }
            // 文件夹拖入：展开媒体
            let mut files = Vec::new();
            for p in media {
                if p.is_dir() {
                    let mut inner: Vec<PathBuf> = std::fs::read_dir(&p)
                        .map(|rd| {
                            rd.filter_map(|e| e.ok().map(|e| e.path()))
                                .filter(|x| is_media(x))
                                .collect()
                        })
                        .unwrap_or_default();
                    inner.sort();
                    files.extend(inner);
                } else {
                    files.push(p);
                }
            }
            if !files.is_empty() {
                self.add_files(files, true);
            }
        }

        // 快捷键（界面有焦点时；视频区焦点时由 mpv Lua 桥处理同一套键）
        let no_focus = ctx.memory(|m| m.focused().is_none());
        if no_focus && self.dialog.is_none() {
            self.handle_keys(ctx);
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.do_ui_action(UiAction::Esc, ctx);
        }

        // mpv 未启动时的设置条
        if self.show_mpv_settings {
            egui::TopBottomPanel::top("mpv-settings").show(ctx, |ui| {
                if !self.mpv_error.is_empty() {
                    ui.colored_label(egui::Color32::LIGHT_RED, &self.mpv_error);
                    ui.label("确认 mpv.exe 和本程序在同一文件夹，或在下面填 mpv.exe 的完整路径。");
                }
                ui.horizontal(|ui| {
                    ui.label("mpv 路径：");
                    ui.text_edit_singleline(&mut self.mpv_path_edit);
                    if ui.button("浏览").clicked() {
                        if let Some(f) = rfd::FileDialog::new().pick_file() {
                            self.mpv_path_edit = f.to_string_lossy().to_string();
                        }
                    }
                    if ui.button("保存并重启").clicked() {
                        self.saved.mpv_path = self.mpv_path_edit.clone();
                        store_saved(&self.saved);
                        self.mpv = None;
                        self.start_mpv();
                        if self.mpv.is_some() {
                            self.show_mpv_settings = false;
                        }
                    }
                    if ui.button("关闭").clicked() {
                        self.show_mpv_settings = false;
                    }
                });
            });
        }

        // 右侧播放列表（全屏自动隐藏时一并藏，开关状态保留）
        if self.show_playlist && chrome {
            egui::SidePanel::right("playlist")
                .default_width(280.0)
                .width_range(180.0..=420.0)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading(format!("播放列表（{}）", self.playlist.len()));
                        if ui.small_button("添加文件").clicked() {
                            if let Some(files) = rfd::FileDialog::new()
                                .add_filter("媒体", MEDIA_EXTS)
                                .pick_files()
                            {
                                self.add_files(files, false);
                            }
                        }
                        if ui.small_button("清空").clicked() {
                            self.playlist.clear();
                            self.current = None;
                        }
                    });
                    ui.separator();
                    let mut to_play: Option<usize> = None;
                    let mut to_remove: Option<usize> = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (i, p) in self.playlist.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let name =
                                    p.file_name().unwrap_or_default().to_string_lossy();
                                let mark = if Some(i) == self.current { "▶ " } else { "" };
                                let resp = ui.selectable_label(
                                    Some(i) == self.current,
                                    format!("{mark}{}. {name}", i + 1),
                                );
                                if resp.double_clicked() {
                                    to_play = Some(i);
                                }
                                if ui.small_button("✕").clicked() {
                                    to_remove = Some(i);
                                }
                            });
                        }
                        if self.playlist.is_empty() {
                            ui.label("把视频拖进来，或点「添加文件」。\n双击列表项播放。");
                        }
                    });
                    if let Some(i) = to_play {
                        self.play_index(i);
                    }
                    if let Some(i) = to_remove {
                        self.playlist.remove(i);
                        match self.current {
                            Some(c) if c == i => self.current = None,
                            Some(c) if c > i => self.current = Some(c - 1),
                            _ => {}
                        }
                    }
                });
        }

        // 底部控制条（全屏鼠标静止 2.5 秒后隐藏，视频区随之占满）
        if chrome {
        egui::TopBottomPanel::bottom("controls").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(fmt_time(self.seek_drag.unwrap_or(self.time_pos)));
                let mut pos = self.seek_drag.unwrap_or(self.time_pos);
                let dur = self.duration.max(1.0);
                ui.spacing_mut().slider_width =
                    (ui.available_width() - 70.0).max(80.0);
                let resp = ui.add(egui::Slider::new(&mut pos, 0.0..=dur).show_value(false));
                if resp.dragged() {
                    self.seek_drag = Some(pos);
                }
                if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                    self.cmd(json!(["seek", pos, "absolute"]));
                    self.seek_drag = None;
                }
                ui.label(fmt_time(self.duration));
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("打开").clicked() {
                    self.open_dialog();
                }
                if ui.button("上个").on_hover_text("上一个 (PageUp)").clicked() {
                    self.do_ui_action(UiAction::Prev, ctx);
                }
                let play_label = if self.paused { "▶ 播放" } else { "⏸ 暂停" };
                if ui.button(play_label).on_hover_text("空格").clicked() {
                    self.cmd(json!(["cycle", "pause"]));
                }
                if ui.button("下个").on_hover_text("下一个 (PageDown)").clicked() {
                    self.do_ui_action(UiAction::Next, ctx);
                }
                if ui.button("停止").on_hover_text("停止 (F4)").clicked() {
                    self.cmd(json!(["stop"]));
                }
                ui.separator();
                if ui.button(if self.muted { "静音✓" } else { "静音" }).clicked() {
                    self.cmd(json!(["cycle", "mute"]));
                }
                let mut vol = self.volume;
                ui.spacing_mut().slider_width = 90.0;
                if ui
                    .add(egui::Slider::new(&mut vol, 0.0..=130.0).show_value(false))
                    .changed()
                {
                    self.cmd(json!(["set_property", "volume", vol]));
                }
                ui.label(format!("{:.0}%", self.volume));
                ui.separator();
                ui.label(format!("{:.2}x", self.speed));
                for s in [0.5, 1.0, 1.5, 2.0] {
                    if ui.small_button(format!("{s}")).clicked() {
                        self.cmd(json!(["set_property", "speed", s]));
                    }
                }
                ui.separator();
                if let (Some(a), Some(b)) = (self.ab_a, self.ab_b) {
                    ui.label(format!("A-B {}→{}", fmt_time(a), fmt_time(b)));
                }
                if ui.button("截图").on_hover_text("Ctrl+E").clicked() {
                    self.do_menu_action(MenuAction::Screenshot, ctx);
                }
                if ui
                    .button(if self.show_playlist { "列表✓" } else { "列表" })
                    .on_hover_text("播放列表 (F6)")
                    .clicked()
                {
                    self.do_menu_action(MenuAction::Playlist, ctx);
                }
                if ui.button("⛶ 全屏").on_hover_text("Enter / 双击画面").clicked() {
                    toggle_fullscreen(ctx);
                }
                ui.separator();
                ui.label(&self.status);
            });
            ui.add_space(2.0);
        });
        }

        // 中央视频区：占位矩形，mpv 子窗口盖在上面
        let mut menu_action: Option<MenuAction> = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(egui::Color32::BLACK))
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                self.video_rect = rect;
                let resp = ui.allocate_rect(rect, egui::Sense::click());
                if self.idle || self.mpv.is_none() {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        if self.mpv.is_none() {
                            "mpv 没启动，看上面的提示"
                        } else {
                            "把视频拖进来就能播\n\n空格 播放/暂停 · ←/→ 快退快进 · Enter 全屏\n右键菜单 · F6 播放列表 · F3 打开文件"
                        },
                        egui::FontId::proportional(20.0),
                        egui::Color32::from_gray(170),
                    );
                }
                if resp.double_clicked() {
                    toggle_fullscreen(ctx);
                }
                let snap = self.snapshot();
                resp.context_menu(|ui| {
                    menu_ui(ui, &snap, &mut menu_action);
                });
            });
        if let Some(act) = menu_action {
            self.do_menu_action(act, ctx);
        }

        // 视频子窗口定位/显隐
        if let Some(host) = &mut self.host {
            let ppp = ctx.pixels_per_point();
            let r = self.video_rect;
            host.set_rect(
                (r.min.x * ppp) as i32,
                (r.min.y * ppp) as i32,
                (r.width() * ppp) as i32,
                (r.height() * ppp) as i32,
            );
            host.set_visible(!self.idle && self.mpv.is_some());
        }

        // 右键菜单（独立置顶小窗口，避免被视频子窗口盖住）
        if let Some((pos, snap)) = self.menu.clone() {
            let mut act: Option<MenuAction> = None;
            let builder = egui::ViewportBuilder::default()
                .with_title("菜单")
                .with_position(pos)
                .with_inner_size([270.0, 560.0])
                .with_decorations(false)
                .with_resizable(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop);
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("rpp-menu"),
                builder,
                |ctx, _class| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            menu_ui(ui, &snap, &mut act);
                        });
                    });
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        act = Some(MenuAction::Close);
                    }
                },
            );
            if let Some(act) = act {
                self.menu = None;
                self.do_menu_action(act, ctx);
            }
        }

        // 网址 / 跳转对话框（同为独立小窗口）
        if self.dialog.is_some() {
            let mut result: Option<Option<String>> = None; // Some(Some)=确定 Some(None)=取消
            let (title, hint) = match &self.dialog {
                Some(Dialog::Url(_)) => ("打开网址", "粘贴视频网址或直播流地址，回车播放"),
                _ => ("跳到时间", "输入时间，如 12:34 或 1:02:03，回车跳转"),
            };
            let builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size([420.0, 130.0])
                .with_resizable(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop);
            let dialog = &mut self.dialog;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("rpp-dialog"),
                builder,
                |ctx, _class| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label(hint);
                        let text = match dialog {
                            Some(Dialog::Url(s)) => s,
                            Some(Dialog::Goto(s)) => s,
                            None => return,
                        };
                        let resp = ui.text_edit_singleline(text);
                        resp.request_focus();
                        ui.horizontal(|ui| {
                            if ui.button("确定").clicked()
                                || ctx.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                result = Some(Some(text.clone()));
                            }
                            if ui.button("取消").clicked()
                                || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                result = Some(None);
                            }
                        });
                    });
                },
            );
            if let Some(res) = result {
                let dlg = self.dialog.take();
                if let (Some(text), Some(dlg)) = (res, dlg) {
                    match dlg {
                        Dialog::Url(_) => {
                            if !text.trim().is_empty() {
                                self.play_url(text.trim());
                            }
                        }
                        Dialog::Goto(_) => {
                            if let Some(sec) = parse_time(&text) {
                                self.cmd(json!(["seek", sec, "absolute"]));
                            } else {
                                self.status = "时间格式不对，如 12:34".into();
                            }
                        }
                    }
                }
            }
        }
    }
}

impl App {
    fn handle_keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let (pressed, ctrl, shift, alt) = ctx.input(|i| {
            let keys = [
                Key::Space, Key::ArrowRight, Key::ArrowLeft, Key::ArrowUp, Key::ArrowDown,
                Key::Enter, Key::F6, Key::F3, Key::F4, Key::PageUp, Key::PageDown, Key::D,
                Key::F, Key::X, Key::C, Key::Z, Key::OpenBracket, Key::CloseBracket,
                Key::Backslash, Key::Comma, Key::Period, Key::Slash, Key::M, Key::Tab,
                Key::E, Key::U, Key::G, Key::Backspace, Key::H, Key::O, Key::Escape,
            ];
            let pressed: Vec<Key> =
                keys.iter().copied().filter(|k| i.key_pressed(*k)).collect();
            (pressed, i.modifiers.ctrl, i.modifiers.shift, i.modifiers.alt)
        });
        for key in pressed {
            match key {
                Key::Space => self.cmd(json!(["cycle", "pause"])),
                Key::ArrowRight => {
                    let step = if ctrl && alt { 300 } else if shift { 60 } else if ctrl { 30 } else { 5 };
                    self.cmd(json!(["seek", step, "relative"]));
                }
                Key::ArrowLeft => {
                    let step = if ctrl && alt { 300 } else if shift { 60 } else if ctrl { 30 } else { 5 };
                    self.cmd(json!(["seek", -step, "relative"]));
                }
                Key::ArrowUp => self.cmd(json!(["add", "volume", 5])),
                Key::ArrowDown => self.cmd(json!(["add", "volume", -5])),
                Key::Enter => toggle_fullscreen(ctx),
                Key::F6 => self.do_menu_action(MenuAction::Playlist, ctx),
                Key::F3 => self.open_dialog(),
                Key::F4 => self.cmd(json!(["stop"])),
                Key::PageUp => self.do_ui_action(UiAction::Prev, ctx),
                Key::PageDown => self.do_ui_action(UiAction::Next, ctx),
                Key::D => self.cmd(json!(["frame-back-step"])),
                Key::F => self.cmd(json!(["frame-step"])),
                Key::X => self.cmd(json!(["multiply", "speed", 0.9])),
                Key::C if ctrl => {} // 复制帧未实现，留空避免误触
                Key::C => self.cmd(json!(["multiply", "speed", 1.1])),
                Key::Z if ctrl => {}
                Key::Z => self.cmd(json!(["set_property", "speed", 1.0])),
                Key::OpenBracket => {
                    self.cmd(json!(["set_property", "ab-loop-a", self.time_pos]))
                }
                Key::CloseBracket => {
                    self.cmd(json!(["set_property", "ab-loop-b", self.time_pos]))
                }
                Key::Backslash => self.do_menu_action(MenuAction::AbClear, ctx),
                Key::Comma => self.cmd(json!(["add", "sub-delay", -0.5])),
                Key::Period => self.cmd(json!(["add", "sub-delay", 0.5])),
                Key::Slash => self.cmd(json!(["set_property", "sub-delay", 0])),
                Key::M => self.cmd(json!(["cycle", "mute"])),
                Key::Tab => self.show_info(),
                Key::E if ctrl => self.do_menu_action(MenuAction::Screenshot, ctx),
                Key::U if ctrl => self.dialog = Some(Dialog::Url(String::new())),
                Key::G => self.dialog = Some(Dialog::Goto(String::new())),
                Key::Backspace => self.cmd(json!(["seek", 0, "absolute"])),
                Key::H if alt => self.cmd(json!(["cycle", "sub-visibility"])),
                Key::O if alt => self.do_menu_action(MenuAction::SubOpen, ctx),
                Key::Escape => self.do_ui_action(UiAction::Esc, ctx),
                _ => {}
            }
        }
    }
}

fn install_cjk_font(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert("cjk".into(), egui::FontData::from_owned(bytes));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().insert(0, "cjk".into());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}

fn main() -> eframe::Result<()> {
    // 命令行传文件（文件关联打开）：非选项参数都当媒体文件
    let initial_files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| !p.to_string_lossy().starts_with('-'))
        .collect();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([720.0, 450.0])
            .with_title("RustPotPlayer"),
        ..Default::default()
    };
    eframe::run_native(
        "RustPotPlayer",
        options,
        Box::new(move |cc| {
            install_cjk_font(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(App::new(initial_files)))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_fmt_parse() {
        assert_eq!(fmt_time(0.0), "00:00");
        assert_eq!(fmt_time(65.0), "01:05");
        assert_eq!(fmt_time(3725.0), "1:02:05");
        assert_eq!(parse_time("12:34"), Some(754.0));
        assert_eq!(parse_time("1:02:03"), Some(3723.0));
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("abc"), None);
    }
    #[test]
    fn autohide_rules() {
        let still = AUTOHIDE_DELAY + Duration::from_millis(100);
        let fresh = Duration::from_millis(100);
        // 非全屏常显
        assert!(chrome_visible(false, false, still));
        // 全屏播放中、鼠标刚动过：显示；静止超 2.5s：隐藏
        assert!(chrome_visible(true, false, fresh));
        assert!(!chrome_visible(true, false, still));
        assert!(chrome_visible(true, false, AUTOHIDE_DELAY - Duration::from_millis(1)));
        // 暂停/拖进度/菜单打开等 hold：全屏也不隐藏
        assert!(chrome_visible(true, true, still));
    }
    #[test]
    fn mouse_move_threshold() {
        let a = egui::pos2(100.0, 100.0);
        assert!(!mouse_moved_enough(a, egui::pos2(101.0, 101.0))); // 抖动不算
        assert!(mouse_moved_enough(a, egui::pos2(110.0, 100.0)));
    }
    #[test]
    fn ext_classify() {
        assert!(is_media(&PathBuf::from("a.MKV")));
        assert!(!is_media(&PathBuf::from("a.srt")));
        assert!(is_subtitle(&PathBuf::from("a.ass")));
    }
}
