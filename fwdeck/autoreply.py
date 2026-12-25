"""Auto-reply rules: when a serial line matches, send a reply to the device."""

import collections
import json
import re
import threading
import time

MIN_GAP = 0.5      # seconds between two replies of one rule on one port
BURST = 5          # this many replies ...
WINDOW = 10.0      # ... within this many seconds means the rule is looping


class AutoReply:
    def __init__(self, path):
        self.path = path
        self.lock = threading.Lock()
        self.sent = collections.defaultdict(collections.deque)
        try:
            with open(path) as handle:
                self.rules = json.load(handle)
        except (OSError, ValueError):
            self.rules = []

    def save(self, rules):
        clean = []
        for rule in rules:
            item = {"pattern": str(rule["pattern"]), "reply": str(rule["reply"]),
                    "regex": bool(rule.get("regex")), "enabled": bool(rule.get("enabled", True))}
            if not item["pattern"]:
                raise ValueError("Chuỗi cần tìm không được để trống")
            if item["regex"]:
                try:
                    re.compile(item["pattern"])
                except re.error as error:
                    raise ValueError(f"Regex sai: {item['pattern']} ({error})")
            clean.append(item)
        with self.lock:
            self.rules = clean
            self.sent.clear()
            self._write()

    def _write(self):
        with open(self.path, "w") as handle:
            json.dump(self.rules, handle, ensure_ascii=False, indent=2)

    def match(self, port, line, now=None):
        """Return (replies, notices) for one received line."""
        now = time.time() if now is None else now
        replies, notices = [], []
        with self.lock:
            for index, rule in enumerate(self.rules):
                if not rule["enabled"]:
                    continue
                found = (re.search(rule["pattern"], line) if rule["regex"]
                         else rule["pattern"] in line)
                if not found:
                    continue
                times = self.sent[(port, index)]
                while times and now - times[0] > WINDOW:
                    times.popleft()
                if times and now - times[-1] < MIN_GAP:
                    continue
                if len(times) >= BURST:
                    rule["enabled"] = False
                    self._write()
                    notices.append(f"Đã tắt luật “{rule['pattern']}” vì lặp liên tục")
                    continue
                times.append(now)
                replies.append(rule["reply"])
        return replies, notices
