#!/usr/bin/env python3
"""Work package 24 (lasers and assembly table) in a real client, driven over the control socket.

  basic   one charged laser finds one assembly table, feeds it and a recipe completes into a chest

  ../bc103/bc103 run -- python3 -B tests/wp24.py --task wp24 --only basic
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
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp24"
BASELINE = ROOT.parent / "ui-baseline" / "bcce" / "assembly_table"
ASSEMBLY_PANEL = ROOT / "assets/buildcraftsilicon/textures/gui/assembly_table.png"
TOP = 200
PARTS = ("basic", "laser", "gui", "render")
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

    def stand(self, x, y, z):
        self.raw("tp", x + 0.5, y, z + 0.5, timeout=30)
        self.wait(2)

    def open_menu(self, pos):
        self.stand(pos[0], pos[1], pos[2] + 1)
        self.raw("look", 180, 20, timeout=30)
        for _ in range(4):
            self.raw("interact", *pos, "up", "--hold", 0.3, timeout=30)
            self.wait(3)
            if self.screen() not in (None, "none", "playing"):
                self.wait(3)
                return True
        return False

    def screen(self):
        return self.status()["screen"]

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def ui(self):
        return {widget["id"]: widget for widget in self.raw("ui", timeout=30)["widgets"]}

    def origin(self, first_slot):
        bounds = self.ui()["slot-300"]["bounds"]
        return [bounds[0] - first_slot[0], bounds[1] - first_slot[1]]

    def at(self, offset, dx=0.5, dy=0.5):
        x, y, w, h = offset if len(offset) == 4 else (offset[0], offset[1], 0, 0)
        return [round(self._origin[0] + x + w * dx), round(self._origin[1] + y + h * dy)]

    def click(self, offset, right=False, shift=False, dx=0.5, dy=0.5):
        at = self.at(offset, dx, dy)
        if shift:
            self.raw("key", "shift", "down", timeout=20)
        self.raw("click-at", *at, *(["right"] if right else []), timeout=30)
        if shift:
            self.raw("key", "shift", "up", timeout=20)
        self.wait(2)
        return at

    def point(self, x, y):
        self.raw("scroll-at", x, y, 0, timeout=20)

    def away(self):
        self.point(*self.at((3, 3)))
        self.wait(2)

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 15
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.3)
        return path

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


def mj_number(text):
    return int(text)


def parse_laser(game, pos):
    line = game.command(f"bc silicon laser {pos[0]} {pos[1]} {pos[2]}")[0]
    battery = int(re.search(r"battery=(-?\d+)", line).group(1))
    target = None
    found = re.search(r"target=Some\(\[(-?\d+), (-?\d+), (-?\d+)\]\)", line)
    if found:
        target = tuple(int(value) for value in found.groups())
    average = int(re.search(r"average=(-?\d+)", line).group(1))
    render = int(re.search(r"render=(-?\d+)", line).group(1))
    return {"battery": battery, "target": target, "average": average, "render": render, "line": line}


def ui_compare(tag, baseline, horizon, extents=(0, 0, 0, 0), rects=(), mask=False):
    metrics = EVIDENCE / f"{tag}.json"
    command = [
        sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
        str(EVIDENCE / f"{tag}-compare.png"),
        "--baseline-screen", str(BASELINE),
        "--current-body", "232", "70", "176", "220",
        "--extents", *(str(value) for value in extents),
        "--metrics", str(metrics),
        "--diff", str(EVIDENCE / f"{tag}-diff.png"),
    ]
    if mask:
        command += ["--mask", str(ASSEMBLY_PANEL)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


def changed(first, second, box=(0, 0, 176, 220)):
    images = [Image.open(path).convert("RGB") for path in (first, second)]
    at = tuple(
        int(value * 2)
        for value in (232 + box[0], 70 + box[1], 232 + box[0] + box[2], 70 + box[1] + box[3])
    )
    crops = [image.crop(at) for image in images]
    histogram = ImageChops.difference(*crops).convert("L").histogram()
    return 1 - (histogram[0] + histogram[1]) / (crops[0].width * crops[0].height)


def gui(game, checks):
    world = game.new_world("gui")
    table = (0, TOP, 0)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.wait(3)
    filled = game.command("bc inv fill 0 200 0 center minecraft:redstone 8")[0]
    checks.that("gui: the table takes eight redstone into its inputs", "went=8" in filled, filled)
    game.wait(10)
    opened = game.open_menu(table)
    checks.that("gui: a right click opens the assembly table menu", opened, game.screen())
    if not opened:
        return world
    game._origin = game.origin((8, 36))
    widgets = game.ui()
    host_slots = [widgets.get(f"slot-{300 + index}") for index in range(12)]
    checks.that("gui: the menu has twelve host-drawn input slots and no more",
                all(host_slots) and widgets.get("slot-312") is None,
                sorted(key for key in widgets if key.startswith("slot-")))
    empty = game.shot("assembly-empty.png")
    before = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: the red stone chipset recipe is discovered but not saved",
                "buildcraftsilicon:assembly/redstone_chipset:0" in before, before)

    game.click((116, 36, 16, 16))
    game.wait(6)
    saved = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: clicking a display slot saves and activates its recipe",
                "buildcraftsilicon:assembly/redstone_chipset:3" in saved
                and "target=10000000000" in saved, saved)
    game.away()
    after_click = game.shot("assembly-saved.png")
    checks.that("gui: the saved recipe icon and target change the panel",
                changed(empty, after_click, (116, 36, 54, 72)) > 0.005,
                changed(empty, after_click, (116, 36, 54, 72)))

    push(game, table, "up", 2_000_000_000)
    push(game, table, "up", 2_000_000_000)
    game.wait(10)
    live = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: the open menu receives the table's power", "power=4000000000" in live, live)
    game.away()
    active = game.shot("assembly-active.png")
    rect = ui_compare("assembly-active", BASELINE / "active-window.png", active,
                      rects=[(0, 0, 176, 220)], mask=True)[0]
    checks.that(f"gui: the active panel matches the baseline (within_8 {rect['within_8']:.4f})",
                rect["within_8"] >= 0.97, rect)

    game.click((116, 36, 16, 16))
    game.wait(6)
    off = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: clicking the active recipe again unsaves it and clears the target",
                "buildcraftsilicon:assembly/redstone_chipset:0" in off
                and "target=0" in off and "power=0" in off, off)
    return world


def prepare_table(game, pos, chest=None):
    game.set(pos, "buildcraftsilicon:assembly_table")
    game.wait(3)
    if chest is not None:
        game.set(chest, "minecraft:chest")
    filled = game.command(f"bc inv fill {pos[0]} {pos[1]} {pos[2]} center minecraft:white_stained_glass 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not put the lens input in {pos}: {filled}")
    game.wait(8)
    saved = game.command(
        f"bc silicon save {pos[0]} {pos[1]} {pos[2]} buildcraftsilicon:assembly/lens/regular/white")[0]
    if "saved" not in saved:
        raise SystemExit(f"could not save the lens recipe at {pos}: {saved}")
    game.wait(5)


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


def laser(game, checks):
    world = game.new_world("laser")
    recipe_energy = 500_000_000
    directions = [
        ("down", (0, 202, 0), (0, 200, 0)),
        ("up", (0, 200, 0), (0, 202, 0)),
        ("north", (0, 200, 0), (0, 200, -2)),
        ("south", (0, 200, 0), (0, 200, 2)),
        ("west", (0, 200, 0), (-2, 200, 0)),
        ("east", (0, 200, 0), (2, 200, 0)),
    ]
    for facing, laser_pos, table_pos in directions:
        game.set(laser_pos, "minecraft:air")
        game.set(table_pos, "minecraft:air")
        prepare_table(game, table_pos)
        game.set(laser_pos, f"buildcraftsilicon:laser[facing={facing}]")
        game.wait(4)
        target = parse_laser(game, laser_pos)
        checks.that(f"laser: facing {facing} finds the table",
                    target["target"] == table_pos, target["line"])
        push(game, laser_pos, "up", 1_024_000_000)
        game.wait(100)
        after = parse_laser(game, laser_pos)
        table_mj = mj_line(game, table_pos)
        slots = game.raw("container", *table_pos, timeout=30)["slots"]
        checks.that(f"laser: facing {facing} transfers exactly 500 MJ and consumes the input",
                    after["battery"] == 1_024_000_000 - recipe_energy
                    and table_mj == (0, 0) and not stack_ids(slots),
                    (after["line"], table_mj, stack_ids(slots)))
        game.set(laser_pos, "minecraft:air")
        game.set(table_pos, "minecraft:air")
        game.wait(2)

    # Occlusion: a stone in the path stops the beam at once; removing it recovers.
    table_pos = (2, TOP, 0)
    laser_pos = (-2, TOP, 0)
    blocker = (-1, TOP, 0)
    prepare_table(game, table_pos)
    game.set(laser_pos, "buildcraftsilicon:laser[facing=east]")
    game.wait(4)
    checks.that("laser: the open path finds the table", parse_laser(game, laser_pos)["target"] == table_pos,
                parse_laser(game, laser_pos)["line"])
    push(game, laser_pos, "up", 1_024_000_000)
    game.wait(2)
    game.set(blocker, "minecraft:stone")
    game.wait(4)
    blocked = parse_laser(game, laser_pos)
    checks.that("laser: a stone in the path clears the target", blocked["target"] is None, blocked["line"])
    before = blocked["battery"]
    game.wait(10)
    checks.that("laser: a blocked laser spends no more power", parse_laser(game, laser_pos)["battery"] == before,
                (before, parse_laser(game, laser_pos)))
    game.set(blocker, "minecraft:air")
    game.wait(30)
    recovered = parse_laser(game, laser_pos)
    checks.that("laser: removing the stone restores target and transfer",
                recovered["target"] == table_pos and recovered["battery"] < before, (before, recovered))

    # Range: a table seven blocks away is outside the six-block cone.
    game.set(laser_pos, "minecraft:air")
    game.set(table_pos, "minecraft:air")
    far = (7, TOP, 0)
    near_laser = (0, TOP, 0)
    prepare_table(game, far)
    game.set(near_laser, "buildcraftsilicon:laser[facing=east]")
    game.wait(12)
    push(game, near_laser, "up", 1_024_000_000)
    game.wait(5)
    far_before = parse_laser(game, near_laser)
    game.wait(10)
    far_after = parse_laser(game, near_laser)
    checks.that("laser: a table seven blocks away is not targeted",
                far_before["target"] is None and far_after["battery"] == far_before["battery"],
                (far_before, far_after))
    game.set(near_laser, "minecraft:air")
    game.set(far, "minecraft:air")

    # Removing the target makes the beam stop and the battery stop draining.
    prepare_table(game, table_pos)
    game.set(laser_pos, "buildcraftsilicon:laser[facing=east]")
    game.wait(4)
    push(game, laser_pos, "up", 1_024_000_000)
    game.wait(2)
    game.set(table_pos, "minecraft:air")
    game.wait(5)
    gone = parse_laser(game, laser_pos)
    game.wait(10)
    gone_after = parse_laser(game, laser_pos)
    checks.that("laser: removing the table stops the beam and the drain",
                gone["target"] is None and gone_after["battery"] == gone["battery"], (gone, gone_after))
    game.set(laser_pos, "minecraft:air")

    # Two tables: the first completion rotates to the second (or a new target when it is full).
    first = (2, TOP, 1)
    second = (2, TOP, -1)
    prepare_table(game, first)
    prepare_table(game, second)
    game.set(laser_pos, "buildcraftsilicon:laser[facing=east]")
    game.wait(4)
    push(game, laser_pos, "up", 1_024_000_000)
    # Below half a battery the BCCE ramp slows down: two 500 MJ recipes from one 1024 MJ
    # charge take about 307 ticks, not 157.
    game.wait(340)
    one = game.raw("container", *first, timeout=30)["slots"]
    two = game.raw("container", *second, timeout=30)["slots"]
    after = parse_laser(game, laser_pos)
    checks.that("laser: two tables both complete and the laser stops at the spent total",
                not stack_ids(one) and not stack_ids(two)
                and after["battery"] == 1_024_000_000 - 2 * recipe_energy,
                (stack_ids(one), stack_ids(two), after))
    return world


def beam_pixels(path):
    """Count the laser sprites' bright colours in the upper part of a 1280x720 screenshot."""
    image = Image.open(path).convert("RGB")
    width, height = image.size
    counts = {"red": 0, "yellow": 0, "green": 0, "blue": 0}
    for y in range(40, height - 100, 2):
        for x in range(40, width - 40, 2):
            r, g, b = image.getpixel((x, y))
            if r >= 240 and g < 80 and b < 80:
                counts["red"] += 1
            elif r >= 220 and g >= 170 and b < 80:
                counts["yellow"] += 1
            elif g >= 170 and r < 140 and b < 80:
                counts["green"] += 1
            elif b >= 180 and r < 60 and g < 170:
                counts["blue"] += 1
    return counts


def diff_pixels(first, second, box, threshold=40):
    images = [Image.open(path).convert("RGB") for path in (first, second)]
    crops = [image.crop(box) for image in images]
    count = 0
    for a, b in zip(crops[0].getdata(), crops[1].getdata()):
        if max(abs(a[axis] - b[axis]) for axis in range(3)) >= threshold:
            count += 1
    return count


def render(game, checks):
    world = game.new_world("render")
    center = (0, TOP, 0)
    game.set(center, "buildcraftsilicon:assembly_table")
    filled = game.command("bc inv fill 0 200 0 center minecraft:redstone 8")[0]
    checks.that("render: the table has eight redstone for the 10 GJ chipset", "went=8" in filled, filled)
    game.wait(8)
    game.command("bc silicon save 0 200 0 buildcraftsilicon:assembly/redstone_chipset")
    game.wait(4)

    sides = [
        ((0, TOP, -2), "south", 100_000_000),       # red
        ((0, TOP, 2), "north", 300_000_000),        # yellow
        ((-2, TOP, 0), "east", 450_000_000),        # green
        ((2, TOP, 0), "west", 1_024_000_000),       # blue
    ]
    for pos, facing, _ in sides:
        game.set(pos, f"buildcraftsilicon:laser[facing={facing}]")
    game.wait(4)
    targets = {pos: parse_laser(game, pos)["target"] for pos, _, _ in sides}
    checks.that("render: four lasers from four directions all target the table",
                all(target == center for target in targets.values()), targets)

    game.command("gamemode spectator")
    game.wait(3)
    game.raw("tp", 0.5, TOP + 3, 4.5, timeout=30)
    game.wait(3)
    game.look_at([0.5, TOP + 0.55, 0.5])
    for pos, _, charge in sides:
        push(game, pos, "up", charge)
    game.wait(1)
    active = {pos: parse_laser(game, pos) for pos, _, _ in sides}
    checks.that("render: all four beams have positive render power",
                all(state["render"] > 0 and state["target"] == center for state in active.values()), active)
    four = game.shot("beam-four.png")
    counts = beam_pixels(four)
    game.say(f"    beam pixel counts: {counts}")
    checks.that("render: four power bands are visible in one shot",
                all(count > 0 for count in counts.values()), counts)

    # Leave one laser and move its target; the beam follows the new table.
    for pos, _, _ in sides[:3]:
        game.set(pos, "minecraft:air")
    laser_pos = sides[3][0]
    game.wait(4)
    game.look_at([0.5, TOP + 0.55, 0.5])
    game.wait(4)
    before = game.shot("beam-before-move.png")
    before_counts = beam_pixels(before)
    game.say(f"    single beam pixel counts: {before_counts}")
    game.set(center, "minecraft:air")
    moved = (0, TOP, 1)
    game.set(moved, "buildcraftsilicon:assembly_table")
    game.command("bc inv fill 0 200 1 center minecraft:redstone 8")
    game.wait(8)
    game.command("bc silicon save 0 200 1 buildcraftsilicon:assembly/redstone_chipset")
    game.wait(15)
    found = parse_laser(game, laser_pos)
    checks.that("render: removing the old table moves the laser to the new one",
                found["target"] == moved, found["line"])
    game.look_at([0.5, TOP + 0.55, 0.5])
    game.wait(4)
    after = game.shot("beam-moved.png")
    moved_counts = beam_pixels(after)
    game.say(f"    moved beam pixel counts: {moved_counts}")
    checks.that("render: the beam is still drawn after the target moved",
                moved_counts["blue"] > 10, moved_counts)
    changed_pixels = diff_pixels(before, after, (280, 120, 1000, 520))
    checks.that("render: moving the target changes where the beam is drawn",
                changed_pixels > 80, changed_pixels)

    game.set(moved, "minecraft:air")
    game.wait(10)
    off = parse_laser(game, laser_pos)
    game.look_at([0.5, TOP + 0.55, 0.5])
    game.wait(4)
    off_path = game.shot("beam-off.png")
    off_counts = beam_pixels(off_path)
    game.say(f"    off beam pixel counts: {off_counts}")
    checks.that("render: removing the target leaves no beam behind",
                off["target"] is None and off["render"] == 0 and sum(off_counts.values()) == 0,
                (off["line"], off_counts))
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
        if "laser" in parts:
            laser(game, checks)
        if "gui" in parts:
            gui(game, checks)
        if "render" in parts:
            render(game, checks)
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

