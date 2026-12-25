"""Over-the-air update commands: ArduinoOTA, HTTP upload, and MCUboot SMP."""

import glob
import os
import re
import subprocess
import sys
import tempfile
import time

import chips

METHODS = {
    "arduino": "WiFi: ArduinoOTA (ESP32 / ESP8266)",
    "http": "WiFi: HTTP upload (trang /update trên thiết bị)",
    "ble": "BLE: MCUboot SMP (nRF / Zephyr)",
    "udp": "WiFi/Ethernet: MCUboot SMP qua UDP",
}


def find_espota():
    pattern = f"{chips.HOME}/.platformio/packages/framework-arduinoespressif*/tools/espota.py"
    pattern_arduino = f"{chips.HOME}/Library/Arduino15/packages/esp32/hardware/esp32/*/tools/espota.py"
    found = sorted(glob.glob(pattern) + glob.glob(pattern_arduino))
    return found[-1] if found else None


def available():
    smp = bool(chips.find_tool("smpmgr"))
    return {
        "arduino": {"installed": bool(find_espota()), "hint": "Cài Arduino-ESP32 qua PlatformIO hoặc Arduino IDE"},
        "http": {"installed": bool(chips.find_tool("curl")), "hint": "Cần curl"},
        "ble": {"installed": smp, "hint": "pipx install smpmgr"},
        "udp": {"installed": smp, "hint": "pipx install smpmgr"},
    }


def _target(value, label):
    value = (value or "").strip()
    if not value or value.startswith("-") or not re.fullmatch(r"[\w.:\- ]+", value):
        raise ValueError(f"Nhập {label} hợp lệ")
    return value


def build_command(method, action, target, path, password="", field="firmware", port=3232):
    """Return the argv for one OTA operation."""
    if method not in METHODS:
        raise ValueError("Chọn cách OTA")
    if action == "upload" and not path:
        raise ValueError("Chọn file firmware")

    if method == "arduino":
        espota = find_espota()
        if not espota:
            raise ValueError("Không tìm thấy espota.py")
        if action != "upload":
            raise ValueError("ArduinoOTA chỉ hỗ trợ upload")
        command = [sys.executable, espota, "-i", _target(target, "địa chỉ IP"),
                   "-p", str(int(port)), "-f", path, "-r"]
        return command + (["-a", password] if password else [])

    if method == "http":
        url = (target or "").strip()
        if not re.match(r"https?://[^\s]+$", url):
            raise ValueError("Nhập URL dạng http://192.168.1.42/update")
        if action != "upload":
            raise ValueError("HTTP chỉ hỗ trợ upload")
        if not re.fullmatch(r"\w+", field or ""):
            raise ValueError("Tên field chỉ gồm chữ và số")
        if '"' in path:
            raise ValueError("Đường dẫn file không được chứa dấu nháy kép")
        command = [chips.find_tool("curl") or "curl", "--fail", "--show-error", "--progress-bar",
                   "--connect-timeout", "10"]
        if password:
            command += ["-u", password]
        return command + ["-F", f'{field}=@"{path}"', url]

    smpmgr = chips.find_tool("smpmgr")
    if not smpmgr:
        raise ValueError("Chưa cài smpmgr. Chạy: pipx install smpmgr")
    flag = "--ble" if method == "ble" else "--ip"
    head = [smpmgr, flag, _target(target, "tên hoặc địa chỉ BLE" if method == "ble" else "địa chỉ IP"),
            "--timeout", "10"]
    if action == "upload":
        # No --confirm: MCUboot reverts if the new image does not boot well.
        return head + ["upgrade", path]
    if action == "state":
        return head + ["image", "state-read"]
    if action == "confirm":
        return head + ["image", "state-write", "--confirm"]
    raise ValueError("Thao tác không hợp lệ")


def parse_browse(output):
    """Device names from `dns-sd -B` output."""
    names = []
    for line in output.splitlines():
        parts = line.split(None, 6)
        if len(parts) == 7 and parts[1] == "Add":
            names.append(parts[6].strip())
    return sorted(set(names))


def discover(seconds=3):
    """Find ArduinoOTA devices announced on the local network."""
    tool = chips.find_tool("dns-sd")
    if not tool:
        raise ValueError("Tìm thiết bị cần dns-sd (có sẵn trên macOS). Hãy nhập IP.")
    # dns-sd never exits by itself, so collect output for a moment and stop it.
    with tempfile.TemporaryFile("w+") as out:
        process = subprocess.Popen([tool, "-B", "_arduino._tcp", "local"],
                                   stdout=out, stderr=subprocess.DEVNULL,
                                   env={**os.environ, "NSUnbufferedIO": "YES"})
        time.sleep(seconds)
        process.terminate()
        process.wait(timeout=3)
        out.seek(0)
        return [f"{name}.local" for name in parse_browse(out.read())]
