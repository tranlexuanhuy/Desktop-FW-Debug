"""Chip catalog, flash command builders, and flash layout (partition) rules."""

import glob
import os
import shutil

KB = 1024
MB = 1024 * KB

HOME = os.path.expanduser("~")


def find_tool(name):
    """Look in PATH first, then in the usual PlatformIO / Espressif folders."""
    found = shutil.which(name)
    if found:
        return found
    patterns = [
        f"{HOME}/.platformio/penv/bin/{name}",
        f"{HOME}/.platformio/packages/*/bin/{name}",
        f"{HOME}/.espressif/tools/*/*/*/bin/{name}",
        f"{HOME}/Library/Python/*/bin/{name}",
        f"/Applications/STMicroelectronics/STM32Cube/STM32CubeProgrammer/"
        f"STM32CubeProgrammer.app/Contents/MacOs/bin/{name}",
    ]
    for pattern in patterns:
        matches = sorted(glob.glob(pattern))
        if matches:
            return matches[-1]
    return None


def _esp(label, boot, flash=4 * MB, chip_id=None):
    return {"label": label, "family": "esp", "boot": boot, "flash": flash,
            "base": 0, "chip_id": chip_id, "methods": ["esptool"]}


def _nrf(label, flash, family, target):
    return {"label": label, "family": "nrf", "flash": flash, "base": 0,
            "nrf_family": family, "target": target,
            "methods": ["nrfjprog", "pyocd"]}


def _stm(label, flash, sectors, ocd, target):
    return {"label": label, "family": "stm32", "flash": flash,
            "base": 0x08000000, "sectors": sectors, "openocd": ocd,
            "target": target,
            "methods": ["openocd", "pyocd", "cubeprog", "stflash", "dfu"]}


F4_512 = [16 * KB] * 4 + [64 * KB] + [128 * KB] * 3
F4_1M = [16 * KB] * 4 + [64 * KB] + [128 * KB] * 7

CHIPS = {
    "esp32": _esp("ESP32", 0x1000, chip_id=0),
    "esp32s2": _esp("ESP32-S2", 0x1000, chip_id=2),
    "esp32s3": _esp("ESP32-S3", 0x0, 8 * MB, chip_id=9),
    "esp32c3": _esp("ESP32-C3", 0x0, chip_id=5),
    "esp32c6": _esp("ESP32-C6", 0x0, chip_id=13),
    "esp32h2": _esp("ESP32-H2", 0x0, chip_id=16),
    "esp8266": _esp("ESP8266", 0x0),
    "nrf52832": _nrf("nRF52832", 512 * KB, "NRF52", "nrf52832"),
    "nrf52840": _nrf("nRF52840", 1 * MB, "NRF52", "nrf52840"),
    "nrf5340": _nrf("nRF5340 (app core)", 1 * MB, "NRF53", "nrf5340_xxaa"),
    "stm32f103c8": _stm("STM32F103C8", 64 * KB, [1 * KB] * 64,
                        "stm32f1x", "stm32f103c8"),
    "stm32f411ce": _stm("STM32F411CE", 512 * KB, F4_512,
                        "stm32f4x", "stm32f411ce"),
    "stm32f407vg": _stm("STM32F407VG", 1 * MB, F4_1M,
                        "stm32f4x", "stm32f407vg"),
    "stm32g071rb": _stm("STM32G071RB", 128 * KB, [2 * KB] * 64,
                        "stm32g0x", "stm32g071rb"),
    "stm32l476rg": _stm("STM32L476RG", 1 * MB, [2 * KB] * 512,
                        "stm32l4x", "stm32l476rg"),
    "rp2040": {"label": "RP2040", "family": "rp2", "flash": 2 * MB,
               "base": 0x10000000, "methods": ["picotool"]},
}

METHODS = {
    "esptool": ("esptool (UART/USB)", "esptool", "pip install esptool"),
    "nrfjprog": ("nrfjprog (J-Link)", "nrfjprog",
                 "Cài nRF Command Line Tools từ nordicsemi.com"),
    "pyocd": ("pyOCD (CMSIS-DAP / ST-Link / J-Link)", "pyocd",
              "pip install pyocd"),
    "openocd": ("OpenOCD (ST-Link)", "openocd", "brew install open-ocd"),
    "cubeprog": ("STM32CubeProgrammer (ST-Link)", "STM32_Programmer_CLI",
                 "Cài STM32CubeProgrammer từ st.com"),
    "stflash": ("st-flash (ST-Link)", "st-flash", "brew install stlink"),
    "dfu": ("dfu-util (USB DFU, giữ BOOT0)", "dfu-util",
            "brew install dfu-util"),
    "picotool": ("picotool (BOOTSEL)", "picotool", "brew install picotool"),
}


def parse_address(text):
    text = str(text).strip()
    if not text:
        raise ValueError("Thiếu địa chỉ nạp")
    try:
        return int(text, 0)
    except ValueError:
        raise ValueError(f"Địa chỉ không hợp lệ: {text}")


def build_commands(chip_key, method, action, port, files, baud=460800):
    """Return a list of argv lists. files = [{path, name, address, size}]."""
    chip = CHIPS.get(chip_key)
    if not chip:
        raise ValueError("Chưa chọn chip")
    if method not in chip["methods"]:
        raise ValueError(f"{chip['label']} không hỗ trợ cách nạp này")
    if action not in ("flash", "erase", "info", "recover"):
        raise ValueError("Thao tác không hợp lệ")
    _, exe, hint = METHODS[method]
    tool = find_tool(exe)
    if not tool:
        raise ValueError(f"Chưa cài {exe}. {hint}")
    if action == "flash" and not files:
        raise ValueError("Chưa thêm file firmware")

    def need_bin_address(f):
        ext = os.path.splitext(f["name"])[1].lower()
        if ext == ".bin":
            return parse_address(f["address"])
        return None

    cmds = []
    if method == "esptool":
        if not port or port == "demo":
            raise ValueError("Chọn cổng serial thật để nạp ESP")
        head = [tool, "--chip", chip_key, "--port", port, "--baud", str(int(baud))]
        if action == "erase":
            cmds.append(head + ["erase_flash"])
        elif action == "info":
            cmds.append(head + ["flash_id"])
        elif action == "flash":
            cmd = head + ["write_flash", "-z"]
            for f in files:
                if not f["name"].lower().endswith(".bin"):
                    raise ValueError("esptool chỉ nạp file .bin")
                cmd += [hex(parse_address(f["address"])), f["path"]]
            cmds.append(cmd)
    elif method == "nrfjprog":
        head = [tool, "-f", chip["nrf_family"]]
        if action == "erase":
            cmds.append(head + ["--eraseall"])
        elif action == "info":
            cmds.append(head + ["--deviceversion"])
        elif action == "recover":
            cmds.append(head + ["--recover"])
        else:
            for f in files:
                if not f["name"].lower().endswith(".hex"):
                    raise ValueError("nrfjprog cần file .hex")
                cmds.append(head + ["--program", f["path"], "--sectorerase", "--verify"])
            cmds.append(head + ["--reset"])
    elif method == "pyocd":
        target = ["-t", chip["target"]]
        if action == "erase":
            cmds.append([tool, "erase", "--chip"] + target)
        elif action == "info":
            cmds.append([tool, "list"])
        elif action == "flash":
            for f in files:
                cmd = [tool, "flash"] + target
                addr = need_bin_address(f)
                if addr is not None:
                    cmd += ["--base-address", hex(addr)]
                cmds.append(cmd + [f["path"]])
    elif method == "openocd":
        head = [tool, "-f", "interface/stlink.cfg", "-f", f"target/{chip['openocd']}.cfg"]
        if action == "erase":
            cmds.append(head + ["-c", f"init; reset halt; {chip['openocd']} mass_erase 0; exit"])
        elif action == "info":
            cmds.append(head + ["-c", "init; reset halt; flash probe 0; exit"])
        elif action == "flash":
            for f in files:
                addr = need_bin_address(f)
                suffix = f" {hex(addr)}" if addr is not None else ""
                # Braces keep Tcl from splitting paths that contain spaces.
                cmds.append(head + ["-c", f"program {{{f['path']}}}{suffix} verify reset exit"])
    elif method == "cubeprog":
        head = [tool, "-c", "port=SWD"]
        if action == "erase":
            cmds.append(head + ["-e", "all"])
        elif action == "info":
            cmds.append(head)
        elif action == "flash":
            for f in files:
                addr = need_bin_address(f)
                extra = [hex(addr)] if addr is not None else []
                cmds.append(head + ["-w", f["path"]] + extra + ["-v", "-rst"])
    elif method == "stflash":
        if action == "erase":
            cmds.append([tool, "erase"])
        elif action == "info":
            cmds.append([find_tool("st-info") or "st-info", "--probe"])
        elif action == "flash":
            for f in files:
                if f["name"].lower().endswith(".elf"):
                    raise ValueError("st-flash cần file .hex hoặc .bin")
                if f["name"].lower().endswith(".hex"):
                    cmds.append([tool, "--reset", "--format", "ihex", "write", f["path"]])
                else:
                    cmds.append([tool, "--reset", "write", f["path"], hex(parse_address(f["address"]))])
    elif method == "dfu":
        if action == "info":
            cmds.append([tool, "-l"])
        elif action == "flash":
            for f in files:
                if not f["name"].lower().endswith(".bin"):
                    raise ValueError("DFU cần file .bin")
                cmds.append([tool, "-a", "0", "-s", f"{hex(parse_address(f['address']))}:leave", "-D", f["path"]])
    elif method == "picotool":
        if action == "erase":
            cmds.append([tool, "erase"])
        elif action == "info":
            cmds.append([tool, "info", "-a"])
        elif action == "flash":
            for f in files:
                cmd = [tool, "load", "-v", "-x", f["path"]]
                addr = need_bin_address(f)
                if addr is not None:
                    cmd += ["-o", hex(addr)]
                cmds.append(cmd)

    if not cmds:
        raise ValueError(f"{METHODS[method][0]} không hỗ trợ thao tác này")
    return cmds


def check_files(chip_key, files):
    """Warnings that catch the usual mistakes before the chip is touched."""
    chip = CHIPS[chip_key]
    warnings = []
    spans = []
    for f in files:
        if not f["name"].lower().endswith(".bin"):
            continue
        try:
            addr = parse_address(f["address"])
        except ValueError as error:
            warnings.append(f"{f['name']}: {error}")
            continue
        end = addr + f["size"]
        if addr < chip["base"] or end > chip["base"] + chip["flash"]:
            warnings.append(
                f"{f['name']}: vùng {hex(addr)}–{hex(end)} nằm ngoài flash "
                f"{chip['flash'] // KB} KB (bắt đầu {hex(chip['base'])})")
        spans.append((addr, end, f["name"]))
        found = f.get("chip_id")
        if chip["family"] == "esp" and chip.get("chip_id") is not None \
                and found is not None and found != chip["chip_id"]:
            other = next((c["label"] for c in CHIPS.values()
                          if c.get("chip_id") == found), f"chip id {found}")
            warnings.append(f"{f['name']}: image build cho {other}, đang chọn {chip['label']}")
        if chip["family"] == "esp" and "bootloader" in f["name"].lower() and addr != chip["boot"]:
            warnings.append(f"{f['name']}: bootloader của {chip['label']} phải ở {hex(chip['boot'])}")
    spans.sort()
    for (_, end_a, name_a), (start_b, _, name_b) in zip(spans, spans[1:]):
        if start_b < end_a:
            warnings.append(f"{name_a} đè lên {name_b} tại {hex(start_b)}")
    return warnings


# ---------------------------------------------------------------- partitions

def _p(name, type_, subtype, offset, size):
    return {"name": name, "type": type_, "subtype": subtype, "offset": offset, "size": size}


def layout_templates(chip_key):
    chip = CHIPS[chip_key]
    flash = chip["flash"]
    if chip["family"] == "esp":
        nvs = [_p("nvs", "data", "nvs", 0x9000, 0x6000),
               _p("phy_init", "data", "phy", 0xF000, 0x1000)]
        slot = (flash // 2 - 0x20000) // 0x10000 * 0x10000
        ota_end = 0x20000 + 2 * slot
        return {
            "Một app (factory)": nvs + [
                _p("factory", "app", "factory", 0x10000, flash // 2),
                _p("storage", "data", "spiffs", 0x10000 + flash // 2, flash - 0x10000 - flash // 2)],
            "OTA 2 slot": [
                _p("nvs", "data", "nvs", 0x9000, 0x5000),
                _p("otadata", "data", "ota", 0xE000, 0x2000),
                _p("ota_0", "app", "ota_0", 0x20000, slot),
                _p("ota_1", "app", "ota_1", 0x20000 + slot, slot),
            ] + ([_p("storage", "data", "spiffs", ota_end, flash - ota_end)] if flash > ota_end else []),
        }
    if chip["family"] == "nrf":
        sd = 0x26000 if chip_key == "nrf52832" else 0x27000
        boot = 0x8000
        data = 0x6000
        templates = {
            "App thuần (không SoftDevice)": [
                _p("app", "app", "", 0, flash - data),
                _p("storage", "data", "", flash - data, data)],
            "MCUboot + 2 slot": [
                _p("mcuboot", "boot", "", 0, 0xC000),
                _p("slot0", "app", "", 0xC000, (flash - 0xC000 - data) // 2 // 0x1000 * 0x1000),
                _p("slot1", "app", "", 0xC000 + (flash - 0xC000 - data) // 2 // 0x1000 * 0x1000,
                   (flash - 0xC000 - data) // 2 // 0x1000 * 0x1000),
                _p("storage", "data", "", flash - data, data)],
        }
        if chip_key != "nrf5340":
            templates["SoftDevice + app + bootloader"] = [
                _p("softdevice", "boot", "", 0, sd),
                _p("app", "app", "", sd, flash - sd - boot - data),
                _p("storage", "data", "", flash - boot - data, data),
                _p("bootloader", "boot", "", flash - boot, boot)]
        return templates
    base = chip["base"]
    if chip["family"] == "stm32":
        sectors = chip["sectors"]
        if sectors[0] == 16 * KB:
            return {
                "Chỉ app": [_p("app", "app", "", base, flash)],
                "Bootloader + config + app": [
                    _p("bootloader", "boot", "", base, 32 * KB),
                    _p("config", "data", "", base + 32 * KB, 32 * KB),
                    _p("app", "app", "", base + 64 * KB, flash - 64 * KB)],
            }
        page = sectors[0]
        boot = 16 * KB
        cfg = 2 * page
        return {
            "Chỉ app": [_p("app", "app", "", base, flash)],
            "Bootloader + app + config": [
                _p("bootloader", "boot", "", base, boot),
                _p("app", "app", "", base + boot, flash - boot - cfg),
                _p("config", "data", "", base + flash - cfg, cfg)],
        }
    return {
        "boot2 + app + data": [
            _p("boot2", "boot", "", base, 0x100),
            _p("app", "app", "", base + 0x100, flash // 2 - 0x100),
            _p("storage", "data", "", base + flash // 2, flash // 2)],
    }


def _boundaries(chip):
    edges = {0}
    total = 0
    for size in chip["sectors"]:
        total += size
        edges.add(total)
    return edges


def validate_layout(chip_key, parts):
    chip = CHIPS[chip_key]
    errors = []
    base, flash = chip["base"], chip["flash"]
    names = set()
    for p in parts:
        name, off, size = p["name"], p["offset"], p["size"]
        if not name:
            errors.append("Có phân vùng chưa đặt tên")
        if name in names:
            errors.append(f"Tên trùng: {name}")
        names.add(name)
        if size <= 0:
            errors.append(f"{name}: size phải lớn hơn 0")
            continue
        if off < base or off + size > base + flash:
            errors.append(f"{name}: vượt ngoài flash {flash // KB} KB")
            continue
        if chip["family"] == "esp":
            if off < 0x9000:
                errors.append(f"{name}: offset phải từ 0x9000 (vùng trước dành cho bootloader và partition table)")
            align = 0x10000 if p["type"] == "app" else 0x1000
            if off % align:
                errors.append(f"{name}: offset phải chia hết cho {hex(align)}")
            if size % 0x1000:
                errors.append(f"{name}: size phải chia hết cho 0x1000")
            if len(name) > 16:
                errors.append(f"{name}: tên tối đa 16 ký tự")
        elif chip["family"] == "nrf":
            if off % 0x1000 or size % 0x1000:
                errors.append(f"{name}: phải căn theo page 4 KB")
        elif chip["family"] == "stm32":
            edges = _boundaries(chip)
            if off - base not in edges or off - base + size not in edges:
                errors.append(f"{name}: đầu và cuối phải trùng ranh giới sector, nếu không xoá sẽ mất vùng bên cạnh")
    ordered = sorted(parts, key=lambda p: p["offset"])
    for a, b in zip(ordered, ordered[1:]):
        if b["offset"] < a["offset"] + a["size"]:
            errors.append(f"{a['name']} chồng lên {b['name']}")
    if chip["family"] == "esp":
        if not any(p["type"] == "app" for p in parts):
            errors.append("Cần ít nhất một phân vùng app")
        ota = [p for p in parts if p["subtype"].startswith("ota_")]
        if ota and not any(p["subtype"] == "ota" for p in parts):
            errors.append("Có slot OTA thì cần phân vùng otadata (data/ota)")
    return errors


def export_layout(chip_key, parts):
    chip = CHIPS[chip_key]
    ordered = sorted(parts, key=lambda p: p["offset"])
    if chip["family"] == "esp":
        lines = ["# Name, Type, SubType, Offset, Size"]
        lines += [f"{p['name']}, {p['type']}, {p['subtype']}, {hex(p['offset'])}, {hex(p['size'])}"
                  for p in ordered]
        return {"filename": "partitions.csv", "text": "\n".join(lines) + "\n"}
    lines = [f"/* {chip['label']} flash layout. Paste into your linker script. */", "MEMORY", "{"]
    for p in ordered:
        label = "".join(c if c.isalnum() else "_" for c in p["name"]).upper()
        lines.append(f"  FLASH_{label} (rx) : ORIGIN = 0x{p['offset']:08X}, LENGTH = 0x{p['size']:X}")
    lines.append("}")
    return {"filename": "flash_layout.ld", "text": "\n".join(lines) + "\n"}
