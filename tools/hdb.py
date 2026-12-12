"""Horizon Unix control socket client shared by the CLI and acceptance tests."""
import json
import os
from pathlib import Path
import re
import socket
import time


class ControlError(RuntimeError):
    pass


def game_dir(task):
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_-]*", task):
        raise ValueError(f"invalid task name: {task}")
    home = Path(os.environ.get("BC_HORIZON_HOME", Path.home() / "Desktop/mc/horizon"))
    return home / f"bc-dev-{task}"


def control_socket(task):
    """The task's control socket (`bc-<task>.sock`): every task has its own, in its own directory."""
    return game_dir(task) / "control" / f"bc-{task}.sock"


def wait_until(check, timeout, description):
    deadline = time.monotonic() + timeout
    while True:
        result = check()
        if result:
            return result
        if time.monotonic() >= deadline:
            raise TimeoutError(description)
        time.sleep(0.1)


def wait_log(path, pattern, timeout):
    path = Path(path)
    pattern = re.compile(pattern)

    def check():
        if path.exists():
            return next((line for line in path.read_text(errors="replace").splitlines()
                         if pattern.search(line)), None)

    return wait_until(check, timeout, f"{pattern.pattern!r} absent from {path}")


class Hdb:
    def __init__(self, path, trace=None):
        self.path = Path(path)
        self.trace = trace

    def request(self, command, timeout=45):
        if "\n" in command or "\r" in command:
            raise ValueError("one socket command per request")
        with socket.socket(socket.AF_UNIX) as connection:
            connection.settimeout(timeout)
            connection.connect(str(self.path))
            connection.sendall((command + "\n").encode())
            line = connection.makefile("rb").readline()
        if not line:
            raise ControlError(f"socket closed while handling {command!r}")
        reply = json.loads(line)
        if self.trace:
            self.trace(command, reply)
        if isinstance(reply, dict) and "error" in reply:
            raise ControlError(f"{command}: {reply['error']}")
        return reply

    def ready(self, timeout=40):
        def check():
            try:
                return self.request("hello", timeout=1)
            except (OSError, ValueError, ControlError):
                return None

        return wait_until(check, timeout, f"{self.path} did not answer hello")

    def loaded(self, timeout=40):
        return self.request(f"wait-for loaded --timeout {timeout}", timeout=timeout + 5)

    def command(self, command):
        return self.request(f"command {command.removeprefix('/')}")

    def block(self, pos, state):
        return self.request(f"setblock {pos} {state}")

    def give(self, item, count=1):
        return self.request(f"give {item} {count}")

    def interact(self, pos, face="north"):
        return self.request(f"interact {pos} {face} --hold 0.3")

    def shot(self, path):
        return self.request(f"screenshot {Path(path).resolve()}")

    def click(self, x, y):
        return self.request(f"click-gui {x} {y}")

    def data(self, pos):
        return self._data_command(f"data get block {pos}", (
            "has the following block data", "拥有以下方块数据",
        ))

    def merge(self, pos, snbt):
        return self._data_command(f"data merge block {pos} {snbt}", (
            "Modified block data", "已修改位于",
        ))

    def _data_command(self, command, expected):
        lines = self.command(command)["chat"]
        match = next((line for line in reversed(lines)
                      if any(marker in line for marker in expected)), None)
        if match is None:
            raise ControlError(f"{command}: {lines}")
        return match
