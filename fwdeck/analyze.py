"""Firmware file inspection, crash decoding and memory size reports."""

import os
import re
import subprocess

from chips import find_tool

ELF_MACHINES = {
    0x28: ("ARM", ["arm-none-eabi-"]),
    0x5E: ("Xtensa", ["xtensa-esp32-elf-", "xtensa-esp32s3-elf-", "xtensa-esp-elf-"]),
    0xF3: ("RISC-V", ["riscv32-esp-elf-"]),
}


def inspect_file(path):
    info = {"size": os.path.getsize(path), "kind": "bin", "chip_id": None}
    with open(path, "rb") as handle:
        head = handle.read(32)
    if head[:4] == b"\x7fELF" and len(head) >= 20:
        info["kind"] = "elf"
    elif head[:1] == b":":
        info["kind"] = "hex"
    elif head[:4] == b"UF2\n":
        info["kind"] = "uf2"
    elif head[:1] == b"\xe9" and len(head) >= 24:
        info["kind"] = "esp-image"
        chip_id = int.from_bytes(head[12:14], "little")
        if chip_id in (0, 2, 5, 9, 13, 16):
            info["chip_id"] = chip_id
    return info


def _binutil(path, name):
    with open(path, "rb") as handle:
        head = handle.read(20)
    if head[:4] != b"\x7fELF":
        raise ValueError("Cần file .elf (nằm trong thư mục build)")
    machine = int.from_bytes(head[18:20], "little")
    if machine not in ELF_MACHINES:
        raise ValueError(f"Kiến trúc ELF chưa hỗ trợ: {hex(machine)}")
    arch, prefixes = ELF_MACHINES[machine]
    for prefix in prefixes:
        tool = find_tool(prefix + name)
        if tool:
            return arch, tool
    raise ValueError(f"Không tìm thấy {prefixes[0]}{name} cho {arch}")


def extract_addresses(text):
    """Pick code addresses out of a crash dump."""
    backtrace = []
    for line in re.findall(r"Backtrace:(.*)", text):
        backtrace += re.findall(r"(0x[0-9a-fA-F]{8}):0x[0-9a-fA-F]{8}", line)
    if backtrace:
        return backtrace
    named = re.findall(r"\b(?:PC|LR|MEPC|RA)\b\s*[:=]?\s*(0x[0-9a-fA-F]{8})", text, re.I)
    if named:
        return list(dict.fromkeys(named))
    return list(dict.fromkeys(re.findall(r"0x(?:40|42|08|00)[0-9a-fA-F]{6}", text)))


CFSR_BITS = {
    0: "IACCVIOL: nhảy vào vùng cấm thực thi (con trỏ hàm hỏng)",
    1: "DACCVIOL: truy cập dữ liệu vi phạm MPU",
    3: "MUNSTKERR: lỗi unstacking khi thoát ngắt",
    4: "MSTKERR: lỗi stacking khi vào ngắt (thường do tràn stack)",
    7: "MMARVALID: địa chỉ lỗi nằm trong MMFAR",
    8: "IBUSERR: lỗi bus khi nạp lệnh",
    9: "PRECISERR: lỗi bus chính xác, xem địa chỉ trong BFAR",
    10: "IMPRECISERR: lỗi bus trễ (ghi vào địa chỉ sai, PC không chính xác)",
    11: "UNSTKERR: lỗi bus khi unstacking",
    12: "STKERR: lỗi bus khi stacking (kiểm tra tràn stack)",
    15: "BFARVALID: BFAR hợp lệ",
    16: "UNDEFINSTR: lệnh không xác định (flash hỏng hoặc nhảy sai)",
    17: "INVSTATE: sai trạng thái Thumb (con trỏ hàm thiếu bit 0)",
    18: "INVPC: EXC_RETURN không hợp lệ (stack bị ghi đè)",
    19: "NOCP: dùng FPU khi chưa bật",
    24: "UNALIGNED: truy cập không căn lề",
    25: "DIVBYZERO: chia cho 0",
}


def decode_cfsr(value):
    return [text for bit, text in CFSR_BITS.items() if value >> bit & 1]


def decode_crash(text, elf_path=None):
    report = []
    match = re.search(r"CFSR\s*[:=]?\s*(0x[0-9a-fA-F]+)", text, re.I)
    if match:
        report.append(f"CFSR {match.group(1)}:")
        report += ["  " + line for line in decode_cfsr(int(match.group(1), 16))] or ["  không có cờ lỗi"]
    addresses = extract_addresses(text)
    if not elf_path:
        if addresses:
            report.append("Tìm thấy địa chỉ: " + " ".join(addresses))
            report.append("Thêm file .elf để đổi sang tên hàm và số dòng.")
    elif addresses:
        arch, tool = _binutil(elf_path, "addr2line")
        out = subprocess.run([tool, "-pfiaC", "-e", elf_path] + addresses[:64],
                             capture_output=True, text=True, timeout=30)
        report.append(f"Backtrace ({arch}):")
        report.append((out.stdout or out.stderr).strip())
    if not report:
        report.append("Không thấy backtrace, PC/LR hay CFSR trong đoạn log này.")
    return "\n".join(report)


def size_report(elf_path):
    _, tool = _binutil(elf_path, "size")
    out = subprocess.run([tool, "-B", elf_path], capture_output=True, text=True, timeout=30)
    if out.returncode:
        raise ValueError(out.stderr.strip() or "size lỗi")
    text, data, bss = (int(v) for v in out.stdout.splitlines()[1].split()[:3])
    detail = subprocess.run([tool, "-A", elf_path], capture_output=True, text=True, timeout=30)
    return {"text": text, "data": data, "bss": bss,
            "flash": text + data, "ram": data + bss, "sections": detail.stdout}
