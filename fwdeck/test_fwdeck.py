import json
import os
import pty
import struct
import tempfile
import time
import unittest

import analyze
import autoreply
import chips
import ota
import production
import project
import server
import sizes


class LayoutTests(unittest.TestCase):
    def test_every_template_is_valid(self):
        for key in chips.CHIPS:
            for name, parts in chips.layout_templates(key).items():
                with self.subTest(chip=key, template=name):
                    self.assertEqual(chips.validate_layout(key, parts), [])

    def test_stm32_f4_rejects_mid_sector_boundary(self):
        parts = [{"name": "a", "type": "app", "subtype": "", "offset": 0x08000000, "size": 0x5000}]
        self.assertTrue(chips.validate_layout("stm32f411ce", parts))

    def test_esp_overlap_and_alignment(self):
        parts = [
            {"name": "a", "type": "app", "subtype": "factory", "offset": 0x11000, "size": 0x10000},
            {"name": "b", "type": "data", "subtype": "nvs", "offset": 0x12000, "size": 0x1000},
        ]
        errors = " ".join(chips.validate_layout("esp32", parts))
        self.assertIn("0x10000", errors)
        self.assertIn("chồng", errors)


class FlashTests(unittest.TestCase):
    def test_wrong_chip_and_overlap_are_reported(self):
        files = [
            {"name": "bootloader.bin", "address": "0x0", "size": 0x9000, "chip_id": 9},
            {"name": "app.bin", "address": "0x8000", "size": 100, "chip_id": None},
        ]
        text = " ".join(chips.check_files("esp32", files))
        self.assertIn("ESP32-S3", text)
        self.assertIn("0x1000", text)
        self.assertIn("đè", text)

    @unittest.skipUnless(chips.find_tool("esptool"), "esptool not installed")
    def test_esptool_command(self):
        files = [{"name": "app.bin", "path": "/x/app.bin", "address": "0x10000", "size": 1}]
        command = chips.build_commands("esp32c3", "esptool", "flash", "/dev/cu.x", files)[0]
        self.assertEqual(command[-3:], ["-z", "0x10000", "/x/app.bin"])


class CrashTests(unittest.TestCase):
    def test_backtrace_takes_pc_not_stack(self):
        text = "Backtrace: 0x400d1a2c:0x3ffb4f10 0x400d1b77:0x3ffb4f30"
        self.assertEqual(analyze.extract_addresses(text), ["0x400d1a2c", "0x400d1b77"])

    def test_cfsr(self):
        self.assertIn("DIVBYZERO", analyze.decode_crash("CFSR=0x02000000"))


class SerialTests(unittest.TestCase):
    def test_reads_lines_from_a_virtual_port(self):
        master, slave = pty.openpty()
        port = os.ttyname(slave)
        session = server.SerialSession(port, 115200)
        try:
            os.write(master, b"I (1) test: hello\r\n")
            deadline = time.time() + 2
            while time.time() < deadline and not server.history[port]:
                time.sleep(0.05)
            self.assertEqual(server.history[port][0]["text"], "I (1) test: hello")
            session.write("ping\n")
            self.assertIn(b"ping", os.read(master, 100))
        finally:
            session.close()
            os.close(master)
            os.close(slave)


def write(root, name, data=b""):
    path = os.path.join(root, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as handle:
        handle.write(data.encode() if isinstance(data, str) else data)


class ProjectTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = folder.name

    def test_platformio_esp32s3_reads_offsets_from_partition_table(self):
        write(self.root, "platformio.ini",
              "[env:s3]\nplatform = espressif32\nboard = esp32-s3-devkitc-1\n")
        table = struct.pack("<HBBII20x", 0x50AA, 0, 0x10, 0x20000, 0x100000)
        write(self.root, ".pio/build/s3/partitions.bin", table)
        write(self.root, ".pio/build/s3/bootloader.bin", b"x")
        write(self.root, ".pio/build/s3/firmware.bin", b"x")
        info = project.detect(self.root)
        self.assertEqual(info["chip"], "esp32s3")
        self.assertEqual([f["address"] for f in info["files"]], ["0x0", "0x8000", "0x20000"])

    def test_esp_idf_uses_flasher_args(self):
        write(self.root, "CMakeLists.txt", "include($ENV{IDF_PATH}/tools/cmake/project.cmake)")
        write(self.root, "sdkconfig", 'CONFIG_IDF_TARGET="esp32c3"\n')
        write(self.root, "build/app.bin", b"x")
        write(self.root, "build/flasher_args.json",
              json.dumps({"flash_files": {"0x10000": "app.bin"}}))
        info = project.detect(self.root)
        self.assertEqual((info["type"], info["chip"]), ("ESP-IDF", "esp32c3"))
        self.assertEqual(info["files"][0]["address"], "0x10000")

    def test_platformio_stm32_prefers_elf_over_bin(self):
        write(self.root, "platformio.ini",
              "[env:bp]\nplatform = ststm32\nboard = blackpill_f411ce\n")
        write(self.root, ".pio/build/bp/firmware.elf", b"x")
        write(self.root, ".pio/build/bp/firmware.bin", b"x")
        info = project.detect(self.root)
        self.assertEqual(info["chip"], "stm32f411ce")
        self.assertEqual(info["files"][0]["name"], "firmware.elf")

    def test_unknown_board_is_not_guessed(self):
        self.assertIsNone(project.guess_chip("nucleo_h743zi"))

    def test_unknown_folder(self):
        with self.assertRaises(ValueError):
            project.detect(self.root)


class TempDirTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = folder.name


class AutoReplyTests(TempDirTest):
    def rules(self, **extra):
        replies = autoreply.AutoReply(os.path.join(self.root, "r.json"))
        replies.save([{"pattern": "login:", "reply": "admin", **extra}])
        return replies

    def test_replies_on_match_only(self):
        replies = self.rules()
        self.assertEqual(replies.match("p", "login:", now=1)[0], ["admin"])
        self.assertEqual(replies.match("p", "hello", now=2)[0], [])

    def test_looping_rule_is_disabled(self):
        replies = self.rules()
        for second in range(5):
            replies.match("p", "login:", now=second + 1)
        sent, notices = replies.match("p", "login:", now=7)
        self.assertEqual(sent, [])
        self.assertTrue(notices)
        self.assertFalse(replies.rules[0]["enabled"])

    def test_bad_regex_is_rejected(self):
        with self.assertRaises(ValueError):
            self.rules(pattern="(", regex=True)


class SizeTests(TempDirTest):
    def test_same_build_is_recorded_once(self):
        write(self.root, "a.elf", b"one")
        store, elf = os.path.join(self.root, "s.json"), os.path.join(self.root, "a.elf")
        report = lambda _: {"flash": 100, "ram": 10}
        sizes.record(store, "/p", elf, report)
        self.assertEqual(len(sizes.record(store, "/p", elf, report)), 1)
        write(self.root, "a.elf", b"two")
        self.assertEqual(len(sizes.record(store, "/p", elf, report)), 2)


@unittest.skipUnless(chips.find_tool("esptool"), "esptool not installed")
class ProductionTests(TempDirTest):
    def batch(self, code=0):
        self.commands = []

        def run(command):
            self.commands.append(command)
            if "read_mac" in command:
                return 0, "MAC: AA:BB:CC:DD:EE:01\n"
            return code, "output"

        batch = production.Batch(self.root, lambda: {}, lambda _: None, lambda *_: None, run)
        write(self.root, "app.bin", b"firmware")
        batch.config = {"chip": "esp32", "method": "esptool", "baud": 460800, "auto": True,
                        "firmware": "app.bin", "sha256": "x", "files": [
                            {"name": "app.bin", "path": os.path.join(self.root, "app.bin"),
                             "address": "0x10000", "size": 8}]}
        return batch

    def test_pass_is_logged_and_same_board_is_not_flashed_twice(self):
        batch = self.batch()
        batch.flash_one("/dev/cu.a")
        batch.flash_one("/dev/cu.b")
        self.assertEqual([r["result"] for r in batch.rows], ["PASS"])
        self.assertEqual(sum("write_flash" in c for c in self.commands), 1)
        self.assertIn("aa:bb:cc:dd:ee:01", batch.csv_text())

    def test_failed_flash_is_logged(self):
        batch = self.batch(code=2)
        batch.flash_one("/dev/cu.a")
        self.assertEqual(batch.rows[0]["result"], "FAIL")

    def test_start_refuses_wrong_chip_image(self):
        batch = self.batch()
        files = [{**batch.config["files"][0], "chip_id": 9}]
        with self.assertRaises(ValueError):
            batch.start("esp32", "esptool", files, 460800)
        self.assertFalse(batch.armed)

    def test_parse_stm32_uid(self):
        text = "0x1fff7a10: 00380041 30365114 33353234 "
        self.assertEqual(production.parse_id("openocd", text), "003800413036511433353234")


class OtaTests(unittest.TestCase):
    def test_http_command(self):
        command = ota.build_command("http", "upload", "http://10.0.0.2/update", "/x/a.bin")
        self.assertEqual(command[-2:], ['firmware=@"/x/a.bin"', "http://10.0.0.2/update"])

    def test_target_cannot_be_an_option(self):
        with self.assertRaises(ValueError):
            ota.build_command("arduino", "upload", "--help", "/x/a.bin")

    def test_parse_dns_sd_output(self):
        text = ("Timestamp     A/R    Flags  if Domain               Service Type         Instance Name\n"
                "12:00:00.000  Add        2  14 local.               _arduino._tcp.       esp32-a1b2\n")
        self.assertEqual(ota.parse_browse(text), ["esp32-a1b2"])


class PresetTests(unittest.TestCase):
    def test_placeholders_are_quoted(self):
        filled = server.fill_preset("cd {dir}", None, tempfile.gettempdir() + "/a b;rm")
        self.assertTrue(filled.startswith("cd '"))

    def test_missing_port(self):
        with self.assertRaises(ValueError):
            server.fill_preset("lsof {port}", "", "")


if __name__ == "__main__":
    unittest.main()
