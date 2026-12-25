#!/usr/bin/env python3
"""FW Deck: a local web app for serial monitoring and firmware flashing."""

import argparse
import collections
import json
import math
import os
import queue
import re
import secrets
import shlex
import signal
import subprocess
import sys
import threading
import time
import uuid
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

import analyze
import autoreply
import chips
import ota
import production
import project
import sizes

try:
    import serial
    from serial.tools import list_ports
except ImportError:
    sys.exit("Thiếu pyserial. Chạy: python3 -m pip install pyserial")

ROOT = os.path.dirname(os.path.abspath(__file__))
STATIC = os.path.join(ROOT, "static")
DATA = os.path.join(ROOT, "data")
UPLOADS = os.path.join(DATA, "uploads")
PRESETS = os.path.join(DATA, "presets.json")
MAX_UPLOAD = 64 * 1024 * 1024
TOKEN = secrets.token_urlsafe(24)

clients = set()
clients_lock = threading.Lock()
history = collections.defaultdict(lambda: collections.deque(maxlen=500))
sessions = {}
sessions_lock = threading.Lock()
jobs = {}
jobs_lock = threading.Lock()
uploads = {}
SIZES = os.path.join(DATA, "sizes.json")
auto_reply = autoreply.AutoReply(os.path.join(DATA, "autoreply.json"))


def publish(channel, text, kind="line"):
    event = {"channel": channel, "kind": kind, "text": text, "time": time.time()}
    with clients_lock:
        if kind == "line":
            history[channel].append(event)
        for client in clients:
            try:
                client.put_nowait(event)
            except queue.Full:
                pass


# ------------------------------------------------------------------- serial

def received(session, port, line):
    """Show one line from a device, then answer it if a rule matches."""
    publish(port, line)
    replies, notices = auto_reply.match(port, line)
    for reply in replies:
        publish(port, f"🤖 Tự gửi: {reply}", "status")
        try:
            session.write(reply + "\r\n")
        except (OSError, serial.SerialException) as error:
            publish(port, f"Không gửi được: {error}", "status")
    for notice in notices:
        publish(port, "🤖 " + notice, "status")

DEMO_LINES = [
    "rst:0x1 (POWERON_RESET),boot:0x13 (SPI_FAST_FLASH_BOOT)",
    "I (312) boot: ESP-IDF v5.3 2nd stage bootloader",
    "I (528) wifi: connecting to AP...",
    "D (601) wifi: scan done, 7 networks found",
    "W (1840) wifi: weak signal, rssi=-83",
    "I (2210) wifi: got ip 192.168.1.42",
    "\x1b[0;32mI (2500) sensor: temp=27.4C hum=61%\x1b[0m",
    "<inf> bt_hci_core: HW Platform: Nordic Semiconductor",
    "<wrn> bt_att: Unhandled ATT code 0x1d",
    "E (4021) i2c: transaction timeout on addr 0x44",
    "Guru Meditation Error: Core  0 panic'ed (LoadProhibited). Exception was unhandled.",
    "Backtrace: 0x400d1a2c:0x3ffb4f10 0x400d1b77:0x3ffb4f30",
]


class DemoSession:
    """Fake device so the UI can be tried without hardware."""

    def __init__(self):
        self.baud = 115200
        self.stop = threading.Event()
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        index = 0
        while not self.stop.wait(0.7):
            received(self, "demo", DEMO_LINES[index % len(DEMO_LINES)])
            # A slowly changing reading, so the plot has something to draw.
            received(self, "demo", f"I ({index * 700}) sensor: temp={27 + 4 * math.sin(index / 5):.1f} "
                                   f"hum={60 + 8 * math.cos(index / 7):.1f}")
            index += 1

    def write(self, data):
        publish("demo", f"I (0) demo: received {data!r}")

    def reset(self):
        publish("demo", DEMO_LINES[0])

    def close(self):
        self.stop.set()


class SerialSession:
    def __init__(self, port, baud):
        self.port, self.baud = port, baud
        self.stop = threading.Event()
        self.handle = self._open()
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def _open(self):
        handle = serial.Serial()
        handle.port, handle.baudrate, handle.timeout = self.port, self.baud, 0.1
        # Keep DTR/RTS low so opening the monitor does not reset the board.
        handle.dtr = False
        handle.rts = False
        handle.open()
        return handle

    def run(self):
        buffer = b""
        last = time.time()
        while not self.stop.is_set():
            try:
                chunk = self.handle.read(self.handle.in_waiting or 1)
            except (OSError, serial.SerialException):
                if self.stop.is_set():
                    break
                publish(self.port, "Mất kết nối, đang chờ thiết bị cắm lại…", "status")
                self._reconnect()
                continue
            if chunk:
                buffer += chunk
                last = time.time()
                while b"\n" in buffer:
                    line, buffer = buffer.split(b"\n", 1)
                    received(self, self.port, line.decode("utf-8", "replace").rstrip("\r"))
            if buffer and (time.time() - last > 0.3 or len(buffer) > 4096):
                received(self, self.port, buffer.decode("utf-8", "replace").rstrip("\r"))
                buffer = b""

    def _reconnect(self):
        try:
            self.handle.close()
        except OSError:
            pass
        while not self.stop.wait(1):
            try:
                self.handle = self._open()
                publish(self.port, "Đã kết nối lại", "status")
                return
            except (OSError, serial.SerialException):
                pass

    def write(self, data):
        self.handle.write(data.encode())

    def reset(self):
        self.handle.dtr = False
        self.handle.rts = True
        time.sleep(0.1)
        self.handle.rts = False

    def close(self):
        self.stop.set()
        self.thread.join(timeout=2)
        try:
            self.handle.close()
        except OSError:
            pass


def open_serial(port, baud):
    with sessions_lock:
        current = sessions.get(port)
        if current and current.baud == baud:
            return
        if current:
            current.close()
            del sessions[port]
        sessions[port] = DemoSession() if port == "demo" else SerialSession(port, baud)
    publish(port, f"Đã mở {port} @ {baud}", "status")


def close_serial(port):
    with sessions_lock:
        session = sessions.pop(port, None)
    if session:
        session.close()
        publish(port, f"Đã đóng {port}", "status")
    return session


def get_session(port):
    session = sessions.get(port)
    if not session:
        raise ValueError("Cổng chưa mở")
    return session


KNOWN_USB = {
    0x303A: "Espressif (USB native)",
    0x10C4: "CP210x (thường là board ESP)",
    0x1A86: "CH340 (thường là board ESP/Arduino)",
    0x0403: "FTDI",
    0x1366: "SEGGER J-Link (nRF DK)",
    0x0483: "STMicroelectronics (ST-Link)",
    0x1915: "Nordic Semiconductor",
    0x2E8A: "Raspberry Pi RP2040",
    0x239A: "Adafruit",
}


def port_owner(port):
    """Name the other process that holds the port, if any."""
    try:
        out = subprocess.run(["lsof", "-F", "pc", port], capture_output=True, text=True, timeout=3).stdout
    except (OSError, subprocess.TimeoutExpired):
        return None
    pid = None
    for line in out.splitlines():
        if line.startswith("p"):
            pid = int(line[1:])
        elif line.startswith("c") and pid != os.getpid():
            return f"{line[1:]} (PID {pid})"
    return None


def scan_ports():
    found = []
    for info in list_ports.comports():
        usb = info.vid is not None
        if sys.platform == "darwin" and not usb:
            continue  # Bluetooth and debug consoles are noise.
        label = KNOWN_USB.get(info.vid) or info.product or info.description
        found.append({"port": info.device, "label": label, "usb": usb,
                      "id": f"{info.vid:04x}:{info.pid:04x}" if usb else "",
                      "open": info.device in sessions, "owner": port_owner(info.device)})
    found.append({"port": "demo", "label": "Thiết bị giả lập (thử giao diện)",
                  "usb": False, "id": "", "open": "demo" in sessions, "owner": None})
    return found


# --------------------------------------------------------------------- jobs

def run_job(channel, commands, shell=False, port=None, hide=""):
    """Run commands in order and stream output. Frees `port` while running."""
    with jobs_lock:
        if channel in jobs:
            raise ValueError("Đang có lệnh chạy ở khung này")
        job = jobs[channel] = {"process": None, "cancelled": False}

    def work():
        released = None
        ok = False
        started = time.time()
        try:
            if port and port in sessions:
                released = close_serial(port).baud
                publish(channel, f"Tạm đóng monitor {port} để nạp", "status")
            for command in commands:
                if job["cancelled"]:
                    break
                shown = command if shell else shlex.join(command)
                if hide:
                    shown = shown.replace(shlex.quote(hide), "****").replace(hide, "****")
                publish(channel, "$ " + shown, "cmd")
                process = subprocess.Popen(
                    command, shell=shell, stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                    start_new_session=True, cwd=os.path.expanduser("~"),
                    env={**os.environ, "PYTHONUNBUFFERED": "1"})
                job["process"] = process
                buffer = b""
                while True:
                    chunk = os.read(process.stdout.fileno(), 4096)
                    if not chunk:
                        break
                    parts = re.split(rb"[\r\n]+", buffer + chunk)
                    buffer = parts.pop()
                    for part in parts:
                        if part:
                            publish(channel, part.decode("utf-8", "replace"))
                if buffer:
                    publish(channel, buffer.decode("utf-8", "replace"))
                if process.wait() != 0:
                    publish(channel, f"✗ Lỗi (exit {process.returncode}) sau {time.time() - started:.1f}s", "fail")
                    break
            else:
                ok = True
                publish(channel, f"✓ Xong trong {time.time() - started:.1f}s", "ok")
        except OSError as error:
            publish(channel, f"✗ {error}", "fail")
        finally:
            with jobs_lock:
                jobs.pop(channel, None)
            publish(channel, "ok" if ok else "fail", "done")
            if released:
                time.sleep(1)  # Native USB ports need a moment to come back.
                try:
                    open_serial(port, released)
                except (OSError, serial.SerialException) as error:
                    publish(port, f"Không mở lại được monitor: {error}", "status")

    threading.Thread(target=work, daemon=True).start()


def stop_job(channel):
    job = jobs.get(channel)
    if not job:
        return
    job["cancelled"] = True
    process = job["process"]
    if process and process.poll() is None:
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass


# --------------------------------------------------------------- production

def usb_ports():
    return {p.device: p.vid for p in list_ports.comports() if p.vid is not None}


batch = production.Batch(DATA, usb_ports, close_serial,
                         lambda text, kind: publish("production", text, kind))


# ------------------------------------------------------------------ presets

DEFAULT_PRESETS = [
    {"name": "Liệt kê cổng serial", "command": "ls -l /dev/cu.*"},
    {"name": "Ai đang giữ cổng", "command": "lsof {port}"},
    {"name": "ESP: đọc chip + flash", "command": "esptool.py --port {port} flash_id"},
    {"name": "PlatformIO: build", "command": "cd {dir} && pio run"},
    {"name": "PlatformIO: build + upload", "command": "cd {dir} && pio run -t upload --upload-port {port}"},
    {"name": "ESP-IDF: build", "command": "cd {dir} && . $HOME/esp/esp-idf/export.sh && idf.py build"},
    {"name": "Zephyr: build nRF52840 DK", "command": "cd {dir} && west build -b nrf52840dk/nrf52840"},
    {"name": "Tìm debugger đang cắm", "command": "pyocd list"},
]


def load_presets():
    try:
        with open(PRESETS) as handle:
            return json.load(handle)
    except (OSError, ValueError):
        return DEFAULT_PRESETS


def save_presets(items):
    clean = [{"name": str(i["name"]), "command": str(i["command"])} for i in items]
    with open(PRESETS, "w") as handle:
        json.dump(clean, handle, ensure_ascii=False, indent=2)


def fill_preset(command, port, directory):
    values = {"{port}": port, "{dir}": os.path.expanduser(directory) if directory else ""}
    for key, value in values.items():
        if key in command:
            if not value:
                raise ValueError("Lệnh này cần " + ("chọn cổng" if key == "{port}" else "nhập thư mục project"))
            command = command.replace(key, shlex.quote(value))
    return command


# --------------------------------------------------------------------- HTTP

def flash_files(body):
    files = []
    for item in body.get("files", []):
        stored = uploads.get(item["id"])
        if not stored:
            raise ValueError("File không còn trên server, hãy thêm lại")
        files.append({**stored, "address": item.get("address", "")})
    return files


def flash_commands(body):
    return chips.build_commands(
        body["chip"], body["method"], body["action"], body.get("port"),
        flash_files(body), body.get("baud", 460800))


def elf_path(file_id):
    if not file_id:
        return None
    if file_id not in uploads:
        raise ValueError("File không còn trên server, hãy thêm lại")
    return uploads[file_id]["path"]


def api_chips(_):
    return {
        "chips": {k: {**v, "templates": chips.layout_templates(k)} for k, v in chips.CHIPS.items()},
        "methods": {k: {"label": m[0], "installed": bool(chips.find_tool(m[1])), "hint": m[2]}
                    for k, m in chips.METHODS.items()},
    }


def api_serial_open(body):
    port = body["port"]
    if port != "demo" and port not in [p.device for p in list_ports.comports()]:
        raise ValueError("Không tìm thấy cổng " + port)
    owner = None if port == "demo" else port_owner(port)
    if owner:
        raise ValueError(f"Cổng đang bị {owner} giữ. Đóng chương trình đó rồi thử lại.")
    open_serial(port, int(body["baud"]))
    return {}


def api_serial_close(body):
    close_serial(body["port"])
    return {}


def api_serial_send(body):
    get_session(body["port"]).write(body["data"])
    return {}


def api_serial_reset(body):
    get_session(body["port"]).reset()
    return {}


def api_flash_preview(body):
    # File warnings are useful even before a port or tool is ready.
    warnings = chips.check_files(body["chip"], flash_files(body))
    try:
        commands, problem = flash_commands(body), ""
    except ValueError as error:
        commands, problem = [], str(error)
    return {"commands": [shlex.join(c) for c in commands], "warnings": warnings, "problem": problem}


def api_flash_run(body):
    if batch.armed:
        raise ValueError("Đang nạp hàng loạt, hãy dừng trước")
    run_job("flash", flash_commands(body), port=body.get("port"))
    return {}


def api_command(body):
    command = fill_preset(body["command"], body.get("port"), body.get("dir"))
    run_job(body["channel"], [command], shell=True)
    return {}


def api_stop(body):
    stop_job(body["channel"])
    return {}


def api_presets_save(body):
    save_presets(body["presets"])
    return {}


def api_layout(body):
    parts = body["parts"]
    return {"errors": chips.validate_layout(body["chip"], parts),
            **chips.export_layout(body["chip"], parts)}


def api_decode(body):
    return {"report": analyze.decode_crash(body.get("text", ""), elf_path(body.get("elf")))}


def api_size(body):
    path = elf_path(body.get("elf"))
    if not path:
        raise ValueError("Thêm file .elf trước")
    return analyze.size_report(path)


def register_file(path):
    """Make a build output on disk usable by the flash and debug endpoints."""
    file_id = uuid.uuid4().hex[:10]
    uploads[file_id] = {"id": file_id, "name": os.path.basename(path), "path": path,
                        **analyze.inspect_file(path)}
    return uploads[file_id]


def api_project(body):
    info = project.detect(body.get("dir"), body.get("env"))
    info["files"] = [{**register_file(f["path"]), "address": f["address"]} for f in info["files"]]
    info["elf"] = register_file(info["elf"]) if info["elf"] else None
    return info


def api_pick_folder(_):
    if sys.platform != "darwin":
        raise ValueError("Hộp chọn thư mục chỉ có trên macOS, hãy dán đường dẫn")
    out = subprocess.run(
        ["osascript", "-e", 'POSIX path of (choose folder with prompt "Chọn thư mục project firmware")'],
        capture_output=True, text=True, timeout=300)
    return {"dir": out.stdout.strip().rstrip("/") if out.returncode == 0 else ""}


def api_autoreply_save(body):
    auto_reply.save(body["rules"])
    return {"rules": auto_reply.rules}


def api_size_history(body):
    path = elf_path(body.get("elf"))
    if not path:
        raise ValueError("Cần file .elf")
    return {"history": sizes.record(SIZES, body["dir"], path)}


def api_production_start(body):
    if jobs.get("flash"):
        raise ValueError("Đang nạp ở tab Nạp firmware")
    batch.start(body["chip"], body["method"], flash_files(body), body.get("baud", 460800))
    return batch.status()


def api_production_stop(_):
    batch.stop()
    return batch.status()


def api_production_next(_):
    batch.next()
    return batch.status()


def api_ota(body):
    action = body.get("action", "upload")
    path = elf_path(body.get("file")) if action == "upload" else None
    password = body.get("password", "")
    command = ota.build_command(body.get("method"), action, body.get("target"), path,
                                password, body.get("field") or "firmware", body.get("port") or 3232)
    run_job("ota", [command], hide=password)
    return {}


GET_ROUTES = {
    "/api/ports": lambda _: {"ports": scan_ports()},
    "/api/chips": api_chips,
    "/api/presets": lambda _: {"presets": load_presets()},
    "/api/autoreply": lambda _: {"rules": auto_reply.rules},
    "/api/production": lambda _: batch.status(),
    "/api/production/csv": lambda _: {"text": batch.csv_text()},
    "/api/ota": lambda _: {"methods": ota.METHODS, "available": ota.available()},
}
POST_ROUTES = {
    "/api/serial/open": api_serial_open,
    "/api/serial/close": api_serial_close,
    "/api/serial/send": api_serial_send,
    "/api/serial/reset": api_serial_reset,
    "/api/flash/preview": api_flash_preview,
    "/api/flash/run": api_flash_run,
    "/api/command": api_command,
    "/api/stop": api_stop,
    "/api/presets": api_presets_save,
    "/api/layout": api_layout,
    "/api/decode": api_decode,
    "/api/size": api_size,
    "/api/project": api_project,
    "/api/pick-folder": api_pick_folder,
    "/api/autoreply": api_autoreply_save,
    "/api/size/history": api_size_history,
    "/api/production/start": api_production_start,
    "/api/production/stop": api_production_stop,
    "/api/production/next": api_production_next,
    "/api/ota": api_ota,
    "/api/ota/discover": lambda _: {"hosts": ota.discover()},
}
CONTENT_TYPES = {".html": "text/html", ".js": "text/javascript", ".css": "text/css"}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def allowed_host(self):
        # Blocks DNS rebinding: a web page cannot reach us under its own name.
        port = self.server.server_address[1]
        return self.headers.get("Host") in (f"127.0.0.1:{port}", f"localhost:{port}")

    def reply(self, status, body, content_type="application/json"):
        if not isinstance(body, bytes):
            body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", content_type + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def authorized(self, query):
        given = self.headers.get("X-Token") or query.get("token", [""])[0]
        return secrets.compare_digest(given.encode(), TOKEN.encode())

    def do_GET(self):
        url = urlparse(self.path)
        query = parse_qs(url.query)
        if not self.allowed_host():
            return self.reply(403, {"error": "forbidden"})
        if url.path.startswith("/api/"):
            if not self.authorized(query):
                return self.reply(403, {"error": "Hãy tải lại trang"})
            if url.path == "/api/events":
                return self.stream()
            route = GET_ROUTES.get(url.path)
            if not route:
                return self.reply(404, {"error": "not found"})
            return self.reply(200, route(None))
        name = "index.html" if url.path == "/" else url.path.lstrip("/")
        if name not in os.listdir(STATIC):
            return self.reply(404, {"error": "not found"})
        with open(os.path.join(STATIC, name), "rb") as handle:
            body = handle.read()
        if name == "index.html":
            body = body.replace(b"__TOKEN__", TOKEN.encode())
        self.reply(200, body, CONTENT_TYPES.get(os.path.splitext(name)[1], "text/plain"))

    def do_POST(self):
        url = urlparse(self.path)
        if not self.allowed_host() or not self.authorized({}):
            return self.reply(403, {"error": "Hãy tải lại trang"})
        try:
            length = int(self.headers.get("Content-Length", 0))
            if length > MAX_UPLOAD:
                return self.reply(413, {"error": "File quá lớn (tối đa 64 MB)"})
            raw = self.rfile.read(length)
            if url.path == "/api/upload":
                return self.reply(200, self.save_upload(parse_qs(url.query), raw))
            route = POST_ROUTES.get(url.path)
            if not route:
                return self.reply(404, {"error": "not found"})
            self.reply(200, route(json.loads(raw or b"{}")))
        except (ValueError, KeyError, TypeError, OSError, subprocess.TimeoutExpired) as error:
            self.reply(400, {"error": str(error)})

    def save_upload(self, query, raw):
        name = re.sub(r"[^A-Za-z0-9._-]", "_", os.path.basename(query.get("name", ["fw.bin"])[0]))
        file_id = uuid.uuid4().hex[:10]
        folder = os.path.join(UPLOADS, file_id)
        os.makedirs(folder)
        path = os.path.join(folder, name)
        with open(path, "wb") as handle:
            handle.write(raw)
        uploads[file_id] = {"id": file_id, "name": name, "path": path, **analyze.inspect_file(path)}
        return uploads[file_id]

    def stream(self):
        client = queue.Queue(maxsize=5000)
        with clients_lock:
            backlog = [e for lines in history.values() for e in lines]
            clients.add(client)
        try:
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.send_event({"kind": "hello"})
            for event in sorted(backlog, key=lambda e: e["time"]):
                self.send_event(event)
            while True:
                try:
                    self.send_event(client.get(timeout=15))
                except queue.Empty:
                    self.wfile.write(b": ping\n\n")
                    self.wfile.flush()
        except OSError:
            pass
        finally:
            with clients_lock:
                clients.discard(client)

    def send_event(self, event):
        self.wfile.write(b"data: " + json.dumps(event).encode() + b"\n\n")
        self.wfile.flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--no-browser", action="store_true")
    args = parser.parse_args()
    os.makedirs(UPLOADS, exist_ok=True)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.daemon_threads = True
    url = f"http://127.0.0.1:{args.port}"
    print(f"FW Deck đang chạy tại {url}  (Ctrl+C để tắt)")
    if not args.no_browser:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        batch.stop()
        for channel in list(jobs):
            stop_job(channel)
        for port in list(sessions):
            close_serial(port)


if __name__ == "__main__":
    main()
