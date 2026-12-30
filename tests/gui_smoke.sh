#!/bin/bash
# GUI 冒烟测试：在 Xvfb 里启动 RustPotPlayer 并传入测试视频，
# 验证单窗口嵌入（mpv --wid）与出画，截图存 testdata/gui-smoke.png。
# 需要: Xvfb, mpv, ffmpeg（截图用 x11grab），先 cargo build。
set -u
cd "$(dirname "$0")/.."
BIN=target/debug/rust-potplayer
[ -x "$BIN" ] || BIN=target/release/rust-potplayer
export RUST_POTPLAYER_DEBUG=1
Xvfb :99 -screen 0 1400x900x24 &
XVFB=$!
sleep 1
export DISPLAY=:99
T0=$(date +%s%3N)
"$BIN" testdata/test-720p.mp4 > testdata/gui-smoke.log 2>&1 &
APP=$!
sleep 6
T1=$(date +%s%3N)
echo "app+mpv 启动后运行 $((T1-T0))ms，进程状态:"
ps -o pid,etime,cmd -p $APP
pgrep -a mpv | head -2
ffmpeg -y -v error -f x11grab -video_size 1400x900 -i :99 -frames:v 1 testdata/gui-smoke.png \
  && echo "截图: testdata/gui-smoke.png"
cat testdata/gui-smoke.log
kill $APP 2>/dev/null
sleep 1
pkill -f "rust-potplayer-" 2>/dev/null
kill $XVFB 2>/dev/null
echo done
