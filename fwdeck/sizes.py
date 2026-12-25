"""Keep the Flash/RAM usage of each build so changes are visible."""

import hashlib
import json
import os
import threading
import time

import analyze

KEEP = 30
lock = threading.Lock()


def file_hash(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(65536), b""):
            digest.update(block)
    return digest.hexdigest()[:16]


def record(store, project_dir, elf_path, report=analyze.size_report):
    """Add this build if it differs from the last one. Returns the history."""
    with lock:
        try:
            with open(store) as handle:
                data = json.load(handle)
        except (OSError, ValueError):
            data = {}
        history = data.get(project_dir, [])
        digest = file_hash(elf_path)
        if not history or history[-1]["hash"] != digest:
            size = report(elf_path)
            history.append({"time": os.path.getmtime(elf_path) or time.time(), "hash": digest,
                            "flash": size["flash"], "ram": size["ram"]})
            data[project_dir] = history[-KEEP:]
            with open(store, "w") as handle:
                json.dump(data, handle, indent=1)
        return history[-KEEP:]
