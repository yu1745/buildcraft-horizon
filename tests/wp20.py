#!/usr/bin/env python3
"""Snapshots, the architect table and the electronic library in a real client (wp20).

  scan      a marked 3x3x3 area with stairs, a chest holding items, a sign, a pipe, an engine,
            water, an item frame and a painting; the architect table is placed by its item, reads
            the marker area, scans it and every cell is read back. The chest's items are stripped
            by the blueprint security rules; the engine and pipe data are kept.
  template  a 4x1x2 template: only the filled bits are set.
  rotate    four quarter turns of an asymmetric blueprint: every cell and its state is checked.
  copy      a used blueprint into the library, download and upload through the two 50-tick
            arrows; the library list names it and the item keeps the same content key.
  single    the single-block schematic records a block and places it elsewhere; sneak clears it.
  save      library, items and the table's configured box survive a quit and a new process.
  perf      a 16,384 cell blueprint: the scan finishes, the server's worst tick stays under
            100 ms and its tick count keeps rising.
  gui       architect and electronic library (modern and legacy) against ui-baseline/bcce at
            1280x720, GUI scale 2, at least 97% of the panel's opaque texels.

  tests/wp20.py [--task wp20] [--only scan,template,...] [--skip-reenter]

Build first (./scripts/build.sh wp20). The client runs at the baseline's 1280x720, GUI scale 2.
Screenshots, raw replies and every command with its answer go to evidence/wp20/. The exit code
is 1 when a check fails. The client is started here and stopped by its own pid, never by name.
"""
import argparse
import json
import math
import os
import re
import signal
import subprocess
import sys
import time

from PIL import Image
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp20"
BASELINE = ROOT.parent / "ui-baseline" / "bcce"
TOP = 146
VOLUME = "buildcraftcore:marker_volume"
CONNECTOR = "buildcraftcore:marker_connector"
ARCHITECT = "buildcraftbuilders:architect"
LIBRARY = "buildcraftbuilders:library"
BLUEPRINT = "buildcraftbuilders:blueprint"
TEMPLATE = "buildcraftbuilders:template"
SCHEMATIC = "buildcraftbuilders:schematic_single"
SOCKET_ERRORS = (ControlError, OSError, ValueError)
PARTS = {
    "placement": ("placement:", ()),
    "scan": ("scan:", ("wp20-scan-",)),
    "template": ("template:", ("wp20-template-",)),
    "rotate": ("rotate:", ("wp20-rotate-",)),
    "unloaded": ("unloaded:", ("wp20-unloaded-",)),
    "hanging": ("hanging:", ("wp20-hanging-",)),
    "dimensions": ("dimensions:", ("wp20-dimensions-",)),
    "fluid": ("fluid:", ("wp20-fluid-",)),
    "slots": ("slots:", ("wp20-slots-",)),
    "beam": ("beam:", ("wp20-beam-",)),
    "naming": ("naming:", ("wp20-naming-",)),
    "midscan": ("midscan:", ("wp20-midscan-",)),
    "resume": ("resume:", ("wp20-resume-",)),
    "scroll": ("scroll:", ("wp20-scroll-",)),
    "shift": ("shift:", ("wp20-shift-",)),
    "copy": ("copy:", ("wp20-copy-",)),
    "single": ("single:", ("wp20-single-",)),
    "save": ("save:", ()),
    "perf": ("perf:", ("wp20-perf-",)),
    "large": ("large:", ()),
    "gui": ("gui:", ("wp20-gui-",)),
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
            # The pause screen can answer `paused` a frame before its buttons exist.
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
        name = f"Wp20-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=120)
        self.hdb.loaded(300)
        self.worlds.append(name)
        # 跨世界后服务端可能仍在上一格。先实际切格，再给第一件物品。
        self.raw("select", 9, timeout=30)
        for text in ("gamerule minecraft:spawn_mobs false", "gamerule minecraft:doMobSpawning false",
                     f"fill -16 {TOP - 1} -16 24 {TOP - 1} 24 minecraft:stone",
                     f"fill -16 {TOP} -16 24 {TOP + 12} 24 minecraft:air"):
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
        self.raw("select", 9, timeout=30)
        self.wait(10)
        self.raw("select", 1, timeout=30)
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

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def aim(self, pos, face="south"):
        self.raw("look-at", "block", *pos, face, timeout=30)
        self.wait(2)
        return (self.status().get("looking_at") or {}).get("block") or {}

    def click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def sneak_click(self):
        self.wait(2)
        self.raw("key", "shift", "down", timeout=30)
        self.wait(3)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(3)
        self.raw("key", "shift", "up", timeout=30)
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

    def origin(self, first_slot):
        bounds = self.ui()["slot-300"]["bounds"]
        return [bounds[0] - first_slot[0], bounds[1] - first_slot[1]]

    def at(self, offset):
        x, y, w, h = offset if len(offset) == 4 else (*offset, 0, 0)
        origin = self.origin((135.0, 35.0))
        return [round(origin[0] + x + w / 2), round(origin[1] + y + h / 2)]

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
        """How many wasm groups the client has reported stopped in its log so far."""
        try:
            return (EVIDENCE / "client.log").read_text(errors="replace").count("stopped its group")
        except OSError:
            return 0

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp20-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=120)
                except SOCKET_ERRORS:
                    pass


def area(line):
    match = re.search(r"min=\[(-?\d+),(-?\d+),(-?\d+)\] max=\[(-?\d+),(-?\d+),(-?\d+)\]", line)
    return [[int(match[index]) for index in range(1, 4)], [int(match[index]) for index in range(4, 7)]] if match else None


def state_parts(text):
    """A state string as (id, {property: value})."""
    match = re.match(r"([^\[\s]+)(?:\[([^\]]*)\])?", text.strip())
    if not match:
        return "", {}
    properties = {}
    if match.group(2):
        for pair in match.group(2).split(","):
            key, value = pair.split("=", 1)
            properties[key] = value
    return match.group(1), properties


def snapshot_state(text):
    match = re.search(r"state=([^ \n]+)", text)
    return match.group(1) if match else "minecraft:air"


def turn_dir(direction, turns):
    ring = ["north", "east", "south", "west"]
    return ring[(ring.index(direction) + turns) % 4] if direction in ring else direction


RAIL_TURNS = {
    "north_south": ["east_west", "north_south", "east_west"],
    "east_west": ["north_south", "east_west", "north_south"],
    "south_east": ["south_west", "north_west", "north_east"],
    "south_west": ["north_west", "north_east", "south_east"],
    "north_west": ["north_east", "south_east", "south_west"],
    "north_east": ["south_east", "south_west", "north_west"],
    "ascending_east": ["ascending_south", "ascending_west", "ascending_north"],
    "ascending_south": ["ascending_west", "ascending_north", "ascending_east"],
    "ascending_west": ["ascending_north", "ascending_east", "ascending_south"],
    "ascending_north": ["ascending_east", "ascending_south", "ascending_west"],
}


def expected_rotated(text, turns):
    """The whole state vanilla's `BlockState.rotate` gives, property for property."""
    ident, properties = state_parts(text)
    out = dict(properties)
    if ident.endswith("_stairs") or ident.endswith("_door") or ident.endswith("chest"):
        out["facing"] = turn_dir(properties["facing"], turns)
    elif ident.endswith("_log"):
        if turns % 2 == 1:
            out["axis"] = {"x": "z", "z": "x"}.get(properties.get("axis", ""), properties.get("axis", ""))
    elif ident.endswith("rail"):
        out["shape"] = RAIL_TURNS[properties["shape"]][turns - 1]
    elif ident.endswith("_sign"):
        out["rotation"] = str((int(properties["rotation"]) + 4 * turns) % 16)
    return ident, out


def connect_volume(game, marks, stands, faces=None):
    """Place volume markers and join them with the connector, one click each."""
    for pos in marks:
        game.set(*pos, VOLUME)
    game.give(CONNECTOR)
    for index, (pos, (x, y, z)) in enumerate(zip(marks, stands)):
        game.stand(x, y, z)
        try:
            game.aim(pos, faces[index] if faces else "south")
        except SOCKET_ERRORS:
            continue
        game.click()
        game.wait(4)


def make_architect(game, pos):
    """Place the architect table with a real right click (BCCE's `onBlockPlacedBy`).

    The player stands two blocks to the south and looks north, so the stored `facing` is
    `south` and the scanned front cell is the one behind the table (`north`), as in BCCE.
    """
    game.give(ARCHITECT)
    game.stand(pos[0] + 0.5, pos[1], pos[2] + 2.5)
    hit = game.aim((pos[0], pos[1] - 1, pos[2]), "up")
    held = game.command("data get entity @s SelectedItem")
    print("建筑师桌首击", pos, hit, held, flush=True)
    if hit.get("pos") != [pos[0], pos[1] - 1, pos[2]] or hit.get("face") != "up" or ARCHITECT not in str(held):
        game.shot("architect-hand.png")
        raise AssertionError((pos, hit, held))
    game.click()
    game.wait(4)
    placed = game.block(*pos)
    if ARCHITECT not in placed:
        game.shot("architect-placement.png")
        raise AssertionError((pos, hit, held, placed, game.status()))
    return placed


def placement(game, checks):
    """Real right-click placement from all four sides; `facing` and the read box both turn."""
    game.new_world("placement")
    sides = [
        # (table, stand, facing, front)
        ((0, TOP, 0), (0.5, TOP, 2.0), "south", (0, TOP, -1)),
        ((6, TOP, 0), (6.5, TOP, -2.0), "north", (6, TOP, 1)),
        ((0, TOP, 6), (-2.0, TOP, 6.5), "west", (1, TOP, 6)),
        ((6, TOP, 6), (8.0, TOP, 6.5), "east", (5, TOP, 6)),
    ]
    for table, stand, facing, front in sides:
        game.set(*front, VOLUME)
        game.stand(*stand)
        game.give(ARCHITECT)
        hit = game.aim((table[0], table[1] - 1, table[2]), "up")
        checks.that(f"placement {facing}: the crosshair is on the floor under the table",
                    "block" in hit, hit)
        game.click()
        game.wait(6)
        state = game.block(*table)
        data = architect_data(game, table)
        checks.that(f"placement {facing}: a real right click stores facing={facing}",
                    state.startswith(ARCHITECT) and f"facing={facing}" in state and "valid=true" in state,
                    state)
        checks.that(f"placement {facing}: the table reads the marker in front of the player",
                    f"Min: [I; {front[0]}, {front[1]}, {front[2]}]" in data
                    and f"Max: [I; {front[0]}, {front[1]}, {front[2]}]" in data, data)
    # A marker behind the player, nothing beyond the table: the front cell has no area.
    game.set(12, TOP, 16, VOLUME)
    game.stand(12.5, TOP, 14.5)
    game.aim((12, TOP - 1, 12), "up")
    game.click()
    game.wait(6)
    state = game.block(12, TOP, 12)
    data = architect_data(game, (12, TOP, 12))
    checks.that("placement: a marker behind the player is not the table's front, so it is invalid",
                state.startswith(ARCHITECT) and "valid=false" in state and "Valid: 0b" in data,
                f"{state} | {data}")


def architect_data(game, pos):
    lines = game.command(f"data get block {pos[0]} {pos[1]} {pos[2]}")
    text = " ".join(lines)
    return text


def scan_one(game, table, blank=BLUEPRINT, timeout=30):
    """Put a blank snapshot in the table and wait for the used one; returns it."""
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


def snapshot_blocks(game, hsh, size):
    out = {}
    for y in range(size[1]):
        for z in range(size[2]):
            for x in range(size[0]):
                lines = game.command(f"bc snapshot block {hsh} {x} {y} {z}")
                out[(x, y, z)] = lines[0] if lines else ""
    return out


def scan(game, checks):
    game.new_world("scan")
    marks = [(0, TOP, 2), (2, TOP, 2), (2, TOP + 2, 2), (2, TOP + 2, 0)]
    for pos in ((2, TOP + 1, 2), (2, TOP + 1, 0)):
        game.set(*pos, "minecraft:stone")
    stands = [(0.5, TOP, 4.5), (2.5, TOP, 4.5), (2.5, TOP, 4.5), (2.5, TOP, 1.5)]
    connect_volume(game, marks, stands)
    line = game.bc("marker", 0, TOP, 2)
    checks.that("scan: four volume markers join into [0,146,0]..[2,148,2]",
                area(line) == [[0, TOP, 0], [2, TOP + 2, 2]], line)

    content = [
        (1, TOP, 0, "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]"),
        (2, TOP, 0, "minecraft:chest[facing=north,type=single,waterlogged=false]"),
        (0, TOP, 0, "minecraft:oak_sign[rotation=8,waterlogged=false]"),
        (1, TOP, 1, "buildcraftcore:engine[type=stone,facing=north]"),
        (2, TOP, 1, "buildcrafttransport:pipe_holder[kind=wood_item,down=false,up=false,north=false,south=false,west=false,east=false,plug=false,wire=false]"),
        (2, TOP + 1, 1, "minecraft:water[level=0]"),
        (1, TOP + 2, 0, "minecraft:stone"),
        (0, TOP + 2, 0, "minecraft:stone"),
    ]
    for x, y, z, state in content:
        game.set(x, y, z, state)
    game.command('data merge block 2 %d 0 {Items:[{Slot:0b,id:"minecraft:stone",count:5},{Slot:1b,id:"minecraft:diamond",count:2}]}' % TOP)
    game.command('data merge block 0 %d 0 {front_text:{messages:["hello","","",""],color:"black"}}' % TOP)

    # An item frame and a painting, mounted on the two top stones' south faces.
    game.stand(1.5, TOP, 2.5)
    game.give("minecraft:item_frame")
    game.aim((1, TOP + 2, 0))
    game.raw("interact", 1, TOP + 2, 0, "south", timeout=30)
    game.wait(6)
    game.stand(0.5, TOP, 2.5)
    game.give("minecraft:painting")
    game.aim((0, TOP + 2, 0))
    game.raw("interact", 0, TOP + 2, 0, "south", timeout=30)
    game.wait(6)
    game.stand(1.5, TOP, 2.5)
    game.give("minecraft:stone")
    game.aim((1, TOP + 2, 0))
    game.click()
    game.wait(6)

    state = make_architect(game, (0, TOP, 3))
    data = architect_data(game, (0, TOP, 3))
    checks.that("scan: the item-placed table reads its marker area and is valid",
                state.startswith(ARCHITECT) and "valid=true" in state
                and f"Min: [I; 0, {TOP}, 0]" in data and f"Max: [I; 2, {TOP + 2}, 2]" in data, data)
    game.empty_hand()
    used = scan_one(game, (0, TOP, 3))
    checks.that("scan: the table consumes the blank and outputs a used blueprint", used is not None, used)
    hsh = snapshot_hash(game)
    line = game.bc("snapshot")
    checks.that("scan: the library holds the 3x3x3 blueprint", hsh is not None and " 3x3x3 " in line and " blueprint " in line, line)
    blocks = snapshot_blocks(game, hsh, (3, 3, 3))
    checks.that("scan: an air cell is palette zero, not a second air entry",
                "index=0 state=minecraft:air" in blocks[(0, 1, 1)], blocks[(0, 1, 1)])
    checks.that("scan: the stairs keep their state",
                "minecraft:oak_stairs[facing=east" in blocks[(1, 0, 0)], blocks[(1, 0, 0)])
    checks.that("scan: the sign keeps its text block entity", "front_text" in blocks[(0, 0, 0)], blocks[(0, 0, 0)])
    checks.that("scan: the pipe and engine keep their block entity data",
                "state=buildcrafttransport:pipe_holder" in blocks[(2, 0, 1)]
                and "state=buildcraftcore:engine" in blocks[(1, 0, 1)], (blocks[(2, 0, 1)], blocks[(1, 0, 1)]))
    checks.that("scan: the water is a fluid cell", "minecraft:water[level=" in blocks[(2, 1, 1)], blocks[(2, 1, 1)])
    chest = blocks[(2, 0, 0)]
    tile = chest.split(" tile=", 1)[1].split(" deferred=", 1)[0] if " tile=" in chest else chest
    checks.that("scan: the chest's items are stripped from the tile data",
                "tile=" in chest and "minecraft:stone" not in tile and "minecraft:diamond" not in tile,
                chest)
    checks.that("scan: the chest's deferred contents keep the items and their slots",
                "deferred=[slot=0 item=minecraft:stone count=5;slot=1 item=minecraft:diamond count=2]" in chest,
                chest)
    entities = game.command(f"bc snapshot entities {hsh}")
    checks.that("scan: the item frame and the painting are kept",
                any("minecraft:item_frame" in line for line in entities) and any("minecraft:painting" in line for line in entities),
                " | ".join(entities)[:600])
    checks.that("scan: the item frame keeps the item shown", any("minecraft:stone" in line for line in entities),
                " | ".join(entities)[:600])
    advancement = game.bc("advancement")
    checks.that("scan: the owner is granted buildcraftbuilders:architect",
                "buildcraftbuilders:architect/code_trigger" in advancement, advancement)
    return hsh


def template(game, checks):
    game.new_world("template")
    marks = [(0, TOP, 1), (3, TOP, 1), (3, TOP, 0)]
    stands = [(0.5, TOP, 3.5), (3.5, TOP, 3.5), (3.5, TOP, 2.5)]
    connect_volume(game, marks, stands)
    line = game.bc("marker", 0, TOP, 1)
    checks.that("template: three markers give [0,146,0]..[3,146,1]", area(line) == [[0, TOP, 0], [3, TOP, 1]], line)
    game.set(1, TOP, 0, "minecraft:stone")
    game.set(2, TOP, 1, "minecraft:oak_planks")
    state = make_architect(game, (0, TOP, 2))
    # A template marks every non-air block, whatever the blueprint rules would strip. The
    # marker cell at (0,TOP,1) is only reused after the table has claimed the box.
    game.set(0, TOP, 1, "minecraft:bedrock")
    game.set(3, TOP, 0, "minecraft:barrier")
    game.set(3, TOP, 1, "minecraft:ender_chest")
    game.empty_hand()
    used = scan_one(game, (0, TOP, 2), TEMPLATE)
    checks.that("template: the table consumes the blank template and outputs its used form", used is not None, used)
    line = game.bc("snapshot")
    hsh = line.split()[0] if line else ""
    checks.that("template: the entry is a 4x1x2 template", " 4x1x2 " in line and " template " in line, line)
    blocks = snapshot_blocks(game, hsh, (4, 1, 2))
    filled = {local for local, text in blocks.items() if "filled=true" in text}
    checks.that("template: every non-air cell is set, including rule-stripped blocks",
                filled == {(1, 0, 0), (2, 0, 1), (0, 0, 1), (3, 0, 0), (3, 0, 1)}, sorted(filled))


def rotate(game, checks):
    game.new_world("rotate")
    marks = [(0, TOP, 2), (1, TOP, 2), (1, TOP + 2, 2), (1, TOP + 2, 0)]
    for pos in ((1, TOP + 1, 2), (1, TOP + 1, 0)):
        game.set(*pos, "minecraft:stone")
    stands = [(0.5, TOP, 4.5), (1.5, TOP, 4.5), (1.5, TOP, 4.5), (1.5, TOP, 1.5)]
    connect_volume(game, marks, stands)
    line = game.bc("marker", 0, TOP, 2)
    checks.that("rotate: the markers give a 2x3x3 box", area(line) == [[0, TOP, 0], [1, TOP + 2, 2]], line)
    content = {
        (1, TOP, 0): "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]",
        (1, TOP + 1, 2): "minecraft:oak_stairs[facing=east,half=bottom,shape=outer_left,waterlogged=false]",
        (0, TOP, 1): "minecraft:chest[facing=north,type=single,waterlogged=false]",
        (0, TOP + 2, 0): "minecraft:chest[facing=north,type=left,waterlogged=false]",
        (0, TOP + 2, 1): "minecraft:chest[facing=north,type=right,waterlogged=false]",
        (1, TOP, 1): "minecraft:oak_log[axis=x]",
        (0, TOP, 0): "minecraft:rail[shape=north_south,waterlogged=false]",
        (1, TOP + 1, 1): "minecraft:rail[shape=south_east,waterlogged=false]",
        (0, TOP + 1, 0): "minecraft:powered_rail[powered=false,shape=ascending_east,waterlogged=false]",
        (0, TOP + 1, 2): "minecraft:oak_door[facing=west,half=lower,hinge=right,open=false,powered=false]",
        (0, TOP + 2, 2): "minecraft:oak_door[facing=west,half=upper,hinge=right,open=false,powered=false]",
        (0, TOP + 1, 1): "buildcrafttransport:pipe_holder[kind=wood_item,down=false,up=false,north=false,south=false,west=false,east=false,plug=false,wire=false]",
    }
    for (x, y, z), text in content.items():
        game.set(x, y, z, text)
    make_architect(game, (0, TOP, 3))
    data = architect_data(game, (0, TOP, 3))
    checks.that("rotate: the table claims the whole 2x3x3 marker area",
                f"Min: [I; 0, {TOP}, 0]" in data and f"Max: [I; 1, {TOP + 2}, 2]" in data, data)
    game.empty_hand()
    used = scan_one(game, (0, TOP, 3))
    checks.that("rotate: the blueprint is scanned", used is not None, used)
    base = snapshot_hash(game)
    size = (2, 3, 3)
    original = snapshot_blocks(game, base, size)
    for turns in (1, 2, 3):
        line = game.bc("snapshot", "turn", base, turns)
        check = line.split()
        hsh, turned_size = check[0], check[1]
        checks.that(f"rotate: {turns} quarter turn swaps X/Z on an odd turn",
                    turned_size == ("3x3x2" if turns % 2 else "2x3x3"), line)
        turned = snapshot_blocks(game, hsh, tuple(int(v) for v in turned_size.split("x")))
        wrong = []
        for (x, y, z), text in original.items():
            if turns == 1:
                tx, tz = size[2] - 1 - z, x
            elif turns == 2:
                tx, tz = size[0] - 1 - x, size[2] - 1 - z
            elif turns == 3:
                tx, tz = z, size[0] - 1 - x
            else:
                tx, tz = x, z
            got = turned.get((tx, y, tz), "")
            want_id, want = expected_rotated(snapshot_state(text), turns)
            got_id, got_properties = state_parts(snapshot_state(got))
            if (want_id, want) != (got_id, got_properties):
                wrong.append(f"{(x, y, z)}->{(tx, y, tz)} want {want_id}{want} got {got_id}{got_properties}")
        checks.that(f"rotate: {turns} quarter turn maps every cell and every property",
                    not wrong, " | ".join(wrong[:4]))
    four = game.bc("snapshot", "turn", base, 4).split()[0]
    checks.that("rotate: four quarter turns return the original content key", four == base, (four, base))


def unloaded(game, checks):
    game.new_world("unloaded")
    # Keep the table's chunk loaded while the far end of the box is out of view.
    game.command("forceload add 0 0")
    game.wait(4)
    # A far block can only be placed in a loaded chunk: ticket it, place it, then let the
    # chunk go so the scan really meets an unloaded column that still holds the block.
    game.command("forceload add 400 0")
    game.wait(4)
    game.set(400, TOP, 0, "minecraft:stone")
    checks.that("unloaded: the far block is in place before the chunk unloads",
                game.block(400, TOP, 0) == "minecraft:stone", game.block(400, TOP, 0))
    game.command("forceload remove 400 0")
    for _ in range(120):
        game.wait(2)
        if game.block(400, TOP, 0) != "minecraft:stone":
            break
    checks.that("unloaded: the far chunk unloaded",
                game.block(400, TOP, 0) != "minecraft:stone", game.block(400, TOP, 0))
    game.set(0, TOP - 1, -1, "minecraft:stone")
    game.set(0, TOP, -1, VOLUME)
    make_architect(game, (0, TOP, 0))
    game.command(f"data merge block 0 {TOP} 0 {{Min:[I;0,{TOP},0],Max:[I;400,{TOP},0],Valid:1b,MarkerBox:0b}}")
    game.wait(100)
    data = architect_data(game, (0, TOP, 0))
    checks.that("unloaded: the 401-cell box is configured", f"Max: [I; 400, {TOP}, 0]" in data, data)

    game.empty_hand()
    game.give(BLUEPRINT)
    game.stand(0.5, TOP, 2.5)
    game.raw("look-at", "block", 0, TOP, 0, "south", timeout=30)
    game.raw("interact", 0, TOP, 0, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    ui = game.ui()
    game.raw("click-at", *[round(ui["slot-0"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(2)
    game.raw("click-at", *[round(ui["slot-300"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(30)
    before = game.slots((0, TOP, 0))
    data = architect_data(game, (0, TOP, 0))
    progress = int(re.search(r"Progress: (\d+)", data).group(1)) if re.search(r"Progress: (\d+)", data) else -1
    checks.that("unloaded: the scan stops at the unloaded cell instead of finishing short",
                before[1] is None and 0 <= progress < 1000, f"slots={before} data={data}")

    # Walk towards the far end so each waiting chunk is in view when the scan reaches it;
    # jumping straight to the end would unload the chunk the scan is stopped on.
    for x in range(60, 421, 60):
        game.stand(x + 0.5, TOP, 2.5)
        for _ in range(40):
            game.wait(2)
            if game.slots((0, TOP, 0))[1]:
                break
        if game.slots((0, TOP, 0))[1]:
            break
    after = game.slots((0, TOP, 0))
    checks.that("unloaded: the same scan finishes once the far chunk loads",
                after[1] is not None, after)
    line = game.bc("snapshot")
    hsh = line.split()[0] if line else ""
    checks.that("unloaded: the finished blueprint is the whole 401x1x1 box",
                " 401x1x1 " in line, line)
    far = game.bc("snapshot", "block", hsh, 400, 0, 0)
    checks.that("unloaded: the far cell kept its block", "minecraft:stone" in far, far)
    game.command("forceload remove 0 0")


def hanging(game, checks):
    """Item frames and paintings keep their attachment block and facing; the box edge is open."""
    game.new_world("hanging")
    game.command("forceload add 0 0")
    game.wait(4)
    game.set(0, TOP - 1, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 0))
    game.command(f"data merge block 0 {TOP} 0 {{Min:[I;0,{TOP},0],Max:[I;5,{TOP + 2},5],Valid:1b,MarkerBox:0b}}")
    frames = [((1, TOP + 1, 1), 2), ((3, TOP + 1, 1), 3), ((1, TOP + 1, 3), 4), ((3, TOP + 1, 3), 5)]
    for (x, y, z), facing in frames:
        game.command(f"summon minecraft:item_frame {x + 0.5} {y} {z + 0.5} "
                     f'{{Facing:{facing}b,block_pos:[I;{x},{y},{z}]}}')
    paintings = [((0, TOP, 0), 0), ((5, TOP, 0), 1), ((0, TOP, 5), 2), ((5, TOP, 5), 3)]
    for (x, y, z), facing in paintings:
        game.command(f"summon minecraft:painting {x + 0.5} {y} {z + 0.5} "
                     f'{{facing:{facing}b,block_pos:[I;{x},{y},{z}],variant:"minecraft:kebab"}}')
    # Exactly on the upper edge: the neighbour's half-open box, never this snapshot.
    game.command(f"summon minecraft:armor_stand 6.0 {TOP} 2.5")
    game.wait(6)
    game.empty_hand()
    used = scan_one(game, (0, TOP, 0))
    checks.that("hanging: the box with frames and paintings scans", used is not None, used)
    hsh = snapshot_hash(game)
    lines = game.command(f"bc snapshot entities {hsh}") if hsh else []
    checks.that("hanging: the entity on the box edge is left out",
                "minecraft:armor_stand" not in " ".join(lines), lines)
    # Item frames: 3D Facings 2..5 are north, south, west, east.
    for (x, y, z), facing in frames:
        want = f"hanging=[{x}, {y - TOP}, {z}] facing={facing}"
        checks.that(f"hanging: the item frame at {x},{z} keeps its attachment and facing",
                    any("minecraft:item_frame" in line and want in line for line in lines), lines)
    # Paintings: 2D facings 0..3 are south, west, north, east (3, 4, 2, 5 in 3D).
    for (x, y, z), facing in paintings:
        want = f"hanging=[{x}, 0, {z}] facing={[3, 4, 2, 5][facing]}"
        checks.that(f"hanging: the painting at {x},{z} keeps its attachment and facing",
                    any("minecraft:painting" in line and want in line for line in lines), lines)
    game.command("forceload remove 0 0")

    # A painting whose centre is inside but whose attachment block is outside cannot be stored
    # and read back; the scan must fail to save and leave the blank blueprint alone.
    game.new_world("hangingfail")
    game.command("forceload add 0 0")
    game.wait(4)
    game.set(0, TOP - 1, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 0))
    game.command(f"data merge block 0 {TOP} 0 {{Min:[I;0,{TOP},0],Max:[I;5,{TOP + 2},5],Valid:1b,MarkerBox:0b}}")
    # The 1x2 painting's centre (y=TOP) is inside the box but its attachment block (TOP-1) is
    # below it; the snapshot cannot represent it, so the save must fail.
    game.command(f"summon minecraft:painting 0.5 {TOP - 1} 1.5 "
                 f'{{facing:2b,block_pos:[I;0,{TOP - 1},1],variant:"minecraft:wanderer"}}')
    game.wait(6)
    game.empty_hand()
    game.give(BLUEPRINT)
    game.stand(0.5, TOP, 2.5)
    game.raw("look-at", "block", 0, TOP, 0, "south", timeout=30)
    game.raw("interact", 0, TOP, 0, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    ui = game.ui()
    game.raw("click-at", *[round(ui["slot-0"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(2)
    game.raw("click-at", *[round(ui["slot-300"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    data = ""
    for _ in range(60):
        game.wait(2)
        data = architect_data(game, (0, TOP, 0))
        if "SaveFailed: 1b" in data:
            break
    slots = game.slots((0, TOP, 0))
    checks.that("hanging: an entity outside the box fails the save, not the load",
                "SaveFailed: 1b" in data and slots[1] is None and slots[0] and slots[0].get("item") == BLUEPRINT,
                f"data={data} slots={slots}")
    game.wait(10)
    chat = game.raw("chat-log", 20, timeout=30).get("chat") or []
    tells = game.bc("snapshot", "tells")
    checks.that("hanging: the owner is told the save failed",
                "save_failed_tells=" in tells and not tells.endswith("=0"),
                f"{tells} chat={chat}")
    game.command("forceload remove 0 0")


def dimensions(game, checks):
    """One library for both dimensions: the overworld is the only saved copy."""
    game.new_world("dimensions")
    world = game.worlds[-1]
    game.command("forceload add 0 0")
    game.wait(4)
    game.set(0, TOP - 1, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 0))
    game.command(f"data merge block 0 {TOP} 0 {{Min:[I;0,{TOP},0],Max:[I;0,{TOP},0],Valid:1b,MarkerBox:0b,Name:\"over\"}}")
    game.empty_hand()
    used = scan_one(game, (0, TOP, 0))
    checks.that("dimensions: the overworld snapshot is scanned", used is not None, used)
    game.raw("close", timeout=30)
    game.wait(3)

    # The nether has its own table and its own box, and sees the overworld's entry too.
    game.command("execute in minecraft:the_nether run tp @p 8.5 100 12.5")
    game.wait(20)
    checks.that("dimensions: the player is in the nether", "nether" in (game.status().get("dimension") or ""),
                game.status().get("dimension"))
    # The chunks exist only after the teleport: wait for them, ticket them, then clear the
    # generated terrain before building.
    game.hdb.loaded(300)
    game.command("execute in minecraft:the_nether run forceload add 0 0")
    game.wait(10)
    game.command("fill -16 99 -16 24 99 24 minecraft:stone")
    game.command("fill -16 100 -16 24 112 24 minecraft:air")
    game.set(0, 99, 0, "minecraft:stone")
    make_architect(game, (0, 100, 0))
    game.set(1, 100, 0, "minecraft:diamond_block")
    game.command(f"data merge block 0 100 0 {{Min:[I;0,100,0],Max:[I;1,100,0],Valid:1b,MarkerBox:0b,Name:\"nether\"}}")
    game.empty_hand()
    used = scan_one(game, (0, 100, 0))
    checks.that("dimensions: the nether snapshot is scanned", used is not None, used)
    game.raw("close", timeout=30)
    game.wait(3)
    text = "\n".join(game.command("bc snapshot"))
    checks.that("dimensions: the nether sees both snapshots",
                text.count(" blueprint ") == 2 and '"over"' in text and '"nether"' in text, text)

    # Back in the overworld, both are still there: one cache, no per-dimension merge.
    game.command("execute in minecraft:overworld run tp @p 8.5 146 12.5")
    game.wait(20)
    game.hdb.loaded(300)
    checks.that("dimensions: the player is back in the overworld", "overworld" in (game.status().get("dimension") or ""),
                game.status().get("dimension"))
    text = "\n".join(game.command("bc snapshot"))
    checks.that("dimensions: the overworld sees both snapshots", text.count(" blueprint ") == 2, text)

    # Delete "over" (row 1: names sort nether, over) through the library screen.
    game.set(3, TOP, 2, LIBRARY)
    game.stand(3.5, TOP, 4.5)
    game.raw("look-at", "block", 3, TOP, 2, "south", timeout=30)
    game.raw("interact", 3, TOP, 2, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    ui = game.ui()
    origin = (ui["slot-300"]["bounds"][0] - 175, ui["slot-300"]["bounds"][1] - 67)
    game.raw("click-at", round(origin[0] + 80), round(origin[1] + 62), timeout=30)
    game.wait(3)
    button = game.ui()["delete"]["bounds"]
    game.raw("click-at", round(button[0] + button[2] / 2), round(button[1] + button[3] / 2), timeout=30)
    game.wait(5)
    game.raw("close", timeout=30)
    game.wait(3)
    text = "\n".join(game.command("bc snapshot"))
    checks.that("dimensions: deleting in the overworld removes the entry",
                text.count(" blueprint ") == 1 and '"nether"' in text and '"over"' not in text, text)

    # A restart reads the overworld's pages only: neither dimension resurrects the deleted one.
    game.quit()
    game.start()
    game.open_world(world)
    text = "\n".join(game.command("bc snapshot"))
    checks.that("dimensions: after the restart the overworld still has only the nether entry",
                text.count(" blueprint ") == 1 and '"nether"' in text and '"over"' not in text, text)
    game.command("execute in minecraft:the_nether run tp @p 8.5 100 12.5")
    game.wait(20)
    text = "\n".join(game.command("bc snapshot"))
    checks.that("dimensions: after the restart the nether has only the nether entry",
                text.count(" blueprint ") == 1 and '"nether"' in text and '"over"' not in text, text)


def fluid(game, checks):
    """A flowing level is `!source`, not `falling`: a channel from one source must say so."""
    game.new_world("fluid")
    game.command("forceload add 0 0")
    game.wait(4)
    # A walled 3x1x1 channel, one source at its west end.
    game.command(f"fill -1 {TOP - 1} -1 4 {TOP - 1} 1 minecraft:stone")
    game.command(f"fill -1 {TOP} -1 4 {TOP} 1 minecraft:stone")
    game.command(f"fill 0 {TOP} 0 2 {TOP} 0 minecraft:air")
    game.set(0, TOP - 1, 2, "minecraft:stone")
    game.set(0, TOP, 0, "minecraft:water[level=0]")
    game.wait(40)
    states = [game.block(x, TOP, 0) for x in range(3)]
    checks.that("fluid: the source fills the channel with flowing levels",
                states[0].startswith("minecraft:water[level=0") and any("level=1" in s or "level=2" in s for s in states[1:]),
                states)
    make_architect(game, (0, TOP, 2))
    game.command(f"data merge block 0 {TOP} 2 {{Min:[I;0,{TOP},0],Max:[I;2,{TOP},0],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    used = scan_one(game, (0, TOP, 2))
    checks.that("fluid: the channel scans", used is not None, used)
    hsh = snapshot_hash(game)
    source = game.bc("snapshot", "block", hsh, 0, 0, 0)
    checks.that("fluid: the source is not flowing", "flowing=false" in source and "state=minecraft:water" in source, source)
    for x in (1, 2):
        cell = game.bc("snapshot", "block", hsh, x, 0, 0)
        checks.that(f"fluid: the level at x={x} is flowing", "flowing=true" in cell and "state=minecraft:water" in cell, cell)
    game.command("forceload remove 0 0")


def slots(game, checks):
    """Slot filters: the architect input and the two library inputs refuse by item kind."""
    game.new_world("slots")
    game.command("forceload add 0 0")
    game.wait(4)
    game.set(0, TOP - 1, 0, "minecraft:stone")
    game.set(3, TOP - 1, 2, "minecraft:stone")
    make_architect(game, (0, TOP, 0))
    game.command(f"data merge block 0 {TOP} 0 {{Min:[I;0,{TOP},0],Max:[I;0,{TOP},0],Valid:1b,MarkerBox:0b}}")

    def click(widget, hold=3):
        bounds = game.ui()[widget]["bounds"]
        game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
        game.wait(hold)

    def slot(pos, index):
        values = game.slots(pos)
        return values[index] if index < len(values) else None

    # The architect input takes a snapshot, not cobblestone, even from a shift click.
    game.empty_hand()
    game.give("minecraft:cobblestone")
    game.stand(0.5, TOP, 2.5)
    game.raw("look-at", "block", 0, TOP, 0, "south", timeout=30)
    game.raw("interact", 0, TOP, 0, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    click("slot-0")
    click("slot-300")
    slots_now = game.slots((0, TOP, 0))
    checks.that("slots: cobblestone is refused by the architect input", slot((0, TOP, 0), 0) is None, slots_now)
    click("slot-0")
    game.wait(2)
    game.raw("key", "shift", "down", timeout=30)
    game.wait(2)
    click("slot-0", hold=2)
    game.raw("key", "shift", "up", timeout=30)
    game.wait(4)
    counts = game.raw("inventory", timeout=30)["counts"]
    checks.that("slots: a shift click cannot push cobblestone into the architect",
                slot((0, TOP, 0), 0) is None and counts.get("minecraft:cobblestone") == 1,
                f"slots={game.slots((0, TOP, 0))} counts={counts}")
    game.raw("close", timeout=30)
    game.wait(3)

    # A real scan gives a used blueprint for the library's download tests.
    game.empty_hand()
    used = scan_one(game, (0, TOP, 0))
    checks.that("slots: a blank blueprint is accepted and scanned", used is not None, used)
    click("slot-301")
    click("slot-0")
    game.raw("close", timeout=30)
    game.wait(3)

    game.set(3, TOP, 2, LIBRARY)
    game.stand(3.5, TOP, 4.5)
    game.raw("look-at", "block", 3, TOP, 2, "south", timeout=30)
    game.raw("interact", 3, TOP, 2, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    ui = game.ui()
    origin = (ui["slot-300"]["bounds"][0] - 175, ui["slot-300"]["bounds"][1] - 67)
    game.raw("click-at", round(origin[0] + 80), round(origin[1] + 42), timeout=30)
    game.wait(3)

    # A used blueprint may be downloaded; it may not be uploaded.
    click("slot-0")
    click("slot-302")
    checks.that("slots: a used blueprint is refused by the upload input", slot((3, TOP, 2), 2) is None,
                game.slots((3, TOP, 2)))
    click("slot-0")
    click("slot-0")
    click("slot-301")
    checks.that("slots: a used blueprint is accepted by the download input", slot((3, TOP, 2), 1) is not None,
                game.slots((3, TOP, 2)))
    click("slot-301")
    click("slot-0")
    game.wait(2)

    # A blank blueprint may be uploaded; it may not be downloaded.
    game.empty_hand()
    game.give(BLUEPRINT)
    click("slot-0")
    click("slot-301")
    checks.that("slots: a blank blueprint is refused by the download input", slot((3, TOP, 2), 1) is None,
                game.slots((3, TOP, 2)))
    click("slot-0")
    click("slot-0")
    click("slot-302")
    checks.that("slots: a blank blueprint is accepted by the upload input", slot((3, TOP, 2), 2) is not None,
                game.slots((3, TOP, 2)))
    click("slot-302")
    click("slot-0")
    game.wait(2)

    # Cobblestone is refused by both inputs, directly and by shift click.
    game.empty_hand()
    game.give("minecraft:cobblestone")
    click("slot-0")
    click("slot-301")
    checks.that("slots: cobblestone is refused by the library download input", slot((3, TOP, 2), 1) is None,
                game.slots((3, TOP, 2)))
    click("slot-0")
    click("slot-0")
    click("slot-302")
    checks.that("slots: cobblestone is refused by the library upload input", slot((3, TOP, 2), 2) is None,
                game.slots((3, TOP, 2)))
    click("slot-0")
    game.wait(2)
    game.raw("key", "shift", "down", timeout=30)
    game.wait(2)
    click("slot-0", hold=2)
    game.raw("key", "shift", "up", timeout=30)
    game.wait(4)
    counts = game.raw("inventory", timeout=30)["counts"]
    checks.that("slots: a shift click cannot push cobblestone into the library",
                slot((3, TOP, 2), 1) is None and counts.get("minecraft:cobblestone") == 1,
                f"slots={game.slots((3, TOP, 2))} counts={counts}")
    game.raw("close", timeout=30)
    game.command("forceload remove 0 0")


def beam(game, checks):
    """A running scan draws green cubes and its box outline; once it ends nothing is drawn."""
    game.new_world("beam")
    game.command(f"fill -1 {TOP - 1} -1 32 {TOP - 1} 46 minecraft:stone")
    game.command(f"fill -1 {TOP} -1 32 {TOP + 10} 46 minecraft:air")
    game.command(f"fill 0 {TOP} 0 31 {TOP} 31 minecraft:stone")
    make_architect(game, (0, TOP, 32))
    game.command(f"data merge block 0 {TOP} 32 {{Min:[I;0,{TOP},0],Max:[I;31,{TOP + 7},31],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    game.give(BLUEPRINT)
    game.stand(0.5, TOP, 34.5)
    game.raw("look-at", "block", 0, TOP, 32, "south", timeout=30)
    game.raw("interact", 0, TOP, 32, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    ui = game.ui()
    game.raw("click-at", *[round(ui["slot-0"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(2)
    game.raw("click-at", *[round(ui["slot-300"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(2)
    game.raw("close", timeout=30)
    game.wait(4)
    game.stand(4.5, TOP, 40.5)
    game.look_at((12.0, TOP + 3.0, 16.0))
    game.wait(1)
    game.shot("wp20-scan-beam.png")
    for _ in range(120):
        game.wait(2)
        if game.slots((0, TOP, 32))[1]:
            break
    game.wait(10)
    game.shot("wp20-scan-idle.png")

    def green_pixels(path):
        image = Image.open(path).convert("RGB")
        width, height = image.size
        pixels = image.load()
        count = 0
        for y in range(0, height, 2):
            for x in range(0, width, 2):
                r, g, b = pixels[x, y]
                if g > 90 and g > r + 25 and g > b + 25:
                    count += 1
        return count

    during = green_pixels(EVIDENCE / "wp20-scan-beam.png")
    idle = green_pixels(EVIDENCE / "wp20-scan-idle.png")
    checks.that("beam: the running scan draws green cubes and the box outline",
                during > idle + 200, f"green during={during} idle={idle}")
    checks.that("beam: the scan finished and its animation stopped",
                game.slots((0, TOP, 32))[1] is not None and " 32x8x32 " in game.bc("snapshot"),
                game.bc("snapshot"))


def naming(game, checks):
    """The name field names the snapshot, its item and the library; search filters by name."""
    game.new_world("naming")
    world = game.worlds[-1]
    game.command("forceload add 0 0")
    game.wait(4)

    def name_table(table, name, block):
        front = (table[0], TOP, table[2] - 1)
        game.set(*front, block)
        make_architect(game, table)
        game.command(f"data merge block {table[0]} {TOP} {table[2]} "
                     f"{{Min:[I;{front[0]},{front[1]},{front[2]}],Max:[I;{front[0]},{front[1]},{front[2]}],Valid:1b,MarkerBox:0b}}")
        game.stand(table[0] + 0.5, TOP, table[2] + 2.5)
        game.raw("look-at", "block", *table, "south", timeout=30)
        game.raw("interact", *table, "south", "--hold", 0.3, timeout=30)
        game.wait(4)
        ui = game.ui()
        bounds = ui["field-0"]["bounds"]
        game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
        game.wait(2)
        game.raw("type", name, timeout=20)
        game.wait(2)
        game.raw("key", "enter", "tap", timeout=20)
        game.wait(8)
        data = architect_data(game, table)
        checks.that(f"naming: the table keeps the typed name {name}", f'Name: "{name}"' in data, data)

    def scan_into(table, hotbar):
        game.give(BLUEPRINT)
        game.wait(2)
        selected = game.raw("select", BLUEPRINT, timeout=30).get("selected") - 1
        ui = game.ui()
        game.raw("click-at", *[round(ui[f"slot-{selected}"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
        game.wait(2)
        game.raw("click-at", *[round(ui["slot-300"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
        for _ in range(60):
            game.wait(2)
            if game.slots(table)[1]:
                break
        used = game.slots(table)[1]
        checks.that(f"naming: the table at {table[0]},{table[2]} scans", used is not None, used)
        ui = game.ui()
        game.raw("click-at", *[round(ui["slot-301"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
        game.wait(2)
        game.raw("click-at", *[round(ui[f"slot-{selected}"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
        game.wait(2)
        game.raw("close", timeout=30)
        game.wait(2)

    game.empty_hand()
    name_table((0, TOP, 0), "tower", "minecraft:stone")
    game.raw("close", timeout=30)
    game.wait(2)
    game.stand(0.5, TOP, 2.5)
    game.raw("look-at", "block", 0, TOP, 0, "south", timeout=30)
    game.raw("interact", 0, TOP, 0, "south", "--hold", 0.3, timeout=30)
    game.wait(3)
    scan_into((0, TOP, 0), 0)

    name_table((3, TOP, 0), "castle", "minecraft:oak_log")
    game.wait(2)
    scan_into((3, TOP, 0), 1)

    lines = "\n".join(game.command("bc snapshot"))
    checks.that("naming: the library lists both names", '"tower"' in lines and '"castle"' in lines, lines)
    held = game.raw("select", BLUEPRINT, timeout=30).get("held") or {}
    checks.that("naming: the used blueprint item carries a name",
                'name:"tower"' in str(held.get("components", "")) or 'name:"castle"' in str(held.get("components", "")), held)

    # The library's search filters rows; clicking the only visible row selects that snapshot's key.
    game.set(6, TOP - 1, 0, "minecraft:stone")
    game.set(6, TOP, 0, LIBRARY)
    hashes = {}
    for line in lines.splitlines():
        match = re.match(r'([0-9a-f]{64}).*name="([^"]+)"', line)
        if match:
            hashes[match.group(2)] = match.group(1)
    for query, name in (("tow", "tower"), ("cas", "castle")):
        game.stand(6.5, TOP, 2.5)
        game.raw("look-at", "block", 6, TOP, 0, "south", timeout=30)
        game.raw("interact", 6, TOP, 0, "south", "--hold", 0.3, timeout=30)
        game.wait(5)
        ui = game.ui()
        bounds = ui["field-0"]["bounds"]
        game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
        game.wait(2)
        game.raw("type", query, timeout=20)
        game.wait(4)
        ui = game.ui()
        origin = (ui["slot-300"]["bounds"][0] - 175, ui["slot-300"]["bounds"][1] - 67)
        game.raw("click-at", round(origin[0] + 80), round(origin[1] + 42), timeout=30)
        game.wait(4)
        selected = " ".join(game.command(f"data get block 6 {TOP} 0 Selected"))
        game.raw("close", timeout=30)
        game.wait(3)
        checks.that(f"naming: searching {query!r} selects {name}",
                    hashes.get(name, "missing") in selected, f"want={hashes.get(name)} selected={selected}")

    # Everything survives a new process: the library rows and the used items.
    game.quit()
    game.start()
    game.open_world(world)
    lines = "\n".join(game.command("bc snapshot"))
    counts = game.raw("inventory", timeout=30)["counts"]
    checks.that("naming: both names and the used items survive a restart",
                '"tower"' in lines and '"castle"' in lines and counts.get(BLUEPRINT, 0) >= 2,
                f"{lines} counts={counts}")


def library_lines(game):
    """The library rows, one content hash and its metadata per line."""
    return [line for text in game.command("bc snapshot") for line in text.splitlines()
            if re.match(r"^[0-9a-f]{64} ", line)]


def progress_of(game, table):
    data = architect_data(game, table)
    match = re.search(r"Progress: (\d+)", data)
    return (int(match.group(1)) if match else None), data


def timing_metrics(text):
    """The max whole-tick millisecond fields of `bc snapshot timing`."""
    out = {}
    for key in ("scan", "scan_end", "entities", "encode", "save", "publish", "idle", "total", "ticks", "scans"):
        match = re.search(rf"\b{key}=([0-9.]+)", text)
        if match:
            out[key] = float(match.group(1))
    return out


def click_widget(game, widget, target=None):
    ui = game.ui()
    bounds = ui[widget]["bounds"]
    game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
    game.wait(2)
    if target:
        bounds = ui[target]["bounds"]
        game.raw("click-at", round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2), timeout=30)
        game.wait(2)


def midscan(game, checks):
    """Input removed, table broken and a block changed while a scan runs."""
    game.new_world("midscan")
    game.bc("snapshot", "timing", "reset")
    game.bc("snapshot", "timing", "on")
    game.command("forceload add 0 0")
    game.command("forceload add 1 0")
    game.command(f"fill 0 {TOP} 0 31 {TOP + 15} 15 minecraft:stone")
    table = (0, TOP, 16)
    game.set(0, TOP - 1, 16, "minecraft:stone")
    make_architect(game, table)
    game.command(f"data merge block 0 {TOP} 16 "
                 f"{{Min:[I;0,{TOP},0],Max:[I;31,{TOP + 15},15],Valid:1b,MarkerBox:0b}}")
    game.wait(3)

    def begin():
        game.empty_hand()
        game.stand(0.5, TOP, 18.5)
        game.raw("look-at", "block", *table, "south", timeout=30)
        game.raw("interact", *table, "south", "--hold", 0.3, timeout=30)
        game.wait(4)
        game.give(BLUEPRINT)
        click_widget(game, "slot-0", "slot-300")

    def wait_progress(limit=900):
        value = None
        for _ in range(60):
            value, _ = progress_of(game, table)
            if value is not None and 0 < value < limit:
                break
            game.wait(1)
        return value

    # 1. Taking the blank input out stops the scan and consumes nothing.
    before = library_lines(game)
    begin()
    value = wait_progress()
    checks.that("midscan: the scan runs before its input is removed",
                value is not None and 0 < value < 900, value)
    click_widget(game, "slot-300", "slot-0")
    game.raw("close", timeout=30)
    game.wait(30)
    value, data = progress_of(game, table)
    slots = game.slots(table)
    counts = game.raw("inventory", timeout=30)["counts"]
    checks.that("midscan: removing the input stops the scan without an output",
                "Scanning: 0b" in data and value == 0 and slots[1] is None
                and library_lines(game) == before and counts.get(BLUEPRINT, 0) >= 1,
                f"{data} slots={slots} counts={counts}")

    # 2. Breaking the table abandons the scan. A newly placed table starts from zero, so a
    #    cell that was already scanned before the break must be read again.
    begin()
    value = wait_progress()
    game.set(*table, "minecraft:air")
    game.wait(40)
    checks.that("midscan: breaking the table writes no partial snapshot",
                value is not None and 0 < value < 900 and library_lines(game) == before, value)
    game.set(0, TOP, 0, "minecraft:oak_log")
    game.empty_hand()
    make_architect(game, table)
    game.command(f"data merge block 0 {TOP} 16 "
                 f"{{Min:[I;0,{TOP},0],Max:[I;31,{TOP + 15},15],Valid:1b,MarkerBox:0b}}")
    game.wait(3)
    game.empty_hand()
    used = scan_one(game, table, timeout=90)
    added = [line for line in library_lines(game) if line not in before]
    checks.that("midscan: the replaced table rescans cells that the old table had already read",
                used is not None and len(added) == 1
                and "minecraft:oak_log" in game.command(f"bc snapshot block {added[0][:64]} 0 0 0")[0],
                f"used={used} added={added}")

    # Clear the used output and start a third scan. BCCE reads the level cell by cell: a cell
    # already behind the cursor keeps its scanned value, while one not reached yet is read new.
    before_third = library_lines(game)
    click_widget(game, "slot-301", "slot-0")
    game.raw("close", timeout=30)
    game.wait(3)
    game.empty_hand()
    begin()
    value = wait_progress(600)
    game.set(0, TOP, 0, "minecraft:sand")
    game.set(31, TOP + 15, 15, "minecraft:glass")
    used = None
    for _ in range(90):
        game.wait(2)
        if game.slots(table)[1]:
            used = game.slots(table)[1]
            break
    added = [line for line in library_lines(game) if line not in before_third]
    checks.that("midscan: a block changed while scanning is read at its new state",
                used is not None and len(added) == 1
                and "minecraft:oak_log" in game.command(f"bc snapshot block {added[0][:64]} 0 0 0")[0]
                and "minecraft:glass" in game.command(f"bc snapshot block {added[0][:64]} 31 15 15")[0],
                f"value={value} used={used} added={added}")

    # The host once stopped the group on the first scan after a re-placed table. Repeat that
    # exact break/re-place cycle five times and report the worst callback and its phase.
    worst = 0.0
    worst_phases = {}
    for round_index, block in enumerate(("minecraft:stone", "minecraft:dirt", "minecraft:sand",
                                         "minecraft:gravel", "minecraft:glass")):
        ui = game.ui()
        if ui.get("slot-301", {}).get("stack"):
            click_widget(game, "slot-301", "slot-0")
        game.raw("close", timeout=30)
        game.wait(2)
        game.empty_hand()
        before_round = library_lines(game)
        game.set(0, TOP, 0, block)
        game.bc("snapshot", "timing", "reset")
        begin()
        value = wait_progress()
        game.set(*table, "minecraft:air")
        game.wait(10)
        game.empty_hand()
        make_architect(game, table)
        game.command(f"data merge block 0 {TOP} 16 "
                     f"{{Min:[I;0,{TOP},0],Max:[I;31,{TOP + 15},15],Valid:1b,MarkerBox:0b}}")
        game.wait(3)
        game.empty_hand()
        used = scan_one(game, table, timeout=90)
        added = [line for line in library_lines(game) if line not in before_round]
        report = game.bc("snapshot", "timing")
        metrics = timing_metrics(report)
        total = metrics.get("total", 999.0)
        if total > worst:
            worst, worst_phases = total, metrics
        checks.that(f"midscan repeat {round_index + 1}: the replaced table scans cleanly",
                    used is not None and len(added) == 1 and "total=" in report,
                    f"used={used} added={added} timing={report}")
    game.bc("snapshot", "timing", "off")
    game.say(f"midscan worst_callback max_total_ms={worst:.3f} phases={worst_phases}")
    checks.that("midscan: the worst callback stays below the host's 100 ms budget",
                worst < 100.0, worst_phases)


def resume(game, checks):
    """A scan interrupted by a new process restarts from scratch and keeps its input."""
    game.new_world("resume")
    game.command("forceload add 0 0")
    game.command("forceload add 1 0")
    game.command(f"fill 0 {TOP} 0 31 {TOP + 47} 15 minecraft:stone")
    table = (0, TOP, 16)
    game.set(0, TOP - 1, 16, "minecraft:stone")
    make_architect(game, table)
    game.command(f"data merge block 0 {TOP} 16 "
                 f"{{Min:[I;0,{TOP},0],Max:[I;31,{TOP + 47},15],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    game.stand(0.5, TOP, 18.5)
    game.raw("look-at", "block", *table, "south", timeout=30)
    game.raw("interact", *table, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    game.give(BLUEPRINT)
    click_widget(game, "slot-0", "slot-300")
    value = None
    for _ in range(60):
        value, _ = progress_of(game, table)
        if value is not None and 0 < value < 900:
            break
        game.wait(1)
    # This cell is already behind the cursor; only a scan that restarts reads its new state.
    game.set(0, TOP, 0, "minecraft:oak_log")
    name = game.worlds[-1]
    game.quit()
    game.start()
    # Stand aside: the whole box is stone here, so `open_world`'s default spawn would be inside it.
    game.raw("open", name, 0, "creative", timeout=120)
    game.hdb.loaded(300)
    game.wait(10)
    early_output = game.slots(table)[1]
    early = library_lines(game)
    _value, data = progress_of(game, table)
    checks.that("resume: the interrupted scan has no persisted partial output",
                value is not None and 0 < value < 900 and early_output is None and not early
                and "Progress: 1000" not in data,
                f"before={value} slots={game.slots(table)} library={early} data={data}")
    used = None
    for _ in range(90):
        game.wait(2)
        if game.slots(table)[1]:
            used = game.slots(table)[1]
            break
    lines = library_lines(game)
    checks.that("resume: the input survives and the fresh scan reads the changed cell",
                used is not None and len(lines) == 1
                and "minecraft:oak_log" in game.command(f"bc snapshot block {lines[0][:64]} 0 0 0")[0],
                f"used={used} lines={lines}")


def scroll(game, checks):
    """The library list scrolls: the same screen row selects a later entry after the wheel."""
    game.new_world("scroll")
    game.command("forceload add 0 0")
    game.set(0, TOP - 1, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 0))
    game.command(f"data merge block 0 {TOP} 0 "
                 f"{{Min:[I;0,{TOP},-1],Max:[I;0,{TOP},-1],Valid:1b,MarkerBox:0b}}")
    for block in ("minecraft:stone", "minecraft:dirt", "minecraft:oak_log", "minecraft:sand",
                  "minecraft:gravel", "minecraft:glass", "minecraft:cobblestone"):
        game.empty_hand()
        game.set(0, TOP, -1, block)
        used = scan_one(game, (0, TOP, 0))
        if used is None:
            raise SystemExit(f"scroll: could not scan {block}")
        click_widget(game, "slot-301", "slot-0")
        game.raw("close", timeout=30)
        game.wait(3)
    lines = library_lines(game)
    checks.that("scroll: seven distinct snapshots fill more than one library page", len(lines) >= 7, len(lines))

    game.set(3, TOP, 0, LIBRARY)
    game.stand(3.5, TOP, 2.5)
    game.raw("look-at", "block", 3, TOP, 0, "south", timeout=30)
    game.raw("interact", 3, TOP, 0, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    ui = game.ui()
    origin = (ui["slot-300"]["bounds"][0] - 175, ui["slot-300"]["bounds"][1] - 67)
    list_x, list_y = origin[0] + 8, origin[1] + 32
    row_x, row_y = round(list_x + 70), round(list_y + 10)

    def selected():
        text = " ".join(game.command(f"data get block 3 {TOP} 0 Selected"))
        match = re.search(r"[0-9a-f]{64}", text)
        return match.group(0) if match else ""

    game.raw("click-at", row_x, row_y, timeout=30)
    game.wait(3)
    first = selected()
    game.raw("scroll-at", round(list_x + 70), round(list_y + 50), -4, timeout=30)
    game.wait(4)
    game.raw("click-at", row_x, row_y, timeout=30)
    game.wait(3)
    later = selected()
    listed = {line[:64] for line in lines}
    checks.that("scroll: the wheel moves the list and the same row selects a later entry",
                first == lines[0][:64] and later in listed and later != first,
                f"first={first} later={later} rows={len(lines)}")
    game.raw("close", timeout=30)


def shift(game, checks):
    """Shift clicks move real snapshots into the slots that accept them."""
    game.new_world("shift")
    game.command("forceload add 0 0")
    game.command(f"fill 0 {TOP} 0 15 {TOP + 15} 15 minecraft:stone")
    table = (0, TOP, 16)
    make_architect(game, table)
    game.command(f"data merge block 0 {TOP} 16 "
                 f"{{Min:[I;0,{TOP},0],Max:[I;15,{TOP + 15},15],Valid:1b,MarkerBox:0b}}")
    game.empty_hand()
    game.stand(0.5, TOP, 18.5)
    game.raw("look-at", "block", *table, "south", timeout=30)
    game.raw("interact", *table, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    game.give(BLUEPRINT)
    ui = game.ui()
    game.raw("key", "shift", "down", timeout=30)
    game.wait(2)
    click_widget(game, "slot-0")
    game.raw("key", "shift", "up", timeout=30)
    game.wait(3)
    ui = game.ui()
    checks.that("shift: a blank blueprint shift-clicks into the architect input",
                (ui.get("slot-300", {}).get("stack") or {}).get("item") == BLUEPRINT,
                ui.get("slot-300"))
    used = None
    for _ in range(60):
        game.wait(2)
        ui = game.ui()
        if ui.get("slot-301", {}).get("stack"):
            used = ui["slot-301"]["stack"]
            break
    checks.that("shift: the shift-clicked input scans into a used blueprint",
                used is not None and "header" in str(used.get("components", "")), used)
    click_widget(game, "slot-301", "slot-0")
    game.raw("close", timeout=30)
    game.wait(3)

    game.set(3, TOP, 16, LIBRARY)
    game.stand(3.5, TOP, 18.5)
    game.raw("look-at", "block", 3, TOP, 16, "south", timeout=30)
    game.raw("interact", 3, TOP, 16, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    game.raw("key", "shift", "down", timeout=30)
    game.wait(2)
    click_widget(game, "slot-0")
    game.raw("key", "shift", "up", timeout=30)
    game.wait(3)
    ui = game.ui()
    checks.that("shift: a used blueprint shift-clicks into the library download input",
                "header" in str((ui.get("slot-301", {}).get("stack") or {}).get("components", "")),
                ui.get("slot-301"))
    click_widget(game, "slot-301", "slot-0")
    game.empty_hand()
    game.give(BLUEPRINT)
    selected = game.raw("select", BLUEPRINT, timeout=30).get("selected") - 1
    game.raw("key", "shift", "down", timeout=30)
    game.wait(2)
    click_widget(game, f"slot-{selected}")
    game.raw("key", "shift", "up", timeout=30)
    game.wait(3)
    ui = game.ui()
    checks.that("shift: a blank blueprint shift-clicks into the library upload input",
                (ui.get("slot-302", {}).get("stack") or {}).get("item") == BLUEPRINT,
                ui.get("slot-302"))
    click_widget(game, "slot-302", "slot-0")
    game.raw("close", timeout=30)



def copy(game, checks):
    game.new_world("copy")
    # A tiny 1x1x1 blueprint to move through the library.
    marks = [(0, TOP, 1)]
    connect_volume(game, marks, [(0.5, TOP, 3.5)])
    game.set(0, TOP, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 2))
    game.empty_hand()
    used = scan_one(game, (0, TOP, 2))
    checks.that("copy: the small blueprint is scanned", used is not None, used)
    hsh = snapshot_hash(game)
    # Take the used blueprint out of the table (its screen is still open from the scan).
    ui = game.ui()
    game.raw("click-at", round(ui["slot-301"]["bounds"][0] + 8), round(ui["slot-301"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    game.raw("click-at", round(ui["slot-0"]["bounds"][0] + 8), round(ui["slot-0"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    game.raw("close", timeout=30)
    game.wait(3)
    # A library next to the table.
    game.set(3, TOP, 2, LIBRARY)
    game.stand(3.5, TOP, 4.5)
    game.raw("look-at", "block", 3, TOP, 2, "south", timeout=30)
    game.raw("interact", 3, TOP, 2, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    ui = game.ui()
    # Select the first row (the list is one entry), then download into slot 1.
    origin = (ui["slot-300"]["bounds"][0] - 175, ui["slot-300"]["bounds"][1] - 67)
    game.raw("click-at", round(origin[0] + 80), round(origin[1] + 42), timeout=30)
    game.wait(3)
    # Move the used blueprint into slot 1 (download input).
    game.raw("click-at", round(ui["slot-0"]["bounds"][0] + 8), round(ui["slot-0"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    game.raw("click-at", round(ui["slot-301"]["bounds"][0] + 8), round(ui["slot-301"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    for _ in range(40):
        game.wait(3)
        if game.slots((3, TOP, 2))[0]:
            break
    slots = game.slots((3, TOP, 2))
    checks.that("copy: the download arrow makes a used blueprint in slot 0 after 50 ticks", slots[0] is not None, slots)
    game.raw("click-at", round(ui["slot-300"]["bounds"][0] + 8), round(ui["slot-300"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    # Upload: a blank blueprint into slot 2, selected entry, used in slot 3.
    game.give(BLUEPRINT)
    game.raw("click-at", round(ui["slot-0"]["bounds"][0] + 8), round(ui["slot-0"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    game.raw("click-at", round(ui["slot-302"]["bounds"][0] + 8), round(ui["slot-302"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    for _ in range(40):
        game.wait(3)
        if game.slots((3, TOP, 2))[3]:
            break
    slots = game.slots((3, TOP, 2))
    checks.that("copy: the upload arrow makes a used blueprint in slot 3 after 50 ticks", slots[3] is not None, slots)
    checks.that("copy: the library still holds exactly the same key", game.bc("snapshot").startswith(hsh), game.bc("snapshot"))


def single(game, checks):
    game.new_world("single")
    game.command("gamemode survival")
    game.empty_hand()

    def inventory():
        return dict(game.raw("inventory", timeout=30)["counts"])

    def move(x, y, z):
        for _ in range(6):
            game.raw("tp", x, y, z, timeout=30)
            game.wait(10)
            position = game.player()["position"]
            if all(abs(position[axis] - value) < 0.6 for axis, value in enumerate((x, y, z))):
                return
        # A survival player's movement is server-checked; travel as creative, then test again.
        game.command("gamemode creative")
        game.wait(4)
        game.raw("tp", x, y, z, timeout=30)
        game.wait(10)
        game.command("gamemode survival")
        game.wait(4)
        position = game.player()["position"]
        if not all(abs(position[axis] - value) < 0.6 for axis, value in enumerate((x, y, z))):
            raise SystemExit(f"could not move the player to {x} {y} {z}: {position}")

    def clear_schematic():
        game.empty_hand()
        game.give(SCHEMATIC)

    def record(pos, stand_to, face="south"):
        move(*stand_to)
        game.aim(pos, face)
        game.click()
        game.wait(6)

    def place(target, stand_to):
        move(*stand_to)
        game.aim((target[0], target[1] - 1, target[2]), "up")
        before = inventory()
        game.click()
        game.wait(8)
        return before, inventory()

    # A one-block hole in the stone floor keeps each source from flowing away before it is
    # recorded, and its top face is visible from above.
    for x, fluid in ((0, "minecraft:water[level=0]"), (4, "buildcraftenergy:oil"), (8, "minecraft:lava[level=0]")):
        game.set(x, TOP - 1, 0, fluid)
        assert fluid.split("[")[0] in game.block(x, TOP - 1, 0), (fluid, game.block(x, TOP - 1, 0))

    for x, name in ((0, "water"), (4, "oil"), (8, "lava")):
        # A click passes through a fluid, so the command records it.
        game.empty_hand()
        game.bc("snapshot", "record", x, TOP - 1, 0)
        game.wait(2)
        game.give("minecraft:stone", 1)
        game.raw("select", SCHEMATIC, timeout=30)
        game.wait(2)
        before, after = place((14, TOP, 0), (14.5, TOP, 2.5))
        checks.that(f"single: a {name} source is refused without a fluid and costs nothing",
                    game.block(14, TOP, 0) == "minecraft:air" and before == after
                    and after.get(SCHEMATIC) == 1 and after.get("minecraft:stone") == 1,
                    f"block={game.block(14, TOP, 0)} before={before} after={after}")
        game.sneak_click()
        game.wait(4)
        game.empty_hand()

    # A chest's own item is paid and its scanned contents are restored afterwards.
    game.set(2, TOP, 6, "minecraft:chest[facing=north,type=single,waterlogged=false]")
    game.command('data merge block 2 %d 6 {Items:[{Slot:0b,id:"minecraft:stone",count:5},{Slot:1b,id:"minecraft:diamond",count:2}]}' % TOP)
    clear_schematic()
    record((2, TOP, 6), (2.5, TOP, 8.5))
    game.give("minecraft:chest", 1)
    game.give("minecraft:stone", 5)
    game.give("minecraft:diamond", 2)
    game.raw("select", SCHEMATIC, timeout=30)
    game.wait(2)
    before, after = place((14, TOP, 6), (14.5, TOP, 8.5))
    slots = game.slots((14, TOP, 6))
    checks.that("single: placing a chest pays one chest and restores 5 stone and 2 diamonds in their slots",
                game.block(14, TOP, 6).startswith("minecraft:chest")
                and slots[0] == {"count": 5, "item": "minecraft:stone"}
                and slots[1] == {"count": 2, "item": "minecraft:diamond"}
                and after.get("minecraft:chest", 0) == 0 and after.get("minecraft:stone", 0) == 0
                and after.get("minecraft:diamond", 0) == 0 and after.get(SCHEMATIC) == 1,
                f"slots={slots} before={before} after={after}")
    game.sneak_click()
    game.wait(4)
    game.empty_hand()

    game.set(2, TOP, 10, "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]")
    clear_schematic()
    record((2, TOP, 10), (2.5, TOP, 12.5))
    game.give("minecraft:oak_stairs", 2)
    game.raw("select", SCHEMATIC, timeout=30)
    game.wait(2)
    before, after = place((14, TOP, 10), (14.5, TOP, 12.5))
    checks.that("single: a stair costs one stair and keeps its whole state",
                "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]" == game.block(14, TOP, 10)
                and after.get("minecraft:oak_stairs", 0) == 1,
                f"block={game.block(14, TOP, 10)} before={before} after={after}")
    move(14.5, TOP, 12.5)
    game.aim((14, TOP, 10))
    game.click()
    game.wait(6)
    checks.that("single: clicking the same stair again neither places nor charges",
                after.get("minecraft:oak_stairs", 0) == 1
                and game.block(14, TOP, 10) == "minecraft:oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]",
                inventory())
    game.sneak_click()
    game.wait(4)
    game.empty_hand()

    game.set(2, TOP, 14, "minecraft:cobblestone")
    clear_schematic()
    record((2, TOP, 14), (2.5, TOP, 16.5))
    before, after = place((14, TOP, 14), (14.5, TOP, 16.5))
    checks.that("single: missing materials are refused without touching the world or the backpack",
                game.block(14, TOP, 14) == "minecraft:air" and before == after and after.get(SCHEMATIC) == 1,
                f"block={game.block(14, TOP, 14)} before={before} after={after}")
    game.sneak_click()
    game.wait(4)
    move(14.5, TOP, 18.5)
    game.aim((14, TOP - 1, 18), "up")
    game.click()
    game.wait(6)
    checks.that("single: a sneak click clears the recording (the next click records instead of placing)",
                game.block(14, TOP, 18) == "minecraft:air", game.block(14, TOP, 18))

    for item, first, second, offset, row in (
        ("minecraft:red_bed", "[facing=east,part=foot,occupied=false]",
         "[facing=east,part=head,occupied=false]", (1, 0, 0), 3),
        ("minecraft:oak_door", "[facing=north,half=lower,hinge=left,open=false,powered=false]",
         "[facing=north,half=upper,hinge=left,open=false,powered=false]", (0, 1, 0), 8),
        ("minecraft:sunflower", "[half=lower]", "[half=upper]", (0, 1, 0), 12),
    ):
        origin = (5, TOP, row)
        target = (18, TOP, row)
        partner = tuple(value + step for value, step in zip(target, offset))
        other = tuple(value + step for value, step in zip(origin, offset))
        if item == "minecraft:sunflower":
            for column in (5, 18):
                game.set(column, TOP - 1, row, "minecraft:dirt")
        game.set(*origin, item + first)
        game.set(*other, item + second)
        expected = [game.block(*origin), game.block(*other)]
        clear_schematic()
        record(origin, (5.5, TOP, row + 2.5))
        game.give(item, 1)
        game.raw("select", SCHEMATIC, timeout=30)
        game.wait(2)
        if item == "minecraft:red_bed":
            game.set(19, TOP - 1, row, "minecraft:air")
            move(18.5, TOP, row + 2.5)
            hit = game.aim((18, TOP - 1, row), "up")
            before = inventory()
            game.click()
            game.wait(6)
            checks.that("single: 床头缺支撑时保留物品且两格都为空",
                        hit.get("pos") == [18, TOP - 1, row] and before == inventory()
                        and before.get(item) == 1 and game.block(*target) == game.block(*partner) == "minecraft:air",
                        (hit, before, inventory(), game.block(*target), game.block(*partner)))
            game.set(19, TOP - 1, row, "minecraft:stone")
        before, after = place(target, (18.5, TOP, row + 2.5))
        actual = [game.block(*target), game.block(*partner)]
        checks.that(f"single: {item} 两半均与来源一致且只扣一件",
                    all(state.startswith(item + "[") for state in expected) and actual == expected
                    and before.get(item) == 1 and after.get(item, 0) == 0 and after.get(SCHEMATIC) == 1,
                    (actual, expected, before, after))


def save(game, checks, reenter):
    if reenter:
        return
    game.new_world("save")
    marks = [(0, TOP, 1), (2, TOP, 1), (2, TOP + 2, 1), (2, TOP + 2, 0)]
    for pos in ((2, TOP + 1, 1), (2, TOP + 1, 0)):
        game.set(*pos, "minecraft:stone")
    connect_volume(game, marks, [(0.5, TOP, 3.5), (2.5, TOP, 3.5), (2.5, TOP, 3.5), (2.5, TOP, -1.5)],
                   ["south", "south", "south", "north"])
    game.set(1, TOP, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 2))
    game.empty_hand()
    used = scan_one(game, (0, TOP, 2))
    checks.that("save: before the quit the library holds one snapshot", used is not None and snapshot_hash(game) is not None, game.bc("snapshot"))
    name = game.worlds[-1]
    game.quit()
    game.start()
    game.open_world(name)
    line = game.bc("snapshot")
    checks.that("save: after a new process the library still holds the snapshot",
                " blueprint " in line and snapshot_hash(game) is not None, line)
    data = architect_data(game, (0, TOP, 2))
    checks.that("save: the table keeps its configured box after the restart",
                f"Min: [I; 0, {TOP}, 0]" in data and f"Max: [I; 2, {TOP + 2}, 1]" in data, data)


def perf(game, checks):
    game.new_world("perf")
    # 16 x 16 x 64 = 16,384 cells; two corners and two more on the other axes.
    # The volume box's own resize ray only reaches a few blocks, far short of a 64-high box: the
    # marker path that acquires a box is asserted in `scan`; here the table's saved bounds are
    # written directly so the measured path is the 16,384 cell scan itself.
    game.command(f"fill 0 {TOP} 0 15 {TOP + 63} 15 minecraft:stone")
    game.command(f"fill 1 {TOP + 1} 1 14 {TOP + 62} 14 minecraft:air")
    make_architect(game, (0, TOP, 16))
    game.command(f"data merge block 0 {TOP} 16 {{Min:[I;0,{TOP},0],Max:[I;15,{TOP + 63},15],Valid:1b,MarkerBox:0b}}")
    game.wait(4)
    data = architect_data(game, (0, TOP, 16))
    checks.that("perf: the table's box is 16x64x16",
                f"Min: [I; 0, {TOP}, 0]" in data and f"Max: [I; 15, {TOP + 63}, 15]" in data, data)
    game.empty_hand()
    before = game.bc("stats")
    started = time.monotonic()
    used = scan_one(game, (0, TOP, 16), timeout=120)
    elapsed = time.monotonic() - started
    after = game.bc("stats")
    checks.that("perf: the 16,384 cell blueprint is scanned", used is not None, used)
    line = game.bc("snapshot")
    checks.that("perf: the library holds a 16x64x16 blueprint", " 16x64x16 " in line, line)
    hsh = snapshot_hash(game)
    # Hand the used blueprint to the player: the client asks for its snapshot on demand.
    ui = game.ui()
    game.raw("click-at", *[round(ui["slot-301"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(3)
    game.raw("click-at", *[round(ui["slot-0"]["bounds"][i] + 8) for i in (0, 1)], timeout=30)
    game.wait(3)
    game.raw("close", timeout=30)
    game.wait(2)
    game.raw("select", BLUEPRINT, timeout=30)
    ack = ""
    for _ in range(80):
        game.wait(2)
        ack = game.bc("snapshot", "client")
        if hsh in ack:
            break
    checks.that("perf: the client fetched and decoded the 16,384-cell snapshot on demand",
                hsh is not None and hsh in ack and "cells=16384" in ack and "ok=1" in ack, ack)
    access = game.bc("snapshot", "access", hsh)
    checks.that("perf: snapshot access is granted to its holder but not to an unrelated player",
                "real=true" in access and "fake=false" in access, access)
    # A second scan, profiled from just before the input lands, for the per-tick cost of the two
    # hooks the scan runs under. 16,384 cells at 300 a tick is 55 ticks, so 60 covers the scan.
    game.empty_hand()
    game.stand(0.5, TOP, 18.5)
    game.raw("look-at", "block", 0, TOP, 16, "south", timeout=30)
    game.raw("interact", 0, TOP, 16, "south", "--hold", 0.3, timeout=30)
    game.wait(4)
    game.give(BLUEPRINT)
    click_widget(game, "slot-0")
    game.bc("perf", 60)
    click_widget(game, "slot-300")
    used = None
    for _ in range(120):
        game.wait(2)
        if game.slots((0, TOP, 16))[1]:
            used = game.slots((0, TOP, 16))[1]
            break
    report = ""
    for _ in range(20):
        report = game.bc("perf")
        if "running=false" in report:
            break
        game.wait(20)
    hooks = {}
    for line in report.split("; "):
        for name in ("level_tick_post", "block_entity_tick"):
            if name in line:
                calls = re.search(r"calls=(\d+)", line)
                total = re.search(r"total_ms=([0-9.]+)", line)
                if calls and total:
                    hooks[name] = (int(calls.group(1)), float(total.group(1)))
    ticks = re.search(r"ticks=(\d+)", report)
    checks.that("perf: the profiled scan reports both hook totals",
                used is not None and "running=false" in report
                and hooks.get("level_tick_post", (0,))[0] > 0 and hooks.get("block_entity_tick", (0,))[0] > 0,
                report)
    if ticks:
        per_tick = {name: round(total / max(1, int(ticks.group(1))), 4) for name, (_, total) in hooks.items()}
        game.say(f"perf hook totals={hooks} ticks={ticks.group(1)} ms_per_tick={per_tick}")
    game.say(f"perf after={after}")
    mspt = re.search(r"mspt=([0-9.]+)", after)
    p95 = re.search(r"tick_p95_ms=([0-9.]+)", after)
    checks.that("perf: the post-scan stats report mspt, p95 and max",
                mspt is not None and p95 is not None, after)
    match = re.search(r"tick_max_ms=([0-9.]+)", after)
    worst = float(match.group(1)) if match else 999.0
    checks.that("perf: the server's worst tick during the scan stays under 100 ms", worst < 100.0, after)
    checks.that("perf: the scan finished in a bounded time", elapsed < 30.0, f"{elapsed:.2f}s before={before} after={after}")


def large(game, checks):
    """The largest box land marks can claim (64 blocks a side) of real ground, four times over, and
    a world load that lists them: no callback may come near the host's 100 ms budget."""
    game.new_world("large")
    side, table = 64, (0, TOP, 2)
    game.command(f"forceload add 0 0 {side - 1} {side - 1}")
    game.wait(100)
    make_architect(game, table)
    game.command(f"data merge block {table[0]} {table[1]} {table[2]} "
                 f"{{Min:[I;0,0,0],Max:[I;{side - 1},{side - 1},{side - 1}],Valid:1b,MarkerBox:0b}}")
    game.bc("snapshot", "timing", "reset")
    game.bc("snapshot", "timing", "on")
    for index, block in enumerate(("stone", "dirt", "sand", "gravel")):
        game.set(0, 0, 0, f"minecraft:{block}")
        game.empty_hand()
        used = scan_one(game, table, timeout=240)
        game.raw("close", timeout=30)
        game.wait(3)
        game.empty_hand()
        game.command(f"item replace block {table[0]} {table[1]} {table[2]} container.1 with minecraft:air")
        game.wait(4)
        checks.that(f"large: scan {index + 1} of {side}x{side}x{side} real ground finishes", used is not None, used)
    metrics = timing_metrics(game.bc("snapshot", "timing"))
    game.bc("snapshot", "timing", "off")
    game.say(f"large phases={metrics}")
    checks.that("large: every tick of the scans stays below 50 ms", 0 < metrics.get("total", 999) < 50, metrics)
    lines = library_lines(game)
    checks.that("large: the library lists four snapshots", len(lines) == 4, lines)
    name = game.worlds[-1]
    game.quit()
    game.start()
    game.open_world(name)
    checks.that("large: after a new process the library lists the same four", library_lines(game) == lines, library_lines(game))
    cell = game.command(f"bc snapshot block {lines[0][:64]} 0 0 0")[0]
    checks.that("large: a stored snapshot decodes", "state=minecraft:" in cell, cell)
    # Items whose snapshots the library no longer has: the client asks, is refused, and must still
    # ask for the one it can have. Their hashes sort first, so they are asked first.
    game.empty_hand()
    for digits in ("00" * 32, "01" * 32, "02" * 32, lines[0][:64]):
        octets = ",".join(f"{value - 256 if value > 127 else value}b" for value in bytes.fromhex(digits))
        game.command(f"give @s {BLUEPRINT}[custom_data={{header:{{key:{{hash:[B;{octets}]}}}}}}]")
    ack = ""
    for _ in range(80):
        game.wait(3)
        ack = game.bc("snapshot", "client")
        if lines[0][:64] in ack:
            break
    checks.that("large: three refused snapshots do not keep the fourth from the client",
                lines[0][:64] in ack and f"cells={side ** 3}" in ack and "ok=1" in ack and "grants=1" in ack, ack)
    stats = game.bc("stats")
    game.say(f"large after load {stats}")


def ui_compare(tag, screen, baseline, horizon, body, mask, rects, extents=None):
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
               str(EVIDENCE / f"{tag}-compare.png"), "--baseline-screen", str(BASELINE / screen),
               "--current-body", *(str(value) for value in body),
               "--metrics", str(metrics), "--diff", str(EVIDENCE / f"{tag}-diff.png"),
               "--mask", str(mask)]
    if extents is not None:
        command += ["--extents", *(str(value) for value in extents)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


def gui(game, checks):
    game.new_world("gui")
    # Architect: empty panel, then one with a scanned blueprint.
    game.set(0, TOP, 0, "minecraft:stone")
    make_architect(game, (0, TOP, 2))
    game.empty_hand()
    game.stand(0.5, TOP, 4.5)
    game.raw("look-at", "block", 0, TOP, 2, "south", timeout=30)
    game.raw("interact", 0, TOP, 2, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    game.raw("scroll-at", 620, 200, 0, timeout=30)
    game.wait(3)
    empty = game.shot("wp20-gui-architect-empty.png")
    rects = ui_compare("architect", "architect", BASELINE / "architect" / "empty-window.png", empty,
                       (192, 97, 256, 166), ROOT / "assets" / "buildcraftbuilders" / "textures" / "gui" / "architect.png",
                       [(0, 0, 256, 166)])
    checks.that("gui: the architect panel matches the baseline's opaque texels (97%)",
                rects[0]["pixel_match"] >= 0.97, rects[0])
    # A blank blueprint in the input slot, as the baseline's active window shows (its box is
    # invalid, so nothing is scanned and the item stays).
    game.give(BLUEPRINT)
    ui = game.ui()
    game.raw("click-at", round(ui["slot-0"]["bounds"][0] + 8), round(ui["slot-0"]["bounds"][1] + 8), timeout=30)
    game.wait(3)
    game.raw("click-at", round(ui["slot-300"]["bounds"][0] + 8), round(ui["slot-300"]["bounds"][1] + 8), timeout=30)
    game.wait(8)
    game.raw("scroll-at", 620, 200, 0, timeout=30)
    game.wait(3)
    active = game.shot("wp20-gui-architect-active.png")
    if (BASELINE / "architect" / "active-window.png").is_file():
        rects = ui_compare("architect-active", "architect", BASELINE / "architect" / "active-window.png", active,
                           (192, 97, 256, 166), ROOT / "assets" / "buildcraftbuilders" / "textures" / "gui" / "architect.png",
                           [(0, 0, 256, 166)])
        checks.that("gui: the architect panel with a blueprint also matches (97%)",
                    rects[0]["pixel_match"] >= 0.97, rects[0])
    game.raw("close", timeout=30)
    game.wait(3)
    # Library, modern and legacy, empty: a fresh world so the library has no entry.
    game.new_world("gui2")
    game.set(4, TOP, 2, LIBRARY)
    game.stand(4.5, TOP, 4.5)
    game.raw("look-at", "block", 4, TOP, 2, "south", timeout=30)
    game.raw("interact", 4, TOP, 2, "south", "--hold", 0.3, timeout=30)
    game.wait(5)
    game.raw("scroll-at", 620, 200, 0, timeout=30)
    game.wait(3)
    modern = game.shot("wp20-gui-library-empty.png")
    rects = ui_compare("electronic_library", "electronic_library", BASELINE / "electronic_library" / "empty-window.png", modern,
                       (198, 65, 244, 230), ROOT / "assets" / "buildcraftbuilders" / "textures" / "gui" / "electronic_library.png",
                       [(0, 0, 244, 230)])
    checks.that("gui: the modern library matches the baseline's opaque texels (97%)",
                rects[0]["pixel_match"] >= 0.97, rects[0])
    # Switch to legacy with the L button.
    button = next((widget for widget in game.ui().values() if widget.get("label") == "L"), None)
    if button:
        game.raw("click-at", round(button["bounds"][0] + 8), round(button["bounds"][1] + 8), timeout=30)
        game.wait(5)
        game.raw("scroll-at", 620, 200, 0, timeout=30)
        game.wait(3)
        legacy = game.shot("wp20-gui-library-legacy.png")
        rects = ui_compare("electronic_library_legacy", "electronic_library_legacy", BASELINE / "electronic_library_legacy" / "empty-window.png", legacy,
                           (198, 70, 244, 220), ROOT / "assets" / "buildcraftbuilders" / "textures" / "gui" / "electronic_library_legacy.png",
                           [(0, 0, 244, 220)], extents=(0, 0, 0, 0))
        checks.that("gui: the legacy library matches the baseline's opaque texels (97%)",
                    rects[0]["pixel_match"] >= 0.97, rects[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp20")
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
            if name == "save":
                save(game, checks, args.skip_reenter)
            else:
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
