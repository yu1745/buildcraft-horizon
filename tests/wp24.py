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
PARTS = ("basic", "laser", "gui", "render", "products", "persist", "flow", "automation", "energy", "work", "perf")
STONE_PIPE = "buildcrafttransport:pipe_holder[kind=stone_item]"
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

    def quit(self):
        if not self.running():
            return
        try:
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(40)
        if self.output:
            self.output.close()
            self.output = None

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=90)
        self.hdb.loaded(300)
        self.wait(20)
        self.raw("tp", 0.5, TOP, 2.5, timeout=30)
        self.wait(5)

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

    def world_click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def mine_until(self, done, rounds=8, ticks=6):
        self.wait(2)
        self.raw("mouse", "left", "down", timeout=30)
        try:
            for _ in range(rounds):
                self.wait(ticks)
                if done():
                    return True
            return False
        finally:
            self.raw("mouse", "left", "up", timeout=30)
            self.wait(4)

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

    # Right click does nothing on a display slot; Shift+left follows BCCE's mouseClicked loop and
    # still toggles the recipe.
    game.click((116, 36, 16, 16), right=True)
    game.wait(6)
    still_off = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: a right click on a recipe display slot does not save it",
                "redstone_chipset:0" in still_off and "target=0" in still_off, still_off)
    game.click((116, 36, 16, 16), shift=True)
    game.wait(6)
    shifted = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: Shift+left clicking a possible recipe saves and activates it",
                "redstone_chipset:3" in shifted and "target=10000000000" in shifted, shifted)
    game.click((116, 36, 16, 16), shift=True)
    game.wait(6)
    unsaved = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: Shift+left clicking the active recipe unsaves it again",
                "redstone_chipset:0" in unsaved and "target=0" in unsaved, unsaved)

    # Help ledger: the left tab opens it, hovering the recipe area changes its text; hovering a
    # preview draws the item's tooltip.
    game.away()
    game.wait(6)
    help_closed = game.shot("assembly-help-closed.png")
    game.click((-11, 15))
    game.wait(15)
    game.away()
    game.wait(4)
    help_open = game.shot("assembly-help-open.png")
    opened_ledger = changed(help_closed, help_open, (-160, 0, 160, 120))
    checks.that("gui: clicking the help tab opens the help ledger beside the panel",
                opened_ledger > 0.02, opened_ledger)
    game.point(*game.at((116, 36, 16, 16)))
    game.wait(10)
    help_hover = game.shot("assembly-help-hover.png")
    text_change = changed(help_open, help_hover, (-160, 0, 160, 120))
    checks.that("gui: hovering the recipe display area changes the help ledger's text",
                text_change > 0.003, text_change)
    game.click((-11, 15))
    game.wait(15)
    game.away()
    game.wait(6)
    tooltip_plain = game.shot("assembly-tooltip-plain.png")
    game.point(*game.at((116, 36, 16, 16)))
    game.wait(10)
    tooltip_hover = game.shot("assembly-tooltip-hover.png")
    tooltip_change = changed(tooltip_plain, tooltip_hover, (134, 36, 140, 90))
    checks.that("gui: resting on a recipe preview shows the item's tooltip",
                tooltip_change > 0.002, tooltip_change)

    # Real completion through a GUI click: select the lens recipe, give 200 MJ, then the remaining
    # 300 MJ, and check the input is consumed and the preview clears.
    game.raw("close", timeout=20)
    game.wait(4)
    chest = (0, TOP, -1)
    game.set(chest, "minecraft:chest")
    game.command("bc inv empty 0 200 0")
    filled = game.command("bc inv fill 0 200 0 center minecraft:white_stained_glass 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not fill the lens input: {filled}")
    game.wait(10)
    if not game.open_menu(table):
        checks.that("gui: the menu reopens for the lens recipe", False, game.screen())
        return world
    game._origin = game.origin((8, 36))
    game.click((116, 36, 16, 16))
    game.wait(6)
    lens_active = game.command("bc silicon state 0 200 0")[0]
    checks.that("gui: clicking the lens preview selects the 500 MJ recipe",
                "lens/regular/white:3" in lens_active and "target=500000000" in lens_active,
                lens_active)
    push(game, table, "up", 200_000_000)
    game.wait(8)
    game.away()
    game.wait(4)
    progress = game.shot("assembly-complete-progress.png")
    push(game, table, "up", 300_000_000)
    wait_chest(game, chest, "buildcraftsilicon:plug/lens")
    game.wait(8)
    completed = game.command("bc silicon state 0 200 0")[0]
    chest_dump = game.command(f"bc inv dump {chest[0]} {chest[1]} {chest[2]}")[0]
    slots = game.raw("container", *table, timeout=30)["slots"]
    game.away()
    game.wait(4)
    after_complete = game.shot("assembly-completed.png")
    display_change = changed(progress, after_complete, (116, 36, 54, 72))
    bar_change = changed(progress, after_complete, (86, 36, 4, 70))
    checks.that("gui: the recipe consumes its input and delivers the lens when the click-selected recipe completes",
                "target=0" in completed and "power=0" in completed
                and "buildcraftsilicon:plug/lens" in chest_dump and not stack_ids(slots),
                (completed, chest_dump, stack_ids(slots)))
    checks.that("gui: the completed panel clears the preview and empties the progress bar",
                display_change > 0.01 and bar_change > 0.02,
                (display_change, bar_change))

    # Paging: more than twelve discovered recipes (ten full-cube blocks give twenty facades plus
    # the redstone chipset). Right click does not turn the page; left click does; the ends clamp.
    game.raw("close", timeout=20)
    game.wait(4)
    table2 = (4, TOP, 0)
    game.set(table2, "buildcraftsilicon:assembly_table")
    game.wait(3)
    game.command("bc inv fill 4 200 0 center buildcrafttransport:structure 3")
    for material in ("minecraft:stone", "minecraft:cobblestone", "minecraft:dirt",
                     "minecraft:oak_planks", "minecraft:sand", "minecraft:gravel",
                     "minecraft:iron_block", "minecraft:gold_block", "minecraft:diamond_block",
                     "minecraft:bricks"):
        game.command(f"bc inv fill 4 200 0 center {material} 1")
    game.command("bc inv fill 4 200 0 center minecraft:redstone 1")
    game.wait(30)
    page_state = game.command("bc silicon state 4 200 0")[0]
    entries = re.search(r"entries=\[(.*?)\]", page_state)
    count = len([entry for entry in entries[1].split(",") if entry]) if entries else 0
    checks.that("gui: more than twelve recipes fill a second page", count > 12, page_state)
    if not game.open_menu(table2):
        checks.that("gui: the multi-page menu opens", False, game.screen())
        return world
    game._origin = game.origin((8, 36))
    game.away()
    game.wait(6)
    page1 = game.shot("assembly-page1.png")
    game.click((157, 109, 15, 12), right=True)
    game.wait(8)
    game.away()
    game.wait(4)
    page1_right = game.shot("assembly-page1-right.png")
    checks.that("gui: right clicking the next-page arrow leaves the page unchanged",
                changed(page1, page1_right, (116, 36, 54, 80)) < 0.005,
                changed(page1, page1_right, (116, 36, 54, 80)))
    game.click((157, 109, 15, 12))
    game.wait(10)
    game.away()
    game.wait(4)
    page2 = game.shot("assembly-page2.png")
    page_change = changed(page1, page2, (116, 36, 54, 80))
    checks.that("gui: left clicking the next-page arrow shows the second page",
                page_change > 0.01, page_change)
    game.click((116, 36, 16, 16))
    game.wait(8)
    paged = game.command("bc silicon state 4 200 0")[0]
    checks.that("gui: clicking a preview on the second page saves that recipe",
                paged.count(":3") == 1 and "buildcraftsilicon:special/facade:3" in paged, paged)
    game.click((119, 109, 16, 12))
    game.wait(10)
    game.away()
    game.wait(4)
    page1_back = game.shot("assembly-page1-back.png")
    checks.that("gui: the previous-page arrow returns to the first page",
                changed(page1, page1_back, (116, 36, 54, 80)) < 0.01,
                changed(page1, page1_back, (116, 36, 54, 80)))
    game.click((119, 109, 16, 12))
    game.wait(10)
    game.away()
    game.wait(4)
    page1_again = game.shot("assembly-page1-clamped.png")
    checks.that("gui: the previous-page arrow at the first page stays there instead of wrapping",
                changed(page1_back, page1_again, (116, 36, 54, 80)) < 0.005,
                changed(page1_back, page1_again, (116, 36, 54, 80)))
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
    for pos, kind in ((laser, "laser"), (table, "assembly table")):
        for operation in ("offer", "txn"):
            reply = game.command(f"bc mj {operation} {pos[0]} {pos[1]} {pos[2]} up 1234567")[0]
            checks.that(f"basic: {operation} reports acceptance and rolls back the {kind}",
                        "accepted=1234567 before=0 after=0" in reply and mj_line(game, pos)[0] == 0,
                        reply)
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
    checks.that("basic: the glass input slot is empty", not stack_ids(table_slots), table_slots)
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
    second = (1, TOP + 1, -2)
    prepare_table(game, first)
    prepare_table(game, second)
    game.set(laser_pos, "buildcraftsilicon:laser[facing=east]")
    game.wait(4)
    selected = parse_laser(game, laser_pos)
    checks.that("laser: the search finds both tables and selects one of them",
                "candidates=2" in selected["line"] and selected["target"] in (first, second), selected)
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


def vertical_beam_rows(path, facing):
    image = Image.open(path).convert("RGB")
    top, bottom = (410, 560) if facing == "up" else (155, 345)
    rows = 0
    for row in range(top, bottom):
        blue = []
        for column in range(610, 671):
            red, green, value = image.getpixel((column, row))
            if red < 60 and value >= max(50, 4 * red, 1.6 * green):
                blue.append(column)
        if len(blue) >= 3 and blue[-1] - blue[0] <= 12:
            rows += 1
    return rows, bottom - top


def face_point(pos, face="up"):
    ways = {"down": (1, -1), "up": (1, 1), "north": (2, -1), "south": (2, 1), "west": (0, -1), "east": (0, 1)}
    axis, sign = ways[face]
    point = [pos[index] + 0.5 for index in range(3)]
    point[axis] += sign * 0.25
    return point


def reset_production(game, table=(0, TOP, 0), chest=(1, TOP, 0)):
    for pos in (table, chest):
        if game.block(pos) != "minecraft:air":
            game.set(pos, "minecraft:air")
    game.wait(2)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.set(chest, "minecraft:chest")
    game.wait(3)


def save_and_power(game, table, recipe_id, energy):
    saved = game.command(
        f"bc silicon save {table[0]} {table[1]} {table[2]} {recipe_id}")[0]
    if "saved" not in saved:
        raise SystemExit(f"could not save {recipe_id}: {saved}")
    state = ""
    for _ in range(30):
        game.wait(2)
        state = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
        if f"target={energy}" in state:
            break
    else:
        raise SystemExit(f"{recipe_id} never became active at {energy}: {state}")
    remaining = energy
    while remaining > 0:
        amount = min(remaining, 2_000_000_000)
        push(game, table, "up", amount)
        remaining -= amount


def wait_chest(game, chest, item=None):
    dump = ""
    for _ in range(30):
        game.wait(2)
        dump = game.command(f"bc inv dump {chest[0]} {chest[1]} {chest[2]}")[0]
        if item is None and '{id:"' in dump:
            return dump
        if item is not None and item in dump:
            return dump
    raise SystemExit(f"the chest at {chest} never held {item or 'anything'}: {dump}")


def assemble(game, table, chest, inputs, recipe_id, energy, item):
    reset_production(game, table, chest)
    for name, count in inputs:
        filled = game.command(
            f"bc inv fill {table[0]} {table[1]} {table[2]} center {name} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {count} {name} into {table}: {filled}")
    game.wait(8)
    save_and_power(game, table, recipe_id, energy)
    return wait_chest(game, chest, item)


def give_produced(game, chest, item_id, slot=0):
    game.command(f"item replace entity @s hotbar.0 from block {chest[0]} {chest[1]} {chest[2]} container.{slot}")
    game.wait(3)
    game.raw("select", item_id, timeout=30)
    game.wait(2)
    return game.raw("inventory", timeout=30).get("held") or {}


def pipe_parts(game, pos):
    return game.command(f"bc plug {pos[0]} {pos[1]} {pos[2]}")[0]


def flat_snbt(text):
    return text.replace('"', "").replace(" ", "")


def copy_slot(game, source, source_slot, target, target_slot):
    game.command(
        f"item replace block {target[0]} {target[1]} {target[2]} container.{target_slot} "
        f"from block {source[0]} {source[1]} {source[2]} container.{source_slot}")
    game.wait(2)


def place_and_take(game, pipe, checks, label, item_id, before_held, expect_id, holder=None):
    start_count = (game.raw("inventory", timeout=30).get("counts") or {}).get(item_id, 0)
    game.set(pipe, holder or STONE_PIPE)
    game.wait(3)
    game.stand(pipe[0], pipe[1], pipe[2] + 2)
    game.look_at(face_point(pipe, "up"))
    game.wait(2)
    game.world_click()
    game.wait(4)
    placed = pipe_parts(game, pipe)
    checks.that(f"products: {label} clicks onto a pipe face and keeps its data",
                f"up={expect_id}:" in placed, placed)
    broke = game.mine_until(lambda: f"up={expect_id}:" not in pipe_parts(game, pipe))
    picked = False
    for _ in range(30):
        for entity in game.raw("entities", 12, timeout=30).get("entities", []):
            if entity.get("kind") == "item" and (entity.get("item") or {}).get("item") == item_id:
                pos = entity.get("pos") or []
                if len(pos) == 3:
                    game.command(f"tp @s {pos[0]} {pos[1]} {pos[2]}")
                break
        game.wait(4)
        counts = game.raw("inventory", timeout=30).get("counts") or {}
        if counts.get(item_id, 0) >= start_count:
            picked = True
            break
    if not picked:
        raise SystemExit(f"the {label} was not picked up after breaking it off")
    game.raw("select", item_id, timeout=30)
    game.wait(2)
    after = game.raw("inventory", timeout=30).get("held") or {}
    checks.that(f"products: breaking the {label} off returns the item with the same components",
                broke and after.get("item") == item_id
                and before_held.get("components") == after.get("components"),
                (before_held, after, broke))
    game.set(pipe, "minecraft:air")
    game.wait(2)


def products(game, checks):
    world = game.new_world("products")
    table = (0, TOP, 0)
    chest = (1, TOP, 0)
    pipe = (0, TOP, 3)
    game.command("gamemode survival")
    game.wait(3)

    # Chipset: produce the red one for the recipe class, and the iron one is consumed by a gate.
    for name, recipe_id, energy in (
        ("redstone_chipset/red", "buildcraftsilicon:assembly/redstone_chipset", 10_000_000_000),
        ("iron_chipset", "buildcraftsilicon:assembly/iron_chipset", 20_000_000_000),
    ):
        inputs = [("minecraft:redstone", 1)]
        if name == "iron_chipset":
            inputs.append(("minecraft:iron_ingot", 1))
        dump = assemble(game, table, chest, inputs, recipe_id, energy, "buildcraftsilicon:redstone_chipset")
        item = "buildcraftsilicon:redstone_chipset/red" if name == "redstone_chipset/red" else "buildcraftsilicon:redstone_chipset/iron"
        checks.that(f"products: the assembly produces {item}", item in dump, dump)

    # Consume the produced iron chipset to make a gate, then mount the gate and take it back.
    game.command(f"item replace block {table[0]} {table[1]} {table[2]} container.0 from block {chest[0]} {chest[1]} {chest[2]} container.0")
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(10)
    gate_state = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    checks.that("products: the produced iron chipset lets the gate recipe be discovered",
                "buildcraftsilicon:assembly/gate/and_iron_no_modifier" in gate_state, gate_state)
    save_and_power(game, table, "buildcraftsilicon:assembly/gate/and_iron_no_modifier", 20_000_000_000)
    gate_dump = wait_chest(game, chest, "buildcraftsilicon:plug/gate")
    checks.that("products: the produced iron chipset is consumed into a gate with byte gate components",
                "buildcraftsilicon:plug/gate" in gate_dump
                and "gate:{logic:0b,material:1b,modifier:0b}" in flat_snbt(gate_dump), gate_dump)
    gate_held = give_produced(game, chest, "buildcraftsilicon:plug/gate")
    checks.that("products: the produced gate item carries its custom_data in hand",
                "gate:" in flat_snbt(gate_held.get("components") or ""), gate_held)
    place_and_take(game, pipe, checks, "gate", "buildcraftsilicon:plug/gate", gate_held,
                   "buildcraftsilicon:gate")

    # Lens: produced into the chest, mounted and recovered with Damage as an int.
    lens_dump = assemble(game, table, chest, [("minecraft:white_stained_glass", 1)],
                         "buildcraftsilicon:assembly/lens/regular/white", 500_000_000,
                         "buildcraftsilicon:plug/lens")
    checks.that("products: the lens keeps Damage as an int in custom_data",
                "buildcraftsilicon:plug/lens" in lens_dump and "Damage:0" in flat_snbt(lens_dump), lens_dump)
    lens_held = give_produced(game, chest, "buildcraftsilicon:plug/lens")
    checks.that("products: the produced lens item carries custom_data in hand",
                "Damage:0" in flat_snbt(lens_held.get("components") or ""), lens_held)
    place_and_take(game, pipe, checks, "lens", "buildcraftsilicon:plug/lens", lens_held,
                   "buildcraftsilicon:lens")

    # Facade: the dynamic recipe from three structure pipes and one stone, then mount one.
    reset_production(game, table, chest)
    for name, count in (("buildcrafttransport:structure", 3), ("minecraft:stone", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {name} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {name}: {filled}")
    game.wait(24)
    state = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    checks.that("products: the dynamic facade recipe is discovered",
                "buildcraftsilicon:special/facade" in state, state)
    save_and_power(game, table, "buildcraftsilicon:special/facade", 64_000_000)
    facade_dump = wait_chest(game, chest, "buildcraftsilicon:plug/facade")
    checks.that("products: the facade recipe yields six facades with their state data",
                "buildcraftsilicon:plug/facade" in facade_dump
                and re.search(r"count:6[,}]", flat_snbt(facade_dump)) is not None
                and "facade:" in flat_snbt(facade_dump), facade_dump)
    facade_held = give_produced(game, chest, "buildcraftsilicon:plug/facade")
    checks.that("products: the produced facade item carries state data in hand",
                "facade:" in flat_snbt(facade_held.get("components") or ""), facade_held)
    place_and_take(game, pipe, checks, "facade", "buildcraftsilicon:plug/facade", facade_held,
                   "buildcraftsilicon:facade")

    # Timer, pulsar and light sensor: each recipe produces its item and mounts it on a pipe.
    for label, inputs, recipe_id, energy, item, expect in (
        ("timer", [("minecraft:clock", 1)], "buildcraftsilicon:assembly/plug_timer",
         500_000_000, "buildcraftsilicon:plug/timer", "buildcraftsilicon:timer"),
        ("pulsar", [("buildcraftcore:engine_redstone", 1), ("minecraft:iron_ingot", 2)],
         "buildcraftsilicon:assembly/plug_pulsar", 1_000_000_000,
         "buildcraftsilicon:plug/pulsar", "buildcraftsilicon:pulsar"),
        ("light_sensor", [("minecraft:daylight_detector", 1)], "buildcraftsilicon:assembly/light_sensor",
         500_000_000, "buildcraftsilicon:plug/light_sensor", "buildcraftsilicon:daylight_sensor"),
    ):
        dump = assemble(game, table, chest, inputs, recipe_id, energy, item)
        checks.that(f"products: the assembly produces the {label}", item in dump, dump)
        held = give_produced(game, chest, item)
        # BCCE places the pulsar (like the power adaptor) only on a pipe that takes redstone MJ
        # (PluggablePulsar via ItemPluggableSimple's predicate, ported in WP13): a wooden pipe.
        holder = "buildcrafttransport:pipe_holder[kind=wood_item]" if label == "pulsar" else None
        place_and_take(game, pipe, checks, label, item, held, expect, holder)

    # Wire: produce one colour's eight wires and lay one on a pipe.
    wire_dump = assemble(game, table, chest, [("minecraft:redstone", 1), ("minecraft:white_dye", 1)],
                         "buildcraftsilicon:assembly/wire/white", 5_000_000_000,
                         "buildcrafttransport:wire/white")
    checks.that("products: the wire recipe yields eight white wires",
                "buildcrafttransport:wire/white" in wire_dump
                and re.search(r"count:8[,}]", flat_snbt(wire_dump)) is not None,
                wire_dump)
    give_produced(game, chest, "buildcrafttransport:wire/white")
    game.set(pipe, STONE_PIPE)
    game.wait(3)
    game.stand(pipe[0], pipe[1], pipe[2] + 2)
    game.look_at(face_point(pipe, "up"))
    game.wait(2)
    game.world_click()
    game.wait(4)
    wired = pipe_parts(game, pipe)
    checks.that("products: a produced wire is laid on a pipe and shows in its wire list",
                "white" in wired and "buildcrafttransport:wire/white" in game.command(
                    f"bc inv dump {chest[0]} {chest[1]} {chest[2]}")[0], wired)
    game.set(pipe, "minecraft:air")
    game.wait(2)

    # Quartz chipset -> iron gate + quartz chipset -> quartz modifier gate. Both the gate input
    # and the output carry strict NBT (bytes).
    reset_production(game, table, chest)
    for item, count in (("minecraft:redstone", 1), ("minecraft:iron_ingot", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into {table}: {filled}")
    game.wait(10)
    save_and_power(game, table, "buildcraftsilicon:assembly/iron_chipset", 20_000_000_000)
    wait_chest(game, chest, "buildcraftsilicon:redstone_chipset/iron")
    copy_slot(game, chest, 0, table, 2)
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(10)
    save_and_power(game, table, "buildcraftsilicon:assembly/gate/and_iron_no_modifier", 20_000_000_000)
    wait_chest(game, chest, "buildcraftsilicon:plug/gate")
    copy_slot(game, chest, 0, table, 3)
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(6)
    for item, count in (("minecraft:redstone", 1), ("minecraft:quartz", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into {table}: {filled}")
    game.wait(10)
    save_and_power(game, table, "buildcraftsilicon:assembly/quartz_chipset", 60_000_000_000)
    quartz_dump = wait_chest(game, chest, "buildcraftsilicon:redstone_chipset/quartz")
    checks.that("products: the assembly produces the quartz chipset",
                "buildcraftsilicon:redstone_chipset/quartz" in quartz_dump, quartz_dump)
    copy_slot(game, chest, 0, table, 4)
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(10)
    modifier_state = table_state(game, table)
    checks.that("products: the produced iron gate and quartz chipset discover the modifier recipe",
                "gate/modifier/and_iron_quartz" in modifier_state, modifier_state)
    save_and_power(game, table, "buildcraftsilicon:assembly/gate/modifier/and_iron_quartz", 60_000_000_000)
    quartz_gate_dump = wait_chest(game, chest, "buildcraftsilicon:plug/gate")
    checks.that("products: the produced quartz chipset modifies the produced gate (modifier 2b)",
                "gate:{logic:0b,material:1b,modifier:2b}" in flat_snbt(quartz_gate_dump), quartz_gate_dump)
    quartz_held = give_produced(game, chest, "buildcraftsilicon:plug/gate")
    place_and_take(game, pipe, checks, "quartz modifier gate", "buildcraftsilicon:plug/gate",
                   quartz_held, "buildcraftsilicon:gate")

    # Gold chipset -> gold gate, then diamond chipset -> diamond modifier gate.
    reset_production(game, table, chest)
    for item, count in (("minecraft:redstone", 1), ("minecraft:gold_ingot", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into {table}: {filled}")
    game.wait(10)
    save_and_power(game, table, "buildcraftsilicon:assembly/gold_chipset", 40_000_000_000)
    gold_dump = wait_chest(game, chest, "buildcraftsilicon:redstone_chipset/gold")
    checks.that("products: the assembly produces the gold chipset",
                "buildcraftsilicon:redstone_chipset/gold" in gold_dump, gold_dump)
    copy_slot(game, chest, 0, table, 2)
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(10)
    save_and_power(game, table, "buildcraftsilicon:assembly/gate/and_gold_no_modifier", 80_000_000_000)
    gold_gate_dump = wait_chest(game, chest, "buildcraftsilicon:plug/gate")
    checks.that("products: the produced gold chipset makes a gold gate (material 3b)",
                "gate:{logic:0b,material:3b,modifier:0b}" in flat_snbt(gold_gate_dump), gold_gate_dump)
    copy_slot(game, chest, 0, table, 3)
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(6)
    for item, count in (("minecraft:redstone", 1), ("minecraft:diamond", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into {table}: {filled}")
    game.wait(10)
    save_and_power(game, table, "buildcraftsilicon:assembly/diamond_chipset", 80_000_000_000)
    diamond_dump = wait_chest(game, chest, "buildcraftsilicon:redstone_chipset/diamond")
    checks.that("products: the assembly produces the diamond chipset",
                "buildcraftsilicon:redstone_chipset/diamond" in diamond_dump, diamond_dump)
    copy_slot(game, chest, 0, table, 4)
    game.command(f"bc inv empty {chest[0]} {chest[1]} {chest[2]}")
    game.wait(10)
    diamond_state = table_state(game, table)
    checks.that("products: the produced gold gate and diamond chipset discover the modifier recipe",
                "gate/modifier/and_gold_diamond" in diamond_state, diamond_state)
    save_and_power(game, table, "buildcraftsilicon:assembly/gate/modifier/and_gold_diamond", 180_000_000_000)
    diamond_gate_dump = wait_chest(game, chest, "buildcraftsilicon:plug/gate")
    checks.that("products: the produced diamond chipset modifies the gold gate (material 3b, modifier 3b)",
                "gate:{logic:0b,material:3b,modifier:3b}" in flat_snbt(diamond_gate_dump), diamond_gate_dump)
    diamond_held = give_produced(game, chest, "buildcraftsilicon:plug/gate")
    place_and_take(game, pipe, checks, "diamond modifier gate", "buildcraftsilicon:plug/gate",
                   diamond_held, "buildcraftsilicon:gate")

    # The remaining recipe classes with no consumer in WP24: produce and check their output.
    for label, inputs, recipe_id, energy, item in (
        ("redstone crystal", [("minecraft:redstone_block", 1)],
         "buildcraftsilicon:assembly/redstone_crystal", 100_000_000_000,
         "buildcraftsilicon:redstone_crystal"),
        ("gate copier", [("buildcraftcore:wrench", 1), ("buildcraftsilicon:redstone_chipset/iron", 1)],
         "buildcraftsilicon:assembly/gate_copier", 500_000_000,
         "buildcraftsilicon:gate_copier"),
        ("hard disk", [("minecraft:iron_ingot", 2), ("buildcraftsilicon:redstone_chipset/gold", 1),
                       ("minecraft:quartz", 1), ("minecraft:redstone", 1)],
         "buildcraftrobotics:assembly/hard_disk", 12_000_000_000,
         "buildcraftrobotics:hard_disk"),
    ):
        dump = assemble(game, table, chest, inputs, recipe_id, energy, item)
        checks.that(f"products: the assembly produces the {label}", item in dump, dump)
    return world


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
                off["target"] is None and off["render"] == 0 and sum(off_counts.values()) == 0
                and parse_laser(game, laser_pos)["battery"] == off["battery"] > 0,
                (off["line"], off_counts))
    game.set(laser_pos, "minecraft:air")
    vertical_table = (0, TOP + 3, 0)
    prepare_table(game, vertical_table)
    game.raw("tp", 4.5, TOP + 2, 4.5, timeout=30)
    game.look_at([0.5, TOP + 3.5, 0.5])
    for facing, height in (("up", TOP), ("down", TOP + 6)):
        source = (0, height, 0)
        game.set(source, f"buildcraftsilicon:laser[facing={facing}]")
        push(game, source, "east", 1_024_000_000)
        game.wait(4)
        state = parse_laser(game, source)
        shot = game.shot(f"beam-{facing}.png")
        rows, height = vertical_beam_rows(shot, facing)
        opposite, _ = vertical_beam_rows(shot, "down" if facing == "up" else "up")
        game.say(f"    {facing}: {rows}/{height} rows contain the narrow blue beam")
        checks.that(f"render: the {facing} laser draws a blue beam to the table",
                    state["target"] == vertical_table and state["render"] == 6_400_000
                    and rows >= 0.95 * height and opposite == 0, (state, rows, height, opposite))
        game.set(source, "minecraft:air")
    return world


def persist(game, checks):
    world = game.new_world("persist")
    table = (0, TOP, 0)
    laser = (-2, TOP, 0)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.wait(3)
    for item, count in (("minecraft:redstone", 8), ("minecraft:quartz", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into the table: {filled}")
    game.wait(12)
    discovered = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    checks.that("persist: the redstone and quartz chipset recipes are both discovered",
                "redstone_chipset:0" in discovered and "quartz_chipset:0" in discovered, discovered)
    saved = game.command(
        f"bc silicon save {table[0]} {table[1]} {table[2]} buildcraftsilicon:assembly/redstone_chipset")[0]
    checks.that("persist: the redstone chipset recipe can be selected", "saved" in saved, saved)
    game.wait(6)
    selected = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    checks.that("persist: the selected ten-gigajoule recipe is active beside the quartz chipset",
                "redstone_chipset:3" in selected and "quartz_chipset:0" in selected
                and "target=10000000000" in selected, selected)
    push(game, table, "up", 2_000_000_000)
    push(game, table, "up", 1_000_000_000)
    game.wait(8)
    lens_table = (-2, TOP, -2)
    lens_chest = (-3, TOP, -2)
    prepare_table(game, lens_table, lens_chest)
    game.set(laser, "buildcraftsilicon:laser[facing=north]")
    game.wait(3)
    charged = push(game, laser, "up", 1_000_000_000)
    game.wait(80)
    wait_chest(game, lens_chest, "buildcraftsilicon:plug/lens")
    checks.that("persist: the battery checkpoint follows a real 500 MJ discharge",
                charged.get("accepted") == 1_000_000_000 and mj_line(game, lens_table)[0] == 0, charged)
    game.wait(4)
    before_state = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    before_laser = parse_laser(game, laser)
    before_inv = game.command(
        f"bc inv dump {table[0]} {table[1]} {table[2]}")[0]
    checks.that("persist: before leaving, the table holds 3 GJ of progress and both inputs",
                "power=3000000000 target=10000000000" in before_state
                and "minecraft:redstone" in before_inv and "minecraft:quartz" in before_inv,
                (before_state, before_inv))
    checks.that("persist: the laser holds its 500 MJ before the chunk unload",
                before_laser["battery"] == 500_000_000, before_laser["line"])

    # Walk far enough that the table's and laser's chunk really unloads. While unloaded the
    # debug commands must not find the block entities, and no progress can happen.
    game.raw("fill", 494, TOP - 1, 494, 506, TOP - 1, 506, "minecraft:stone", timeout=60)
    game.raw("fill", 494, TOP, 494, 506, TOP + 6, 506, "minecraft:air", timeout=60)
    game.stand(500.0, TOP, 500.0)
    unloaded = False
    for _ in range(40):
        game.wait(10)
        state_line = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
        laser_line = game.command(f"bc silicon laser {laser[0]} {laser[1]} {laser[2]}")[0]
        if "no assembly table there" in state_line and "no laser there" in laser_line:
            unloaded = True
            break
    checks.that("persist: walking 500 blocks away unloads the machines' chunk", unloaded,
                (state_line, laser_line))
    game.wait(40)

    game.stand(0.0, TOP, 2.0)
    reloaded = False
    for _ in range(30):
        game.wait(4)
        state_line = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
        if "table pos=" in state_line:
            reloaded = True
            break
    after_chunk_state = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    after_chunk_laser = parse_laser(game, laser)
    after_chunk_inv = game.command(f"bc inv dump {table[0]} {table[1]} {table[2]}")[0]
    checks.that("persist: after the chunk unloads and loads again, energy, progress, selection and inventory are unchanged",
                reloaded and "power=3000000000 target=10000000000" in after_chunk_state
                and "redstone_chipset:3" in after_chunk_state
                and "quartz_chipset:0" in after_chunk_state
                and after_chunk_inv == before_inv,
                (after_chunk_state, before_inv, after_chunk_inv))
    checks.that("persist: the laser battery is unchanged after the chunk unload",
                after_chunk_laser["battery"] == before_laser["battery"]
                and after_chunk_laser["target"] == before_laser["target"],
                (before_laser["line"], after_chunk_laser["line"]))

    # Quit the client process completely and open the same saved world again.
    game.quit()
    game.start()
    game.open_world(world)
    game.wait(10)
    re_state = game.command(f"bc silicon state {table[0]} {table[1]} {table[2]}")[0]
    re_laser = parse_laser(game, laser)
    re_inv = game.command(f"bc inv dump {table[0]} {table[1]} {table[2]}")[0]
    checks.that("persist: a new client process keeps the table's power, target, selected recipe and inventory",
                "power=3000000000 target=10000000000" in re_state
                and "redstone_chipset:3" in re_state and "quartz_chipset:0" in re_state
                and re_inv == before_inv,
                (re_state, re_inv))
    checks.that("persist: a new client process keeps the laser's battery",
                re_laser["battery"] == before_laser["battery"], (before_laser["line"], re_laser["line"]))
    return world


def item_entities(game, radius=12):
    found = {}
    for entity in game.raw("entities", radius, timeout=30).get("entities", []):
        if entity.get("kind") == "item":
            item = entity.get("item") or {}
            item_id = item.get("item")
            if item_id:
                found[item_id] = found.get(item_id, 0) + int(item.get("count", 0))
    return found


def table_state(game, pos):
    return game.command(f"bc silicon state {pos[0]} {pos[1]} {pos[2]}")[0]


def inv_dump(game, pos):
    return game.command(f"bc inv dump {pos[0]} {pos[1]} {pos[2]}")[0]


def flow(game, checks):
    world = game.new_world("flow")
    game.wait(3)

    # 1. Two saved recipes rotate: one lens each, white then red, then back to the still-stocked
    # white recipe.
    table, chest = (0, TOP, 0), (1, TOP, 0)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.set(chest, "minecraft:chest")
    game.wait(3)
    for item, count in (("minecraft:white_stained_glass", 2), ("minecraft:red_stained_glass", 1)):
        filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into {table}: {filled}")
    game.wait(10)
    discovered = table_state(game, table)
    checks.that("flow: both lens recipes are discovered from the table's inputs",
                "lens/regular/white:0" in discovered and "lens/regular/red:0" in discovered, discovered)
    game.command(f"bc silicon save {table[0]} {table[1]} {table[2]} buildcraftsilicon:assembly/lens/regular/white")
    game.wait(4)
    game.command(f"bc silicon save {table[0]} {table[1]} {table[2]} buildcraftsilicon:assembly/lens/regular/red")
    game.wait(6)
    both = table_state(game, table)
    checks.that("flow: with no active recipe the first saved-enough recipe becomes active",
                "lens/regular/white:3" in both and "lens/regular/red:2" in both
                and "target=500000000" in both, both)
    push(game, table, "up", 500_000_000)
    game.wait(8)
    first = inv_dump(game, chest)
    after_first = table_state(game, table)
    checks.that("flow: the first 500 MJ crafts the white lens and rotates the active recipe to red",
                "Damage:0" in flat_snbt(first) and "Damage:14" not in flat_snbt(first)
                and "lens/regular/red:3" in after_first and "lens/regular/white:2" in after_first
                and "target=500000000" in after_first, (first, after_first))
    push(game, table, "up", 500_000_000)
    game.wait(8)
    second = inv_dump(game, chest)
    after_second = table_state(game, table)
    checks.that("flow: the next 500 MJ crafts the red lens, consumes its glass and activates white again",
                "Damage:0" in flat_snbt(second) and "Damage:14" in flat_snbt(second)
                and "lens/regular/white:3" in after_second and "lens/regular/red:1" in after_second,
                (second, after_second))
    # 2. A shortage stops the table and the laser; refilling resumes it.
    table2, chest2, laser2 = (4, TOP, 0), (5, TOP, 0), (2, TOP, 0)
    game.set(table2, "buildcraftsilicon:assembly_table")
    game.set(chest2, "minecraft:chest")
    filled = game.command(f"bc inv fill {table2[0]} {table2[1]} {table2[2]} center minecraft:white_stained_glass 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not put glass into {table2}: {filled}")
    game.wait(8)
    game.command(f"bc silicon save {table2[0]} {table2[1]} {table2[2]} buildcraftsilicon:assembly/lens/regular/white")
    game.wait(5)
    push(game, table2, "up", 200_000_000)
    game.wait(4)
    partial = table_state(game, table2)
    checks.that("flow: the table holds partial progress before the ingredient is removed",
                "power=200000000" in partial and "target=500000000" in partial, partial)
    game.set(laser2, "buildcraftsilicon:laser[facing=east]")
    game.wait(4)
    push(game, laser2, "up", 1_024_000_000)
    game.wait(6)
    laser_before = parse_laser(game, laser2)
    game.command(f"bc inv empty {table2[0]} {table2[1]} {table2[2]}")
    game.wait(8)
    stopped = table_state(game, table2)
    laser_stopped = parse_laser(game, laser2)
    game.wait(12)
    laser_after = parse_laser(game, laser2)
    refused = push(game, table2, "up", 100_000_000)
    stopped_again = table_state(game, table2)
    checks.that("flow: removing the ingredient clears target and power, stops the laser and refuses MJ",
                "power=0" in stopped and "target=0" in stopped
                and "lens/regular/white:1" in stopped
                and laser_stopped["target"] is None
                and laser_after["battery"] == laser_stopped["battery"]
                and refused.get("accepted") == 0 and "power=0" in stopped_again,
                (stopped, laser_before["line"], laser_stopped["line"], laser_after["line"], refused))
    filled = game.command(f"bc inv fill {table2[0]} {table2[1]} {table2[2]} center minecraft:white_stained_glass 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not refill {table2}: {filled}")
    game.wait(20)
    resumed = table_state(game, table2)
    laser_resumed = parse_laser(game, laser2)
    checks.that("flow: refilling the ingredient re-activates the recipe and the laser resumes",
                "lens/regular/white:3" in resumed and "target=500000000" in resumed
                and laser_resumed["target"] == table2
                and laser_resumed["battery"] < laser_after["battery"],
                (resumed, laser_after["line"], laser_resumed["line"]))
    push(game, table2, "up", 500_000_000)
    game.wait(8)
    chest2_dump = inv_dump(game, chest2)
    checks.that("flow: after refilling and finishing, the lens reaches the chest and the input is gone",
                "buildcraftsilicon:plug/lens" in chest2_dump
                and not stack_ids(game.raw("container", *table2, timeout=30)["slots"]),
                chest2_dump)
    game.set(laser2, "minecraft:air")

    # 3. Output through an item pipe to a chest: eight white wires appear intact, nothing left behind.
    table3, pipe3, chest3 = (4, TOP, 8), (5, TOP, 8), (6, TOP, 8)
    game.set(table3, "buildcraftsilicon:assembly_table")
    game.set(pipe3, STONE_PIPE)
    game.set(chest3, "minecraft:chest")
    game.wait(4)
    for item, count in (("minecraft:redstone", 1), ("minecraft:white_dye", 1)):
        filled = game.command(f"bc inv fill {table3[0]} {table3[1]} {table3[2]} center {item} {count}")[0]
        if f"went={count}" not in filled:
            raise SystemExit(f"could not put {item} into {table3}: {filled}")
    game.wait(8)
    game.command(f"bc silicon save {table3[0]} {table3[1]} {table3[2]} buildcraftsilicon:assembly/wire/white")
    game.wait(5)
    save_and_power(game, table3, "buildcraftsilicon:assembly/wire/white", 5_000_000_000)
    pipe_dump = ""
    for _ in range(40):
        game.wait(4)
        pipe_dump = inv_dump(game, chest3)
        if "buildcrafttransport:wire/white" in pipe_dump:
            break
    checks.that("flow: a wire recipe delivered through an item pipe reaches the chest as all eight wires",
                "buildcrafttransport:wire/white" in pipe_dump
                and re.search(r"count:8[,}]", flat_snbt(pipe_dump)) is not None,
                pipe_dump)
    table3_slots = game.raw("container", *table3, timeout=30)["slots"]
    checks.that("flow: the pipe output conserves the recipe count and leaves no input behind",
                not stack_ids(table3_slots) and sum(item_entities(game).values()) == 0,
                (stack_ids(table3_slots), item_entities(game)))
    game.set(pipe3, "minecraft:air")
    game.set(chest3, "minecraft:air")
    game.set(table3, "minecraft:air")

    # 4. Nowhere to go: the same lens output drops as an item entity with the right count.
    table4 = (-4, TOP, 8)
    game.set((table4[0], TOP - 1, table4[2] + 1), "minecraft:stone")
    game.set((table4[0], TOP - 1, table4[2] + 2), "minecraft:stone")
    game.stand(table4[0], TOP, table4[2] + 2)
    game.raw("command", "gamemode survival", timeout=30)
    game.wait(3)
    game.set(table4, "buildcraftsilicon:assembly_table")
    game.wait(3)
    game.command(f"bc inv fill {table4[0]} {table4[1]} {table4[2]} center minecraft:white_stained_glass 1")
    game.wait(8)
    game.command(f"bc silicon save {table4[0]} {table4[1]} {table4[2]} buildcraftsilicon:assembly/lens/regular/white")
    game.wait(5)
    push(game, table4, "up", 500_000_000)
    dropped = {}
    for _ in range(30):
        game.wait(4)
        dropped = item_entities(game)
        if dropped:
            break
    dropped_table = game.raw("container", *table4, timeout=30)["slots"]
    checks.that("flow: with no acceptor the lens drops at the table, once, and the input is consumed",
                dropped == {"buildcraftsilicon:plug/lens": 1}
                and not stack_ids(dropped_table),
                (dropped, stack_ids(dropped_table)))
    return world


def automation(game, checks):
    world = game.new_world("automation")
    source, sink = (-4, TOP, 3), (1, TOP, 3)
    above, below = (-4, TOP + 1, 3), (1, TOP - 1, 3)
    material = "minecraft:white_stained_glass"

    def contents(pos):
        return stack_ids(game.raw("container", *pos, timeout=30)["slots"])

    game.set(source, "buildcraftsilicon:assembly_table")
    game.set(above, "minecraft:hopper[facing=down]")
    game.raw("container", *above, material, 1, timeout=30)
    game.wait(25)
    checks.that("automation: a hopper inserts glass and wakes recipe discovery",
                contents(above) == [] and contents(source) == [(material, 1)]
                and "lens/regular/white:0" in table_state(game, source), inv_dump(game, source))
    game.set(sink, "buildcraftsilicon:assembly_table")
    game.set((-3, TOP, 3), "buildcrafttransport:pipe_holder[kind=wood_item]")
    for column in (-2, -1, 0):
        game.set((column, TOP, 3), STONE_PIPE)
    motor = (-3, TOP, 2)
    place_engine(game, motor, "south")
    for _ in range(80):
        game.wait(10)
        if contents(sink):
            break
    checks.that("automation: a redstone engine drives the wooden pipe from one input grid to another",
                contents(source) == [] and contents(sink) == [(material, 1)]
                and engine_line(game, motor)["pushed"] > 0 and not item_entities(game),
                (contents(source), contents(sink), engine_line(game, motor)))
    game.set(below, "minecraft:hopper[facing=east]")
    game.wait(25)
    checks.that("automation: the lower hopper extracts exactly the real input and clears the preview",
                contents(sink) == [] and contents(below) == [(material, 1)]
                and "entries=[]" in table_state(game, sink), (contents(below), table_state(game, sink)))

    table, chest = (4, TOP, -3), (5, TOP, -3)
    game.stand(4, TOP, 0)
    prepare_table(game, table, chest)
    for slot in range(27):
        game.command(f"item replace block 5 200 -3 container.{slot} with minecraft:stone 64")
    packed = [("minecraft:stone", 64)] * 27
    checks.that("automation: every destination slot is full before crafting", contents(chest) == packed, contents(chest))
    push(game, table, "up", 500_000_000)
    game.wait(5)
    dropped = item_entities(game)
    checks.that("automation: a full chest stays intact and one lens drops after one glass is consumed",
                contents(chest) == packed and not contents(table) and dropped == {"buildcraftsilicon:plug/lens": 1},
                (contents(chest), contents(table), dropped))
    return world


def engine_line(game, pos):
    line = game.command(f"bc engine {pos[0]} {pos[1]} {pos[2]}")[0]
    pushed = re.search(r"pushed=(-?\d+)", line)
    gen = re.search(r"gen=(-?\d+)", line)
    if pushed is None or gen is None:
        raise SystemExit(f"no engine data at {pos}: {line!r}")
    return {"pushed": int(pushed.group(1)), "gen": int(gen.group(1)), "line": line}


def place_engine(game, pos, facing):
    game.set(pos, f"buildcraftcore:engine[type=wood,facing={facing}]")
    game.command(f"data merge block {pos[0]} {pos[1]} {pos[2]} {{Manual:1b}}")
    below = (pos[0], pos[1] - 1, pos[2])
    game.set(below, "minecraft:redstone_block")
    game.wait(2)


def freeze_engine(game, pos):
    game.raw("command", f"bc freeze {pos[0]} {pos[1]} {pos[2]}", timeout=30)
    game.wait(3)


def energy(game, checks):
    world = game.new_world("energy")
    MICRO = 1_000_000

    # 1. One laser, one table and one real redstone engine: the engine's pushed counter, what the
    # laser takes, and what the table receives must be the same microMJ total.
    table = (0, TOP, 0)
    laser = (-2, TOP, 0)
    engine = (-3, TOP, 0)
    blocker = (-1, TOP, 0)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.wait(3)
    filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center minecraft:redstone 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not fill the redstone chipset inputs: {filled}")
    game.wait(10)
    game.command(
        f"bc silicon save {table[0]} {table[1]} {table[2]} buildcraftsilicon:assembly/redstone_chipset")
    game.wait(5)
    target = mj_line(game, table)
    checks.that("energy: the redstone chipset recipe has a 10000 MJ target", target == (0, 10_000_000_000), target)
    game.set(blocker, "minecraft:stone")
    place_engine(game, engine, "east")
    game.set(laser, "buildcraftsilicon:laser[facing=east]")
    game.wait(4)
    first_engine = engine_line(game, engine)
    for _ in range(40):
        game.wait(20)
        first_engine = engine_line(game, engine)
        if first_engine["pushed"] >= 2 * MICRO:
            break
    freeze_engine(game, engine)
    first_frozen = engine_line(game, engine)
    first_laser = parse_laser(game, laser)
    first_table = mj_line(game, table)
    checks.that("energy: one redstone engine pays exactly what the blocked laser stores",
                first_frozen["pushed"] >= MICRO
                and first_laser["battery"] == first_frozen["pushed"]
                and first_laser["target"] is None and first_table == (0, 10_000_000_000),
                (first_engine["line"], first_frozen["line"], first_laser["line"], first_table))
    game.set(blocker, "minecraft:air")
    game.wait(20)
    game.set(blocker, "minecraft:stone")
    game.wait(6)
    first_after_laser = parse_laser(game, laser)
    first_after_table = mj_line(game, table)
    checks.that("energy: the laser's stored energy becomes the table's received energy with nothing lost",
                first_after_laser["battery"] < first_laser["battery"]
                and first_after_table[0] > 0
                and first_after_table[0] + first_after_laser["battery"] == first_frozen["pushed"],
                (first_laser["battery"], first_after_laser["line"], first_after_table))
    for pos in (engine, (engine[0], TOP - 1, engine[2]), laser, table, blocker):
        game.set(pos, "minecraft:air")
    game.wait(5)

    # 2. Four lasers around one table, each fed by its own redstone engine.
    center = (0, TOP, 5)
    chest = (0, TOP - 1, 5)
    rigs = [
        ((center[0] - 2, TOP, center[2]), "east", (center[0] - 3, TOP, center[2]), (center[0] - 1, TOP, center[2])),
        ((center[0] + 2, TOP, center[2]), "west", (center[0] + 3, TOP, center[2]), (center[0] + 1, TOP, center[2])),
        ((center[0], TOP, center[2] - 2), "south", (center[0], TOP, center[2] - 3), (center[0], TOP, center[2] - 1)),
        ((center[0], TOP, center[2] + 2), "north", (center[0], TOP, center[2] + 3), (center[0], TOP, center[2] + 1)),
    ]
    game.set(center, "buildcraftsilicon:assembly_table")
    game.set(chest, "minecraft:chest")
    game.wait(3)
    filled = game.command(f"bc inv fill {center[0]} {center[1]} {center[2]} center minecraft:redstone 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not fill the four-laser table: {filled}")
    game.wait(10)
    game.command(
        f"bc silicon save {center[0]} {center[1]} {center[2]} buildcraftsilicon:assembly/redstone_chipset")
    game.wait(5)
    for laser_pos, facing, _, blocker_pos in rigs:
        game.set(blocker_pos, "minecraft:stone")
        game.set(laser_pos, f"buildcraftsilicon:laser[facing={facing}]")
    for _, facing, engine_pos, _ in rigs:
        place_engine(game, engine_pos, facing)
    game.wait(4)
    for _ in range(40):
        game.wait(20)
        pushed = [engine_line(game, rig[2])["pushed"] for rig in rigs]
        if min(pushed) >= 2 * MICRO:
            break
    for rig in rigs:
        freeze_engine(game, rig[2])
    frozen_engines = [engine_line(game, rig[2]) for rig in rigs]
    blocked_lasers = [parse_laser(game, rig[0]) for rig in rigs]
    center_before = mj_line(game, center)
    sum_paid = sum(entry["pushed"] for entry in frozen_engines)
    sum_laser = sum(entry["battery"] for entry in blocked_lasers)
    checks.that("energy: four engines pay exactly what the four blocked lasers store",
                all(entry["pushed"] >= MICRO for entry in frozen_engines)
                and all(entry["battery"] > 0 and entry["target"] is None for entry in blocked_lasers)
                and sum_laser == sum_paid and center_before == (0, 10_000_000_000),
                ([entry["line"] for entry in frozen_engines], [entry["line"] for entry in blocked_lasers],
                 sum_paid, sum_laser, center_before))
    for rig in rigs:
        game.set(rig[3], "minecraft:air")
    game.wait(30)
    for rig in rigs:
        game.set(rig[3], "minecraft:stone")
    game.wait(6)
    delivered_lasers = [parse_laser(game, rig[0]) for rig in rigs]
    center_after = mj_line(game, center)
    residual = sum(entry["battery"] for entry in delivered_lasers)
    checks.that("energy: the four lasers' deliveries and their remainder add up to the four engines' output",
                center_after[0] > 0 and residual < sum_laser
                and center_after[0] + residual == sum_paid
                and center_after[0] < 10_000_000_000,
                (center_before, center_after, [entry["line"] for entry in delivered_lasers],
                 sum_paid, residual))
    chest_before = stack_ids(game.raw("container", *chest, timeout=30)["slots"])
    checks.that("energy: no recipe finishes before the full 10000 MJ are received", not chest_before, chest_before)
    # Finish the 10 GJ baseline directly into the table and check the total and the output.
    remaining = 10_000_000_000 - center_after[0]
    direct = 0
    while remaining > 0:
        amount = min(remaining, 2_000_000_000)
        reply = push(game, center, "up", amount)
        if reply.get("accepted") != amount:
            raise SystemExit(f"the table refused {amount} of the remaining {remaining}: {reply}")
        direct += reply["accepted"]
        remaining -= amount
    baseline = center_after[0] + direct
    wait_chest(game, chest, "buildcraftsilicon:redstone_chipset")
    chest_dump = inv_dump(game, chest)
    center_done = table_state(game, center)
    checks.that("energy: the redstone chipset completes exactly at the 10000 MJ baseline",
                baseline == 10_000_000_000
                and "buildcraftsilicon:redstone_chipset/red" in chest_dump
                and "power=0" in center_done and "target=0" in center_done,
                (center_after, direct, baseline, chest_dump, center_done))
    for rig in rigs:
        for pos in (rig[0], rig[2], (rig[2][0], TOP - 1, rig[2][2]), rig[3]):
            game.set(pos, "minecraft:air")
    return world


def statement_show(game, pos):
    line = game.command(f"bc statement show {pos[0]} {pos[1]} {pos[2]}")[0]
    found = {
        key: int(value)
        for key, value in re.findall(r"(control|work|on)=(\d+)", line)
    }
    found["line"] = line
    return found


def work(game, checks):
    world = game.new_world("work")
    table = (0, TOP, 0)
    demo = (1, TOP, 0)
    lamp = (1, TOP, 1)
    game.set(table, "buildcraftsilicon:assembly_table")
    game.set(demo, "buildcraftlib:statement_demo")
    game.set(lamp, "minecraft:redstone_lamp")
    game.wait(4)
    filled = game.command(f"bc inv fill {table[0]} {table[1]} {table[2]} center minecraft:redstone 1")[0]
    if "went=1" not in filled:
        raise SystemExit(f"could not put redstone into the table: {filled}")
    game.wait(8)
    game.command(
        f"bc silicon save {table[0]} {table[1]} {table[2]} buildcraftsilicon:assembly/redstone_chipset")
    game.wait(6)
    run_state = table_state(game, table)
    checks.that("work: the table reports work while its selected recipe has a target",
                "target=10000000000" in run_state and "redstone_chipset:3" in run_state, run_state)
    sources = game.command(f"bc statement sources {demo[0]} {demo[1]} {demo[2]}")[0]
    checks.that("work: the neighbour's statement sources list the work triggers on the table's face",
                "buildcraft:work.scheduled@west" in sources and "buildcraft:work.done@west" in sources,
                sources)
    game.command(
        f"bc statement set {demo[0]} {demo[1]} {demo[2]} trigger 0 west buildcraft:work.scheduled")
    game.command(
        f"bc statement set {demo[0]} {demo[1]} {demo[2]} action 0 south buildcraft:redstone.output")
    game.wait(6)
    scheduled = statement_show(game, demo)
    lamp_on = game.block(lamp)
    checks.that("work: work.scheduled turns the gate action on and lights the lamp while the table has a target",
                scheduled["on"] == 1 and "lit=true" in lamp_on, (scheduled["line"], lamp_on))
    game.command(f"bc inv empty {table[0]} {table[1]} {table[2]}")
    game.wait(8)
    idle_state = table_state(game, table)
    game.command(
        f"bc statement set {demo[0]} {demo[1]} {demo[2]} trigger 0 west buildcraft:work.done")
    game.wait(6)
    done = statement_show(game, demo)
    lamp_done = game.block(lamp)
    game.command(
        f"bc statement set {demo[0]} {demo[1]} {demo[2]} trigger 0 west buildcraft:work.scheduled")
    game.wait(6)
    idle_scheduled = statement_show(game, demo)
    lamp_idle = game.block(lamp)
    checks.that("work: when the table's target clears, work.done turns on and work.scheduled turns off",
                "target=0" in idle_state and done["on"] == 1 and "lit=true" in lamp_done
                and idle_scheduled["on"] == 0 and "lit=false" in lamp_idle,
                (idle_state, done["line"], lamp_done, idle_scheduled["line"], lamp_idle))
    return world


def profile_cost(profile):
    """Server-side mod callback milliseconds and the report's ticks: total_ms / ticks."""
    found = re.search(r"ticks=(\d+)", profile)
    ticks = int(found.group(1)) if found else 0
    server = {
        "level_tick_post", "block_entity_tick", "block_entity_update_tag", "contents_changed",
        "block_changed", "payload", "block_entity_on_load", "neighbor_changed", "level_save",
        "level_unload", "chunk_unload",
        "entity_tick_listened", "entity_tick_pre", "mob_despawn", "entity_join_level", "entity_leave_level",
    }
    hooks = {}
    for hook, calls, total in re.findall(r"([a-z_]+) calls=(\d+) total_ms=([\d.]+)", profile):
        if hook in server:
            hooks[hook] = {"calls": int(calls), "total_ms": float(total)}
    total = sum(entry["total_ms"] for entry in hooks.values())
    return {"ticks": ticks, "total_ms": total, "ms_per_tick": total / ticks if ticks else float("inf"),
            "hooks": hooks, "profile": profile}


def median(values):
    ordered = sorted(values)
    middle = len(ordered) // 2
    if len(ordered) % 2:
        return ordered[middle]
    return (ordered[middle - 1] + ordered[middle]) / 2


def perf(game, checks):
    world = game.new_world("perf")
    for rule in ("random_tick_speed 0", "advance_weather false", "fire_spread_radius_around_player 0"):
        answer = game.command(f"gamerule minecraft:{rule}")
        if "Incorrect argument" in " ".join(answer):
            raise SystemExit(f"invalid performance fixture rule {rule}: {answer}")
    game.command("weather clear 1000000")
    game.raw("options-set", "renderDistance", 8, timeout=20)
    game.raw("fill", -16, TOP - 1, -16, 40, TOP - 1, 40, "minecraft:stone", timeout=120)
    game.raw("fill", -16, TOP, -16, 40, TOP + 10, 40, "minecraft:air", timeout=120)
    # A fresh world keeps the animals its chunks generated with; their entity and mob_despawn hooks
    # swung the totals from run to run (2870 vs 1190 mob_despawn calls), so the fixture has none.
    game.command("kill @e[type=!minecraft:player]")
    game.wait(4)

    tables = [(x * 8, TOP, z * 8) for x in range(4) for z in range(4)]
    rigs = []
    facing_for = {"west": "east", "east": "west", "north": "south", "south": "north"}
    offsets = [((-2, 0), "east", "west"), ((2, 0), "west", "east"),
               ((0, -2), "south", "north"), ((0, 2), "north", "south")]
    for table in tables:
        game.set(table, "buildcraftsilicon:assembly_table")
    game.wait(4)
    for table in tables:
        filled = game.command(
            f"bc inv fill {table[0]} {table[1]} {table[2]} center minecraft:redstone_block 1")[0]
        if "went=1" not in filled:
            raise SystemExit(f"could not fill the perf table at {table}: {filled}")
    game.wait(16)
    for table in tables:
        saved = game.command(
            f"bc silicon save {table[0]} {table[1]} {table[2]} buildcraftsilicon:assembly/redstone_crystal")[0]
        if "saved" not in saved:
            raise SystemExit(f"could not save the perf recipe at {table}: {saved}")
    game.wait(16)
    for table in tables:
        for (dx, dz), facing, _ in offsets:
            rigs.append(((table[0] + dx, TOP, table[2] + dz), facing, table))
    for laser_pos, facing, _ in rigs:
        game.set(laser_pos, f"buildcraftsilicon:laser[facing={facing}]")
    game.wait(15)
    targets_ok = True
    target_detail = []
    for laser_pos, _, table in rigs:
        state = parse_laser(game, laser_pos)
        if state["target"] != table:
            targets_ok = False
            target_detail.append((laser_pos, table, state["line"]))
    checks.that("perf: all 64 lasers target their sixteen tables", targets_ok, target_detail[:4])

    def top_up():
        for laser_pos, _, _ in rigs:
            reply = push(game, laser_pos, "up", 1_024_000_000)
            if reply.get("after") != 1_024_000_000 or reply.get("accepted", 0) <= 0:
                raise SystemExit(f"laser at {laser_pos} did not discharge and refill: {reply}")
        game.wait(4)

    def server_windows(label, count, ticks, wait_ticks):
        windows = []
        for index in range(count):
            if label == "full":
                top_up()
                before = [mj_line(game, table)[0] for table in tables]
            game.command(f"bc perf {ticks}")
            game.wait(wait_ticks)
            profile = game.command("bc perf")[0]
            cost = profile_cost(profile)
            if cost["ticks"] != ticks or "level_tick_post" not in cost["hooks"] or "running=false" not in profile:
                raise SystemExit(f"incomplete {label} profile: {profile}")
            cost["window"] = index + 1
            if label == "full":
                after = [mj_line(game, table)[0] for table in tables]
                increments = [end - start for start, end in zip(before, after)]
                states = [parse_laser(game, pos) for pos, _, _ in rigs]
                working = sum(state["target"] == table and 0 < state["battery"] < 1_024_000_000
                              and state["render"] > 0 for state, (_, _, table) in zip(states, rigs))
                cost.update(table_increments=increments, working_lasers=working)
                checks.that(f"perf: full window {index + 1} keeps 64 lasers firing and all 16 tables advancing",
                            working == 64 and min(increments) > 0 and max(after) < 100_000_000_000,
                            (working, increments))
            windows.append(cost)
        return windows

    top_up()
    game.wait(8)
    active_tables = [mj_line(game, table) for table in tables]
    checks.that("perf: sixteen tables are receiving energy under full load",
                all(power > 0 and cap == 100_000_000_000 for power, cap in active_tables), active_tables[:4])

    # 64 beams on screen at once, then frame time in three windows.
    game.command("gamemode spectator")
    game.wait(3)
    game.raw("key", "f1", "tap", timeout=30)
    game.raw("tp", 12.5, TOP + 12, 34.5, timeout=30)
    game.wait(6)
    game.look_at([12.5, TOP + 0.5, 12.5])
    game.wait(20)
    top_up()
    game.shot("perf-64-beams.png")
    beam_counts = beam_pixels(EVIDENCE / "perf-64-beams.png")
    checks.that("perf: the sixty-four lasers draw visible beams in the one view",
                sum(beam_counts.values()) > 50, beam_counts)
    frames = []
    for index in range(3):
        reply = game.raw("bench", 2, "raw", timeout=90)
        frames.append({
            "window": index + 1,
            "frame_p50_ms": reply.get("p50_ms"),
            "frame_p95_ms": reply.get("p95_ms"),
            "frame_p99_ms": reply.get("p99_ms"),
            "frame_max_ms": reply.get("max_ms"),
        })
        top_up()
        game.wait(6)

    game.raw("command", "gamemode creative", timeout=30)
    game.wait(3)
    full_windows = server_windows("full", 3, 70, 75)
    full_median = median([entry["ms_per_tick"] for entry in full_windows])
    checks.that("perf: 64 lasers and 16 tables full load cost at most 2 ms/tick (median of three total_ms/ticks windows)",
                all(entry["ticks"] > 0 for entry in full_windows) and full_median <= 2.0,
                [{"window": entry["window"], "ticks": entry["ticks"], "total_ms": entry["total_ms"],
                  "ms_per_tick": entry["ms_per_tick"]} for entry in full_windows])

    # Idle: clear the tables' inputs and replace the lasers, so all eighty machines have no
    # target and no stored energy.
    for table in tables:
        game.command(f"bc inv empty {table[0]} {table[1]} {table[2]}")
    game.wait(12)
    for laser_pos, facing, _ in rigs:
        game.set(laser_pos, "minecraft:air")
    game.wait(4)
    idle_windows = []
    positions = [pos for pos, _, _ in rigs] + tables
    for window in range(1, 4):
        if window > 1:
            for table in tables:
                game.set(table, "buildcraftsilicon:assembly_table")
        for laser_pos, facing, _ in rigs:
            game.set(laser_pos, f"buildcraftsilicon:laser[facing={facing}]")
        game.wait(20)
        idle_tables = [table_state(game, table) for table in tables]
        idle_lasers = [parse_laser(game, rig[0]) for rig in rigs]
        checks.that(f"perf: idle window {window} has sixteen targetless tables and sixty-four empty lasers",
                    all("power=0 target=0" in state for state in idle_tables)
                    and all(entry["battery"] == 0 and entry["target"] is None for entry in idle_lasers),
                    (idle_tables[:2], idle_lasers[:2]))
        idle = server_windows("idle", 1, 100, 105)[0]
        for pos in positions:
            game.set(pos, "minecraft:air")
        game.wait(20)
        occupied = [pos for pos in positions if game.block(pos) != "minecraft:air"]
        checks.that(f"perf: baseline {window} has all eighty machines removed", not occupied, occupied)
        baseline = server_windows("baseline", 1, 100, 105)[0]
        baseline["window"] = window
        delta = idle["ms_per_tick"] - baseline["ms_per_tick"]
        idle.update(window=window, baseline=baseline, delta_ms_per_tick=delta)
        idle_windows.append(idle)
        game.say(f"    idle {window}: {idle['ms_per_tick']:.4f} - {baseline['ms_per_tick']:.4f} = {delta:.4f} ms/tick")
    idle_median = median([entry["delta_ms_per_tick"] for entry in idle_windows])
    checks.that("perf: median idle cost above paired empty baselines is at most 0.1 ms/tick",
                idle_median <= 0.1,
                [(entry["ms_per_tick"], entry["baseline"]["ms_per_tick"], entry["delta_ms_per_tick"])
                 for entry in idle_windows])
    frame_median = median([entry["frame_p95_ms"] for entry in frames])
    checks.that("perf: 64 beams on screen keep frame p95 at or under 5 ms (median of three windows)",
                all(entry["frame_p95_ms"] is not None for entry in frames) and frame_median <= 5.0,
                frames)
    evidence = {
        "full": full_windows,
        "full_median_ms_per_tick": full_median,
        "idle": idle_windows,
        "idle_median_ms_per_tick": median([entry["ms_per_tick"] for entry in idle_windows]),
        "idle_delta_median_ms_per_tick": idle_median,
        "frames": frames,
        "frame_median_p95_ms": frame_median,
        "beam_pixels": beam_counts,
        "load": game.load() if hasattr(game, "load") else None,
    }
    (EVIDENCE / "perf.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n")
    game.say(
        f"    perf full median {full_median:.4f} ms/tick, idle delta median {idle_median:.4f} ms/tick, "
        f"frame p95 median {frame_median:.2f} ms")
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
        if "products" in parts:
            products(game, checks)
        if "persist" in parts:
            persist(game, checks)
        if "flow" in parts:
            flow(game, checks)
        if "automation" in parts:
            automation(game, checks)
        if "energy" in parts:
            energy(game, checks)
        if "work" in parts:
            work(game, checks)
        if "perf" in parts:
            perf(game, checks)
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
