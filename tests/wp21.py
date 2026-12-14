#!/usr/bin/env python3
"""Builders, build tasks and ghost previews in a real client (wp21).

  probe     minimal chain: place a builder, insert a scanned 3x3x3 blueprint, charge it,
            supply stone, and assert the building appears.

  tests/wp21.py [--task wp21] [--only probe,...]

The client runs at the baseline's 1280x720, GUI scale 2, in a clean world per part. Raw
commands and their answers go to evidence/wp21/. The exit code is 1 when a check fails.
"""
import argparse
import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import time

from PIL import Image
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp21"
BASELINE = ROOT.parent / "ui-baseline" / "bcce"
TOP = 146
VOLUME = "buildcraftcore:marker_volume"
CONNECTOR = "buildcraftcore:marker_connector"
ARCHITECT = "buildcraftbuilders:architect"
BUILDER = "buildcraftbuilders:builder"
BLUEPRINT = "buildcraftbuilders:blueprint"
TEMPLATE = "buildcraftbuilders:template"
SCHEMATIC = "buildcraftbuilders:schematic_single"
SOCKET_ERRORS = (ControlError, OSError, ValueError)
PARTS = {
    "probe": ("probe:", ("wp21-probe-",)),
}


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok),
                             "detail": detail if isinstance(detail, dict) else str(detail)[:500]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


class Game:
    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:1200]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")
        self.log.flush()

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines and text.startswith("bc "):
            raise SystemExit(f"no answer to {text!r}: the mod's group may be stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        lines = self.command("bc " + " ".join(str(word) for word in words))
        return lines[0] if lines else ""

    def start(self):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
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
        self.hdb.ready(60)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "120"), ("inactivityFpsLimit", "minimized")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SOCKET_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def quit(self):
        if not self.running():
            return
        try:
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(40)

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(15)
        if self.output:
            self.output.close()

    def wait_gone(self, seconds):
        try:
            self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(10)

    def status(self):
        return self.raw("state", timeout=30)

    def in_world(self):
        return bool(self.status().get("player"))

    def title(self):
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            for _ in range(60):
                try:
                    self.raw("click-button", "Save and Quit to Title", timeout=10)
                    break
                except ControlError:
                    time.sleep(0.2)
        except SOCKET_ERRORS:
            pass
        for _ in range(60):
            if self.status().get("screen") == "title":
                return
            time.sleep(0.5)

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp21-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.worlds.append(name)
        for text in ("gamerule minecraft:spawn_mobs false", "gamerule minecraft:doMobSpawning false",
                     f"fill -16 {TOP - 1} -16 40 {TOP - 1} 40 minecraft:stone",
                     f"fill -16 {TOP} -16 40 {TOP + 12} 40 minecraft:air"):
            self.command(text)
        self.wait(10)
        self.stand(8.5, TOP, 12.5)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.wait(10)
        self.stand(8.5, TOP, 12.5)

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def stand(self, x, y, z):
        position = None
        for _ in range(6):
            self.raw("tp", x, y, z, timeout=30)
            self.wait(3)
            position = self.player()["position"]
            if all(abs(position[axis] - want) < 0.6 for axis, want in enumerate((x, y, z))):
                return position
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def aim(self, pos, face="south"):
        self.raw("look-at", "block", *pos, face, timeout=30)
        self.wait(2)
        return (self.status().get("looking_at") or {}).get("block") or {}

    def click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def give(self, item, count=1, select=True):
        self.raw("give", item, count, timeout=30)
        self.wait(3)
        if select:
            self.raw("select", item, timeout=30)
            self.wait(2)

    def empty_hand(self):
        self.command("clear")
        self.wait(3)

    def set(self, *words):
        self.raw("setblock", *words, timeout=30)
        self.wait(3)

    def slots(self, pos):
        return self.raw("container", *pos, timeout=30)["slots"]

    def ui(self):
        return {widget["id"]: widget for widget in self.raw("ui", timeout=30)["widgets"]}

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 20
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.4)
        return path

    def stopped_groups(self):
        try:
            return (EVIDENCE / "client.log").read_text(errors="replace").count("stopped its group")
        except OSError:
            return 0

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp21-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=120)
                except SOCKET_ERRORS:
                    pass


def architect_data(game, pos):
    lines = game.command(f"data get block {pos[0]} {pos[1]} {pos[2]}")
    return " ".join(lines)


def make_architect(game, pos):
    game.give(ARCHITECT)
    game.stand(pos[0] + 0.5, pos[1], pos[2] + 2.5)
    hit = game.aim((pos[0], pos[1] - 1, pos[2]), "up")
    if "block" not in hit:
        raise SystemExit(f"could not aim at the floor under {pos}")
    game.click()
    game.wait(4)
    return game.block(*pos)


def scan_one(game, table, blank=BLUEPRINT, timeout=60):
    game.give(blank)
    game.stand(table[0] + 0.5, table[1], table[2] + 2.5)
    game.raw("look-at", "block", *table, "south", timeout=30)
    game.raw("interact", *table, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    ui = game.ui()
    game.raw("click-at", *[round(ui["slot-0"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(2)
    game.raw("click-at", *[round(ui["slot-300"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    for _ in range(timeout * 4):
        game.wait(2)
        if game.slots(table)[1]:
            return game.slots(table)[1]
    return None


def click_widget(game, widget, target=None):
    ui = game.ui()
    bounds = ui[widget]["bounds"]
    game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
    game.wait(2)
    if target:
        bounds = ui[target]["bounds"]
        game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
        game.wait(2)


def builder_state(game, pos):
    line = game.bc("builder", *pos)
    out = {}
    for part in line.split():
        if "=" in part:
            key, value = part.split("=", 1)
            out[key] = value
    return out


def probe(game, checks):
    """Minimal end-to-end chain: place, blueprint, charge, materials, blocks won."""
    game.new_world("probe")
    source = (10, TOP, 0)
    game.command(f"fill {source[0]} {source[1]} {source[2]} {source[0] + 2} {source[1] + 2} {source[2] + 2} minecraft:stone")
    game.command(f"setblock {source[0] + 1} {source[1] + 1} {source[2] + 1} minecraft:air")
    make_architect(game, (10, TOP, 4))
    game.command(f"data merge block 10 {TOP} 4 "
                 f"{{Min:[I;{source[0]},{source[1]},{source[2]}],Max:[I;{source[0] + 2},{source[1] + 2},{source[2] + 2}],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    used = scan_one(game, (10, TOP, 4))
    checks.that("probe: the 3x3x3 blueprint scans", used is not None, used)
    # Move the used blueprint from the table's output (menu slot 301) to hotbar slot 0.
    click_widget(game, "slot-301", "slot-0")
    game.raw("close", timeout=30)
    game.wait(3)
    counts = game.raw("inventory", timeout=30)["counts"]
    checks.that("probe: the used blueprint is back in the player's inventory",
                counts.get(BLUEPRINT, 0) >= 1, counts)

    # Place the builder with a real right click. Player south, facing south, build box north.
    builder = (0, TOP, 2)
    game.give(BUILDER)
    game.stand(builder[0] + 0.5, TOP, builder[2] + 2.5)
    hit = game.aim((builder[0], TOP, builder[2] - 1), "up")
    checks.that("probe: crosshair is on the floor where the builder will be placed", "block" in hit, hit)
    game.click()
    game.wait(6)
    state = game.block(*builder)
    checks.that("probe: a real right click places the builder facing south",
                state.startswith(BUILDER) and "facing=south" in state, state)

    # Open the builder menu and drag the blueprint from hotbar slot 0 into slot 300.
    game.raw("look-at", "block", *builder, "south", timeout=30)
    game.raw("interact", *builder, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    click_widget(game, "slot-0", "slot-300")
    game.wait(6)
    server_slots = game.slots(builder)
    checks.that("probe: the used blueprint sits in the builder's snapshot slot",
                bool(server_slots) and server_slots[0] is not None and server_slots[0].get("item") == BLUEPRINT,
                server_slots)
    game.raw("close", timeout=30)
    game.wait(3)

    # Charge and supply stone through the container capability, then wait for the build.
    game.bc("builder", "charge", *builder, 2000)
    game.raw("container", *builder, "minecraft:stone", 27, timeout=30)
    game.wait(10)
    seen = ""
    for _ in range(200):
        game.wait(5)
        seen = game.bc("builder", *builder)
        if "done=true" in seen or "status=3" in seen:
            break
    data = builder_state(game, builder)
    checks.that("probe: the builder finishes the 3x3x3 blueprint", data.get("done") == "true", seen)
    base = (builder[0], TOP, builder[2] - 1)
    mismatches = []
    for y in range(3):
        for z in range(3):
            for x in range(3):
                pos = (base[0] + x, base[1] + y, base[2] + z)
                want = "minecraft:air" if (x, y, z) == (1, 1, 1) else "minecraft:stone"
                got = game.block(*pos)
                if not got.startswith(want):
                    mismatches.append((pos, got, want))
    checks.that("probe: every cell matches the 3x3x3 blueprint", not mismatches, mismatches[:6])
    checks.that("probe: the blueprint went back to the resource slots after completing",
                any(stack and stack.get("item") == BLUEPRINT for stack in game.slots(builder)),
                game.slots(builder))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp21")
    parser.add_argument("--only", default="")
    parser.add_argument("--skip-reenter", action="store_true")
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    for log_name in ("commands.log", "client.log"):
        (EVIDENCE / log_name).write_text("")
    wanted = [name.strip() for name in args.only.split(",") if name.strip()] or list(PARTS)
    game = Game(args.task, open(EVIDENCE / "commands.log", "a"))
    checks = Checks(game)
    try:
        game.start()
        for name in wanted:
            prefix = PARTS[name][0][0]
            print(f"== {name} ==", flush=True)
            before_stops = game.stopped_groups()
            globals()[name](game, checks)
            after_stops = game.stopped_groups()
            if after_stops > before_stops:
                checks.that(f"{name}: the mod's wasm group did not stop", False,
                            f"{after_stops - before_stops} new \"stopped its group\" line(s)")
        if not args.skip_reenter:
            game.delete_worlds()
    finally:
        game.quit()
        game.stop()
        for result in checks.results:
            game.log.write(json.dumps(result, ensure_ascii=False) + "\n")
        game.log.close()
    failed = checks.failed()
    print(f"\n{len(checks.results) - len(failed)}/{len(checks.results)} checks passed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
