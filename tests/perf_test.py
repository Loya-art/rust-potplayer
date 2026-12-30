#!/usr/bin/env python3
"""RustPotPlayer 响应速度实测（VM/Linux）。

用与程序相同的 mpv JSON IPC 协议测：
  1. mpv 启动 -> IPC 就绪
  2. loadfile -> file-loaded（打开文件到出画的引擎侧耗时）
  3. seek -> seek 完成事件
  4. 倍速切换 -> 属性确认
  5. 暂停切换 -> 属性确认
每项多次取中位数。需要 mpv、ffmpeg 在 PATH。
用法: python3 tests/perf_test.py [次数]
"""
import json
import os
import socket
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
VIDEO = os.path.join(ROOT, "testdata", "test-720p.mp4")


def make_video():
    if os.path.exists(VIDEO):
        return
    os.makedirs(os.path.dirname(VIDEO), exist_ok=True)
    subprocess.run(
        ["ffmpeg", "-y", "-f", "lavfi",
         "-i", "testsrc2=size=1280x720:rate=30:duration=30",
         "-f", "lavfi", "-i", "sine=frequency=440:duration=30",
         "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
         "-c:a", "aac", "-shortest", VIDEO],
        check=True, capture_output=True)


class Mpv:
    def __init__(self):
        self.sock_path = os.path.join(tempfile.mkdtemp(), "mpv.sock")
        t0 = time.perf_counter()
        self.proc = subprocess.Popen(
            ["mpv", "--idle=yes", "--vo=null", "--ao=null",
             "--input-default-bindings=no",
             f"--input-ipc-server={self.sock_path}"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL)
        self.sock = socket.socket(socket.AF_UNIX)
        while True:
            try:
                self.sock.connect(self.sock_path)
                break
            except OSError:
                if time.perf_counter() - t0 > 10:
                    raise RuntimeError("mpv IPC 连接超时")
                time.sleep(0.005)
        self.start_ms = (time.perf_counter() - t0) * 1000
        self.f = self.sock.makefile("rwb", buffering=0)
        self.next_id = 1
        self.events = []

    def cmd(self, *args):
        rid = self.next_id
        self.next_id += 1
        self.f.write((json.dumps({"command": list(args), "request_id": rid}) + "\n").encode())
        return rid

    def wait(self, pred, timeout=10):
        """等满足 pred(msg) 的消息，返回耗时 ms（从调用时起）。"""
        t0 = time.perf_counter()
        while time.perf_counter() - t0 < timeout:
            line = self.f.readline()
            if not line:
                break
            msg = json.loads(line)
            if pred(msg):
                return (time.perf_counter() - t0) * 1000
        raise RuntimeError("等待超时")

    def wait_reply(self, rid):
        return self.wait(lambda m: m.get("request_id") == rid)

    def close(self):
        try:
            self.cmd("quit")
            self.proc.wait(timeout=5)
        except Exception:
            self.proc.kill()


def one_run():
    m = Mpv()
    out = {"mpv启动→IPC就绪": m.start_ms}
    m.cmd("loadfile", VIDEO, "replace")
    out["打开文件→file-loaded"] = m.wait(lambda x: x.get("event") == "file-loaded")
    # 等播放推进一点再 seek
    time.sleep(0.3)
    m.cmd("seek", 15, "absolute")
    out["seek到15s→完成"] = m.wait(lambda x: x.get("event") == "playback-restart")
    rid = m.cmd("set_property", "speed", 2.0)
    out["倍速切换→确认"] = m.wait_reply(rid)
    rid = m.cmd("cycle", "pause")
    out["暂停切换→确认"] = m.wait_reply(rid)
    rid = m.cmd("get_property", "time-pos")
    out["属性查询往返"] = m.wait_reply(rid)
    m.close()
    return out


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 5
    make_video()
    ver = subprocess.run(["mpv", "--version"], capture_output=True, text=True)
    print(ver.stdout.splitlines()[0])
    print(f"测试视频: {VIDEO} (1280x720 h264+aac 30s), 跑 {n} 次取中位数")
    runs = [one_run() for _ in range(n)]
    for key in runs[0]:
        vals = [r[key] for r in runs]
        print(f"{key:24s} 中位数 {statistics.median(vals):7.1f} ms   "
              f"范围 {min(vals):.1f}–{max(vals):.1f} ms")
    print("注: vo=null 无画面渲染；真实出画还含解码首帧+渲染，见 GUI 冒烟测试日志。")


if __name__ == "__main__":
    main()
