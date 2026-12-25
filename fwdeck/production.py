"""Production flashing: flash every board that gets plugged in and log it."""

import csv
import os
import re
import shutil
import subprocess
import threading
import time

import chips
from sizes import file_hash

# USB vendors used by ESP boards. Other devices are never flashed automatically.
ESP_VIDS = {0x303A, 0x10C4, 0x1A86, 0x0403}
FIELDS = ["time", "device_id", "port", "chip", "firmware", "sha256", "result", "seconds"]
UI_TIMEOUT = 15  # disarm when the page stops polling
GONE_AFTER = 3   # native USB drops for a moment on reset

STM_UID = {"stm32f1x": 0x1FFFF7E8, "stm32f4x": 0x1FFF7A10,
           "stm32g0x": 0x1FFF7590, "stm32l4x": 0x1FFF7590}


def id_command(chip_key, method, port):
    """Command that prints the unique ID of the connected chip, or None."""
    chip = chips.CHIPS[chip_key]
    if method == "esptool":
        return [chips.find_tool("esptool"), "--chip", chip_key, "--port", port, "read_mac"]
    if method == "nrfjprog" and chip["nrf_family"] == "NRF52":
        return [chips.find_tool("nrfjprog"), "-f", "NRF52", "--memrd", "0x10000060", "--n", "8"]
    if method == "openocd" and chip.get("openocd") in STM_UID:
        return [chips.find_tool("openocd"), "-f", "interface/stlink.cfg",
                "-f", f"target/{chip['openocd']}.cfg",
                "-c", f"init; reset halt; mdw {hex(STM_UID[chip['openocd']])} 3; reset run; exit"]
    return None


def parse_id(method, output):
    if method == "esptool":
        found = re.search(r"MAC:\s*((?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2})", output)
        return found.group(1).lower() if found else ""
    if method == "nrfjprog":
        found = re.search(r"0x10000060:\s*([0-9A-Fa-f]{8})\s+([0-9A-Fa-f]{8})", output)
    else:
        found = re.search(r"0x1ff[0-9a-f]{5}:\s*([0-9a-f]{8})\s+([0-9a-f]{8})\s+([0-9a-f]{8})", output)
    return "".join(found.groups()).upper() if found else ""


def run_command(command):
    try:
        out = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, timeout=180)
    except (OSError, subprocess.TimeoutExpired) as error:
        return 1, str(error)
    return out.returncode, out.stdout.decode("utf-8", "replace")


class Batch:
    def __init__(self, folder, list_ports, release_port, log, run=run_command):
        self.folder = folder
        self.list_ports = list_ports      # () -> {device: vid}
        self.release_port = release_port  # (device) -> None
        self.log = log                    # (text, kind) -> None
        self.run = run
        self.csv_path = os.path.join(folder, "production.csv")
        self.lock = threading.Lock()
        self.armed = False
        self.config = None
        self.rows = []
        self.busy = ""
        self.last_poll = 0
        self.wake = threading.Event()
        self.manual = False

    def start(self, chip_key, method, files, baud):
        if self.armed or self.busy:
            raise ValueError("Đợt nạp đang chạy")
        auto = method == "esptool"
        # Fails early on a missing tool or a wrong file type.
        chips.build_commands(chip_key, method, "flash", "/dev/check" if auto else None, files, baud)
        warnings = chips.check_files(chip_key, files)
        if warnings:
            raise ValueError("Sửa cảnh báo trước khi nạp hàng loạt: " + "; ".join(warnings))
        # Snapshot the firmware so a rebuild cannot change it halfway through.
        snapshot = os.path.join(self.folder, "batch", time.strftime("%Y%m%d-%H%M%S"))
        frozen = []
        for index, item in enumerate(files):
            os.makedirs(os.path.join(snapshot, str(index)), exist_ok=True)
            path = os.path.join(snapshot, str(index), item["name"])
            shutil.copyfile(item["path"], path)
            frozen.append({**item, "path": path})
        main = max(frozen, key=lambda f: f["size"])
        self.config = {"chip": chip_key, "method": method, "files": frozen, "baud": baud,
                       "auto": auto, "firmware": main["name"], "sha256": file_hash(main["path"])}
        self.rows = []
        self.manual = False
        self.armed = True
        self.last_poll = time.time()
        ignored = set(self.list_ports()) if auto else set()
        self.log("Bắt đầu. " + ("Cắm board vào để nạp. Board đang cắm sẵn được bỏ qua."
                                if auto else "Gắn debugger vào board rồi bấm “Nạp board này”."), "status")
        threading.Thread(target=self._loop, args=(ignored,), daemon=True).start()

    def stop(self, reason="Đã dừng"):
        if self.armed:
            self.armed = False
            self.wake.set()
            self.log(reason, "status")

    def next(self):
        if not self.armed or self.config["auto"]:
            raise ValueError("Chưa bắt đầu đợt nạp qua debugger")
        if self.busy:
            raise ValueError("Đang nạp board trước")
        self.manual = True
        self.wake.set()

    def status(self):
        self.last_poll = time.time()
        passed = sum(1 for r in self.rows if r["result"] == "PASS")
        return {"armed": self.armed, "busy": self.busy, "rows": self.rows[-100:],
                "passed": passed, "failed": len(self.rows) - passed,
                "auto": bool(self.config and self.config["auto"])}

    def _loop(self, seen):
        config = self.config
        missing = {}
        while self.armed and self.config is config:
            if time.time() - self.last_poll > UI_TIMEOUT:
                self.stop("Tự dừng vì trang FW Deck đã đóng")
                break
            if config["auto"]:
                present = self.list_ports()
                now = time.time()
                for device in list(seen):
                    if device in present:
                        missing.pop(device, None)
                    elif now - missing.setdefault(device, now) >= GONE_AFTER:
                        seen.discard(device)
                        missing.pop(device)
                for device, vid in sorted(present.items()):
                    if device not in seen and vid in ESP_VIDS and self.armed:
                        seen.add(device)
                        self.flash_one(device)
            elif self.manual:
                self.manual = False
                self.flash_one(None)
            self.wake.wait(1)
            self.wake.clear()

    def flash_one(self, port):
        config = self.config
        self.busy = port or "debugger"
        started = time.time()
        try:
            if port:
                self.release_port(port)
                time.sleep(1)
            device_id = ""
            command = id_command(config["chip"], config["method"], port)
            if command:
                code, output = self.run(command)
                device_id = parse_id(config["method"], output) if code == 0 else ""
            if device_id and any(r["device_id"] == device_id and r["result"] == "PASS" for r in self.rows):
                self.log(f"{device_id} đã nạp rồi, bỏ qua", "status")
                return
            self.log(f"Đang nạp {self.busy} {device_id}", "cmd")
            ok = True
            for command in chips.build_commands(config["chip"], config["method"], "flash",
                                                port, config["files"], config["baud"]):
                code, output = self.run(command)
                if code != 0:
                    ok = False
                    for line in output.strip().splitlines()[-8:]:
                        self.log(line, "line")
                    break
            self._record(device_id, port, "PASS" if ok else "FAIL", time.time() - started)
        except (OSError, ValueError) as error:
            self.log(str(error), "fail")
            self._record("", port, "FAIL", time.time() - started)
        finally:
            self.busy = ""

    def _record(self, device_id, port, result, seconds):
        row = {"time": time.strftime("%Y-%m-%d %H:%M:%S"), "device_id": device_id,
               "port": port or "", "chip": self.config["chip"],
               "firmware": self.config["firmware"], "sha256": self.config["sha256"],
               "result": result, "seconds": round(seconds, 1)}
        with self.lock:
            self.rows.append(row)
            fresh = not os.path.exists(self.csv_path)
            with open(self.csv_path, "a", newline="") as handle:
                writer = csv.DictWriter(handle, FIELDS)
                if fresh:
                    writer.writeheader()
                writer.writerow(row)
        mark = "✓ PASS" if result == "PASS" else "✗ FAIL"
        self.log(f"{mark} {device_id or port or ''} ({row['seconds']}s). Rút board ra, cắm board tiếp theo.",
                 "ok" if result == "PASS" else "fail")

    def csv_text(self):
        try:
            with open(self.csv_path) as handle:
                return handle.read()
        except OSError:
            return ",".join(FIELDS) + "\n"
