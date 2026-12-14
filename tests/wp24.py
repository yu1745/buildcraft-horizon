#!/usr/bin/env python3
"""Work package 24 (lasers and assembly table) in a real client, driven over the control socket.

  basic   one charged laser finds one assembly table, feeds it and a recipe completes into a chest

  ../bc103/bc103 run -- python3 -B tests/wp24.py --task wp24 --only basic
"""
import argparse
import json
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp24"
TOP = 200
PARTS = ("basic",)
SOCKET_ERRORS = (ControlError, OSError, ValueError)


class Game:
    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text)["chat"]
        if not lines:
            raise SystemExit(f"no answer to {text!r}")
        return lines

    def start(self):
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running")
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + ["guiScale:2"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH="1280", BC_HEIGHT="720"),
            start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(90)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SOCKET_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def wait_gone(self, seconds):
        try:
            self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(10)

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
            self.output = None

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=180)
        except SOCKET_ERRORS:
            pass
        for _ in range(90):
            if not self.in_world():
                return
            time.sleep(1)

    def status(self):
        return self.raw("status", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp24-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=90)
        deadline = time.monotonic() + 300
        while time.monotonic() < deadline:
            try:
                if self.in_world():
                    break
            except SOCKET_ERRORS:
                pass
            time.sleep(0.2)
        else:
            raise SystemExit("the world did not load")
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -8, TOP - 1, -8, 8, TOP - 1, 8, "minecraft:stone", timeout=60)
        self.raw("fill", -8, TOP, -8, 8, TOP + 8, 8, "minecraft:air", timeout=60)
        self.command("time set 6000")
        self.raw("tp", 0.5, TOP, 0.5, timeout=30)
        self.wait(5)
        return name

    def wait(self, ticks):
        return self.raw("wait", ticks, timeout=ticks / 20 + 60).get("ticks", ticks)

    def block(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def set(self, pos, state):
        self.raw("setblock", *pos, state, timeout=30)
        for _ in range(60):
            if self.block(pos).startswith(state.split("[")[0]):
                return
            self.wait(1)
        raise SystemExit(f"{pos} did not become {state}: {self.block(pos)}")

    def delete_worlds(self):
        self.title()
        try:
            worlds = self.raw("worlds", timeout=30)["worlds"]
        except SOCKET_ERRORS:
            return
        for world in worlds:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp24-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=120)
                except SOCKET_ERRORS:
                    pass


class Checks:
    def __init__(self, game):
        self.game, self.results, self.notes = game, [], []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def mj_line(game, pos):
    line = game.command(f"bc mj {pos[0]} {pos[1]} {pos[2]}")[0]
    found = {key: (int(a), int(b)) for key, a, b in re.findall(r"(mj)=(\d+)/(\d+)", line)}
    return found.get("mj", (None, None))


def push(game, pos, side, amount):
    line = game.command(f"bc mj push {pos[0]} {pos[1]} {pos[2]} {side} {amount}")[0]
    return {key: int(value) for key, value in re.findall(r"(\w+)=(-?\d+)", line)}


def stack_ids(slots):
    return [(slot.get("item") or slot.get("id"), slot.get("count")) for slot in slots if slot]


def basic(game, checks):
    world = game.new_world("basic")
    table = (0, TOP, 0)
    chest = (1, TOP, 0)
    laser = (-2, TOP, 0)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.wait(3)
    filled = game.command("bc inv fill 0 200 0 center minecraft:white_stained_glass 1")[0]
    checks.that("basic: the assembly table accepts an input through ITEMS", "went=1" in filled, filled)
    game.wait(10)
    state = game.command("bc silicon state 0 200 0")[0]
    checks.that("basic: the lens recipe is discovered", "buildcraftsilicon:assembly/lens/regular/white" in state, state)
    saved = game.command("bc silicon save 0 200 0 buildcraftsilicon:assembly/lens/regular/white")[0]
    checks.that("basic: the recipe can be saved", "saved" in saved, saved)
    game.wait(5)
    target = mj_line(game, table)
    checks.that("basic: saving the recipe gives the table a 500 MJ target", target == (0, 500_000_000), target)

    game.set(chest, "minecraft:chest")
    game.set(laser, "buildcraftsilicon:laser[facing=east]")
    game.wait(3)
    before_laser = mj_line(game, laser)
    pushed = push(game, laser, "up", 1_024_000_000)
    after_push = mj_line(game, laser)
    checks.that("basic: the laser takes the full 1024 MJ battery", pushed.get("accepted") == 1_024_000_000
                and before_laser == (0, 1_024_000_000) and 0 < after_push[0] <= 1_024_000_000,
                (before_laser, pushed, after_push))
    game.wait(120)
    after_laser = mj_line(game, laser)
    after_table = mj_line(game, table)
    chest_slots = game.raw("container", *chest, timeout=30)["slots"]
    table_slots = game.raw("container", *table, timeout=30)["slots"]
    game.say(f"    laser={after_laser} table={after_table} chest={stack_ids(chest_slots)} table_items={stack_ids(table_slots)}")
    checks.that("basic: the laser spends 500 MJ into the table",
                after_laser == (1_024_000_000 - 500_000_000, 1_024_000_000), after_laser)
    checks.that("basic: the table reports no remaining target after the input is consumed",
                after_table == (0, 0), after_table)
    checks.that("basic: the lens is delivered to the chest",
                ("buildcraftsilicon:plug/lens", 1) in stack_ids(chest_slots), chest_slots)
    checks.that("basic: the redstone input slot is empty", not stack_ids(table_slots), table_slots)
    return world


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp24"))
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error(f"unknown part(s) {', '.join(unknown)}; known: {', '.join(PARTS)}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    if len(parts) == len(PARTS):
        (EVIDENCE / "client.log").write_text("")
    trace = "run.log" if len(parts) == len(PARTS) else f"run-{','.join(parts)}.log"
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        if "basic" in parts:
            basic(game, checks)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
    log = (EVIDENCE / "client.log").read_text(errors="replace") if (EVIDENCE / "client.log").exists() else ""
    checks.that("basic: client.log has no ERROR", "ERROR" not in log, "")
    checks.that("basic: the mod group was not stopped", "stopped its group" not in log, "")
    failed = checks.failed()
    summary = {
        "checks": checks.results,
        "failed": len(failed),
        "parts": parts,
        "seconds": round(time.monotonic() - started),
        "at": time.strftime("%Y-%m-%d %H:%M"),
    }
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {summary['seconds']} s")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())

