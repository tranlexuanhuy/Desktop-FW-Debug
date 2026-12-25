"""Detect firmware projects, their build commands and their build outputs."""

import configparser
import glob
import json
import os
import re
import shlex
import struct

import chips


def _read(path):
    try:
        with open(path, errors="replace") as handle:
            return handle.read(1_000_000)
    except OSError:
        return ""


def guess_chip(text):
    """Map a board / MCU name to a chip key. Returns None rather than guessing."""
    name = re.sub(r"[^a-z0-9]", "", text.lower())
    for variant in ("s3", "s2", "c3", "c6", "h2"):
        if "esp32" + variant in name or (name.startswith("esp32") and variant in name):
            return "esp32" + variant
    for key in ("esp8266", "nrf52840", "nrf52832", "nrf5340", "rp2040"):
        if key in name:
            return key
    if "esp32" in name:
        return "esp32"
    for key in chips.CHIPS:
        if key.startswith("stm32") and key[5:9] in name:
            return key
    return None


def _platformio_envs(root):
    config = configparser.ConfigParser(interpolation=None, strict=False,
                                       inline_comment_prefixes=(";", "#"))
    try:
        config.read_string(_read(os.path.join(root, "platformio.ini")))
    except configparser.Error as error:
        raise ValueError(f"Không đọc được platformio.ini: {error}")
    common = dict(config["env"]) if config.has_section("env") else {}
    envs = {}
    for section in config.sections():
        if section.startswith("env:"):
            envs[section[4:]] = {**common, **dict(config[section])}
    return envs


def _env_chip(options):
    board = options.get("board", "")
    platform = options.get("platform", "")
    chip = guess_chip(board)
    if chip:
        return chip
    if "espressif8266" in platform:
        return "esp8266"
    if "espressif32" in platform:
        # Most boards without a variant in their name are the classic ESP32.
        return "esp32"
    if board == "nrf52_dk":
        return "nrf52832"
    return None


def detect(directory, env=None):
    root = os.path.abspath(os.path.expanduser(directory or ""))
    if not directory or not os.path.isdir(root):
        raise ValueError("Không tìm thấy thư mục: " + (directory or "(trống)"))
    q = shlex.quote(root)
    info = {"dir": root, "name": os.path.basename(root), "envs": [], "env": None, "chip": None}
    cmake = _read(os.path.join(root, "CMakeLists.txt"))

    if os.path.isfile(os.path.join(root, "platformio.ini")):
        envs = _platformio_envs(root)
        if not envs:
            raise ValueError("platformio.ini không có [env:...] nào")
        chosen = env if env in envs else next(iter(envs))
        pio = shlex.quote(chips.find_tool("pio") or "pio")
        run = f"cd {q} && {pio} run -e {shlex.quote(chosen)}"
        info.update(type="PlatformIO", envs=list(envs), env=chosen,
                    chip=_env_chip(envs[chosen]),
                    framework=envs[chosen].get("framework", ""),
                    build=run, clean=run + " -t clean")
    elif "tools/cmake/project.cmake" in cmake:
        config = _read(os.path.join(root, "sdkconfig"))
        target = re.search(r'CONFIG_IDF_TARGET="(\w+)"', config)
        setup = f"cd {q} && {{ command -v idf.py >/dev/null || . \"$HOME/esp/esp-idf/export.sh\"; }}"
        info.update(type="ESP-IDF", chip=guess_chip(target.group(1)) if target else None,
                    build=setup + " && idf.py build", clean=setup + " && idf.py fullclean")
    elif "find_package(Zephyr" in cmake:
        config = ""
        for path in glob.glob(os.path.join(glob.escape(root), "build", "**", ".config"), recursive=True):
            config += _read(path)
        soc = re.search(r'CONFIG_SOC="([^"]+)"', config)
        west = shlex.quote(chips.find_tool("west") or "west")
        info.update(type="Zephyr / NCS", chip=guess_chip(soc.group(1)) if soc else None,
                    build=f"cd {q} && {west} build", clean=f"cd {q} && {west} build -t clean")
    elif os.path.isfile(os.path.join(root, "Makefile")) or glob.glob(os.path.join(glob.escape(root), "*.ioc")):
        ioc = "".join(_read(p) for p in glob.glob(os.path.join(glob.escape(root), "*.ioc")))
        mcu = re.search(r"Mcu\.(?:CPN|UserName|Name)=(\S+)", ioc)
        has_make = os.path.isfile(os.path.join(root, "Makefile"))
        info.update(type="STM32CubeMX" if ioc else "Makefile",
                    chip=guess_chip(mcu.group(1)) if mcu else None,
                    build=f"cd {q} && make -j8" if has_make else "",
                    clean=f"cd {q} && make clean" if has_make else "")
    else:
        raise ValueError("Không nhận ra project. Hỗ trợ PlatformIO, ESP-IDF, Zephyr, Makefile, CubeMX.")

    info["files"], info["elf"] = artifacts(info)
    return info


def partition_offsets(path):
    """Read a compiled ESP partition table. Returns (app_offset, otadata_offset)."""
    apps, otadata = [], None
    try:
        with open(path, "rb") as handle:
            data = handle.read(0xC00)
    except OSError:
        data = b""
    for i in range(0, len(data) - 31, 32):
        magic, kind, subtype, offset = struct.unpack_from("<HBBI", data, i)
        if magic != 0x50AA:
            break
        if kind == 0:
            apps.append(offset)
        elif kind == 1 and subtype == 0:
            otadata = offset
    return (min(apps) if apps else 0x10000), otadata


def _file(path, address=""):
    return {"path": path, "name": os.path.basename(path), "address": address}


def _first(*paths):
    return next((p for p in paths if os.path.isfile(p)), None)


def artifacts(info):
    root, chip_key = info["dir"], info["chip"]
    chip = chips.CHIPS.get(chip_key or "")
    files, elf = [], None

    if info["type"] == "ESP-IDF":
        build = os.path.join(root, "build")
        try:
            args = json.loads(_read(os.path.join(build, "flasher_args.json")))
            entries = sorted(args["flash_files"].items(), key=lambda kv: int(kv[0], 0))
        except (ValueError, KeyError):
            return [], None
        files = [_file(os.path.join(build, rel), address) for address, rel in entries
                 if os.path.isfile(os.path.join(build, rel))]
        if not info["chip"]:
            info["chip"] = guess_chip(args.get("extra_esptool_args", {}).get("chip", ""))
        app = args.get("app", {}).get("file", "")
        elf = _first(os.path.join(build, os.path.splitext(app)[0] + ".elf")) if app else None
        elf = elf or next(iter(sorted(glob.glob(os.path.join(glob.escape(build), "*.elf")))), None)
        return files, elf

    if info["type"] == "PlatformIO":
        build = os.path.join(root, ".pio", "build", info["env"])
        elf = _first(os.path.join(build, "firmware.elf"))
        if chip and chip["family"] == "esp":
            app = _first(os.path.join(build, "firmware.bin"))
            if not app:
                return [], elf
            if chip_key == "esp8266":
                return [_file(app, "0x0")], elf
            table = _first(os.path.join(build, "partitions.bin"))
            app_offset, otadata = partition_offsets(table) if table else (0x10000, None)
            boot = _first(os.path.join(build, "bootloader.bin"))
            if boot:
                files.append(_file(boot, hex(chip["boot"])))
            if table:
                files.append(_file(table, "0x8000"))
            if otadata and "arduino" in info.get("framework", ""):
                boot_app0 = _first(os.path.join(
                    chips.HOME, ".platformio", "packages", "framework-arduinoespressif32",
                    "tools", "partitions", "boot_app0.bin"))
                if boot_app0:
                    files.append(_file(boot_app0, hex(otadata)))
            files.append(_file(app, hex(app_offset)))
            return files, elf
        stem = os.path.join(build, "firmware")
    elif info["type"].startswith("Zephyr"):
        found = sorted(glob.glob(os.path.join(glob.escape(root), "build", "**", "zephyr", "zephyr.elf"),
                                 recursive=True), key=os.path.getmtime)
        if not found:
            return [], None
        elf = found[-1]
        merged = _first(os.path.join(root, "build", "merged.hex"))
        if merged:
            return [_file(merged)], elf
        stem = elf[:-4]
    else:
        found = []
        for folder in ("build", "Debug", "Release"):
            found += glob.glob(os.path.join(glob.escape(root), folder, "*.elf"))
        if not found:
            return [], None
        elf = max(found, key=os.path.getmtime)
        stem = elf[:-4]

    # HEX and ELF carry their own addresses, so prefer them over a raw BIN.
    if chip and chip["family"] == "rp2":
        output = _first(stem + ".uf2", stem + ".elf")
    else:
        output = _first(stem + ".hex", stem + ".elf")
    return ([_file(output)] if output else []), elf or _first(stem + ".elf")
