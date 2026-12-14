#!/usr/bin/env python3
"""Work package 06 (MJ commons and conversion) in a real client, over the control socket.

  rate     a dynamo eats MJ at its gear rate and makes 10 FE a MJ; a full buffer burns nothing;
           unpowered it leaks 1 FE a tick; its heat stops at 200 °C without exploding
  convert  the converter's two readings through MJ and FE, whole FE only: a partial push, a full
           buffer, a simulated push and an aborted transaction leave both sides unchanged
  ui       the dynamo menu beside ui-baseline/bcce/dynamo_mj at 1280x720 and GUI scale 2; one gear
           a slot; the FE bar and the ledgers
  persist  set the machines' numbers and a gear, quit to the title, start a new client process and
           enter the world again: the numbers and the gear are the same
  perf     50 dynamos and 50 converters working at once: mspt and the mod hooks' own profile
  ic2      the IC2 Horizon build in this tree as an endpoint: the `ENERGY` handler it answers takes
           FE; whether a BatBox or a cable talks to the converter is recorded as not verified

  taskset -c 0-3,8-9 python3 -B tests/wp06.py [--task wp06] [--only rate,convert,ui,persist,perf,ic2]

The package is built first (./scripts/build.sh wp06). Every part but `persist` gets a new world;
the worlds are deleted at the end. Screenshots, comparisons, raw numbers and every command with its
reply go to evidence/wp06/. The exit code is 1 when a check fails. The client is started here and
stopped by its own pid, never by name.
"""
import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp06"
BASELINE = ROOT.parent / "ui-baseline" / "bcce" / "dynamo_mj"
PANEL_TEXTURE = ROOT / "assets/buildcraftenergy/textures/gui/mj_dynamo_gui.png"
DYNAMO = "buildcraftenergy:mj_dynamo"
CONVERTER = "buildcraftcompat:mj_converter"
IRON = "buildcraftcore:gears/gear_iron"
GOLD = "buildcraftcore:gears/gear_gold"
TOP = 200
MICRO = 1_000_000
MICRO_PER_FE = 100_000
MAX_FE = 10_000
MAX_MJ = 1_000 * MICRO
SOCKET_ERRORS = (ControlError, OSError, ValueError)
PARTS = ("rate", "convert", "ui", "persist", "perf", "ic2")
# Where this run's part of evidence/wp06/client.log begins.
LOG_FROM = 0


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None
        self.window = (1280, 720)
        self.px = 2
        self._origin = [232.0, 91.0]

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
        if not lines and not text.startswith("gamerule"):
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def start(self, window=(1280, 720), scale=2):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
        self.window, self.px = window, scale
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + [f"guiScale:{scale}"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH=str(window[0]), BC_HEIGHT=str(window[1]), BC_CLIENT_CPUS=os.environ.get("BC_CLIENT_CPUS", "0-3,8-9")),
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

    def quit(self):
        if not self.running():
            return
        try:
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(60)
        self.stop()

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
            self.output = None

    def wait_gone(self, seconds):
        try:
            self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(10)

    def status(self):
        return self.raw("status", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp06-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=90)
        self.hdb_loaded(300)
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        no_toasts(self)
        self.raw("fill", -12, TOP - 1, -12, 20, TOP - 1, 20, "minecraft:stone", timeout=60)
        self.raw("fill", -12, TOP, -12, 20, TOP + 14, 20, "minecraft:air", timeout=60)
        self.command("time set 6000")
        self.stand(0, TOP, 0)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=90)
        self.hdb_loaded(300)
        self.wait(10)
        self.stand(0, TOP, 0)

    def hdb_loaded(self, timeout):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                if self.in_world():
                    return
            except SOCKET_ERRORS:
                pass
            time.sleep(0.2)
        raise SystemExit("the world did not load in time")

    def stand(self, x, y, z):
        position = None
        for _ in range(5):
            self.raw("tp", x + 0.5, y, z + 0.5, timeout=30)
            self.wait(2)
            position = self.status()["player"]["position"]
            if abs(position[0] - x - 0.5) < 0.6 and abs(position[2] - z - 0.5) < 0.6 and abs(position[1] - y) < 1.6:
                self.raw("look", 0, 20, timeout=30)
                return
            self.raw("tp", x + 0.5, y + 30, z + 0.5, timeout=30)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def wait(self, ticks):
        return self.raw("wait", ticks, timeout=ticks / 20 + 60).get("ticks", ticks)

    def set(self, pos, state):
        self.raw("setblock", *pos, state, timeout=30)
        for _ in range(60):
            if self.block(*pos).startswith(state.split("[")[0]):
                return
            self.wait(1)
        raise SystemExit(f"{pos} did not become {state}: {self.block(*pos)}")

    def block(self, x, y, z):
        return self.raw("getblock", x, y, z, timeout=30)["block"]

    def screen(self):
        return self.status()["screen"]

    def menu_open(self):
        return self.screen() not in (None, "none", "playing")

    def open_menu(self, pos, face="south"):
        self.raw("tp", pos[0] + 0.5, pos[1] + 1, pos[2] + 2.5, timeout=30)
        self.wait(2)
        self.raw("look", 180, 20, timeout=30)
        for _ in range(4):
            self.raw("interact", *pos, face, "--hold", 0.3, timeout=30)
            self.wait(3)
            if self.menu_open():
                self.wait(3)
                return True
        return False

    def ui(self):
        return {widget["id"]: widget for widget in self.raw("ui", timeout=30)["widgets"]}

    def origin(self, first_slot):
        bounds = self.ui()["slot-300"]["bounds"]
        return [bounds[0] - first_slot[0], bounds[1] - first_slot[1]]

    def at(self, offset, dx=0.5, dy=0.5):
        x, y, w, h = offset if len(offset) == 4 else (offset[0], offset[1], 0, 0)
        return [round(self._origin[0] + x + w * dx), round(self._origin[1] + y + h * dy)]

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 15
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.25)
        return path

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

    def slot300(self):
        return (self.ui().get("slot-300") or {}).get("stack")

    def carried(self):
        return self.raw("menu", timeout=30)["carried"]

    def items(self, pos):
        return self.raw("container", *pos, timeout=30)["slots"]

    def nbt(self, pos):
        return self.raw("command", f"data get block {pos[0]} {pos[1]} {pos[2]}", timeout=30)["chat"]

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

    def delete_worlds(self):
        self.title()
        try:
            worlds = self.raw("worlds", timeout=30)["worlds"]
        except SOCKET_ERRORS:
            return
        for world in worlds:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp06-"):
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

    def note(self, text):
        self.notes.append(text)
        self.game.say(f"NOTE {text}")

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def no_toasts(game):
    try:
        game.raw("command", "recipe give @s *", timeout=30)
    except SOCKET_ERRORS:
        pass


def parse(text, pattern, name):
    found = re.search(pattern, text)
    if not found:
        raise SystemExit(f"{name} not in {text!r}")
    return found.group(1)


def dynamo(game, pos):
    line = game.command(f"bc dynamo {pos[0]} {pos[1]} {pos[2]}")[0]
    found = dict(re.findall(r"(\w+)=([^\s]+)", line))
    stage = found.get("stage", "")
    found["stage"] = stage.removeprefix("Some(").removesuffix(")")
    for key in ("mj", "fe", "rate", "fe_rate", "output", "ticks"):
        found[key] = int(found[key])
    found["heat"] = float(found["heat"])
    found["progress"] = float(found["progress"])
    found["pumping"] = found["pumping"] == "true"
    found["powered"] = found["powered"] == "true"
    return found


def mj_line(game, pos):
    line = game.command(f"bc mj {pos[0]} {pos[1]} {pos[2]}")[0]
    found = {key: (int(a), int(b)) for key, a, b in re.findall(r"(mj|fe)=(\d+)/(\d+)", line)}
    return found


def push(game, pos, side, amount, what="push"):
    line = game.command(f"bc mj {what} {pos[0]} {pos[1]} {pos[2]} {side} {amount}")[0]
    return {key: int(value) for key, value in re.findall(r"(\w+)=(-?\d+)", line)}


def ui_compare(tag, horizon, rect=(0, 0, 176, 177), extents=(22, 5, 24, 0)):
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(BASELINE / "empty-window.png"), str(horizon),
               str(EVIDENCE / f"{tag}-compare.png"), "--baseline-screen", str(BASELINE),
               "--current-body", "232", "91", "176", "177",
               "--extents", *(str(value) for value in extents),
               "--metrics", str(metrics), "--diff", str(EVIDENCE / f"{tag}-diff.png"),
               "--mask", str(PANEL_TEXTURE), "--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"][0]


def rate(game, checks):
    game.new_world("rate")
    dyn = (3, TOP, 2)
    conv = (3, TOP + 1, 2)
    game.set(conv, CONVERTER)
    # Place one by its item: an empty hand is not needed, and BCCE turns a new dynamo to its
    # first receiver, which is the converter above it.
    game.raw("give", DYNAMO, 1, timeout=30)
    game.stand(4, TOP, 2)
    game.raw("look", 90, 45, timeout=30)
    placed = False
    for _ in range(5):
        try:
            game.raw("place", *dyn, "--item", DYNAMO, timeout=30)
            placed = True
            break
        except ControlError:
            game.wait(10)
    state = game.block(*dyn)
    checks.that("rate: the dynamo item places a dynamo facing the converter", placed and "facing=up" in state, state)
    if not placed:
        game.set(dyn, f"{DYNAMO}[facing=up]")
    # Beside the dynamo, not in the spot the player stands on.
    redstone = (3, TOP, 3)
    game.set(redstone, "minecraft:redstone_block")
    game.set(redstone, "minecraft:air")
    game.command(f"bc mj set {dyn[0]} {dyn[1]} {dyn[2]} {100 * MICRO}")
    before = mj_line(game, conv)
    d0 = dynamo(game, dyn)
    game.set(redstone, "minecraft:redstone_block")
    game.wait(5)
    live = dynamo(game, dyn)
    checks.that("rate: with power the dynamo burns 4 MJ a tick", live["rate"] == 4 * MICRO and live["fe_rate"] == 40, live)
    checks.that("rate: a burn tick makes 40 FE", live["mj"] > 0 and live["output"] == 40, live)
    game.wait(60)
    after = mj_line(game, conv)
    d1 = dynamo(game, dyn)
    burned = d0["mj"] - d1["mj"]
    gained = after["fe"][0] - before["fe"][0]
    checks.that("rate: 100 MJ became 1000 FE (10 FE to the MJ)", burned == 100 * MICRO and gained == 1000, (burned, gained, d1))
    checks.that("rate: the battery is empty, the converter exactly full of what it made",
                d1["mj"] == 0 and after["fe"][0] == gained, (d1, after))
    # `neighborChanged`: the receiver moves from the top to the west side and the dynamo follows it;
    # turned by a wrench it stays (checked in wp01's way, through the saved flag).
    west = (dyn[0] - 1, dyn[1], dyn[2])
    game.set(conv, "minecraft:air")
    game.set(west, CONVERTER)
    game.wait(3)
    checks.that("rate: a receiver put beside an unaimed dynamo turns it there", "facing=west" in game.block(*dyn), game.block(*dyn))
    game.command(f"data merge block {dyn[0]} {dyn[1]} {dyn[2]} {{Manual:1b}}")
    game.set(west, "minecraft:air")
    game.set(conv, CONVERTER)
    game.wait(3)
    checks.that("rate: an aimed dynamo is not turned by a neighbour", "facing=west" in game.block(*dyn), game.block(*dyn))
    game.command(f"data merge block {dyn[0]} {dyn[1]} {dyn[2]} {{Manual:0b}}")
    # Full buffer and nowhere to push it: no burn. (With a receiver that has room the buffer is
    # pushed out before `burn` asks, exactly as BCCE's `sendPower` then `burn` does.)
    game.set(conv, "minecraft:air")
    game.command(f"bc mj fe {dyn[0]} {dyn[1]} {dyn[2]} {MAX_FE}")
    game.command(f"bc mj set {dyn[0]} {dyn[1]} {dyn[2]} {100 * MICRO}")
    game.wait(15)
    full = dynamo(game, dyn)
    checks.that("rate: a full FE buffer burns no MJ", full["mj"] == 100 * MICRO and full["output"] == 0
                and full["fe"] == MAX_FE, full)
    # Gear rates.
    game.command(f"data merge block {dyn[0]} {dyn[1]} {dyn[2]} {{Items:[{{Slot:0b,id:\"{IRON}\",count:1}}]}}")
    game.wait(3)
    iron = dynamo(game, dyn)
    checks.that("rate: one iron gear makes 6 MJ/t, 60 FE/t", iron["rate"] == 6 * MICRO and iron["fe_rate"] == 60, iron)
    items = ",".join(f'{{Slot:{slot}b,id:"{GOLD}",count:1}}' for slot in range(4))
    game.command(f"data merge block {dyn[0]} {dyn[1]} {dyn[2]} {{Items:[{items}]}}")
    game.wait(3)
    gold = dynamo(game, dyn)
    checks.that("rate: four gold gears make 16 MJ/t, 160 FE/t", gold["rate"] == 16 * MICRO and gold["fe_rate"] == 160, gold)
    # Unpowered leak: exactly one FE a tick, measured by the dynamo's own tick counter.
    game.set(redstone, "minecraft:air")
    game.command(f"bc mj set {dyn[0]} {dyn[1]} {dyn[2]} 0")
    game.command(f"bc mj fe {dyn[0]} {dyn[1]} {dyn[2]} 500")
    game.wait(3)
    leak0 = dynamo(game, dyn)
    game.wait(40)
    leak1 = dynamo(game, dyn)
    checks.that("rate: unpowered, it leaks one FE a tick",
                leak0["fe"] - leak1["fe"] == leak1["ticks"] - leak0["ticks"] > 0,
                (leak0["fe"], leak1["fe"], leak0["ticks"], leak1["ticks"]))
    # Heat: capped at 200 °C, red, and no explosion (BCCE's dynamo never overheats).
    game.command(f"data merge block {dyn[0]} {dyn[1]} {dyn[2]} {{heat:199.99d,Items:[]}}")
    game.command(f"bc mj set {dyn[0]} {dyn[1]} {dyn[2]} {100 * MICRO}")
    game.command(f"bc mj fe {dyn[0]} {dyn[1]} {dyn[2]} 0")
    game.set(redstone, "minecraft:redstone_block")
    game.wait(8)
    hot = dynamo(game, dyn)
    checks.that("rate: heat stops at 200 °C, red, never overheated", 199.9 <= hot["heat"] <= 200.0 and hot["stage"] == "Red", hot)
    checks.that("rate: the dynamo did not explode", game.block(*dyn).startswith(DYNAMO), game.block(*dyn))
    return game.worlds[-1]


def convert(game, checks):
    game.new_world("convert")
    pos = (0, TOP, 0)
    game.set(pos, CONVERTER)
    game.command(f"bc mj fe {pos[0]} {pos[1]} {pos[2]} 0")
    game.command(f"bc mj set {pos[0]} {pos[1]} {pos[2]} 0")
    # A push of 0.15 MJ takes exactly one whole FE (0.1 MJ); the 0.05 stays in the source.
    pushed = push(game, pos, "down", 150_000)
    after = mj_line(game, pos)
    checks.that("convert: MJ in takes whole FE only (0.15 MJ -> 0.1 MJ, 1 FE)",
                pushed.get("accepted") == MICRO_PER_FE and after["fe"][0] == 1 and after["mj"][0] == MICRO_PER_FE,
                (pushed, after))
    pushed = push(game, pos, "down", 50_000)
    after = mj_line(game, pos)
    checks.that("convert: a fraction below one FE is not taken", pushed.get("accepted") == 0 and after["fe"][0] == 1,
                (pushed, after))
    # A full buffer takes nothing.
    game.command(f"bc mj fe {pos[0]} {pos[1]} {pos[2]} {MAX_FE}")
    pushed = push(game, pos, "down", MICRO)
    checks.that("convert: a full buffer takes nothing", pushed.get("accepted") == 0 and mj_line(game, pos)["fe"][0] == MAX_FE,
                pushed)
    # A simulated push changes nothing.
    game.command(f"bc mj fe {pos[0]} {pos[1]} {pos[2]} 1000")
    offered = push(game, pos, "down", 250_000, "offer")
    checks.that("convert: a simulated push reports 2 FE and changes nothing",
                offered.get("accepted") == 2 * MICRO_PER_FE and offered.get("before") == offered.get("after")
                and mj_line(game, pos)["fe"][0] == 1000, offered)
    # An aborted transaction changes nothing either.
    aborted = push(game, pos, "down", MICRO, "txn")
    checks.that("convert: an aborted transaction reports the push and changes nothing",
                aborted.get("accepted") == MICRO and aborted.get("before") == aborted.get("after")
                and mj_line(game, pos)["fe"][0] == 1000, aborted)
    # MJ out: 0.15 MJ asks for 1 FE; the rest never leaves.
    pulled = push(game, pos, "down", 150_000, "pull")
    checks.that("convert: MJ out gives whole FE only (150000 asked, 100000 moved)",
                pulled.get("moved") == MICRO_PER_FE and mj_line(game, pos)["fe"][0] == 999, pulled)
    # FE in then MJ out: ten FE in are readable as one MJ, and one FE comes back out (0.1 MJ).
    game.command(f"bc mj fe {pos[0]} {pos[1]} {pos[2]} 1000")
    fe_in = game.command(f"bc mj push-fe {pos[0]} {pos[1]} {pos[2]} north 10")[0]
    moved_in = int(re.search(r"moved=(\d+)", fe_in).group(1))
    readable = mj_line(game, pos)
    pulled = push(game, pos, "north", MICRO_PER_FE, "pull")
    after = mj_line(game, pos)
    checks.that("convert: FE in is MJ out (10 FE in read as 1 MJ, 1 FE out, 1009 left)",
                moved_in == 10 and readable["mj"][0] == 1010 * MICRO_PER_FE
                and pulled.get("moved") == MICRO_PER_FE and after["fe"][0] == 1009,
                (fe_in, readable, pulled, after))
    # One FE of room: a 1 MJ push takes one FE.
    game.command(f"bc mj fe {pos[0]} {pos[1]} {pos[2]} 9999")
    pushed = push(game, pos, "down", MICRO)
    after = mj_line(game, pos)
    checks.that("convert: a target with one FE of room takes one FE of the MJ push",
                pushed.get("accepted") == MICRO_PER_FE and after["fe"][0] == MAX_FE, (pushed, after))
    return game.worlds[-1]


def open_dynamo(game, dyn):
    if not game.open_menu(dyn):
        return False
    game._origin = game.origin((44, 44))
    return True


def ui(game, checks):
    game.new_world("ui")
    dyn = (3, TOP, 2)
    game.set(dyn, f"{DYNAMO}[facing=up]")
    game.set((3, TOP + 1, 2), CONVERTER)
    game.command(f"bc mj set {dyn[0]} {dyn[1]} {dyn[2]} {50 * MICRO}")
    if not open_dynamo(game, dyn):
        checks.that("ui: a right click opens the dynamo menu", False, game.screen())
        return game.worlds[-1]
    checks.that("ui: a right click opens the dynamo menu", True, game.screen())
    origin = game.origin((44, 44))
    checks.that("ui: the panel is at (232, 91) at 1280x720, GUI scale 2", origin == [232.0, 91.0], origin)
    empty = game.shot("ui-empty.png")
    panel = ui_compare("ui-panel", empty, extents=(22, 5, 24, 0))
    checks.that("ui: the empty panel matches the baseline (>= 0.97 exact)",
                panel["pixel_match"] >= 0.97 and panel["within_8"] >= 0.99, panel)
    # One gear a slot, placed as a player does.
    game.command("clear @s")
    game.raw("give", IRON, 2, timeout=30)
    game.wait(10)
    game.raw("click-slot", 0, timeout=30)
    game.wait(2)
    game.click((44, 44, 16, 16))
    game.wait(6)
    first = game.slot300()
    checks.that("ui: a click puts one gear in the first upgrade slot", first is not None and first["count"] == 1 and first["item"] == IRON, first)
    game.click((44, 44, 16, 16))
    game.wait(6)
    second = game.slot300()
    carried = game.carried()
    checks.that("ui: the slot takes only one gear", second is not None and second["count"] == 1
                and carried is not None and carried["count"] == 1, (second, carried))
    game.command(f"bc mj fe {dyn[0]} {dyn[1]} {dyn[2]} 5000")
    game.wait(3)
    seen = dynamo(game, dyn)
    charged = game.shot("ui-charged.png")
    # The battery's inside is 6 by 60 at (139, 18): half full, only its lower half changed.
    with Image.open(empty) as before, Image.open(charged) as after:
        share = []
        for top in (18, 49):
            box = tuple(round(v * 2) for v in (232 + 139, 91 + top, 232 + 145, 91 + top + 29))
            difference = ImageChops.difference(before.convert("RGB").crop(box), after.convert("RGB").crop(box)).convert("L")
            share.append(sum(value > 8 for value in difference.getdata()) / (difference.width * difference.height))
    checks.that("ui: 5000 FE fills the lower half of the FE bar and not the upper", share[0] == 0 and share[1] > 0.95, share)
    checks.that("ui: the menu's server copy shows the gear and the FE buffer",
                seen["rate"] == 6 * MICRO and 4990 <= seen["fe"] <= 5000, seen)
    # The power ledger's tab is the second of the right stack, then the help ledger on the left.
    game.away()
    game.wait(5)
    game.click((187, 46), dx=0.4, dy=0.5)
    game.wait(8)
    game.shot("ui-power-ledger.png")
    # The owner's ledger, the first tab of the same right-hand stack: a picture of the name the
    # deferred claim wrote; its text is not a host widget, so this is evidence, not an assertion.
    game.click((187, 15), dx=0.4, dy=0.5)
    game.wait(8)
    game.shot("ui-owner-ledger.png")
    game.click((-11, 15), dx=0.4, dy=0.5)
    game.wait(8)
    game.shot("ui-help-ledger.png")
    return game.worlds[-1]


def persist(game, checks, world):
    game.title()
    game.open_world(world)
    dyn = (3, TOP, 2)
    conv = (3, TOP + 1, 2)
    # The UI part left a gear in slot 0 and 5000 FE; make the numbers exact and stop the burn.
    game.command(f"bc mj fe {dyn[0]} {dyn[1]} {dyn[2]} 0")
    game.command(f"bc mj set {dyn[0]} {dyn[1]} {dyn[2]} {50 * MICRO}")
    game.command(f"bc mj fe {conv[0]} {conv[1]} {conv[2]} 1234")
    game.set((3, TOP - 1, 2), "minecraft:stone")
    before = dynamo(game, dyn)
    before_conv = mj_line(game, conv)
    game.title()
    game.stop()
    game.start()
    game.open_world(world)
    after = dynamo(game, dyn)
    after_conv = mj_line(game, conv)
    checks.that("persist: the dynamo's MJ and gear survive a new client process",
                after["mj"] == before["mj"] == 50 * MICRO and after["rate"] == 6 * MICRO,
                (before, after))
    checks.that("persist: the converter's FE survives", after_conv["fe"][0] == before_conv["fe"][0] == 1234, (before_conv, after_conv))
    checks.that("persist: the dynamo's FE buffer survives", after["fe"] == before["fe"] == 0, (before["fe"], after["fe"]))
    if game.open_menu(dyn):
        game._origin = game.origin((44, 44))
        slot = game.slot300()
        checks.that("persist: the menu's gear slot is drawn again", slot is not None and slot["count"] == 1, slot)
        game.raw("key", "escape", "tap", timeout=20)
    else:
        checks.that("persist: the menu opens after a new process", False, game.screen())


def perf(game, checks):
    game.new_world("perf")
    # Off the strip the redstone fill covers.
    game.stand(10, TOP + 1, 10)
    # 50 dynamos in a 10 by 5 grid at y=201, each on a redstone block at y=200 and under a
    # converter at y=202.
    for z in range(5):
        game.raw("fill", 0, TOP, z, 18, TOP, z, "minecraft:redstone_block", timeout=30)
        for x in range(0, 20, 2):
            game.set((x, TOP + 1, z), f"{DYNAMO}[facing=up]")
            game.set((x, TOP + 2, z), CONVERTER)
    for z in range(5):
        for x in range(0, 20, 2):
            game.command(f"bc mj set {x} {TOP + 1} {z} {100 * MICRO}")
    game.wait(5)
    start = dynamics(game)
    stats0 = game.command("bc stats")[0]
    game.command("bc perf 100")
    game.wait(105)
    profile = game.command("bc perf")[0]
    stats1 = game.command("bc stats")[0]
    end = dynamics(game)
    working = sum(1 for item in end if item["mj"] == 0)
    checks.that("perf: 50 dynamos all burn their battery into their converters",
                len(end) == 50 and working == 50, (len(end), working, end[:2]))
    # The converters of the first row hold the FE their dynamos made.
    converters = [mj_line(game, (x, TOP + 2, 0))["fe"][0] for x in range(0, 20, 2)]
    checks.that("perf: each converter has FE from its dynamo", all(value > 0 for value in converters), converters)
    mspt0 = parse(stats0, r"mspt=([\d.]+)", "mspt")
    mspt1 = parse(stats1, r"mspt=([\d.]+)", "mspt")
    p95 = parse(stats1, r"tick_p95_ms=([\d.]+)", "p95")
    maximum = parse(stats1, r"tick_max_ms=([\d.]+)", "max")
    checks.that("perf: the server still ticks the 50-dynamo scene", float(mspt1) < 50.0, stats1)
    checks.note(f"perf 50 dynamos: mspt before {mspt0}, after {mspt1}, p95 {p95}, max {maximum}; profile: {profile}")
    stopped = stopped_group()
    checks.that("perf: the mod group was not stopped", not stopped, stopped)
    return game.worlds[-1]


def dynamics(game):
    result = []
    for z in range(5):
        for x in range(0, 20, 2):
            result.append(dynamo(game, (x, TOP + 1, z)))
    return result


def stopped_group():
    log = EVIDENCE / "client.log"
    if not log.exists():
        return ""
    text = log.read_text(errors="replace")[LOG_FROM:]
    return "\n".join(line for line in text.splitlines() if "stopped its group" in line)


def ic2(game, checks):
    ic2 = ROOT.parent.parent / "ic2-horizon" / "ic2" / "ic2.hmod"
    if not ic2.is_file():
        checks.note("ic2: no built ic2.hmod was found; the IC2 endpoint is not verified")
        return None
    game.new_world("ic2")
    machine = (0, TOP, 0)
    try:
        game.set(machine, "ic2_120:macerator")
    except (SystemExit, ControlError) as error:
        checks.note(f"ic2: the built package has no macerator ({error}); nothing verified")
        return None
    checks.that("ic2: the built package's macerator is placed", game.block(*machine).startswith("ic2_120:macerator"), game.block(*machine))
    before = mj_line(game, machine)
    got = 0
    for side in ("down", "up", "north", "south", "west", "east"):
        line = game.command(f"bc mj push-fe {machine[0]} {machine[1]} {machine[2]} {side} 50")[0]
        got += int(re.search(r"moved=(\d+)", line).group(1))
    after = mj_line(game, machine)
    checks.that("ic2: the machine's ENERGY handler takes FE (32 EU a push)",
                got == 192 and after["fe"][0] == before["fe"][0] + got, (before, after, got))
    # A converter next to it: the package's energy net does not pull from a foreign provider.
    conv = (1, TOP, 0)
    game.set(conv, CONVERTER)
    game.command(f"bc mj fe {conv[0]} {conv[1]} {conv[2]} 1000")
    game.wait(60)
    conv_after = mj_line(game, conv)
    machine_after = mj_line(game, machine)
    checks.note(f"ic2: adjacency: converter {conv_after}, macerator {machine_after}; no transfer observed")
    # The build has no BatBox: its content is generator, macerator and cables only.
    found = False
    for name in ("ic2_120:batbox", "ic2:batbox"):
        try:
            game.raw("setblock", 2, TOP, 0, name, timeout=20)
            found = True
        except ControlError:
            pass
    checks.note("ic2: the built package has a BatBox block" if found else
                "ic2: the built package has no BatBox block (only generator, macerator and cables); the BatBox endpoint is not verified")
    return game.worlds[-1]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp06"))
    parser.add_argument("--only", default=",".join(PARTS), help="the parts to run")
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error(f"unknown part(s) {', '.join(unknown)}; known: {', '.join(PARTS)}")
    if "persist" in parts and "ui" not in parts:
        parser.error("persist needs ui: it leaves the world persist enters again")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    print(f"## building {args.task} ...", flush=True)
    build = subprocess.run(
        [str(ROOT / "scripts" / "build.sh"), args.task],
        env=dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target"), CARGO_BUILD_JOBS="6"),
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    (EVIDENCE / "build.log").write_text(build.stdout)
    if build.returncode != 0:
        print(build.stdout[-4000:], flush=True)
        raise SystemExit(f"the build failed; its log is {EVIDENCE / 'build.log'}")
    whole = len(parts) == len(PARTS)
    global LOG_FROM
    if whole:
        (EVIDENCE / "client.log").write_text("")
    LOG_FROM = (EVIDENCE / "client.log").stat().st_size if (EVIDENCE / "client.log").exists() else 0
    trace = "run.log" if whole else f"run-{','.join(parts)}.log"
    summary_file = EVIDENCE / "summary.json"
    previous = json.loads(summary_file.read_text()) if summary_file.exists() and not whole else {}
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    worlds = {}
    started = time.monotonic()
    # The IC2 package is copied from its read-only build into this task's own game directory; the
    # mod list gets its line and loses it again when this run ends.
    ic2_source = ROOT.parent.parent / "ic2-horizon" / "ic2" / "ic2.hmod"
    ic2_installed = False
    if "ic2" in parts and ic2_source.is_file():
        shutil.copyfile(ic2_source, game.dir / "horizon-mods" / "ic2.hmod")
        (game.dir / "horizon-mods.txt").write_text("mod.buildcraft:true\nmod.ic2_120:true\n")
        ic2_installed = True
    game.say(f"## wp06 {time.strftime('%Y-%m-%d %H:%M')} load {os.getloadavg()[0]:.1f} parts {','.join(parts)}")
    try:
        game.start()
        if "rate" in parts:
            worlds["rate"] = rate(game, checks)
        if "convert" in parts:
            worlds["convert"] = convert(game, checks)
        if "ui" in parts:
            worlds["ui"] = ui(game, checks)
        if "persist" in parts and worlds.get("ui"):
            persist(game, checks, worlds["ui"])
        if "perf" in parts:
            worlds["perf"] = perf(game, checks)
        if "ic2" in parts:
            worlds["ic2"] = ic2(game, checks)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
        if ic2_installed:
            (game.dir / "horizon-mods" / "ic2.hmod").unlink(missing_ok=True)
            (game.dir / "horizon-mods.txt").write_text("mod.buildcraft:true\n")
    failed = checks.failed()
    record = previous.get("checks", [])
    record = [check for check in record if check["check"].split(":")[0] not in parts] + checks.results
    record.sort(key=lambda check: parts.index(check["check"].split(":")[0]) if check["check"].split(":")[0] in parts else -1)
    summary = {"checks": record, "failed": sum(not check["ok"] for check in record), "parts": parts,
               "notes": checks.notes, "load_at_start": os.getloadavg()[0],
               "seconds": round(time.monotonic() - started), "at": time.strftime("%Y-%m-%d %H:%M")}
    summary_file.write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {summary['seconds']} s; "
             f"the record holds {len(record)} checks, {summary['failed']} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
