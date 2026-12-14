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
    game.raw("container", *builder, item, count, timeout=30)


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
