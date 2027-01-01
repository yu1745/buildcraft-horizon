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
import statistics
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
MODULE = "buildcraftcore:redstone_control_module"
WRENCH = "buildcraftcore:wrench"
SOCKET_ERRORS = (ControlError, OSError, ValueError)
PARTS = {
    "probe": ("probe:", ("wp21-probe-",)),
    "mixed": ("mixed:", ("wp21-mixed-",)),
    "template": ("template:", ("wp21-template-",)),
    "excavate": ("excavate:", ("wp21-excavate-",)),
    "shortage": ("shortage:", ("wp21-shortage-",)),
    "energy": ("energy:", ("wp21-energy-",)),
    "pause": ("pause:", ("wp21-pause-",)),
    "reenter": ("reenter:", ("wp21-reenter-",)),
    "unload": ("unload:", ("wp21-unload-",)),
    "crosschunk": ("crosschunk:", ("wp21-crosschunk-",)),
    "cancel": ("cancel:", ("wp21-cancel-",)),
    "external": ("external:", ("wp21-external-",)),
    "path": ("path:", ("wp21-path-",)),
    "gui": ("gui:", ("wp21-gui-",)),
    "ghost": ("ghost", ("wp21-ghost-",)),
    "perf": ("perf:", ("wp21-perf-",)),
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
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"], stdout=self.output, stderr=subprocess.STDOUT,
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
        # Across worlds the server can keep the previous slot while the client shows slot 1.
        # Force a real hotbar change so Horizon sends SetCarriedItem for slot 1.
        self.raw("select", 9, timeout=30)
        for text in ("gamerule minecraft:spawn_mobs false",
                     f"fill -16 {TOP - 1} -16 40 {TOP - 1} 40 minecraft:stone",
                     f"fill -16 {TOP} -16 40 {TOP + 6} 40 minecraft:air",
                     f"fill -16 {TOP + 7} -16 40 {TOP + 12} 40 minecraft:air"):
            self.command(text)
        self.wait(10)
        self.raw("select", 1, timeout=30)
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

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {
            "frames": reply["frames"],
            "avg_fps": reply["avg_fps"],
            "low_1pct_fps": reply["low_1pct_fps"],
            "frame_p50_ms": reply["p50_ms"],
            "frame_p95_ms": reply["p95_ms"],
            "frame_p99_ms": reply["p99_ms"],
            "frame_max_ms": reply["max_ms"],
        }

    def steady(self, rounds=6, seconds=2):
        first = self.bench(seconds)
        for _ in range(rounds):
            second = self.bench(seconds)
            if max(first["frame_p95_ms"], second["frame_p95_ms"]) <= 4.0 * min(
                first["frame_p95_ms"], second["frame_p95_ms"]
            ):
                break
            first = second
        return self.bench(seconds)

    def clocks(self, samples=5):
        found = []
        for _ in range(samples):
            self.wait(15)
            fields = re.findall(r"(\w+)=([\d.]+)", self.bc("stats").rsplit("|", 1)[-1])
            found.append({key: float(value) for key, value in fields})
        return found

    def mode(self, name):
        self.command(f"gamemode {name}")
        self.wait(5)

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
    held = game.command("data get entity @s SelectedItem")
    if not any(ARCHITECT in line for line in held):
        raise SystemExit(f"server is not holding the architect at {pos}: {held}")
    game.click()
    game.wait(4)
    state = game.block(*pos)
    if not state.startswith(ARCHITECT) or "facing=south" not in state:
        raise SystemExit(f"architect placement failed at {pos}: {state}")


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


def snapshot_hash(game):
    lines = game.command("bc snapshot")
    for line in lines:
        match = re.match(r"([0-9a-f]{64}) ", line)
        if match:
            return match.group(1)
    return None


def wait_ticks(game, predicate, limit=300, step=3):
    for _ in range(limit):
        game.wait(step)
        value = predicate()
        if value:
            return value
    return predicate()


def supply(game, builder, item, count):
    left = count
    while left > 0:
        part = min(64, left)
        game.raw("container", *builder, item, part, timeout=30)
        left -= part


def close_menu(game):
    try:
        game.raw("close", timeout=30)
    except SOCKET_ERRORS:
        pass
    game.wait(3)


def scan_area(game, table, source, size, blank=BLUEPRINT, setup=None):
    x0, y0, z0 = source
    sx, sy, sz = size
    game.command(f"fill {x0} {y0} {z0} {x0 + sx - 1} {y0 + sy - 1} {z0 + sz - 1} minecraft:air")
    if setup:
        setup()
    make_architect(game, table)
    game.command(
        f"data merge block {table[0]} {table[1]} {table[2]} "
        f"{{Min:[I;{x0},{y0},{z0}],Max:[I;{x0 + sx - 1},{y0 + sy - 1},{z0 + sz - 1}],Valid:1b,MarkerBox:0b}}"
    )
    game.empty_hand()
    used = scan_one(game, table, blank=blank)
    if used is None:
        return None
    click_widget(game, "slot-301", "slot-0")
    close_menu(game)
    return snapshot_hash(game)


def put_blueprint_in_builder(game, builder, face="south"):
    open_builder(game, builder, face)
    ui = game.ui()
    # The used blueprint sits in the player's first hotbar slot after `scan_one`.
    click_widget(game, "slot-0", "slot-300")
    game.wait(5)
    close_menu(game)


def simple_stone_blueprint(game, source=(10, TOP, 0), size=(2, 1, 1), blank=BLUEPRINT):
    def setup():
        x0, y0, z0 = source
        sx, sy, sz = size
        game.command(f"fill {x0} {y0} {z0} {x0 + sx - 1} {y0 + sy - 1} {z0 + sz - 1} minecraft:stone")
    return scan_area(game, (10, TOP, 4), source, size, blank=blank, setup=setup)


def click_widget(game, widget, target=None):
    ui = game.ui()
    bounds = ui[widget]["bounds"]
    game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
    game.wait(2)
    if target:
        bounds = ui[target]["bounds"]
        game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
        game.wait(2)


def click_at(game, x, y):
    game.raw("click-at", round(x), round(y), timeout=30)
    game.wait(3)


PANEL_ORIGIN = (192, 69)


def click_builder_switch(game, index):
    """Click one of the builder's three switches: 0 needMaterial, 1 rotate, 2 excavate."""
    x = PANEL_ORIGIN[0] + 178 + index * 18 + 9
    y = PANEL_ORIGIN[1] + 196 + 9
    click_at(game, x, y)


def toggle_architect_creative(game, table):
    game.raw("look-at", "block", *table, "south", timeout=30)
    game.raw("interact", *table, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    ui = game.ui()
    mode = ui.get("mode")
    if mode is None:
        return False
    click_at(game, mode["bounds"][0] + mode["bounds"][2] / 2, mode["bounds"][1] + mode["bounds"][3] / 2)
    game.wait(4)
    close_menu(game)
    return True


def builder_state(game, pos):
    line = game.bc("builder", *pos)
    out = {}
    for part in line.split():
        if "=" in part:
            key, value = part.split("=", 1)
            out[key] = value
    return out


def resource_counts(game, pos):
    out = {}
    for stack in game.slots(pos)[1:]:
        if stack:
            out[stack["item"]] = out.get(stack["item"], 0) + stack["count"]
    return out


def blueprint_box(state):
    low = [int(v) for v in re.findall(r"-?\d+", state["low"])]
    high = [int(v) for v in re.findall(r"-?\d+", state["high"])]
    return low, high


def engine_pushed(game, pos):
    lines = game.command(f"data get block {pos[0]} {pos[1]} {pos[2]} Pushed")
    text = " ".join(lines)
    match = re.search(r"(\d+)L", text)
    return int(match.group(1)) if match else None


def expected_place_spend(builder, cells):
    total = 0
    for cell in cells:
        dx = cell[0] - builder[0]
        dy = cell[1] - builder[1]
        dz = cell[2] - builder[2]
        target = int(math.floor(math.sqrt(dx * dx + dy * dy + dz * dz) * 10 * 1_000_000))
        total += (target + 1) // 2
    return total


def state_parts(text):
    match = re.match(r"([^\[\s]+)(?:\[([^\]]*)\])?", text.strip())
    if not match:
        return "", {}
    properties = {}
    if match.group(2):
        for pair in match.group(2).split(","):
            key, value = pair.split("=", 1)
            properties[key] = value
    return match.group(1), properties


def turn_dir(direction, turns):
    ring = ["north", "east", "south", "west"]
    return ring[(ring.index(direction) + turns) % 4] if direction in ring else direction


STAND_FOR = {
    "south": ((0.5, 2.5), "south"),
    "north": ((0.5, -2.5), "north"),
    "east": ((2.5, 0.5), "east"),
    "west": ((-2.5, 0.5), "west"),
}


def place_builder(game, builder, facing):
    (dx, dz), face = STAND_FOR[facing]
    game.give(BUILDER)
    game.stand(builder[0] + dx, TOP, builder[2] + dz)
    hit = game.aim((builder[0], TOP - 1, builder[2]), "up")
    if "block" not in hit:
        raise SystemExit(f"could not aim at the floor under the builder for {facing}")
    game.click()
    game.wait(6)
    state = game.block(*builder)
    if not (state.startswith(BUILDER) and f"facing={facing}" in state):
        raise SystemExit(f"builder did not face {facing}: {state}")
    return face


def open_builder(game, builder, face):
    game.raw("look-at", "block", *builder, face, timeout=30)
    game.raw("interact", *builder, face, "--hold", 0.3, timeout=30)
    game.wait(5)


def charge_full(game, builder):
    game.bc("builder", "charge", *builder, 16000)


def wait_done(game, builder, checks, name, limit=400, keep_full=False):
    seen = ""
    for _ in range(limit):
        if keep_full:
            charge_full(game, builder)
        game.wait(3)
        seen = game.bc("builder", *builder)
        if "done=true" in seen:
            return seen
    checks.that(f"{name}: the builder finishes", False, seen)
    return seen


def entity_near(game, kind, pos, radius=0.3):
    lines = game.command(
        f"data get entity @e[type={kind},x={pos[0]},y={pos[1]},z={pos[2]},distance=..{radius},limit=1]"
    )
    text = " ".join(lines)
    return None if "found no entity" in text.lower() or "no entity" in text.lower() else text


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
    hit = game.aim((builder[0], TOP - 1, builder[2]), "up")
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
    started = builder_state(game, builder)
    low = started.get("low")
    high = started.get("high")
    checks.that("probe: the builder reports its building box",
                low is not None and high is not None, started)
    seen = ""
    for _ in range(200):
        game.wait(5)
        seen = game.bc("builder", *builder)
        if "done=true" in seen or "status=3" in seen:
            break
    data = builder_state(game, builder)
    checks.that("probe: the builder finishes the 3x3x3 blueprint",
                data.get("done") == "true" and int(data.get("spent", "0")) > 0, seen)
    low = [int(v) for v in re.findall(r"-?\d+", data["low"])]
    high = [int(v) for v in re.findall(r"-?\d+", data["high"])]
    mismatches = []
    for y in range(low[1], high[1] + 1):
        for z in range(low[2], high[2] + 1):
            for x in range(low[0], high[0] + 1):
                pos = (x, y, z)
                local = (x - low[0], y - low[1], z - low[2])
                want = "minecraft:air" if local == (1, 1, 1) else "minecraft:stone"
                got = game.block(*pos)
                if not got.startswith(want):
                    mismatches.append((pos, got, want))
    checks.that("probe: every cell matches the 3x3x3 blueprint", not mismatches, mismatches[:6])
    checks.that("probe: the builder clears snapshot_type when the job ends",
                "snapshot_type=none" in game.block(*builder), game.block(*builder))
    checks.that("probe: the blueprint went back to the resource slots after completing",
                any(stack and stack.get("item") == BLUEPRINT for stack in game.slots(builder)),
                game.slots(builder))


SOURCE_ORIGIN = (10, TOP, 0)


def source_pos(x, y, z):
    return (SOURCE_ORIGIN[0] + x, SOURCE_ORIGIN[1] + y, SOURCE_ORIGIN[2] + z)


def build_mixed_source(game):
    """A 3x3x3 source with stairs, a bed, a door, a sign, a chest with contents, an engine, a
    pipe, an enclosed water source and an item frame holding a diamond."""
    x0, y0, z0 = SOURCE_ORIGIN
    game.command(f"fill {x0} {y0} {z0} {x0 + 2} {y0 + 2} {z0 + 2} minecraft:stone")
    game.set(*source_pos(0, 0, 0), "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]")
    game.set(*source_pos(1, 0, 0), "minecraft:red_bed[facing=east,part=foot,occupied=false]")
    game.set(*source_pos(2, 0, 0), "minecraft:red_bed[facing=east,part=head,occupied=false]")
    game.set(*source_pos(0, 0, 2), "minecraft:oak_door[facing=east,half=lower,hinge=left,open=false,powered=false]")
    game.set(*source_pos(0, 1, 2), "minecraft:oak_door[facing=east,half=upper,hinge=left,open=false,powered=false]")
    game.set(*source_pos(1, 0, 2), "minecraft:oak_sign[rotation=8,waterlogged=false]")
    game.set(*source_pos(1, 2, 0), "minecraft:chest[facing=north,type=single,waterlogged=false]")
    game.command(f'data merge block {source_pos(1, 2, 0)[0]} {source_pos(1, 2, 0)[1]} {source_pos(1, 2, 0)[2]} '
                 '{Items:[{Slot:0b,id:"minecraft:stone",count:5},{Slot:1b,id:"minecraft:diamond",count:2}]}')
    game.command(f'data merge block {source_pos(1, 0, 2)[0]} {source_pos(1, 0, 2)[1]} {source_pos(1, 0, 2)[2]} '
                 '{front_text:{messages:["hello","","",""],color:"black"}}')
    game.set(*source_pos(0, 2, 2), "buildcraftcore:engine[type=stone,facing=north]")
    game.set(*source_pos(2, 2, 2), "buildcrafttransport:pipe_holder[kind=wood_item,down=false,up=false,north=false,south=false,west=false,east=false,plug=false,wire=false]")
    # Summon the item frame on the south face of the stone at local (2,2,0), holding a diamond.
    fx, fy, fz = source_pos(2, 2, 0)
    game.command(
        f"summon minecraft:item_frame {fx + 0.5} {fy} {fz + 0.5} "
        f'{{Facing:3b,block_pos:[I;{fx},{fy},{fz}],Item:{{id:"minecraft:diamond",count:1}}}}'
    )
    game.wait(6)
    # Water last, so the enclosed source does not flow before its walls exist.
    game.set(*source_pos(1, 1, 1), "minecraft:water[level=0]")
    game.wait(6)


def scan_mixed(game, checks):
    build_mixed_source(game)
    make_architect(game, (10, TOP, 4))
    game.command(f"data merge block 10 {TOP} 4 "
                 f"{{Min:[I;{SOURCE_ORIGIN[0]},{SOURCE_ORIGIN[1]},{SOURCE_ORIGIN[2]}],"
                 f"Max:[I;{SOURCE_ORIGIN[0] + 2},{SOURCE_ORIGIN[1] + 2},{SOURCE_ORIGIN[2] + 2}],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    used = scan_one(game, (10, TOP, 4), timeout=60)
    checks.that("mixed: the 3x3x3 mixed blueprint scans", used is not None, used)
    click_widget(game, "slot-301", "slot-0")
    game.raw("close", timeout=30)
    game.wait(3)
    hsh = snapshot_hash(game)
    if hsh:
        entities = game.command(f"bc snapshot entities {hsh}")
        checks.that("mixed: the scan keeps the item frame with its diamond",
                    any("minecraft:item_frame" in line and "minecraft:diamond" in line for line in entities),
                    entities)
    return hsh


def mixed(game, checks):
    """The 3x3x3 mixed blueprint built once in each cardinal facing, with full material audit."""
    turns_for = {"south": 0, "west": 1, "north": 2, "east": 3}
    for facing in ("south", "west", "north", "east"):
        game.new_world(f"mixed-{facing}")
        scan_mixed(game, checks)
        builder = (0, TOP, 2)
        face = place_builder(game, builder, facing)
        open_builder(game, builder, face)
        click_widget(game, "slot-0", "slot-300")
        game.wait(6)
        game.raw("close", timeout=30)
        game.wait(3)
        charge_full(game, builder)
        loaded = builder_state(game, builder)
        checks.that(f"mixed {facing}: the blueprint is loaded before building",
                    loaded.get("kind") == "blueprint" and loaded.get("cells") == "27", loaded)
        supplied = {
            "minecraft:stone": 25,
            "minecraft:red_bed": 2,
            "minecraft:oak_door": 2,
            "minecraft:oak_stairs": 2,
            "minecraft:oak_sign": 2,
            "minecraft:chest": 2,
            "buildcraftenergy:engine_stone": 2,
            "buildcrafttransport:wood_item": 2,
            "minecraft:item_frame": 2,
            "minecraft:diamond": 4,
        }
        for item, count in supplied.items():
            game.raw("container", *builder, item, count, timeout=30)
        game.bc("fluid", "put", *builder, "water", 2000)
        game.wait(6)
        started = builder_state(game, builder)
        if "low" not in started:
            checks.that(f"mixed {facing}: builder state is readable", False, started)
            continue
        wait_done(game, builder, checks, f"mixed {facing}", keep_full=True)
        state = builder_state(game, builder)
        checks.that(f"mixed {facing}: the blueprint finishes in place",
                    state.get("done") == "true" and state.get("placed") == "26"
                    and state.get("correct") == "27", state)
        low = [int(v) for v in re.findall(r"-?\d+", state["low"])]
        high = [int(v) for v in re.findall(r"-?\d+", state["high"])]
        turns = turns_for[facing]

        def at(x, y, z):
            local = [x, y, z]
            turned = {
                0: local,
                1: [2 - z, y, x],
                2: [2 - x, y, 2 - z],
                3: [z, y, 2 - x],
            }[turns]
            return (low[0] + turned[0], low[1] + turned[1], low[2] + turned[2])

        bad = []
        checks_wanted = {
            (0, 0, 0): ("minecraft:oak_stairs", {"facing": turn_dir("east", turns), "half": "bottom"}),
            (1, 0, 0): ("minecraft:red_bed", {"facing": turn_dir("east", turns), "part": "foot"}),
            (2, 0, 0): ("minecraft:red_bed", {"facing": turn_dir("east", turns), "part": "head"}),
            (0, 0, 2): ("minecraft:oak_door", {"facing": turn_dir("east", turns), "half": "lower"}),
            (0, 1, 2): ("minecraft:oak_door", {"facing": turn_dir("east", turns), "half": "upper"}),
            (1, 0, 2): ("minecraft:oak_sign", {}),
            (1, 2, 0): ("minecraft:chest", {"facing": turn_dir("north", turns)}),
            (0, 2, 2): ("buildcraftcore:engine", {"type": "stone", "facing": turn_dir("north", turns)}),
            (2, 2, 2): ("buildcrafttransport:pipe_holder", {"kind": "wood_item"}),
            (1, 1, 1): ("minecraft:water", {"level": "0"}),
        }
        for y in range(3):
            for z in range(3):
                for x in range(3):
                    got = game.block(*at(x, y, z))
                    ident, props = state_parts(got)
                    wanted = checks_wanted.get((x, y, z), ("minecraft:stone", {}))
                    if ident != wanted[0]:
                        bad.append(((x, y, z), got, wanted[0]))
                        continue
                    for key, value in wanted[1].items():
                        if props.get(key) != value:
                            bad.append(((x, y, z), got, f"{key}={value}"))
        checks.that(f"mixed {facing}: every block state matches the rotated blueprint", not bad, bad[:8])
        sign_text = " ".join(game.command(f"data get block {at(1, 0, 2)[0]} {at(1, 0, 2)[1]} {at(1, 0, 2)[2]}"))
        checks.that(f"mixed {facing}: the sign keeps its text block entity", "hello" in sign_text, sign_text[:200])
        chest_slots = game.slots(at(1, 2, 0))
        checks.that(f"mixed {facing}: the chest deferred contents arrived in their slots",
                    chest_slots[:2] == [{"count": 5, "item": "minecraft:stone"},
                                        {"count": 2, "item": "minecraft:diamond"}], chest_slots[:4])
        # The scan recorded the frame at [2.5, 2.5, 0.03125]; Horizon's ItemFrame
        # bounds put the center 0.03125 from the attached block along its facing.
        frame_local = {
            0: (2.5, 2.5, 0.03125),
            1: (3.0 - 0.03125, 2.5, 2.5),
            2: (3.0 - 2.5, 2.5, 3.0 - 0.03125),
            3: (0.03125, 2.5, 3.0 - 2.5),
        }[turns]
        frame_pos = [low[0] + frame_local[0], low[1] + frame_local[1], low[2] + frame_local[2]]
        frame_nbt = entity_near(game, "minecraft:item_frame", frame_pos, 0.4)
        want_facing = [3, 4, 2, 5][turns]
        checks.that(f"mixed {facing}: the item frame is spawned at its rotated position",
                    frame_nbt is not None and f"Facing:{want_facing}b" in frame_nbt.replace(" ", "")
                    and "minecraft:diamond" in frame_nbt,
                    frame_nbt[:300] if frame_nbt else "missing")
        left = resource_counts(game, builder)
        expected_left = {
            "minecraft:stone": 3,
            "minecraft:red_bed": 1,
            "minecraft:oak_door": 1,
            "minecraft:oak_stairs": 1,
            "minecraft:oak_sign": 1,
            "minecraft:chest": 1,
            "buildcraftenergy:engine_stone": 1,
            "buildcrafttransport:wood_item": 1,
            "minecraft:item_frame": 1,
            "minecraft:diamond": 1,
            BLUEPRINT: 1,
        }
        checks.that(f"mixed {facing}: materials balance exactly (supplied = used + left)",
                    left == expected_left, f"left={left} expected={expected_left}")
        fluid = game.bc("fluid", "contents", *builder)
        checks.that(f"mixed {facing}: 1000 mB of water is left in the tanks after placing 1000 mB",
                    "water" in fluid and "1000" in fluid, fluid)


def template(game, checks):
    """A scanned template builds every filled cell with the selector block and leaves holes air."""
    game.new_world("template")
    source, size = (10, TOP, 0), (4, 1, 2)

    def setup():
        game.set(11, TOP, 0, "minecraft:stone")
        game.set(12, TOP, 1, "minecraft:oak_planks")

    hsh = scan_area(game, (10, TOP, 4), source, size, blank=TEMPLATE, setup=setup)
    checks.that("template: the 4x1x2 template scans", hsh is not None, hsh)
    line = game.bc("snapshot")
    checks.that("template: the library entry is 4x1x2 template",
                " template 4x1x2 " in line, line)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    loaded = builder_state(game, builder)
    checks.that("template: the builder loads the template (kind=template, 8 cells)",
                loaded.get("kind") == "template" and loaded.get("cells") == "8", loaded)
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", 10)
    wait_done(game, builder, checks, "template")
    state = builder_state(game, builder)
    checks.that("template: the template completes all filled cells",
                state.get("done") == "true" and state.get("placed") == "2", state)
    low, high = blueprint_box(state)
    bad = []
    filled = {(1, 0, 0), (2, 0, 1)}
    for z in range(size[2]):
        for y in range(size[1]):
            for x in range(size[0]):
                pos = (low[0] + x, low[1] + y, low[2] + z)
                got = game.block(*pos)
                want = "minecraft:stone" if (x, y, z) in filled else "minecraft:air"
                if not got.startswith(want):
                    bad.append((pos, got, want))
    checks.that("template: filled cells got the selector block and holes stayed air",
                not bad, bad[:8])
    left = resource_counts(game, builder)
    checks.that("template: two selector stones were consumed and the template returned",
                left.get("minecraft:stone") == 8 and left.get(TEMPLATE) == 1 and left.get(BLUEPRINT, 0) == 0,
                left)


def excavate_pair(game, tag):
    """A fresh world with a 2x1x2 blueprint in a builder; returns (builder, low, high)."""
    game.new_world(tag)
    source, size = (10, TOP, 0), (2, 1, 2)

    def setup():
        game.set(10, TOP, 0, "minecraft:stone")
        game.set(11, TOP, 1, "minecraft:stone")

    hsh = scan_area(game, (10, TOP, 4), source, size, setup=setup)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    return hsh, builder, face, low, high


def excavate(game, checks):
    """Debris and air cells are dug with canExcavate on, stay pending when off, and bedrock is left."""
    hsh, builder, face, low, high = excavate_pair(game, "excavate")
    checks.that("excavate: the 2x1x2 blueprint scans", hsh is not None, hsh)
    stone_cells = [(low[0], low[1], low[2]), (low[0] + 1, low[1], low[2] + 1)]
    air_cells = [(low[0] + 1, low[1], low[2]), (low[0], low[1], low[2] + 1)]
    game.set(*stone_cells[0], "minecraft:dirt")
    game.set(*air_cells[0], "minecraft:cobblestone")
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", 2)
    wait_done(game, builder, checks, "excavate on")
    state = builder_state(game, builder)
    final = [game.block(*stone_cells[0]), game.block(*stone_cells[1]),
             game.block(*air_cells[0]), game.block(*air_cells[1])]
    checks.that("excavate on: debris and the stray block are broken, both stones placed",
                state.get("done") == "true" and state.get("placed") == "2"
                and int(state.get("broken", "0")) >= 2
                and final[0].startswith("minecraft:stone") and final[1].startswith("minecraft:stone")
                and final[2].startswith("minecraft:air") and final[3].startswith("minecraft:air"),
                f"state={state} final={final}")

    recovered = resource_counts(game, builder)
    checks.that("excavate on: both drops reach the resource slots exactly once",
                recovered == {"minecraft:dirt": 1, "minecraft:cobblestone": 1, BLUEPRINT: 1}, recovered)

    # The same blueprint with canExcavate turned off by the GUI switch: debris stays, the
    # empty stone cell is still built, and toggling it back on completes the job.
    hsh, builder2, face2, low, high = excavate_pair(game, "excavate-off")
    checks.that("excavate: the 2x1x2 blueprint scans for the off case", hsh is not None, hsh)
    open_builder(game, builder2, face2)
    click_builder_switch(game, 2)
    close_menu(game)
    state = builder_state(game, builder2)
    checks.that("excavate off: the GUI switch clears can_excavate",
                state.get("can_excavate") == "false", state)
    stone2 = [(low[0], low[1], low[2]), (low[0] + 1, low[1], low[2] + 1)]
    air2 = [(low[0] + 1, low[1], low[2]), (low[0], low[1], low[2] + 1)]
    game.set(*stone2[0], "minecraft:dirt")
    game.set(*air2[0], "minecraft:cobblestone")
    charge_full(game, builder2)
    # Only one stone: with excavate off the builder places the free cell and waits. Turning
    # excavate back on digs the debris, then waits for the second stone instead of finishing
    # before the toggle can be observed.
    supply(game, builder2, "minecraft:stone", 1)
    game.wait(50)
    state = builder_state(game, builder2)
    checks.that("excavate off: the builder does not dig the debris or stray block",
                state.get("done") == "false" and state.get("broken") == "0"
                and state.get("can_excavate") == "false"
                and state.get("placed") == "1"
                and game.block(*stone2[0]).startswith("minecraft:dirt")
                and game.block(*air2[0]).startswith("minecraft:cobblestone"),
                f"state={state} dirt={game.block(*stone2[0])} stray={game.block(*air2[0])}")
    open_builder(game, builder2, face2)
    click_builder_switch(game, 2)
    close_menu(game)
    state = builder_state(game, builder2)
    checks.that("excavate off: the GUI switch turns it back on",
                state.get("can_excavate") == "true" and state.get("done") == "false"
                and state.get("broken") == "2"
                and game.block(*air2[0]).startswith("minecraft:air"),
                f"state={state} stray={game.block(*air2[0])}")
    supply(game, builder2, "minecraft:stone", 1)
    wait_done(game, builder2, checks, "excavate re-enabled", keep_full=True)
    state = builder_state(game, builder2)
    final = [game.block(*stone2[0]), game.block(*stone2[1]),
             game.block(*air2[0]), game.block(*air2[1])]
    checks.that("excavate re-enabled: the paused cells finish and match the blueprint",
                state.get("done") == "true" and int(state.get("broken", "0")) >= 2
                and final[0].startswith("minecraft:stone") and final[1].startswith("minecraft:stone")
                and final[2].startswith("minecraft:air") and final[3].startswith("minecraft:air"),
                f"state={state} final={final}")

    # A single bedrock cell cannot be excavated, so the builder stays unfinished and leaves it.
    game.new_world("excavate-bedrock")
    source1, size1 = (10, TOP, 0), (1, 1, 1)
    hsh = scan_area(game, (10, TOP, 4), source1, size1,
                    setup=lambda: game.set(10, TOP, 0, "minecraft:stone"))
    checks.that("excavate: the 1x1x1 blueprint scans", hsh is not None, hsh)
    builder3 = (0, TOP, 2)
    face3 = place_builder(game, builder3, "south")
    put_blueprint_in_builder(game, builder3, face3)
    low, high = blueprint_box(builder_state(game, builder3))
    game.set(*low, "minecraft:bedrock")
    charge_full(game, builder3)
    supply(game, builder3, "minecraft:stone", 1)
    game.wait(60)
    state = builder_state(game, builder3)
    checks.that("excavate: bedrock is never broken and the job does not claim completion",
                state.get("done") == "false" and state.get("broken") == "0"
                and state.get("break_tasks") == "0"
                and game.block(*low).startswith("minecraft:bedrock"),
                f"state={state} block={game.block(*low)}")


def shortage(game, checks):
    """Missing planks stop the job with the right requirement display; creative waives materials."""
    game.new_world("shortage")
    source, size = (10, TOP, 0), (2, 1, 2)

    def setup():
        for x in (10, 11):
            game.set(x, TOP, 0, "minecraft:stone")
            game.set(x, TOP, 1, "minecraft:oak_planks")

    hsh = scan_area(game, (10, TOP, 4), source, size, setup=setup)
    checks.that("shortage: the mixed-material 2x1x2 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", 2)
    game.wait(60)
    state = builder_state(game, builder)
    display = game.bc("builder", "display", *builder)
    checks.that("shortage: the two stone cells finish while the two plank cells wait",
                state.get("done") == "false" and state.get("placed") == "2"
                and game.block(low[0], low[1], low[2]).startswith("minecraft:stone")
                and game.block(low[0] + 1, low[1], low[2]).startswith("minecraft:stone")
                and game.block(low[0], low[1], low[2] + 1).startswith("minecraft:air"),
                state)
    checks.that("shortage: the requirement display asks for exactly two oak planks",
                "minecraft:oak_planksx2" in display and "minecraft:stone" not in display, display)
    supply(game, builder, "minecraft:oak_planks", 2)
    wait_done(game, builder, checks, "shortage")
    state = builder_state(game, builder)
    final = [game.block(low[0] + x, low[1], low[2] + z) for z in range(2) for x in range(2)]
    checks.that("shortage: supplying planks resumes and completes the blueprint",
                state.get("done") == "true" and state.get("placed") == "4"
                and all(text.startswith("minecraft:stone" if index < 2 else "minecraft:oak_planks")
                        for index, text in enumerate(final)),
                f"state={state} final={final}")

    # Creative insertion of a blueprint allowing creative mode needs no materials at all.
    game.new_world("shortage-creative")
    source2, size2 = (10, TOP, 0), (2, 1, 1)
    game.command(f"fill 10 {TOP} 0 11 {TOP} 0 minecraft:stone")
    make_architect(game, (10, TOP, 4))
    toggled = toggle_architect_creative(game, (10, TOP, 4))
    game.command(f"data merge block 10 {TOP} 4 "
                 f"{{Min:[I;10,{TOP},0],Max:[I;11,{TOP},0],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    used = scan_one(game, (10, TOP, 4))
    checks.that("shortage: the blueprint scans with AllowCreative enabled",
                toggled and used is not None, f"toggled={toggled} used={used is not None}")
    if used is None:
        return
    click_widget(game, "slot-301", "slot-0")
    close_menu(game)
    builder2 = (0, TOP, 2)
    face2 = place_builder(game, builder2, "south")
    put_blueprint_in_builder(game, builder2, face2)
    loaded = builder_state(game, builder2)
    checks.that("shortage: a creative inserter of an allowCreative blueprint sets need_material=false",
                loaded.get("kind") == "blueprint" and loaded.get("need_material") == "false", loaded)
    charge_full(game, builder2)
    wait_done(game, builder2, checks, "shortage creative", keep_full=True)
    state = builder_state(game, builder2)
    low, high = blueprint_box(state)
    placed = [game.block(low[0], low[1], low[2]), game.block(low[0] + 1, low[1], low[2])]
    left = resource_counts(game, builder2)
    checks.that("shortage: the creative blueprint builds without consuming any material",
                state.get("done") == "true" and state.get("placed") == "2"
                and all(text.startswith("minecraft:stone") for text in placed)
                and left == {BLUEPRINT: 1},
                f"state={state} placed={placed} left={left}")


def use_item_on_builder(game, builder, face, item):
    """Stand facing the builder, hold `item` and right click the builder."""
    game.give(item, 1, select=True)
    (dx, dz), _ = STAND_FOR[face]
    game.stand(builder[0] + dx, TOP, builder[2] + dz)
    hit = game.aim(builder, face)
    if "block" not in hit:
        raise SystemExit(f"could not aim at the builder at {builder}")
    game.click()
    game.wait(5)


def inventory_count(game, item):
    return game.raw("inventory", timeout=30)["counts"].get(item, 0)


def box_cells(low, high):
    return [(x, y, z) for y in range(low[1], high[1] + 1)
            for z in range(low[2], high[2] + 1) for x in range(low[0], high[0] + 1)]


def box_counts(game, low, high):
    reply = game.raw("blocks", *low, *high, timeout=60)
    return reply.get("counts", {}), reply.get("blocks", [])


def tank_fluid(game, builder, fluid="minecraft:water"):
    line = game.bc("fluid", "contents", *builder)
    total = 0
    prefix = fluid + ":"
    for part in line.split():
        if not part.startswith("tank") or "=" not in part:
            continue
        rest = part.split("=", 1)[1]
        if rest.startswith(prefix):
            total += int(rest[len(prefix):].split("/", 1)[0])
    return total


def drop_counts(game, radius=24):
    out = {}
    reply = game.raw("entities", radius, "item", timeout=30)
    for entity in reply.get("entities", []):
        stack = entity.get("item") or {}
        if stack.get("item"):
            out[stack["item"]] = out.get(stack["item"], 0) + int(stack.get("count", 0))
    return out


def wait_for(game, predicate, limit=200, step=3):
    for _ in range(limit):
        game.wait(step)
        value = predicate()
        if value:
            return value
    return predicate()


def fill_from_bucket(game, builder, face, item="minecraft:water_bucket"):
    game.give(item, 1, select=True)
    (dx, dz), _ = STAND_FOR[face]
    game.stand(builder[0] + dx, TOP, builder[2] + dz)
    # A single click: in creative the bucket is not consumed, so a held interaction would fill
    # once per use tick instead of dropping exactly one bucket into the tank.
    hit = game.aim(builder, face)
    if "block" not in hit:
        raise SystemExit(f"could not aim at the builder at {builder}")
    game.click()
    game.wait(8)
    if game.status().get("screen") == "container":
        close_menu(game)


def energy(game, checks):
    """A real engine charges the builder; the engine's push, received and spent all balance."""
    game.new_world("energy")
    source, size = (10, TOP, 0), (2, 1, 2)

    def setup():
        for x in (10, 11):
            for z in (0, 1):
                game.set(x, TOP, z, "minecraft:stone")

    hsh = scan_area(game, (10, TOP, 4), source, size, setup=setup)
    checks.that("energy: the 2x1x2 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    cells = [(x, y, z) for y in range(low[1], high[1] + 1)
             for z in range(low[2], high[2] + 1) for x in range(low[0], high[0] + 1)]
    debris = cells[0]
    # Dirt on one target cell forces one break task: hardness 0.5 -> 32*(0.5+1) = 48 MJ
    # target, at two progress per microMJ = 24 MJ actually withdrawn.
    game.set(*debris, "minecraft:dirt")
    supply(game, builder, "minecraft:stone", len(cells))
    engine = (builder[0] + 1, TOP, builder[2])
    signal = (engine[0], TOP, engine[2] + 1)
    game.set(*engine, "buildcraftcore:engine[type=creative,facing=west]")
    game.set(*signal, "minecraft:redstone_block")
    expected = expected_place_spend(builder, cells) + 24_000_000
    seen = ""
    for _ in range(400):
        game.wait(5)
        seen = game.bc("builder", *builder)
        if "done=true" in seen:
            break
    checks.that("energy: the engine-powered job completes and breaks the debris",
                "done=true" in seen and "placed=4" in seen and "broken=1" in seen, seen)
    # Cut the engine's signal, let any buffered stroke land, then read all three ledgers.
    game.set(*signal, "minecraft:air")
    game.wait(20)
    state = builder_state(game, builder)
    pushed = engine_pushed(game, engine)
    engine_line = game.bc("engine", *engine)
    received = int(state.get("received", "0"))
    spent = int(state.get("spent", "0"))
    battery = int(state.get("battery", "0"))
    checks.that("energy: the engine paid exactly what the builder received",
                pushed is not None and pushed > 0 and received == pushed
                and f"pushed={pushed}" in engine_line,
                f"pushed={pushed} received={received} engine={engine_line}")
    checks.that("energy: the tasks spent exactly their placement and breaking cost",
                spent == expected,
                f"spent={spent} expected={expected} state={state}")
    checks.that("energy: battery equals received minus spent",
                battery == received - spent,
                f"battery={battery} received={received} spent={spent}")
    mj = game.command(f"bc mj {builder[0]} {builder[1]} {builder[2]}")[0]
    checks.that("energy: the MJ capability reads the same stored charge",
                f"mj={battery}/16000000000" in mj, mj)


def pause(game, checks):
    """The redstone module pauses work without charge; a signal resumes it."""
    game.new_world("pause")
    source, size = (10, TOP, 0), (2, 1, 2)

    def setup():
        for x in (10, 11):
            for z in (0, 1):
                game.set(x, TOP, z, "minecraft:stone")

    hsh = scan_area(game, (10, TOP, 4), source, size, setup=setup)
    checks.that("pause: the 2x1x2 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    use_item_on_builder(game, builder, face, MODULE)
    state = game.block(*builder)
    screen = game.status().get("screen")
    checks.that("pause: the module installs by right click and no menu opens",
                "redstone_module=true" in state and screen != "container",
                f"state={state} screen={screen}")
    game.wait(5)
    builder_info = builder_state(game, builder)
    checks.that("pause: with the module installed and no signal the builder is paused",
                builder_info.get("paused") == "true" and builder_info.get("status") == "2",
                builder_info)
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", 4)
    game.wait(30)
    builder_info = builder_state(game, builder)
    checks.that("pause: a paused builder spends no energy and places nothing",
                builder_info.get("paused") == "true" and builder_info.get("placed") == "0"
                and builder_info.get("spent") == "0"
                and builder_info.get("battery") == "16000000000",
                builder_info)
    signal = (builder[0] - 1, TOP, builder[2])
    game.set(*signal, "minecraft:redstone_block")
    wait_done(game, builder, checks, "pause")
    state_after = builder_state(game, builder)
    low, high = blueprint_box(state_after)
    cells = [game.block(x, y, z) for y in range(low[1], high[1] + 1)
             for z in range(low[2], high[2] + 1) for x in range(low[0], high[0] + 1)]
    checks.that("pause: the signal resumes and completes the blueprint",
                state_after.get("done") == "true" and state_after.get("placed") == "4"
                and state_after.get("paused") == "false" and int(state_after.get("spent", "0")) > 0
                and all(text.startswith("minecraft:stone") for text in cells),
                f"state={state_after} cells={cells}")
    # In survival the module is consumed when installed and returned when wrenched off.
    game.command("gamemode survival")
    game.wait(3)
    game.empty_hand()
    game.give(WRENCH)
    hit = game.aim(builder, face)
    game.click()
    game.wait(5)
    state = game.block(*builder)
    checks.that("pause: a wrench removes the module and returns it in survival",
                "redstone_module=false" in state and inventory_count(game, MODULE) == 1,
                f"state={state} inventory={game.raw('inventory', timeout=30)['counts']}")
    game.empty_hand()
    game.give(MODULE)
    game.aim(builder, face)
    game.click()
    game.wait(5)
    state = game.block(*builder)
    checks.that("pause: installing in survival consumes one module and claims the click",
                "redstone_module=true" in state and inventory_count(game, MODULE) == 0
                and game.status().get("screen") != "container",
                f"state={state} inventory={game.raw('inventory', timeout=30)['counts']}")
    game.empty_hand()
    game.give(WRENCH)
    game.aim(builder, face)
    game.click()
    game.wait(5)
    checks.that("pause: wrenching the survival-installed module returns it",
                "redstone_module=false" in game.block(*builder)
                and inventory_count(game, MODULE) == 1,
                f"state={game.block(*builder)} inventory={game.raw('inventory', timeout=30)['counts']}")

    # Mid-job signal loss: an 8x8x8 job cannot finish on one battery, so removing the signal
    # pauses it in flight and re-adding it (with recharge) finishes every cell.
    game.command("gamemode creative")
    game.wait(3)
    game.new_world("pause-mid")
    source2, size2 = (10, TOP, 0), (8, 8, 8)
    hsh = scan_area(game, (20, TOP, 4), source2, size2, setup=lambda: game.command(
        f"fill {source2[0]} {source2[1]} {source2[2]} "
        f"{source2[0] + size2[0] - 1} {source2[1] + size2[1] - 1} {source2[2] + size2[2] - 1} minecraft:stone"))
    checks.that("pause-mid: the 8x8x8 blueprint scans", hsh is not None, hsh)
    builder2 = (0, TOP, 2)
    face2 = place_builder(game, builder2, "south")
    put_blueprint_in_builder(game, builder2, face2)
    use_item_on_builder(game, builder2, face2, MODULE)
    charge_full(game, builder2)
    supply(game, builder2, "minecraft:stone", size2[0] * size2[1] * size2[2])
    signal2 = (builder2[0] - 1, TOP, builder2[2])
    game.set(*signal2, "minecraft:redstone_block")
    moving = None
    for _ in range(120):
        game.wait(1)
        candidate = builder_state(game, builder2)
        if int(candidate.get("placed", "0")) > 0 and candidate.get("done") == "false":
            moving = candidate
            break
    checks.that("pause-mid: the builder starts placing before the signal is cut",
                moving is not None, moving)
    game.set(*signal2, "minecraft:air")
    game.wait(5)
    before = builder_state(game, builder2)
    game.wait(25)
    after = builder_state(game, builder2)
    checks.that("pause-mid: cutting the signal pauses work with no energy or progress change",
                before.get("paused") == "true" and after.get("paused") == "true"
                and after.get("done") == "false"
                and before.get("placed") == after.get("placed")
                and before.get("battery") == after.get("battery")
                and before.get("spent") == after.get("spent"),
                f"before={before} after={after}")
    game.set(*signal2, "minecraft:redstone_block")
    wait_done(game, builder2, checks, "pause-mid resume", keep_full=True)
    final = builder_state(game, builder2)
    low, high = blueprint_box(final)
    corners = [game.block(x, y, z)
               for x in (low[0], high[0]) for y in (low[1], high[1]) for z in (low[2], high[2])]
    checks.that("pause-mid: restoring the signal finishes all 512 cells",
                final.get("done") == "true" and final.get("placed") == "512"
                and all(text.startswith("minecraft:stone") for text in corners),
                f"state={final} corners={corners}")


def reenter(game, checks):
    """Quit in the middle of a job and finish it from a fresh client process."""
    game.new_world("reenter")
    source, size = (10, TOP, 0), (3, 3, 3)
    hsh = scan_area(game, (10, TOP, 4), source, size, setup=lambda: game.command(
        f"fill 10 {TOP} 0 12 {TOP + 2} 2 minecraft:stone"))
    checks.that("reenter: the 3x3x3 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    cells = box_cells(low, high)
    charge_full(game, builder)
    # Only ten stones: the builder finishes ten cells and stays unfinished on the other 17.
    supply(game, builder, "minecraft:stone", 10)
    for _ in range(120):
        game.wait(3)
        candidate = builder_state(game, builder)
        if candidate.get("placed") == "10":
            break
    game.wait(10)
    before = builder_state(game, builder)
    placed_before = int(before.get("placed", "0"))
    left_before = resource_counts(game, builder).get("minecraft:stone", 0)
    checks.that("reenter: the job is half built with no material lost before quitting",
                before.get("kind") == "blueprint" and before.get("done") == "false"
                and placed_before == 10 and placed_before < len(cells)
                and placed_before + left_before == 10,
                f"state={before} left={left_before}")
    world = game.worlds[-1]
    game.quit()
    game.start()
    game.open_world(world)
    game.wait(10)
    after = builder_state(game, builder)
    placed_after = int(after.get("placed", "0"))
    left_after = resource_counts(game, builder).get("minecraft:stone", 0)
    snapshot_slot = game.slots(builder)[0]
    checks.that("reenter: a new process reloads the half-built job without double charging",
                after.get("kind") == "blueprint" and after.get("done") == "false"
                and placed_after >= placed_before and placed_after < len(cells)
                and placed_after + left_after == 10
                and snapshot_slot is not None and snapshot_slot.get("item") == BLUEPRINT,
                f"before={before} after={after} left={left_after} slot={snapshot_slot}")
    supply(game, builder, "minecraft:stone", len(cells) - placed_after)
    charge_full(game, builder)
    wait_done(game, builder, checks, "reenter", keep_full=True)
    final = builder_state(game, builder)
    counts, _ = box_counts(game, low, high)
    left = resource_counts(game, builder)
    spent = int(final.get("spent", "0"))
    expected = expected_place_spend(builder, cells)
    checks.that("reenter: the reloaded job finishes every cell and returns the blueprint",
                final.get("done") == "true" and final.get("placed") == str(len(cells))
                and counts.get("minecraft:stone") == len(cells)
                and left.get("minecraft:stone", 0) == 0
                and left.get(BLUEPRINT, 0) == 1
                and spent == expected,
                f"state={final} counts={counts} left={left} spent={spent} expected={expected}")


def chunk_unloaded(game, pos):
    lines = game.command(f"data get block {pos[0]} {pos[1]} {pos[2]}")
    return any("not loaded" in line.lower() for line in lines)


def unload(game, checks):
    """Walk far away until the builder's chunk really unloads, then come back and finish."""
    game.new_world("unload")
    source, size = (10, TOP, 0), (8, 8, 8)
    hsh = scan_area(game, (20, TOP, 4), source, size, setup=lambda: game.command(
        f"fill 10 {TOP} 0 17 {TOP + 7} 7 minecraft:stone"))
    checks.that("unload: the 8x8x8 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    cells = box_cells(low, high)
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", len(cells))
    moving = None
    for _ in range(80):
        game.wait(2)
        moving = builder_state(game, builder)
        if int(moving.get("placed", "0")) > 0:
            break
    placed_before = int((moving or {}).get("placed", "0"))
    checks.that("unload: the builder starts before the player leaves",
                placed_before > 0 and moving.get("done") == "false", moving)
    game.command("gamemode spectator")
    game.raw("tp", 4000, TOP + 30, 4000, timeout=30)
    unloaded = wait_for(game, lambda: chunk_unloaded(game, builder), limit=60, step=5)
    checks.that("unload: the builder's chunk is genuinely unloaded after walking away",
                bool(unloaded), game.command(f"data get block {builder[0]} {builder[1]} {builder[2]}"))
    frozen_a = builder_state(game, builder)
    game.wait(40)
    frozen_b = builder_state(game, builder)
    checks.that("unload: the unloaded chunk releases the runtime and stays unloaded",
                frozen_a.get("kind") == frozen_b.get("kind") == "unloaded" and chunk_unloaded(game, builder),
                f"a={frozen_a} b={frozen_b}")
    game.command("gamemode creative")
    game.stand(8.5, TOP, 12.5)
    loaded = wait_for(game, lambda: not chunk_unloaded(game, builder), limit=60, step=2)
    checks.that("unload: returning loads the builder's chunk again", bool(loaded))
    game.wait(10)
    returned = builder_state(game, builder)
    checks.that("unload: the reloaded builder keeps at least the progress it saved",
                returned.get("kind") == "blueprint"
                and int(returned.get("placed", "0")) >= placed_before,
                f"before={placed_before} returned={returned}")
    charge_full(game, builder)
    wait_done(game, builder, checks, "unload", keep_full=True)
    final = builder_state(game, builder)
    counts, _ = box_counts(game, low, high)
    left = resource_counts(game, builder)
    expected = expected_place_spend(builder, cells)
    checks.that("unload: the job finishes after reloading and the energy ledger still matches",
                final.get("done") == "true" and final.get("placed") == str(len(cells))
                and counts.get("minecraft:stone") == len(cells)
                and left.get("minecraft:stone", 0) == 0
                and left.get(BLUEPRINT, 0) == 1
                and int(final.get("spent", "0")) == expected,
                f"state={final} counts={counts} left={left} expected={expected}")


def crosschunk(game, checks):
    """A blueprint that crosses into an unloaded chunk waits for that chunk to load."""
    distances = game.raw("options-get", "renderDistance", "simulationDistance")["options"]
    try:
        game.new_world("crosschunk")
        # A command's block access follows the view distance. Keep the whole 128-cell source
        # (chunks 0..8) loaded while scanning and clearing the platform.
        game.raw("options-set", "renderDistance", 12, timeout=20)
        game.raw("options-set", "simulationDistance", 10, timeout=20)
        game.wait(20)
        # The blueprint line lands along z=-2 at x=0..143 (chunks 0..8). Extend the floor and
        # clear air well past the far end so the scan and the player can both stand out there.
        # With simulation distance 5 the resident radius is 7 chunks, so chunk 8 unloads while
        # the builder's chunk 0 stays loaded.
        game.command(f"fill 40 {TOP - 1} -8 160 {TOP - 1} 16 minecraft:stone")
        game.command(f"fill 40 {TOP} -8 160 {TOP + 3} 16 minecraft:air")
        source, size = (10, TOP, 0), (144, 1, 1)
        hsh = scan_area(game, (10, TOP, 4), source, size, setup=lambda: game.command(
            f"fill 10 {TOP} 0 153 {TOP} 0 minecraft:stone"))
        checks.that("crosschunk: the 144-long blueprint scans", hsh is not None, hsh)
        builder = (0, TOP, 2)
        face = place_builder(game, builder, "south")
        put_blueprint_in_builder(game, builder, face)
        state = builder_state(game, builder)
        low, high = blueprint_box(state)
        cells = box_cells(low, high)
        far_cell = high if high in cells else cells[-1]
        checks.that("crosschunk: the blueprint is a 144-cell line over chunk borders",
                    len(cells) == 144 and high[0] - low[0] == 143,
                    f"low={low} high={high}")
        # A chest at the far end is a block entity probe: `data get block` answers "not loaded"
        # only while its chunk is really gone (a non-block-entity answers "not a block entity").
        probe = (far_cell[0], TOP + 1, far_cell[2])
        game.set(*probe, "minecraft:chest")
        # The resident radius is max(view+1, 32-(31-simulation)) chunks: with simulation 5
        # (the option minimum) it is 6. From chunk 0 chunks 7..8 (x>=112) are out of range.
        game.raw("options-set", "renderDistance", 2, timeout=20)
        game.raw("options-set", "simulationDistance", 5, timeout=20)
        game.stand(8.5, TOP, 12.5)
        game.wait(20)
        unloaded = wait_for(game, lambda: chunk_unloaded(game, probe), limit=40, step=3)
        checks.that("crosschunk: the far end starts in an unloaded chunk",
                    bool(unloaded), game.command(f"data get block {probe[0]} {probe[1]} {probe[2]}"))
        # Charge and supply only after the far chunk is gone, so the builder's checks see the
        # unloaded cells as unknown rather than classifying them while they were still loaded.
        charge_full(game, builder)
        supply(game, builder, "minecraft:stone", len(cells))
        # The place order is BCCE's far-first order, so the 64 queued cells are the farthest
        # loaded ones and need repeated charging before the first placement lands.
        for _ in range(120):
            charge_full(game, builder)
            game.wait(3)
            if int(builder_state(game, builder).get("placed", "0")) > 0:
                break
        partial = builder_state(game, builder)
        near_counts, _ = box_counts(game, low, (low[0] + 60, high[1], high[2]))
        checks.that("crosschunk: loaded cells are built while the unloaded half remains pending",
                    partial.get("done") == "false" and 0 < int(partial.get("placed", "0")) < len(cells)
                    and int(partial.get("unknown", "0")) > 0
                    and near_counts.get("minecraft:stone", 0) > 0
                    and chunk_unloaded(game, probe),
                    f"state={partial} near={near_counts}")
        # Chunk 4 keeps chunk 0 (the builder) and chunk 8 (the far end) loaded together.
        game.stand(72.5, TOP, 12.5)
        loaded = wait_for(game, lambda: not chunk_unloaded(game, probe), limit=60, step=2)
        checks.that("crosschunk: moving the player loads the far chunk while keeping the builder loaded",
                    bool(loaded) and not chunk_unloaded(game, builder),
                    game.command(f"data get block {probe[0]} {probe[1]} {probe[2]}"))
        game.raw("options-set", "renderDistance", 12, timeout=20)
        game.raw("options-set", "simulationDistance", 10, timeout=20)
        game.wait(30)
        charge_full(game, builder)
        wait_done(game, builder, checks, "crosschunk", keep_full=True)
        final = builder_state(game, builder)
        final_counts, _ = box_counts(game, low, high)
        left = resource_counts(game, builder)
        checks.that("crosschunk: once the far chunk loads the rest of the line finishes",
                    final.get("done") == "true" and final.get("placed") == str(len(cells))
                    and final_counts.get("minecraft:stone") == len(cells)
                    and left.get("minecraft:stone", 0) == 0
                    and left.get(BLUEPRINT, 0) == 1,
                    f"state={final} counts={final_counts} left={left}")
    finally:
        for key, option in distances.items():
            game.raw("options-set", key, option["value"], timeout=20)
        restored = game.raw("options-get", *distances)["options"]
        checks.that("crosschunk: 恢复实机启动时的视距和模拟距离", restored == distances, restored)


def block_id_of(state):
    return state.split("[", 1)[0]


def water_shards(game, radius=24):
    count = 0
    total = 0

    def add(stack):
        nonlocal count, total
        if stack.get("item") != "buildcraftcore:fragile_fluid_shard":
            return
        components = stack.get("components", "")
        if not isinstance(components, str):
            components = json.dumps(components)
        if not re.search(r'id:\s*"minecraft:water"', components):
            return
        match = re.search(r"amount:\s*(\d+)", components)
        if match:
            amount = int(match.group(1))
            copies = int(stack.get("count", 1))
            count += copies
            total += amount * copies

    reply = game.raw("entities", radius, "item", timeout=30)
    for entity in reply.get("entities", []):
        add(entity.get("item") or {})
    inventory = game.raw("inventory", timeout=30)
    for stack in inventory.get("hotbar", []) + inventory.get("main", []):
        if stack:
            add(stack)
    return count, total


def cancel(game, checks):
    """Replacing a blueprint mid-job and breaking a builder conserve every item and fluid."""
    game.new_world("cancel")
    source, size = (10, TOP, 0), (3, 1, 1)
    hsh = scan_area(game, (10, TOP, 4), source, size, setup=lambda: game.command(
        f"fill 10 {TOP} 0 12 {TOP} 0 minecraft:stone"))
    checks.that("cancel: the 3-cell stone blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", 1)
    placed = wait_for(game, lambda: builder_state(game, builder).get("placed") == "1", limit=60, step=2)
    before = builder_state(game, builder)
    checks.that("cancel: one cell is built before the blueprint is swapped",
                bool(placed) and before.get("done") == "false", before)
    for _ in range(2):
        fill_from_bucket(game, builder, face, "minecraft:water_bucket")
    checks.that("cancel: two water buckets fill the builder tank with 2000 mB",
                tank_fluid(game, builder) == 2000, game.bc("fluid", "contents", *builder))
    # A different 3-cell blueprint: two stone and one water, in the same builder box. Reuse the
    # first table's position (after clearing its architect) so the blueprint offset matches the
    # first scan's; the water source sits in a small stone pocket outside the scanned box.
    game.set(10, TOP, 4, "minecraft:air")
    hsh3 = scan_area(game, (10, TOP, 4), source, size, setup=lambda: (
        game.set(10, TOP, 0, "minecraft:stone"),
        game.set(11, TOP, 0, "minecraft:stone"),
        game.set(13, TOP, 0, "minecraft:stone"),
        game.set(12, TOP, -1, "minecraft:stone"),
        game.set(12, TOP, 1, "minecraft:stone"),
        game.set(12, TOP, 0, "minecraft:water"),
    ))
    checks.that("cancel: the stone/stone/water blueprint scans", hsh3 is not None, hsh3)
    (dx, dz), _ = STAND_FOR[face]
    game.stand(builder[0] + dx, TOP, builder[2] + dz)
    open_builder(game, builder, face)
    click_widget(game, "slot-0", "slot-300")
    click_widget(game, "slot-0")
    close_menu(game)
    game.wait(6)
    after_swap = builder_state(game, builder)
    checks.that("cancel: swapping in the GUI returns the old blueprint to the player",
                after_swap.get("kind") == "blueprint"
                and inventory_count(game, BLUEPRINT) >= 1,
                f"state={after_swap} inventory={game.raw('inventory', timeout=30)['counts']}")
    supply(game, builder, "minecraft:stone", 2)
    wait_done(game, builder, checks, "cancel swap", keep_full=True)
    final = builder_state(game, builder)
    final_counts, _ = box_counts(game, low, high)
    resources = resource_counts(game, builder)
    inventory = game.raw("inventory", timeout=30)["counts"]
    drops = drop_counts(game)
    stone_total = (final_counts.get("minecraft:stone", 0)
                   + resources.get("minecraft:stone", 0)
                   + inventory.get("minecraft:stone", 0)
                   + drops.get("minecraft:stone", 0))
    water_total = final_counts.get("minecraft:water", 0) * 1000 + tank_fluid(game, builder)
    checks.that("cancel: the swapped-in blueprint completes with its stone and water",
                final.get("done") == "true"
                and final_counts.get("minecraft:stone") == 2
                and final_counts.get("minecraft:water") == 1
                and water_total == 2000,
                f"state={final} counts={final_counts} tank={tank_fluid(game, builder)}")
    checks.that("cancel: every stone and millibucket is accounted for after the swap",
                stone_total == 3 and water_total == 2000,
                f"stone={stone_total} water={water_total} counts={final_counts} res={resources} inv={inventory} drops={drops}")

    # Breaking a mid-job builder drops its inventory, blueprint and tank fluid as shards.
    game.new_world("cancel-break")
    hsh = scan_area(game, (10, TOP, 4), source, size, setup=lambda: game.command(
        f"fill 10 {TOP} 0 12 {TOP} 0 minecraft:stone"))
    checks.that("cancel-break: the 3-cell stone blueprint scans", hsh is not None, hsh)
    builder2 = (0, TOP, 2)
    face2 = place_builder(game, builder2, "south")
    put_blueprint_in_builder(game, builder2, face2)
    state2 = builder_state(game, builder2)
    low2, high2 = blueprint_box(state2)
    # Only one stone is supplied so the builder stops after one cell, still holding its blueprint
    # and tanks; add seven cobblestone that the job never touches.
    charge_full(game, builder2)
    supply(game, builder2, "minecraft:stone", 1)
    supply(game, builder2, "minecraft:cobblestone", 7)
    wait_for(game, lambda: builder_state(game, builder2).get("placed") == "1", limit=60, step=2)
    for _ in range(2):
        fill_from_bucket(game, builder2, face2, "minecraft:water_bucket")
    checks.that("cancel-break: the mid-job builder holds 2000 mB of water",
                tank_fluid(game, builder2) == 2000, game.bc("fluid", "contents", *builder2))
    game.command("gamemode survival")
    game.empty_hand()
    game.give("minecraft:iron_pickaxe")
    (dx, dz), _ = STAND_FOR[face2]
    game.stand(builder2[0] + dx, TOP, builder2[2] + dz)
    before_break = game.raw("inventory", timeout=30)["counts"]
    broken = game.raw("break", *builder2, timeout=120)
    game.wait(30)
    check_block = game.block(*builder2)
    drops = drop_counts(game, radius=32)
    picked_up = game.raw("inventory", timeout=30)["counts"]
    shard_count, shard_water = water_shards(game, radius=32)
    expected = {BUILDER: 1, BLUEPRINT: 1, "minecraft:cobblestone": 7,
                "buildcraftcore:fragile_fluid_shard": 4}
    checks.that("cancel-break: 实际拆除的是工作中的建造者且掉落清单完全匹配",
                broken.get("ok") and block_id_of(broken.get("block_before", "")) == BUILDER
                and "snapshot_type=blueprint" in broken["block_before"] and broken.get("drops") == expected,
                broken)
    recovered = {item: drops.get(item, 0) + picked_up.get(item, 0) - before_break.get(item, 0)
                 for item in expected}
    checks.that("cancel-break: breaking the builder scatters its items and blueprint",
                check_block == "minecraft:air" and recovered == expected,
                f"block={check_block} drops={drops} inventory={picked_up} before={before_break}")
    checks.that("cancel-break: every millibucket in the tanks drops as water shards",
                shard_water == 2000 and shard_count == 4,
                f"shards={shard_count} water={shard_water} drops={drops}")


def external(game, checks):
    """Player edits during a build are rechecked and the final world still matches the blueprint."""
    game.new_world("external")
    source, size = (10, TOP, 0), (3, 1, 3)
    hsh = scan_area(game, (10, TOP, 4), source, size, setup=lambda: game.command(
        f"fill 10 {TOP} 0 12 {TOP} 2 minecraft:stone"))
    checks.that("external: the 3x1x3 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    cells = box_cells(low, high)
    charge_full(game, builder)
    supply(game, builder, "minecraft:stone", 5)
    wait_for(game, lambda: builder_state(game, builder).get("placed") == "5", limit=80, step=2)
    game.wait(5)
    before = builder_state(game, builder)
    _, blocks = box_counts(game, low, high)
    placed = [(b[0], b[1], b[2]) for b in blocks if b[3].startswith("minecraft:stone")]
    empty = [cell for cell in cells if cell not in set(placed)]
    checks.that("external: five cells are built and the remaining four wait",
                before.get("done") == "false" and len(placed) == 5 and len(empty) == 4,
                f"state={before} placed={placed} empty={empty}")

    def stand_near(target, avoid):
        offsets = [(dx, dz) for dx in range(-3, 4) for dz in range(-3, 4)
                   if (dx, dz) != (0, 0)]
        offsets.sort(key=lambda pair: pair[0] * pair[0] + pair[1] * pair[1])
        for dx, dz in offsets:
            sx, sz = target[0] + dx, target[2] + dz
            if (sx, TOP, sz) in avoid:
                continue
            if block_id_of(game.block(sx, TOP, sz)) != "minecraft:air":
                continue
            if block_id_of(game.block(sx, TOP + 1, sz)) != "minecraft:air":
                continue
            floor = block_id_of(game.block(sx, TOP - 1, sz))
            if floor in ("minecraft:air", "minecraft:cave_air", "minecraft:void_air"):
                continue
            game.stand(sx + 0.5, TOP, sz + 0.5)
            return True
        return False

    # The player places cobblestone on an unbuilt blueprint cell through the real place path.
    avoid = set(cells) | {builder}
    place_target = empty[0]
    checks.that("external: a standing spot beside the target is found", stand_near(place_target, avoid))
    game.give("minecraft:cobblestone", 8)
    game.raw("place", *place_target, "--item", "minecraft:cobblestone", timeout=60)
    dug = wait_for(game, lambda: block_id_of(game.block(*place_target)) == "minecraft:air"
                   and int(builder_state(game, builder).get("broken", "0")) >= 1,
                   limit=60, step=3)
    checks.that("external: the player's cobblestone blocks the cell and the builder excavates it",
                bool(dug) and block_id_of(game.block(*place_target)) == "minecraft:air"
                and int(builder_state(game, builder).get("broken", "0")) >= 1,
                f"block={game.block(*place_target)} state={builder_state(game, builder)}")
    # The player mines one of the builder's finished stone cells through the real break path.
    break_target = placed[0]
    stand_near(break_target, avoid)
    game.empty_hand()
    game.raw("break", *break_target, timeout=60)
    game.wait(20)
    rechecked = wait_for(game, lambda: builder_state(game, builder).get("correct") == "4"
                         and builder_state(game, builder).get("to_place") == "5",
                         limit=40, step=2)
    checks.that("external: mining a built cell is rechecked to five pending placements",
                bool(rechecked) and block_id_of(game.block(*break_target)) == "minecraft:air",
                f"block={game.block(*break_target)} state={builder_state(game, builder)}")
    supply(game, builder, "minecraft:stone", 6)
    wait_done(game, builder, checks, "external", keep_full=True)
    final = builder_state(game, builder)
    counts, _ = box_counts(game, low, high)
    left = resource_counts(game, builder)
    checks.that("external: the final build matches the blueprint everywhere",
                final.get("done") == "true" and counts.get("minecraft:stone") == 9
                and final.get("placed") == "10" and int(final.get("broken", "0")) >= 1
                and left.get("minecraft:stone", 0) == 1,
                f"state={final} counts={counts} left={left}")


def path(game, checks):
    for step_x, step_z, count in [(1, 1, 3), (3, 2, 2)]:
        path_case(game, checks, step_x, step_z, count)


def path_case(game, checks, step_x, step_z, count):
    corner = (count - 1) * step_x
    end = 1 + (count - 1) * step_z
    game.new_world(f"path-{count}")
    game.bc("marker", "line", 0, TOP, 1, step_x, 0, 0, count)
    game.bc("marker", "line", corner, TOP, 1, 0, 0, step_z, count)
    game.wait(10)
    marker_positions = [(index * step_x, TOP, 1) for index in range(count)]
    marker_positions.extend((corner, TOP, 1 + index * step_z) for index in range(1, count))
    path_line = game.bc("marker", *marker_positions[0])
    checks.that(f"path: {len(marker_positions)} 个路径标记组成折线",
                all(block_id_of(game.block(*pos)) == "buildcraftcore:marker_path" for pos in marker_positions),
                [game.block(*pos) for pos in marker_positions])
    members = "; ".join(f"{x}, {y}, {z}" for x, y, z in marker_positions)
    checks.that("path: 标记顺序与折线一致", path_line == f"path loop=false members=[{members}]", path_line)
    source, size = (10, TOP, 0), (1, 1, 1)
    hsh = scan_area(game, (10, TOP, 4), source, size,
                    setup=lambda: game.set(10, TOP, 0, "minecraft:stone"))
    checks.that("path: the 1x1x1 blueprint scans", hsh is not None, hsh)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    checks.that("path: placing the builder takes the path markers",
                all(block_id_of(game.block(*pos)) == "minecraft:air" for pos in marker_positions)
                and "not a marker" in game.bc("marker", *marker_positions[0]),
                f"blocks={[game.block(*pos) for pos in marker_positions]} probe={game.bc('marker', *marker_positions[0])}")
    put_blueprint_in_builder(game, builder, face)
    state = builder_state(game, builder)
    low, high = blueprint_box(state)
    expected = [(x, TOP, -2) for x in range(corner + 1)]
    expected.extend((corner, TOP, z - 3) for z in range(2, end + 1))
    copies = 5 if count == 3 else 6
    checks.that(f"path: {len(marker_positions)} 个标记展开为 {copies} 个独立落点",
                state.get("bases") == str(copies) and len(set(expected)) == copies
                and tuple(low) == tuple(high) == expected[0],
                f"state={state} expected={expected}")
    supply(game, builder, "minecraft:stone", len(expected))
    game.bc("builder", "charge", *builder, 25)
    moving = None
    for _ in range(80):
        game.wait(2)
        moving = builder_state(game, builder)
        if int(moving.get("base_index", "0")) >= 1:
            break
    checks.that("path: the builder advances along the path before finishing",
                moving is not None and int(moving.get("base_index", "0")) >= 1
                and moving.get("bases") == str(copies) and moving.get("done") == "false",
                moving)
    charge_full(game, builder)
    wait_done(game, builder, checks, "path")
    final = builder_state(game, builder)
    counts = {pos: block_id_of(game.block(*pos)) for pos in expected}
    left = resource_counts(game, builder)
    lo = tuple(min(pos[i] for pos in expected) for i in range(3))
    hi = tuple(max(pos[i] for pos in expected) for i in range(3))
    region_counts, _ = box_counts(game, lo, hi)
    checks.that("path: every expanded base received one block and the blueprint returned",
                final.get("done") == "true" and final.get("placed") == str(copies)
                and all(block == "minecraft:stone" for block in counts.values())
                and region_counts.get("minecraft:stone") == copies
                and left.get("minecraft:stone", 0) == 0
                and left.get(BLUEPRINT, 0) == 1,
                f"state={final} cells={counts} counts={region_counts} left={left}")


def builder_mask():
    """The opaque texels of the builder panel's two GUI textures, composited as BCCE draws them."""
    path = EVIDENCE / "builder-panel-mask.png"
    builder = Image.open(ROOT / "assets" / "buildcraftbuilders" / "textures" / "gui" / "builder.png").convert("RGBA")
    sheet = Image.open(
        ROOT / "assets" / "buildcraftbuilders" / "textures" / "gui" / "builder_blueprint.png"
    ).convert("RGBA")
    mask = Image.new("RGBA", (256, 222), (0, 0, 0, 0))
    mask.paste(builder.crop((0, 0, 256, 222)), (0, 0))
    mask.paste(sheet.crop((169, 0, 256, 222)), (169, 0))
    mask.save(path)
    return path


def ui_compare_builder(tag, baseline, horizon, mask=None, rects=((0, 0, 256, 222),)):
    metrics = EVIDENCE / f"{tag}.json"
    command = [
        sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
        str(EVIDENCE / f"{tag}-compare.png"),
        "--baseline-screen", str(BASELINE / "builder"),
        "--current-body", "192", "69", "256", "222",
        "--metrics", str(metrics), "--diff", str(EVIDENCE / f"{tag}-diff.png"),
    ]
    if mask is not None:
        command += ["--mask", str(mask)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


def panel_crop(path, box, scale=2, origin=(192, 69)):
    x, y, width, height = box
    with Image.open(path) as image:
        return image.convert("RGB").crop((
            int((origin[0] + x) * scale), int((origin[1] + y) * scale),
            int((origin[0] + x + width) * scale), int((origin[1] + y + height) * scale),
        ))


def screen_crop(path, box, scale=2):
    x, y, width, height = box
    with Image.open(path) as image:
        width = min(width * scale, image.width)
        height = min(height * scale, image.height)
        x = max(0, min(x * scale, image.width - 1))
        y = max(0, min(y * scale, image.height - 1))
        return image.convert("RGB").crop((x, y, min(image.width, x + width), min(image.height, y + height)))


def diff_ratio(first, second):
    if first.size != second.size:
        return 1.0
    total = first.width * first.height
    if not total:
        return 0.0
    changed = sum(
        1
        for a, b in zip(first.getdata(), second.getdata())
        if a != b
    )
    return changed / total


CLIENT_HOOKS = {
    "block_entity_client_tick", "block_entity_render_bounding_box", "block_entity_submit",
    "block_entity_data_received", "client_tick_post", "gui_render_post", "render_level_stage",
    "submit_custom_geometry", "block_highlight", "client_chunk_unload",
}


def profile_start(game):
    """Starts `/modprofile` and returns the profile filenames already present."""
    before = {path.name for path in (game.dir / "profiles").glob("modprofile-*.json")}
    chat = game.raw("command", "modprofile start", timeout=30).get("chat", [])
    text = " ".join(str(line) for line in chat)
    if "error" in text.lower() or "already" in text.lower() or "failed" in text.lower():
        raise SystemExit(f"modprofile start failed: {text}")
    return before


def summarize_profile(path):
    """The newest /modprofile JSON: per-hook calls, total ms, peak ms and dropped samples."""
    data = json.loads(Path(path).read_text())
    hooks = {}
    dropped = 0
    for thread in data.get("threads", []):
        markers = thread.get("markers", {})
        index = markers.get("schema", {}).get("data")
        if index is None:
            continue
        for marker in markers.get("data", []):
            entry = marker[index]
            if not isinstance(entry, dict):
                continue
            dropped = max(dropped, int(entry.get("droppedCalls", 0)))
            if entry.get("type") != "HorizonModAggregate" or entry.get("mod") != "buildcraft":
                continue
            hook = entry.get("hook", "")
            row = hooks.setdefault(hook, {"calls": 0, "total_ms": 0.0, "peak_ms": 0.0})
            row["calls"] += int(entry.get("count", 0))
            row["total_ms"] += int(entry.get("totalNs", 0)) / 1e6
            row["peak_ms"] = max(row["peak_ms"], int(entry.get("maxNs", 0)) / 1e6)
    return {"dropped": dropped, "hooks": hooks}


def profile_stop(game, filename, before):
    """Stops `/modprofile`, saves the new export under evidence/wp21, and summarizes it."""
    chat = game.raw("command", "modprofile stop", timeout=120).get("chat", [])
    files = [
        path for path in (game.dir / "profiles").glob("modprofile-*.json")
        if path.name not in before
    ]
    if not files:
        raise SystemExit(f"modprofile stop wrote no new file: {' '.join(str(line) for line in chat)}")
    latest = max(files, key=lambda path: path.stat().st_mtime)
    shutil.copy2(latest, EVIDENCE / filename)
    summary = summarize_profile(latest)
    summary["file"] = filename
    return summary


def slowest_hook(summary, names=None):
    rows = {
        hook: row for hook, row in summary["hooks"].items()
        if names is None or hook in names
    }
    if not rows or not any(row["calls"] > 0 for row in rows.values()):
        raise SystemExit("modprofile 没有记录到 BuildCraft 回调")
    hook, row = max(rows.items(), key=lambda item: item[1]["peak_ms"])
    return hook, row


def perf_session(game, ticks):
    """Runs `bc perf <ticks>` on the server and returns the finished report line."""
    game.bc("perf", ticks)
    game.wait(ticks + 4)
    report = ""
    for _ in range(4):
        report = game.bc("perf")
        if "running=false" in report:
            return report
        game.wait(5)
    return report


def parse_perf_report(report):
    match = re.search(r"ticks=(\d+) running=(true|false)", report)
    if not match:
        raise SystemExit(f"unreadable bc perf report: {report}")
    hooks = {}
    if "mods=[" in report:
        body = report.split("mods=[", 1)[1].rsplit("]", 1)[0]
        for part in body.split("; "):
            item = re.match(r"(\S+) calls=(\d+) total_ms=([\d.]+) mean_us=([\d.]+)", part.strip())
            if item:
                hooks[item.group(1)] = {
                    "calls": int(item.group(2)),
                    "total_ms": float(item.group(3)),
                    "mean_us": float(item.group(4)),
                }
    return int(match.group(1)), match.group(2) == "true", hooks


def server_tick_cost(report):
    ticks, running, hooks = parse_perf_report(report)
    server = {hook: row for hook, row in hooks.items() if hook not in CLIENT_HOOKS}
    total = sum(row["total_ms"] for row in server.values())
    machines = sum(row["total_ms"] for hook, row in server.items()
                   if not hook.startswith(("entity_", "mob_")))
    return {
        "ticks": ticks,
        "running": running,
        "ms_per_tick": total / max(1, ticks),
        "non_entity_ms_per_tick": machines / max(1, ticks),
        "hooks": server,
        "all_hooks": hooks,
    }


def wait_snapshot_ack(game, cells, limit=160):
    """Polls the client's last snapshot acknowledgement until this cell count arrives."""
    ack = ""
    for _ in range(limit):
        game.wait(4)
        ack = game.bc("snapshot", "client")
        if f"cells={cells}" in ack and "ok=1" in ack:
            return ack
    return ack


def camera_pose(game, eye, target):
    delta = [target[axis] - eye[axis] for axis in range(3)]
    yaw = math.degrees(math.atan2(-delta[0], delta[2])) % 360
    pitch = -math.degrees(math.atan2(delta[1], math.hypot(delta[0], delta[2])))
    game.raw("camera", "pose", *(f"{value:.3f}" for value in eye), f"{yaw:.3f}", f"{pitch:.3f}", timeout=30)


def ghost(game, checks):
    """1024/4096/16384-cell ghosts: frames, callback peaks, screenshots, disappearance."""
    game.new_world("ghost")
    game.command("gamerule minecraft:advance_time false")
    game.command("gamerule minecraft:advance_weather false")
    game.command("weather clear")
    game.command("time set 6000")
    game.raw("options-set", "enableVsync", "false", timeout=20)
    game.raw("options-set", "maxFps", "60", timeout=20)
    game.raw("key", "f1", "tap", timeout=30)
    table = (10, TOP, 34)
    make_architect(game, table)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    results = {}

    for cells, size in ((1024, (8, 8, 16)), (4096, (16, 16, 16)), (16384, (32, 16, 32))):
        sx, sy, sz = size
        x0, y0, z0 = 10, TOP, 0
        x1, y1, z1 = x0 + sx - 1, y0 + sy - 1, z0 + sz - 1
        game.empty_hand()
        game.command(f"fill {x0} {y0} {z0} {x1} {y1} {z1} minecraft:stone")
        game.command(
            f"data merge block {table[0]} {table[1]} {table[2]} "
            f"{{Min:[I;{x0},{y0},{z0}],Max:[I;{x1},{y1},{z1}],Valid:1b,MarkerBox:0b}}"
        )
        game.wait(4)
        game.empty_hand()
        used = scan_one(game, table, timeout=120)
        checks.that(f"ghost {cells}: the {sx}x{sy}x{sz} blueprint scans", used is not None, used)
        if used is None:
            return
        game.command(f"fill {x0} {y0} {z0} {x1} {y1} {z1} minecraft:air")
        game.wait(8)

        # Profile the whole arrival: cache fetch and decode, the shared 3D scene, and inserting
        # the blueprint into the builder (the ghost face list is built once when it arrives).
        game.raw("options-set", "maxFps", "60", timeout=20)
        before = profile_start(game)
        click_widget(game, "slot-301", "slot-0")
        close_menu(game)
        ack = wait_snapshot_ack(game, cells)
        game.stand(builder[0] + 0.5, TOP, builder[2] + 2.5)
        open_builder(game, builder, face)
        blueprint_slot, _ = slot_with_item(game, BLUEPRINT)
        if blueprint_slot is None:
            checks.that(f"ghost {cells}: the used blueprint is in the player's inventory", False,
                        game.raw("inventory", timeout=30)["counts"])
            return
        click_widget(game, blueprint_slot, "slot-300")
        close_menu(game)
        game.wait(25)
        summary = profile_stop(game, f"ghost-{cells}-profile.json", before)
        state = builder_state(game, builder)
        checks.that(f"ghost {cells}: the client cached the snapshot and the builder holds every cell",
                    f"cells={cells}" in ack and "ok=1" in ack
                    and state.get("kind") == "blueprint" and state.get("cells") == str(cells),
                    f"ack={ack} state={state}")
        low, high = blueprint_box(state)
        center = [(low[axis] + high[axis] + 1) / 2.0 for axis in range(3)]
        span = max(high[axis] - low[axis] + 1 for axis in range(3))
        eye = [
            center[0] + span * 0.9,
            center[1] + span * 0.8,
            center[2] + span * 1.4,
        ]
        camera_pose(game, eye, center)
        game.wait(12)
        game.raw("options-set", "maxFps", "240", timeout=20)
        game.wait(14)
        shot = game.shot(f"wp21-ghost-{cells}.png")
        windows = []
        rendering = []
        for index in range(3):
            before = profile_start(game)
            game.wait(5)
            rendering.append(profile_stop(game, f"ghost-{cells}-view-{index + 1}.json", before))
            windows.append(game.bench(2))
        samples = [summary, *rendering]
        peak_hook, peak_row = max((slowest_hook(sample) for sample in samples), key=lambda row: row[1]["peak_ms"])
        dropped = sum(sample["dropped"] for sample in samples)
        checks.that(f"ghost {cells}: the slowest callback stays under 50 ms",
                    dropped == 0 and peak_row["peak_ms"] < 50.0,
                    f"peak={peak_hook}:{peak_row['peak_ms']:.2f}ms dropped={dropped}")
        p95s = [window["frame_p95_ms"] for window in windows]
        median_p95 = statistics.median(p95s)
        results[str(cells)] = {
            "size": list(size),
            "frames": windows,
            "median_p95_ms": median_p95,
            "profile": summary,
            "rendering": rendering,
        }
        checks.that(f"ghost {cells}: three frame windows were measured",
                    all(window["frames"] > 20 for window in windows),
                    f"p95={p95s} median={median_p95:.2f}")
        if cells == 16384:
            checks.that("ghost 16384: frame time p95 is at or below 10 ms (median of 3 windows)",
                        median_p95 <= 10.0, f"p95={p95s} median={median_p95:.2f}")

        # Take the blueprint out with a real click and check that the ghost is gone.
        game.stand(builder[0] + 0.5, TOP, builder[2] + 2.5)
        open_builder(game, builder, face)
        click_widget(game, "slot-300", "slot-0")
        close_menu(game)
        game.wait(12)
        removed_state = builder_state(game, builder)
        removed = game.shot(f"wp21-ghost-{cells}-removed.png")
        roi = (180, 180, 900, 480)
        visible_diff = diff_ratio(
            screen_crop(shot, roi, scale=1),
            screen_crop(removed, roi, scale=1),
        )
        checks.that(f"ghost {cells}: taking the blueprint out removes the preview",
                    removed_state.get("kind") == "none" and visible_diff > 0.05,
                    f"state={removed_state} diff={visible_diff:.3f}")

        if cells == 1024:
            # Put the blueprint back, build it for real, then remove the blocks: the built box
            # is opaque in the screenshot, and clearing it matches the no-blueprint screenshot,
            # so no ghost remains after completion either.
            game.stand(builder[0] + 0.5, TOP, builder[2] + 2.5)
            open_builder(game, builder, face)
            blueprint_slot, _ = slot_with_item(game, BLUEPRINT)
            checks.that("ghost 1024: the blueprint is back in the player's inventory", blueprint_slot is not None,
                        blueprint_slot)
            if blueprint_slot is not None:
                click_widget(game, blueprint_slot, "slot-300")
                close_menu(game)
                supply(game, builder, "minecraft:stone", cells)
                charge_full(game, builder)
                wait_done(game, builder, checks, "ghost 1024 build", limit=1200, keep_full=True)
                final = builder_state(game, builder)
                built_shot = game.shot("wp21-ghost-1024-built.png")
                built_diff = diff_ratio(
                    screen_crop(built_shot, roi, scale=1),
                    screen_crop(removed, roi, scale=1),
                )
                checks.that("ghost 1024: the completed build replaces the translucent preview with blocks",
                            final.get("done") == "true" and final.get("kind") == "none" and built_diff > 0.05,
                            f"state={final} diff={built_diff:.3f}")
                game.command(f"fill {low[0]} {low[1]} {low[2]} {high[0]} {high[1]} {high[2]} minecraft:air")
                game.wait(10)
                cleared_shot = game.shot("wp21-ghost-1024-cleared.png")
                cleared_diff = diff_ratio(
                    screen_crop(cleared_shot, roi, scale=1),
                    screen_crop(removed, roi, scale=1),
                )
                checks.that("ghost 1024: after completion and clearing the blocks no ghost remains",
                            cleared_diff < 0.02, f"diff={cleared_diff:.3f}")

    (EVIDENCE / "ghost-results.json").write_text(json.dumps(results, indent=2))


def reload_profile_windows(game, phase, before):
    samples = [profile_stop(game, f"perf64-{phase}-profile.json", before)]
    for index in range(2):
        before = profile_start(game)
        game.wait(50)
        samples.append(profile_stop(game, f"perf64-{phase}-{index + 1}-profile.json", before))
    for sample in samples:
        hook, row = slowest_hook(sample)
        game.say(f"{sample['file']} 峰值 {hook} {row['peak_ms']:.3f} ms 丢样 {sample['dropped']}")
    worst = max(samples, key=lambda sample: slowest_hook(sample)[1]["peak_ms"])
    return {**worst, "dropped": sum(sample["dropped"] for sample in samples), "windows": samples}


def perf(game, checks):
    """Idle builders, a full-speed 16³ build, and a 64³ blueprint's callbacks across a reload."""
    game.new_world("perf-idle")
    idle_world = game.worlds[-1]
    game.raw("options-set", "maxFps", "60", timeout=20)
    game.command("gamerule minecraft:random_tick_speed 0")
    game.command("gamerule minecraft:advance_time false")
    game.command("gamerule minecraft:advance_weather false")
    game.command("weather clear")
    game.command("time set 6000")
    idle_positions = [(-10 + index * 4, TOP, 16) for index in range(8)]
    empty_windows = []
    idle_windows = []
    for index in range(3):
        for position in idle_positions:
            game.set(*position, f"{BUILDER}[facing=south]")
        states = [builder_state(game, position) for position in idle_positions]
        checks.that(f"perf: 第 {index + 1} 窗八台建造者均在原位空闲",
                    all(state.get("kind") == "none" for state in states)
                    and all(block_id_of(game.block(*pos)) == BUILDER for pos in idle_positions), states)
        report = perf_session(game, 100)
        window = server_tick_cost(report)
        window["report"] = report
        idle_windows.append(window)
        for position in idle_positions:
            game.set(*position, "minecraft:air")
        blocks = [game.block(*pos) for pos in idle_positions]
        baseline_report = perf_session(game, 100)
        baseline = server_tick_cost(baseline_report)
        baseline["report"] = baseline_report
        empty_windows.append(baseline)
        checks.that(f"perf: 第 {index + 1} 窗同场八个位置均已清空",
                    all(block_id_of(block) == "minecraft:air" for block in blocks)
                    and not baseline["running"] and baseline["ticks"] >= 95
                    and baseline["hooks"].get("block_entity_tick", {}).get("calls", 0) == 0,
                    f"{blocks} {baseline_report}")
        window["delta_ms_per_tick"] = window["ms_per_tick"] - baseline["ms_per_tick"]
        game.say(f"perf idle window {index + 1}: 八台={window['ms_per_tick']:.4f} "
                 f"空场={baseline['ms_per_tick']:.4f} 差值={window['delta_ms_per_tick']:.4f} ms/tick "
                 f"ticks={window['ticks']} hooks={window['hooks']} baseline={baseline['hooks']}")
    idle_median = statistics.median(window["delta_ms_per_tick"] for window in idle_windows)
    checks.that("perf: 八台空闲相对同期空场增量三窗中位数不超过 0.1 ms/tick",
                all(window["running"] is False and window["ticks"] >= 95
                    and window["hooks"].get("block_entity_tick", {}).get("calls") == 8 * window["ticks"]
                    for window in idle_windows)
                and idle_median <= 0.1,
                f"median={idle_median:.4f} windows={[window['delta_ms_per_tick'] for window in idle_windows]}")

    # One builder placing a 16x16x16 blueprint at the 512 MJ/tick cap.
    game.new_world("perf-build")
    source, size, table = (10, TOP, 0), (16, 16, 16), (10, TOP, 18)
    x0, y0, z0 = source
    x1, y1, z1 = x0 + size[0] - 1, y0 + size[1] - 1, z0 + size[2] - 1
    game.command(f"fill {x0} {y0} {z0} {x1} {y1} {z1} minecraft:stone")
    make_architect(game, table)
    game.command(
        f"data merge block {table[0]} {table[1]} {table[2]} "
        f"{{Min:[I;{x0},{y0},{z0}],Max:[I;{x1},{y1},{z1}],Valid:1b,MarkerBox:0b}}"
    )
    game.wait(4)
    game.empty_hand()
    used = scan_one(game, table, timeout=120)
    checks.that("perf: the 16x16x16 blueprint scans", used is not None, used)
    if used is None:
        return
    click_widget(game, "slot-301", "slot-0")
    close_menu(game)
    game.command(f"fill {x0} {y0} {z0} {x1} {y1} {z1} minecraft:air")
    game.set(*table, "minecraft:air")
    game.wait(8)
    builder = (0, TOP, 2)
    face = place_builder(game, builder, "south")
    open_builder(game, builder, face)
    blueprint_slot, _ = slot_with_item(game, BLUEPRINT)
    if blueprint_slot is not None:
        click_widget(game, blueprint_slot, "slot-300")
    close_menu(game)
    game.wait(8)
    state = builder_state(game, builder)
    checks.that("perf: the builder holds the 16x16x16 blueprint",
                state.get("kind") == "blueprint" and state.get("cells") == "4096", state)
    # Let the initial scan finish with no resources, then fill all 27 slots (1,728 stone) and
    # keep the battery full across each 30-tick window (16,000 MJ > 30 * 512 MJ).
    charge_full(game, builder)
    scanned = None
    for _ in range(120):
        game.wait(2)
        scanned = builder_state(game, builder)
        if scanned.get("unknown") == "0":
            break
    checks.that("perf: the 16x16x16 cells are all checked before full-speed placement",
                scanned is not None and scanned.get("unknown") == "0" and scanned.get("done") == "false",
                scanned)
    supply(game, builder, "minecraft:stone", 1728)
    charged = 0
    for _ in range(80):
        charge_full(game, builder)
        game.wait(3)
        seen = builder_state(game, builder)
        if int(seen.get("placed", "0")) > 0:
            charged = int(seen.get("placed", "0"))
            break
    checks.that("perf: the full-speed build begins placing", charged > 0,
                builder_state(game, builder))
    build_windows = []
    for index in range(3):
        charge_full(game, builder)
        before = int(builder_state(game, builder).get("placed", "0"))
        report = perf_session(game, 30)
        after_state = builder_state(game, builder)
        window = server_tick_cost(report)
        window["report"] = report
        window["placed_before"] = before
        window["placed_after"] = int(after_state.get("placed", "0"))
        window["done"] = after_state.get("done")
        build_windows.append(window)
        game.say(f"perf build window {index + 1}: {window['ms_per_tick']:.3f} ms/tick "
                 f"ticks={window['ticks']} placed={before}->{window['placed_after']} hooks={window['hooks']}")
    build_median = statistics.median(window["ms_per_tick"] for window in build_windows)
    checks.that("perf: a builder placing 16x16x16 at full speed stays at or below 2 ms/tick "
                "(median of 3 windows)",
                all(window["running"] is False and window["ticks"] >= 28
                    and window["placed_after"] > window["placed_before"]
                    and window["done"] == "false" for window in build_windows)
                and build_median <= 2.0,
                f"median={build_median:.3f} windows="
                f"{[round(window['ms_per_tick'], 3) for window in build_windows]}")

    # One builder holding a 64x64x64 blueprint, powered and supplied. Every callback (inserting
    # the blueprint, the snapshot arrival, placements and a save/title/open reload) stays under
    # 50 ms.
    game.new_world("perf64")
    game.raw("options-set", "enableVsync", "false", timeout=20)
    game.command("forceload add 0 0 63 63")
    game.wait(100)
    game.command(f"fill -4 {TOP - 1} 64 10 {TOP - 1} 72 minecraft:stone")
    game.command(f"fill -4 {TOP} 64 10 {TOP + 4} 72 minecraft:air")
    for x in range(0, 64, 4):
        game.command(f"fill {x} {TOP} 0 {x + 3} {TOP + 63} 63 minecraft:stone")
    big_table = (0, TOP, 66)
    make_architect(game, big_table)
    game.command(
        f"data merge block {big_table[0]} {big_table[1]} {big_table[2]} "
        f"{{Min:[I;0,{TOP},0],Max:[I;63,{TOP + 63},63],Valid:1b,MarkerBox:0b}}"
    )
    game.wait(4)
    game.empty_hand()
    started = time.monotonic()
    used = scan_one(game, big_table, timeout=240)
    scan_seconds = time.monotonic() - started
    checks.that("perf: the 64x64x64 blueprint scans", used is not None,
                f"seconds={scan_seconds:.1f} used={used}")
    if used is None:
        return
    for x in range(0, 64, 4):
        game.command(f"fill {x} {TOP} 0 {x + 3} {TOP + 63} 63 minecraft:air")
    game.wait(10)
    game.raw("options-set", "maxFps", "60", timeout=20)
    before = profile_start(game)
    click_widget(game, "slot-301", "slot-0")
    close_menu(game)
    ack = wait_snapshot_ack(game, 64 ** 3, limit=220)
    game.set(*big_table, "minecraft:air")
    face = place_builder(game, big_table, "south")
    open_builder(game, big_table, face)
    blueprint_slot, _ = slot_with_item(game, BLUEPRINT)
    if blueprint_slot is not None:
        click_widget(game, blueprint_slot, "slot-300")
    close_menu(game)
    game.wait(25)
    insert_profile = profile_stop(game, "perf64-insert-profile.json", before)
    state = builder_state(game, big_table)
    checks.that("perf: the 64x64x64 blueprint is cached and loaded into the builder",
                "cells=262144" in ack and "ok=1" in ack
                and state.get("kind") == "blueprint" and state.get("cells") == "262144",
                f"ack={ack} state={state}")
    hook, row = slowest_hook(insert_profile)
    checks.that("perf: inserting the 64x64x64 blueprint keeps every callback under 50 ms",
                insert_profile["dropped"] == 0 and row["peak_ms"] < 50.0,
                f"peak={hook}:{row['peak_ms']:.2f}ms dropped={insert_profile['dropped']} "
                f"hooks={json.dumps(insert_profile['hooks'], sort_keys=True)}")
    supply(game, big_table, "minecraft:stone", 1728)
    for _ in range(400):
        charge_full(game, big_table)
        game.wait(3)
        if int(builder_state(game, big_table).get("placed", "0")) > 0:
            break
    running_profiles = []
    for index in range(3):
        initial = int(builder_state(game, big_table)["placed"])
        before = profile_start(game)
        for _ in range(20):
            charge_full(game, big_table)
            game.wait(5)
        running = profile_stop(game, f"perf64-run-{index + 1}-profile.json", before)
        final = int(builder_state(game, big_table)["placed"])
        checks.that(f"perf64: 第 {index + 1} 窗口有实际建造进度", final > initial,
                    f"placed={initial}->{final}")
        running_profile_hook, running_row = slowest_hook(running)
        running_profiles.append({
            "profile": running,
            "slowest": [running_profile_hook, running_row["peak_ms"]],
        })
        game.say(f"perf64 run window {index + 1}: slowest={running_profile_hook}:"
                 f"{running_row['peak_ms']:.2f}ms dropped={running['dropped']} "
                 f"hooks={json.dumps(running['hooks'], sort_keys=True)}")
    checks.that("perf: a powered and supplied 64x64x64 builder keeps every callback under 50 ms",
                all(row["profile"]["dropped"] == 0 and row["slowest"][1] < 50.0
                    for row in running_profiles),
                f"windows={[row['slowest'] for row in running_profiles]}")

    # Save and quit to the title, then open the same world again: the reload reconstructs the
    # runtime and re-sends the snapshot to the client. /modprofile stays active across the
    # title screen, so this window covers the load callbacks on both sides.
    world = game.worlds[-1]
    before = profile_start(game)
    game.title()
    game.raw("open", world, 0, "creative", timeout=120)
    game.hdb.loaded(300)
    reload_profile = reload_profile_windows(game, "reload", before)
    reload_state = builder_state(game, big_table)
    reload_hook, reload_row = slowest_hook(reload_profile)
    checks.that("perf: reopening the world with the 64x64x64 builder keeps every callback under 50 ms",
                reload_state.get("kind") == "blueprint" and reload_state.get("cells") == "262144"
                and reload_profile["dropped"] == 0 and reload_row["peak_ms"] < 50.0,
                f"state={reload_state} peak={reload_hook}:{reload_row['peak_ms']:.2f}ms "
                f"dropped={reload_profile['dropped']} "
                f"hooks={json.dumps(reload_profile['hooks'], sort_keys=True)}")
    stats = game.bc("stats")
    game.say(f"perf64 after reload stats={stats}")

    # A completely new process must also reload the builder and continue without stopping the
    # mod's group.
    game.quit()
    game.start()
    game.open_world(idle_world)
    game.raw("options-set", "maxFps", "60", timeout=20)
    before = profile_start(game)
    game.open_world(world)
    restart_profile = reload_profile_windows(game, "restart", before)
    restart_hook, restart_row = slowest_hook(restart_profile)
    checks.that("perf: fresh-process reload stays under 50 ms",
                restart_profile["dropped"] == 0 and restart_row["peak_ms"] < 50.0,
                f"peak={restart_hook}:{restart_row['peak_ms']:.2f}ms dropped={restart_profile['dropped']}")
    new_process_state = builder_state(game, big_table)
    checks.that("perf: a new process reloads the 64x64x64 builder without stopping the mod",
                new_process_state.get("kind") == "blueprint"
                and new_process_state.get("cells") == "262144"
                and game.stopped_groups() == 0,
                f"state={new_process_state} stopped={game.stopped_groups()}")
    (EVIDENCE / "perf-results.json").write_text(json.dumps({
        "empty": {"median_ms_per_tick": statistics.median(window["ms_per_tick"] for window in empty_windows),
                  "windows": empty_windows},
        "idle": {"median_ms_per_tick": statistics.median(window["ms_per_tick"] for window in idle_windows),
                 "median_delta_ms_per_tick": idle_median, "windows": idle_windows},
        "build16": {"median_ms_per_tick": build_median, "windows": build_windows},
        "perf64": {
            "scan_seconds": scan_seconds,
            "insert": insert_profile,
            "running": running_profiles,
            "reload": reload_profile,
            "restart": restart_profile,
            "after_reload_stats": stats,
            "new_process_state": new_process_state,
        },
    }, indent=2))


def slot_with_item(game, item):
    ui = game.ui()
    for widget_id, widget in ui.items():
        stack = widget.get("stack") or {}
        if stack.get("item") == item and int(stack.get("count", 0)) > 0:
            return widget_id, widget
    return None, None


def gui(game, checks):
    """Builder panel: baseline match in two states, real clicks, preview drag and tooltips."""
    game.new_world("gui")
    builder = (0, TOP, 2)
    game.give("minecraft:stone", 24, select=False)
    face = place_builder(game, builder, "south")
    open_builder(game, builder, face)
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(4)
    empty = game.shot("wp21-gui-empty.png")
    mask = builder_mask()
    rects = ui_compare_builder("gui-empty", BASELINE / "builder" / "empty-window.png", empty, mask)
    checks.that("gui: the empty builder panel matches the baseline opaque texels (97%)",
                rects[0]["pixel_match"] >= 0.97, rects[0])

    stone_slot, stone_widget = slot_with_item(game, "minecraft:stone")
    checks.that("gui: the 24 stones are in a player slot", stone_slot is not None and stone_widget is not None,
                stone_slot)
    if stone_slot is None:
        return
    click_widget(game, stone_slot, "slot-301")
    server_slots = game.slots(builder)
    checks.that("gui: real clicks move the 24 stones into resource slot 0",
                len(server_slots) > 1 and server_slots[1] and server_slots[1].get("item") == "minecraft:stone"
                and server_slots[1].get("count") == 24,
                server_slots[:3])
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(4)
    active = game.shot("wp21-gui-active.png")
    rects = ui_compare_builder("gui-active", BASELINE / "builder" / "active-window.png", active, mask)
    checks.that("gui: the resource-filled builder panel matches the baseline opaque texels (97%)",
                rects[0]["pixel_match"] >= 0.97, rects[0])
    unmasked = ui_compare_builder("gui-active-unmasked", BASELINE / "builder" / "active-window.png", active)
    game.say(f"gui active unmasked match={unmasked[0]['pixel_match']:.4f}")

    # Take the stones back out of the builder with real clicks.
    click_widget(game, "slot-301", stone_slot)
    close_menu(game)
    checks.that("gui: real clicks take the 24 stones back out of the builder",
                inventory_count(game, "minecraft:stone") == 24,
                game.raw("inventory", timeout=30)["counts"])

    # A 3x3x3 blueprint, scanned and moved into the builder with real clicks.
    source = (10, TOP, 0)
    game.command(f"fill {source[0]} {source[1]} {source[2]} {source[0] + 2} {source[1] + 2} {source[2] + 2} minecraft:stone")
    make_architect(game, (10, TOP, 4))
    game.command(f"data merge block 10 {TOP} 4 "
                 f"{{Min:[I;10,{TOP},0],Max:[I;12,{TOP + 2},2],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    used = scan_one(game, (10, TOP, 4))
    checks.that("gui: the 3x3x3 blueprint scans", used is not None, used)
    if used is None:
        return
    click_widget(game, "slot-301", "slot-0")
    close_menu(game)
    game.give("minecraft:stone", 24, select=False)
    game.stand(builder[0] + 0.5, TOP, builder[2] + 2.5)
    open_builder(game, builder, face)
    blueprint_slot, blueprint_widget = slot_with_item(game, BLUEPRINT)
    checks.that("gui: the used blueprint is in a player slot before the drag", blueprint_slot is not None,
                blueprint_slot)
    if blueprint_slot is None:
        return
    click_widget(game, blueprint_slot, "slot-300")
    server_slots = game.slots(builder)
    checks.that("gui: real clicks move the blueprint into the builder's snapshot slot",
                bool(server_slots) and server_slots[0] and server_slots[0].get("item") == BLUEPRINT,
                server_slots[:2])
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(30)
    blueprint_shot = game.shot("wp21-gui-blueprint.png")
    preview = (6, 4, 70, 64)
    before_preview = panel_crop(blueprint_shot, preview)
    empty_preview = panel_crop(empty, preview)
    colors = len(set(before_preview.getdata()))
    checks.that("gui: the 3D preview area is filled and differs from the empty panel",
                diff_ratio(before_preview, empty_preview) > 0.15 and colors >= 8,
                f"diff={diff_ratio(before_preview, empty_preview):.3f} colors={colors}")
    # Drag across the preview; the rotation changes the scene, nothing else on the panel.
    game.raw("drag-at", 192 + 30, 69 + 30, 192 + 58, 69 + 46, timeout=30)
    game.wait(5)
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(4)
    dragged_shot = game.shot("wp21-gui-blueprint-dragged.png")
    after_preview = panel_crop(dragged_shot, preview)
    outside_before = panel_crop(blueprint_shot, (8, 72, 162, 54))
    outside_after = panel_crop(dragged_shot, (8, 72, 162, 54))
    checks.that("gui: dragging the 3D preview rotates the scene without changing the panel",
                diff_ratio(before_preview, after_preview) > 0.02
                and diff_ratio(outside_before, outside_after) < 0.01,
                f"preview={diff_ratio(before_preview, after_preview):.3f} "
                f"outside={diff_ratio(outside_before, outside_after):.3f}")

    # Hover the bridge blueprint slot: the tooltip and its shared 3D preview appear beside it.
    ui = game.ui()
    bounds = ui["slot-300"]["bounds"]
    cursor = (bounds[0] + bounds[2] / 2, bounds[1] + bounds[3] / 2)
    game.raw("scroll-at", round(cursor[0]), round(cursor[1]), 0, timeout=30)
    game.wait(8)
    hovered = game.shot("wp21-gui-tooltip-blueprint.png")
    region = (int(cursor[0] + 6), int(cursor[1] + 4), 140, 140)
    checks.that("gui: hovering the used blueprint shows a tooltip with the 3D preview",
                diff_ratio(screen_crop(hovered, region), screen_crop(dragged_shot, region)) > 0.05,
                f"diff={diff_ratio(screen_crop(hovered, region), screen_crop(dragged_shot, region)):.3f}")

    # Put stones back into resource slot 0 with real clicks and hover it for the item tooltip.
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(3)
    stone_slot, _ = slot_with_item(game, "minecraft:stone")
    checks.that("gui: the resource tooltip has a real stone stack", stone_slot is not None, stone_slot)
    if stone_slot is not None:
        click_widget(game, stone_slot, "slot-301")
        game.raw("scroll-at", 620, 30, 0, timeout=30)
        game.wait(4)
        plain = game.shot("wp21-gui-resource-plain.png")
        ui = game.ui()
        bounds = ui["slot-301"]["bounds"]
        cursor = (bounds[0] + bounds[2] / 2, bounds[1] + bounds[3] / 2)
        game.raw("scroll-at", round(cursor[0]), round(cursor[1]), 0, timeout=30)
        game.wait(6)
        tip = game.shot("wp21-gui-tooltip-stone.png")
        region = (int(cursor[0] + 6), int(cursor[1] - 12), 120, 32)
        checks.that("gui: hovering a resource slot shows its item tooltip",
                    diff_ratio(screen_crop(tip, region), screen_crop(plain, region)) > 0.02,
                    f"diff={diff_ratio(screen_crop(tip, region), screen_crop(plain, region)):.3f}")

    # The three switches are real clickable widgets and the server reads each one.
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(3)
    flags = ["need_material", "can_rotate", "can_excavate"]
    for index, field in enumerate(flags):
        before = builder_state(game, builder).get(field)
        click_builder_switch(game, index)
        game.wait(3)
        middle = builder_state(game, builder).get(field)
        click_builder_switch(game, index)
        game.wait(3)
        after = builder_state(game, builder).get(field)
        checks.that(f"gui: switch {field} toggles from the panel",
                    before in ("true", "false") and middle == ("false" if before == "true" else "true")
                    and after == before,
                    f"before={before} middle={middle} after={after}")
    # Hovering a switch shows its translated tooltip.
    game.raw("scroll-at", 620, 30, 0, timeout=30)
    game.wait(3)
    switch_plain = game.shot("wp21-gui-switch-plain.png")
    switch_x = 192 + 178 + 9
    switch_y = 69 + 196 + 9
    game.raw("scroll-at", switch_x, switch_y, 0, timeout=30)
    game.wait(6)
    switch_hover = game.shot("wp21-gui-switch-hover.png")
    checks.that("gui: hovering a switch shows its tooltip",
                diff_ratio(panel_crop(switch_hover, (160, 168, 96, 54)),
                           panel_crop(switch_plain, (160, 168, 96, 54))) > 0.005,
                diff_ratio(panel_crop(switch_hover, (160, 168, 96, 54)),
                           panel_crop(switch_plain, (160, 168, 96, 54))))
    close_menu(game)

    # Hopper supply into the builder's ITEMS capability.
    game.new_world("gui-hopper")
    simple_stone_blueprint(game, source=(10, TOP, 0), size=(2, 1, 1))
    hopper_builder = (0, TOP, 2)
    hopper_face = place_builder(game, hopper_builder, "south")
    put_blueprint_in_builder(game, hopper_builder, hopper_face)
    charge_full(game, hopper_builder)
    hopper = (0, TOP, 3)
    game.set(*hopper, "minecraft:hopper[facing=north]")
    game.raw("container", *hopper, "minecraft:stone", 2, timeout=30)
    wait_done(game, hopper_builder, checks, "gui hopper supply", keep_full=True)
    hopper_slots = game.slots(hopper)
    checks.that("gui: a hopper beside the builder feeds its resource slots",
                builder_state(game, hopper_builder).get("done") == "true"
                and all(not stack for stack in hopper_slots),
                f"state={builder_state(game, hopper_builder)} hopper={hopper_slots}")

    # A wooden item pipe, driven by a real engine, feeds the builder from a chest.
    game.new_world("gui-pipe")
    simple_stone_blueprint(game, source=(10, TOP, 0), size=(2, 1, 1))
    pipe_builder = (0, TOP, 2)
    pipe_face = place_builder(game, pipe_builder, "south")
    put_blueprint_in_builder(game, pipe_builder, pipe_face)
    charge_full(game, pipe_builder)
    chest = (3, TOP, 2)
    wood_pipe = (2, TOP, 2)
    stone_pipe = (1, TOP, 2)
    engine = (2, TOP, 3)
    game.set(*chest, "minecraft:chest")
    game.raw("container", *chest, "minecraft:stone", 2, timeout=30)
    game.set(*wood_pipe, "buildcrafttransport:pipe_holder[kind=wood_item,down=false,up=false,north=false,south=false,west=false,east=false,plug=false,wire=false]")
    game.set(*stone_pipe, "buildcrafttransport:pipe_holder[kind=stone_item,down=false,up=false,north=false,south=false,west=false,east=false,plug=false,wire=false]")
    game.set(*engine, "buildcraftcore:engine[type=wood]")
    game.set(engine[0] + 1, TOP, engine[2], "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *wood_pipe, "east")
    wait_done(game, pipe_builder, checks, "gui pipe supply", limit=400, keep_full=True)
    chest_slots = game.slots(chest)
    checks.that("gui: a wooden item pipe feeds the builder from a chest",
                builder_state(game, pipe_builder).get("done") == "true"
                and all(not stack for stack in chest_slots)
                and drop_counts(game, 24).get("minecraft:stone", 0) == 0,
                f"state={builder_state(game, pipe_builder)} chest={chest_slots} drops={drop_counts(game, 24)}")

    source = (3, TOP, 7)
    pump = (2, TOP, 7)
    outlet = (1, TOP, 7)
    receiver = (0, TOP, 7)
    motor = (2, TOP + 1, 7)
    game.set(*source, "buildcraftfactory:tank")
    game.set(*pump, "buildcrafttransport:pipe_holder[kind=wood_fluid]")
    game.set(*outlet, "buildcrafttransport:pipe_holder[kind=gold_fluid]")
    game.set(*receiver, f"{BUILDER}[facing=south]")
    game.set(*motor, "buildcraftcore:engine[type=stone]")
    game.set(3, TOP + 1, 7, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *pump, "east")
    initial = game.bc("fluid", "put", *source, "water", 1000)
    checks.that("gui: the source tank starts with one bucket", "put=1000" in initial, initial)
    game.raw("container", *motor, "minecraft:coal", 8, timeout=30)
    wait_for(game, lambda: tank_fluid(game, receiver) == 1000, limit=60, step=10)
    delivered = tank_fluid(game, receiver)
    source_info = game.bc("tank", "info", *source)
    pipes = [game.bc("fpipe", *pos) for pos in (pump, outlet)]
    game.say(f"供液管线 {pipes} 接收端 {game.bc('fluid', 'contents', *receiver)}")
    checks.that("gui: a powered fluid pipe transfers one bucket into the builder",
                delivered == 1000 and "column=empty:0/" in source_info and engine_pushed(game, motor) == 1000000
                and all("total=0 " in pipe for pipe in pipes),
                f"builder={delivered} source={source_info} engine={game.bc('engine', *motor)}")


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
        checks.that("client: no stopped mod group across all processes", game.stopped_groups() == 0,
                    game.stopped_groups())
        for result in checks.results:
            game.log.write(json.dumps(result, ensure_ascii=False) + "\n")
        game.log.close()
    failed = checks.failed()
    print(f"\n{len(checks.results) - len(failed)}/{len(checks.results)} checks passed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
