#!/usr/bin/env python3
"""Work package 07 (the engine set) in a real client, over the control socket.

  iron      combustion fuel/coolant output and heat curves, a dry engine's explosion with
            blocks inside and outside its blast, and a full residue tank stopping the fuel
  fe        no gear, one iron gear, four iron gears and four gold gears: FE eaten, MJ made, heat
  chain     the redstone/Stirling/combustion chain limits, a receiver removed and added again,
            and a lever switching a running engine off
  click     a real right click with buckets, an empty hand, a held block, ice, a wrench and a
            sneaking wrench
  creative  the creative engine's nine outputs, a wrench changing the output and turning it
  progress  the five engine advancements (free_power, powering_up, lava_power, ice_cool,
            to_much_power), read from the acting player's saved advancement progress
  ui        the combustion and FE menus beside ui-baseline/bcce at 1280x720 and GUI scale 2,
            empty and active, with the power ledger open
  persist   heat, burn time, three tanks, FE, gears, output index and facing across a new client
  pipes_items  the Stirling fuel slot is the only external engine item handler: pipes and
            hoppers reach it and nothing else among the five engine types, the engine wakes
            when fuel arrives, lava buckets leave an extractable empty bucket, and a burning
            engine's saved state survives a real chunk unload within 20 ticks
  perf      100 redstone engines with converters: mspt, the tick hook's own profile and frame
            time, then the same scene switched off

  taskset -c 0-3,8-9 python3 -B tests/wp07.py [--task wp07] [--only iron,fe,chain,click,creative,progress,ui,persist,pipes_items,perf]

The package is built first (`./scripts/build.sh wp07`). Every part but `persist` gets a new
world; the worlds are deleted at the end. Screenshots, comparisons, raw numbers and every
command with its reply go to evidence/wp07/. The exit code is 1 when a check fails. The client
is started here and stopped by its own pid, never by name.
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

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp07"
BASELINE_IRON = ROOT.parent / "ui-baseline" / "bcce" / "engine_iron"
BASELINE_FE = ROOT.parent / "ui-baseline" / "bcce" / "engine_fe"
IRON_TEXTURE = ROOT / "assets/buildcraftenergy/textures/gui/combustion_engine_gui.png"
FE_TEXTURE = ROOT / "assets/buildcraftenergy/textures/gui/fe_engine_gui.png"
ENGINE = "buildcraftcore:engine"
CONVERTER = "buildcraftcompat:mj_converter"
REDSTONE = "buildcraftcore:engine_redstone"
STIRLING = "buildcraftenergy:engine_stone"
IRON = "buildcraftenergy:engine_iron"
FE = "buildcraftenergy:engine_fe"
CREATIVE = "buildcraftcore:engine_creative"
WRENCH = "buildcraftcore:wrench"
IRON_GEAR = "buildcraftcore:gears/gear_iron"
GOLD_GEAR = "buildcraftcore:gears/gear_gold"
TOP = 200
MICRO = 1_000_000
MAX_FE = 10_000
MAX_MJ = 1_000 * MICRO
PARTS = ("iron", "fe", "chain", "click", "creative", "progress", "ui", "persist", "pipes_items", "perf")
SOCKET_ERRORS = (ControlError, OSError, ValueError)
# Where this run's part of evidence/wp07/client.log begins.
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
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:1200]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text)["chat"]
        if not lines and text.startswith("bc "):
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
            env=dict(os.environ, BC_WIDTH=str(window[0]), BC_HEIGHT=str(window[1]),
                     BC_CLIENT_CPUS=os.environ.get("BC_CLIENT_CPUS", "0-3,8-9")),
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

    def new_world(self, tag, span=30):
        if self.in_world():
            self.title()
        name = f"Wp07-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=90)
        self.hdb_loaded(300)
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        no_toasts(self)
        self.raw("fill", -span, TOP - 1, -span, span, TOP - 1, span, "minecraft:stone", timeout=90)
        self.raw("fill", -span, TOP, -span, span, TOP + 14, span, "minecraft:air", timeout=90)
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

    def open_menu(self, pos, face="south", clicks=4):
        step = {"north": (0, -1), "south": (0, 1), "east": (1, 0), "west": (-1, 0)}[face]
        yaw = {"north": 0, "south": 180, "east": 90, "west": 270}[face]
        self.stand(pos[0] + step[0], pos[1], pos[2] + step[1])
        self.raw("look", yaw, 20, timeout=30)
        for _ in range(clicks):
            self.raw("interact", *pos, face, timeout=30)
            self.wait(3)
            if self.menu_open():
                self.wait(2)
                return True
        return False

    def place(self, pos, item):
        """The item goes at `pos` as a right click puts it; several sides are tried."""
        for step, yaw in (((1, 0), 90), ((-1, 0), 270), ((0, 1), 180), ((0, -1), 0)):
            try:
                self.stand(pos[0] + step[0], pos[1], pos[2] + step[1])
                self.raw("look", yaw, 45, timeout=30)
                self.wait(1)
                self.raw("place", *pos, "--item", item, timeout=30)
                return True
            except (ControlError, SystemExit):
                self.wait(5)
        return False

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

    def click_screen(self, at, right=False, shift=False):
        if shift:
            self.raw("key", "shift", "down", timeout=20)
        self.raw("click-at", *at, *(["right"] if right else []), timeout=30)
        if shift:
            self.raw("key", "shift", "up", timeout=20)
        self.wait(2)

    def point(self, x, y):
        self.raw("scroll-at", x, y, 0, timeout=20)

    def away(self):
        self.point(*self.at((3, 3)))
        self.wait(2)

    def carried(self):
        return self.raw("menu", timeout=30)["carried"]

    def items(self, pos):
        return self.raw("container", *pos, timeout=30)["slots"]

    def nbt(self, pos):
        return self.raw("command", f"data get block {pos[0]} {pos[1]} {pos[2]}", timeout=30)["chat"]

    def close(self):
        if self.menu_open():
            self.raw("close", timeout=20)
            self.wait(2)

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
            if world["folder"] in self.worlds or world["folder"].startswith("Wp07-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=120)
                except SOCKET_ERRORS:
                    pass


class Checks:
    def __init__(self, game):
        self.game, self.results, self.notes = game, [], []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": str(detail)[:900]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:400]}"))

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


def select(game, item):
    """Select `item` in the hotbar; `give` reaches the client's inventory a tick or two later."""
    for attempt in range(10):
        try:
            game.raw("select", item, timeout=20)
            return
        except ControlError:
            if attempt == 9:
                raise
            game.wait(2)


def engine(game, pos):
    line = game.command(f"bc engine {pos[0]} {pos[1]} {pos[2]}")[0]
    found = dict(re.findall(r"(\w+)=([^\s]+)", line))
    if not found or "type" not in found:
        raise SystemExit(f"no engine line for {pos}: {line!r}")
    for key in ("power", "output", "part", "stage", "ticks", "gen", "pushed", "signal",
                "manual", "penalty", "blocked", "frozen"):
        found[key] = int(found[key])
    found["burn"], found["burn_total"] = (int(value) for value in found.pop("burn").split("/", 1))
    for key in ("heat", "progress", "paid", "pending", "biome"):
        found[key] = float(found[key])
    found["pumping"] = found["pumping"] == "1"
    found["current_fe"] = int(found.get("fe", 0))
    found["output_index"] = int(found.get("index", 0))
    found["type"] = found["type"]
    found["fuel_id"], found["fuel_amount"] = tank(found, "fuel")
    found["coolant_id"], found["coolant_amount"] = tank(found, "coolant")
    found["residue_id"], found["residue_amount"] = tank(found, "residue")
    return found


def tank(found, name):
    value = found.get(name, "")
    if ":" not in value:
        return "", 0
    ident, amount = value.rsplit(":", 1)
    return ident, int(amount)


def tick_rate(before, after, key):
    ticks = after["ticks"] - before["ticks"]
    return (after[key] - before[key]) / ticks if ticks > 0 else 0.0, ticks


def scalar(biome):
    return min(4.0, max(0.1, ((biome - 1.0) * 0.5) + 1.0))


def reset_engine(game, pos, **values):
    fields = {"Heat": "20.0d", "Power": "0L", "BurnTime": "0.0d", "ActivePower": "0L",
              "ActiveHeat": "0L", "Penalty": "0",
              "Residue": "0.0d", "ResidueBlocked": "0b"}
    fields.update(values)
    game.command(f"data merge block {pos[0]} {pos[1]} {pos[2]} " +
                 "{" + ",".join(f"{key}:{value}" for key, value in fields.items()) + "}")


def set_tank(game, pos, index, fluid, amount):
    return game.command(f"bc engine_tank {pos[0]} {pos[1]} {pos[2]} {index} {fluid} {amount}")[0]


def push_fe(game, pos, amount, side="north"):
    line = game.command(f"bc mj push-fe {pos[0]} {pos[1]} {pos[2]} {side} {amount}")[0]
    return int(re.search(r"moved=(\d+)", line).group(1))


def mj(game, pos):
    line = game.command(f"bc mj {pos[0]} {pos[1]} {pos[2]}")[0]
    return {key: (int(a), int(b)) for key, a, b in re.findall(r"(mj|fe)=(\d+)/(\d+)", line)}


def push(game, pos, side, amount, what="push"):
    line = game.command(f"bc mj {what} {pos[0]} {pos[1]} {pos[2]} {side} {amount}")[0]
    return {key: int(value) for key, value in re.findall(r"(\w+)=(-?\d+)", line)}


def ui_compare(tag, baseline, horizon, texture, extents=(22, 5, 24, 0),
               rects=((0, 0, 175, 176),), baseline_file="empty-window.png", mask=True):
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline / baseline_file),
               str(horizon), str(EVIDENCE / f"{tag}-compare.png"),
               "--baseline-screen", str(baseline), "--current-body", "232", "91", "176", "177",
               "--extents", *(str(value) for value in extents),
               "--metrics", str(metrics), "--diff", str(EVIDENCE / f"{tag}-diff.png")]
    if mask:
        command += ["--mask", str(texture)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


def stopped_group():
    log = EVIDENCE / "client.log"
    if not log.exists():
        return ""
    text = log.read_text(errors="replace")[LOG_FROM:]
    return "\n".join(line for line in text.splitlines() if "stopped its group" in line)


def shift_click_hotbar(game):
    slot = game.ui().get("slot-0")
    bounds = slot["bounds"] if slot else [240.0, 244.0, 16.0, 16.0]
    game.click_screen([round(bounds[0] + bounds[2] / 2), round(bounds[1] + bounds[3] / 2)], shift=True)


def put_item(game, pos, item, count=1):
    """Give `item` and shift-click it in through the engine's menu, as a player does.

    The control command's `container` needs an item list that is already long; an empty
    machine's list is only padded when a menu opens (`gui::menu`), so the real path is used."""
    game.command("clear @s")
    game.raw("give", item, count, timeout=20)
    game.wait(2)
    if not game.open_menu(pos, "south"):
        raise SystemExit(f"the menu did not open at {pos} for {item}")
    shift_click_hotbar(game)
    game.close()


def _ledger_open(game, kind, panel_w=176):
    path = game.shot("_ledger-state.png")
    image = Image.open(path).convert("RGB")
    origin = game._origin
    at = {
        "help": ((origin[0] - 20) * game.px, (origin[1] + 40) * game.px),
        "owner": ((origin[0] + panel_w + 20) * game.px, (origin[1] + 20) * game.px),
        "power": ((origin[0] + panel_w + 20) * game.px, (origin[1] + 80) * game.px),
    }[kind]
    r, g, b = image.getpixel((round(at[0]), round(at[1])))
    path.unlink(missing_ok=True)
    if kind == "help":
        return b > 120 and r > 60
    if kind == "owner":
        return b > 150 and r > 100
    return r > 100 and g < 80


def ledger_closed(game, kind, panel_w=176):
    tab = {"help": (-11, 15), "owner": (panel_w + 11, 15), "power": (panel_w + 11, 46)}[kind]
    game.wait(20)
    for _ in range(3):
        if not _ledger_open(game, kind, panel_w):
            return True
        game.click(tab, dx=0.4)
        game.wait(20)
    return not _ledger_open(game, kind, panel_w)


def gears_into_fe(game, pos, item, count):
    game.close()
    game.command("clear @s")
    game.raw("give", item, count, timeout=30)
    game.wait(2)
    if not game.open_menu(pos, "south"):
        return False
    for _ in range(count):
        shift_click_hotbar(game)
    game.close()
    return True


def iron(game, checks):
    game.new_world("iron")
    pos = (3, TOP, 2)
    game.set(pos, f"{ENGINE}[type=iron,facing=up]")
    game.set((pos[0], TOP - 1, pos[2]), "minecraft:redstone_block")
    set_tank(game, pos, 0, "oil", 1000)
    set_tank(game, pos, 1, "water", 1000)
    reset_engine(game, pos)
    game.wait(2)
    before = engine(game, pos)
    game.wait(20)
    after = engine(game, pos)
    biome = scalar(after["biome"])
    heat_rate, ticks = tick_rate(before, after, "heat")
    expected_heat = 3.0 * 0.0023 * biome / 1.0
    checks.that("iron: oil burns at 3 MJ a tick", after["output"] == 3 * MICRO, (before, after))
    checks.that("iron: the biome-scaled heat curve is 3 MJ x 0.0023 x scalar",
                abs(heat_rate - expected_heat) <= expected_heat * 0.01 and ticks >= 15,
                (before, after, heat_rate, expected_heat, biome))
    checks.that("iron: the fuel tank pays whole milli buckets",
                1 <= before["fuel_amount"] - after["fuel_amount"] <= 3,
                (before["fuel_amount"], after["fuel_amount"], ticks))

    # Two more registered fuels through the same tank.
    for fluid, power in (("fuel_dense", 4), ("fuel_gaseous", 8)):
        set_tank(game, pos, 0, fluid, 1000)
        set_tank(game, pos, 1, "water", 1000)
        reset_engine(game, pos)
        game.wait(2)
        first = engine(game, pos)
        game.wait(10)
        last = engine(game, pos)
        rate, dt = tick_rate(first, last, "heat")
        expected = power * 0.0023 * scalar(last["biome"])
        checks.that(f"iron: {fluid} makes {power} MJ a tick",
                    last["output"] == power * MICRO, (first, last))
        checks.that(f"iron: {fluid} heats at its own registered rate",
                    abs(rate - expected) <= expected * 0.01 and dt >= 7,
                    (first, last, rate, expected))

    # Water cooling: 40 mB a tick, and the heat falls by 40 x 0.0023 / scalar.
    set_tank(game, pos, 0, "empty", 0)
    set_tank(game, pos, 1, "water", 1000)
    reset_engine(game, pos)
    game.command(f"data merge block {pos[0]} {pos[1]} {pos[2]} {{Heat:120.0d}}")
    game.wait(2)
    hot0 = engine(game, pos)
    game.wait(10)
    hot1 = engine(game, pos)
    drop, dt = tick_rate(hot0, hot1, "heat")
    expected_drop = 40.0 * 0.0023 / scalar(hot1["biome"])
    checks.that("iron: water drains 40 mB a tick at 120 C",
                hot0["coolant_amount"] - hot1["coolant_amount"] == 40 * dt,
                (hot0["coolant_amount"], hot1["coolant_amount"], dt))
    checks.that("iron: water cooling is 40 x 0.0023 / the biome scalar a tick",
                drop < 0 and abs(-drop - expected_drop) < 0.002,
                (hot0["heat"], hot1["heat"], drop, expected_drop))

    # A full residue tank: no new fuel is taken once the pending residue cannot fit.
    set_tank(game, pos, 0, "empty", 0)
    set_tank(game, pos, 2, "oil_residue", 10000)
    reset_engine(game, pos, BurnTime="0.0d", Residue="0.875d")
    set_tank(game, pos, 0, "oil", 1000)
    set_tank(game, pos, 1, "water", 1000)
    game.wait(5)
    full = engine(game, pos)
    checks.that("iron: a full residue tank blocks new fuel", full["blocked"] == 1, full)
    checks.that("iron: a blocked engine takes no fuel", full["fuel_amount"] >= 999, full)
    checks.that("iron: a blocked engine makes no output", full["output"] == 0, full)

    # Explosion: an engine with no coolant. BCCE explodes with the engine still in place, whose
    # resistance 10 eats the whole 4-block blast before it leaves the engine's cell: the engine
    # goes, the glass around it stays, and only entities nearby are hurt.
    blast = (18, TOP, 12)
    span = 12
    game.raw("fill", blast[0] - span, TOP - 1, blast[2] - span,
             blast[0] + span, TOP - 1, blast[2] + span, "minecraft:stone", timeout=90)
    game.raw("fill", blast[0] - span, TOP, blast[2] - span,
             blast[0] + span, TOP + 10, blast[2] + span, "minecraft:air", timeout=90)
    inner = [(blast[0] + 2, TOP, blast[2]), (blast[0] - 2, TOP, blast[2] + 1),
             (blast[0], TOP + 2, blast[2]), (blast[0], TOP, blast[2] - 2)]
    outer = [(blast[0] + 8, TOP, blast[2]), (blast[0] - 7, TOP, blast[2]),
             (blast[0], TOP + 8, blast[2]), (blast[0], TOP, blast[2] - 8)]
    for at in inner + outer:
        game.set(at, "minecraft:glass")
    game.set(blast, f"{ENGINE}[type=iron,facing=up]")
    game.set((blast[0], TOP - 1, blast[2]), "minecraft:redstone_block")
    near = (blast[0] + 2, TOP, blast[2] + 2)
    far = (blast[0] + 8, TOP, blast[2] + 8)
    # Midnight: a zombie in the open daylight would burn and lose health.
    game.command("time set 18000")
    for at in (near, far):
        game.command(f"summon minecraft:zombie {at[0] + 0.5} {TOP} {at[2] + 0.5} "
                     "{NoAI:1b,PersistenceRequired:1b}")
    game.wait(2)
    near_before, far_before = zombie_health(game, near), zombie_health(game, far)
    game.command(f"data merge block {blast[0]} {blast[1]} {blast[2]} {{Heat:249.0d}}")
    game.wait(5)
    checks.that("iron: an uncooled overheat removes the engine",
                game.block(*blast).startswith("minecraft:air"), game.block(*blast))
    checks.that("iron: glass within 2 blocks of the blast survives",
                all(game.block(*at).startswith("minecraft:glass") for at in inner),
                [game.block(*at) for at in inner])
    checks.that("iron: glass 7 blocks or more away survives",
                all(game.block(*at).startswith("minecraft:glass") for at in outer),
                [game.block(*at) for at in outer])
    near_after, far_after = zombie_health(game, near), zombie_health(game, far)
    checks.that("iron: a mob two blocks away is hurt by the blast",
                near_before is not None and (near_after is None or near_after < near_before),
                (near_before, near_after))
    checks.that("iron: a mob eight blocks away is not hurt",
                far_before is not None and far_after == far_before, (far_before, far_after))
    return game.worlds[-1]


def zombie_health(game, at):
    """The health of the zombie nearest `at`, or None when the blast removed it."""
    found = game.raw("entities", 512, timeout=30).get("entities", [])
    for entity in found:
        if entity.get("type") != "minecraft:zombie":
            continue
        pos = entity.get("pos") or [0, 0, 0]
        if abs(pos[0] - (at[0] + 0.5)) < 2.5 and abs(pos[2] - (at[2] + 0.5)) < 2.5:
            return entity.get("health")
    return None


def make_fe(game, pos, gears=0, item=IRON_GEAR):
    game.set(pos, f"{ENGINE}[type=fe,facing=up]")
    game.set((pos[0], TOP - 1, pos[2]), "minecraft:redstone_block")
    reset_engine(game, pos, CurrentFE="0")
    if gears:
        if not gears_into_fe(game, pos, item, gears):
            raise SystemExit("the FE menu did not open for its gears")
    push_fe(game, pos, MAX_FE)
    game.wait(2)
    return pos


def fe(game, checks):
    game.new_world("fe")
    # `ConverterUpgradeInventory.BASE_RATE`: four MJ a tick for no gear, paid with 40 FE.
    pos = (3, TOP, 2)
    make_fe(game, pos, 0)
    before = engine(game, pos)
    game.wait(20)
    after = engine(game, pos)
    rate, ticks = tick_rate(before, after, "heat")
    checks.that("fe: no gear eats 40 FE a tick and makes 4 MJ",
                before["current_fe"] - after["current_fe"] == 40 * ticks
                and after["output"] == 4 * MICRO and ticks >= 15,
                (before, after))
    # `updateHeatLevel` cools 0.01 C every tick, then `burn` adds 0.06 C: the net is 0.05 C.
    checks.that("fe: no gear heats 0.05 C a tick (0.06 gained, 0.01 cooled)",
                abs(rate - 0.05) < 0.006, (before, after, rate))

    # One iron gear: 60 FE a tick, 6 MJ.
    pos = (6, TOP, 2)
    make_fe(game, pos, 1)
    before = engine(game, pos)
    game.wait(10)
    after = engine(game, pos)
    checks.that("fe: one iron gear eats 60 FE a tick",
                before["current_fe"] - after["current_fe"] == 60 * (after["ticks"] - before["ticks"]),
                (before, after))
    checks.that("fe: one iron gear makes 6 MJ a tick", after["output"] == 6 * MICRO, after)

    # Four iron gears: 120 FE a tick, 12 MJ.
    pos = (9, TOP, 2)
    make_fe(game, pos, 4)
    before = engine(game, pos)
    game.wait(10)
    after = engine(game, pos)
    checks.that("fe: four iron gears eat 120 FE a tick",
                before["current_fe"] - after["current_fe"] == 120 * (after["ticks"] - before["ticks"]),
                (before, after))
    checks.that("fe: four iron gears make 12 MJ a tick", after["output"] == 12 * MICRO, after)

    # Four gold gears: 160 FE a tick, 16 MJ.
    pos = (12, TOP, 2)
    make_fe(game, pos, 4, GOLD_GEAR)
    before = engine(game, pos)
    game.wait(10)
    after = engine(game, pos)
    checks.that("fe: four gold gears eat 160 FE a tick",
                before["current_fe"] - after["current_fe"] == 160 * (after["ticks"] - before["ticks"]),
                (before, after))
    checks.that("fe: four gold gears make 16 MJ a tick", after["output"] == 16 * MICRO, after)

    # Heat stops at 200 C and cools 0.01 C a tick without power.
    pos = (15, TOP, 2)
    make_fe(game, pos, 0)
    game.command(f"data merge block {pos[0]} {pos[1]} {pos[2]} {{Heat:199.9d}}")
    game.wait(8)
    hot = engine(game, pos)
    checks.that("fe: heat stops at 200 C", 199.9 <= hot["heat"] <= 200.0, hot)
    game.set((pos[0], TOP - 1, pos[2]), "minecraft:air")
    game.wait(20)
    cool = engine(game, pos)
    checks.that("fe: unpowered it cools 0.01 C a tick",
                abs((hot["heat"] - cool["heat"]) / (cool["ticks"] - hot["ticks"]) - 0.01) < 0.002,
                (hot, cool))
    checks.that("fe: the FE engine does not explode", game.block(*pos).startswith(ENGINE), game.block(*pos))
    return game.worlds[-1]


def chain_rows(game, checks):
    game.new_world("chain", span=40)
    def stirling_row(x, count, target_z, fuel=True):
        for z in range(target_z + 1, target_z + 1 + count):
            game.set((x, TOP, z), f"{ENGINE}[type=stone,facing=north]")
            game.command(f"data merge block {x} {TOP} {z} {{Manual:1b}}")
        game.set((x, TOP, target_z), CONVERTER)
        game.set((x, TOP - 1, target_z + 1 + count - 1), "minecraft:redstone_block")
        if fuel:
            put_item(game, (x, TOP, target_z + count), "minecraft:coal")

    stirling_row(4, 3, 7)   # first at 10, two intermediates 9, 8
    stirling_row(8, 4, 7)   # first at 11, three intermediates 10, 9, 8
    game.wait(70)
    ok = mj(game, (4, TOP, 7))["fe"][0]
    over = mj(game, (8, TOP, 7))["fe"][0]
    checks.that("chain: Stirling passes through 2 engines", ok > 0, (ok, engine(game, (4, TOP, 10))))
    checks.that("chain: Stirling stops at a 3rd intermediate", over == 0,
                (over, engine(game, (8, TOP, 11))))

    # Redstone: chain length 0, a direct converter works, an engine in front blocks it.
    def redstone_row(x, with_middle, target_z):
        first = target_z + (2 if with_middle else 1)
        game.set((x, TOP, first), f"{ENGINE}[type=wood,facing=north]")
        game.command(f"data merge block {x} {TOP} {first} {{Manual:1b}}")
        if with_middle:
            game.set((x, TOP, target_z + 1), f"{ENGINE}[type=wood,facing=north]")
            game.command(f"data merge block {x} {TOP} {target_z + 1} {{Manual:1b}}")
        game.set((x, TOP, target_z), CONVERTER)
        game.set((x, TOP - 1, first), "minecraft:redstone_block")

    redstone_row(12, False, 7)
    redstone_row(16, True, 7)
    game.wait(70)
    direct = mj(game, (12, TOP, 7))["fe"][0]
    blocked = mj(game, (16, TOP, 7))["fe"][0]
    checks.that("chain: a redstone engine feeds a direct converter", direct > 0, direct)
    checks.that("chain: a redstone engine does not push through another engine", blocked == 0,
                (blocked, engine(game, (16, TOP, 8))))

    # Combustion: four intermediates reach, five do not.
    def combustion_row(x, count, target_z):
        for z in range(target_z + 1, target_z + 1 + count):
            game.set((x, TOP, z), f"{ENGINE}[type=iron,facing=north]")
            game.command(f"data merge block {x} {TOP} {z} {{Manual:1b}}")
        game.set((x, TOP, target_z), CONVERTER)
        first = target_z + count
        set_tank(game, (x, TOP, first), 0, "fuel_dense", 1000)
        set_tank(game, (x, TOP, first), 1, "water", 1000)
        game.set((x, TOP - 1, first), "minecraft:redstone_block")

    combustion_row(20, 5, 7)   # first 12, four intermediates 11..8
    combustion_row(24, 6, 7)   # first 13, five intermediates 12..8
    game.wait(90)
    four = mj(game, (20, TOP, 7))["fe"][0]
    five = mj(game, (24, TOP, 7))["fe"][0]
    checks.that("chain: combustion passes through 4 engines", four > 0,
                (four, engine(game, (20, TOP, 12))))
    checks.that("chain: combustion stops at a 5th intermediate", five == 0,
                (five, engine(game, (24, TOP, 13))))

    # A receiver added beside an unaimed engine turns it; a manual turn stays.
    turn = (30, TOP, 20)
    game.set(turn, f"{ENGINE}[type=stone,facing=up]")
    game.command(f"data merge block {turn[0]} {turn[1]} {turn[2]} {{Manual:0b}}")
    game.set((turn[0] - 1, TOP, turn[2]), CONVERTER)
    game.wait(4)
    checks.that("chain: a new receiver beside an unaimed engine turns it",
                "facing=west" in game.block(*turn), game.block(*turn))
    game.command(f"data merge block {turn[0]} {turn[1]} {turn[2]} {{Manual:1b}}")
    game.set((turn[0] - 1, TOP, turn[2]), "minecraft:air")
    game.set((turn[0] + 1, TOP, turn[2]), CONVERTER)
    game.wait(4)
    checks.that("chain: a manually aimed engine ignores a later receiver",
                "facing=west" in game.block(*turn), game.block(*turn))

    # A lever clicked by the player switches a running redstone engine off.
    lever_engine = (34, TOP, 20)
    game.set(lever_engine, f"{ENGINE}[type=wood,facing=up]")
    game.set((lever_engine[0], TOP + 1, lever_engine[2]), CONVERTER)
    game.set((lever_engine[0], TOP - 1, lever_engine[2] + 1), "minecraft:stone")
    game.set((lever_engine[0], TOP, lever_engine[2] + 1),
             "minecraft:lever[face=floor,facing=north,powered=false]")
    game.stand(lever_engine[0], TOP, lever_engine[2] + 2)
    game.raw("look", 180, 20, timeout=30)
    game.raw("interact", lever_engine[0], TOP, lever_engine[2] + 1, "south", timeout=30)
    game.wait(30)
    powered = engine(game, lever_engine)
    checks.that("chain: a clicked lever powers the engine", powered["signal"] == 1 and powered["pumping"], powered)
    game.set((lever_engine[0], TOP - 1, lever_engine[2] + 2), "minecraft:stone")
    game.stand(lever_engine[0], TOP, lever_engine[2] + 2)
    game.raw("look", 180, 20, timeout=30)
    game.raw("interact", lever_engine[0], TOP, lever_engine[2] + 1, "south", timeout=30)
    game.wait(260)
    off = engine(game, lever_engine)
    checks.that("chain: a second click stops the engine", off["signal"] == 0 and not off["pumping"], off)

    # A neighbour update or a fuel-slot write must not read the block entity's older copy back
    # into a burning engine: every tick that passed has burned one tick of fuel.
    burning = (38, TOP, 20)
    game.set(burning, f"{ENGINE}[type=stone,facing=up]")
    game.set((burning[0], TOP - 1, burning[2]), "minecraft:redstone_block")
    game.raw("container", *burning, "minecraft:coal", 8, timeout=30)
    game.wait(30)
    before = engine(game, burning)
    for step in range(12):
        game.set((burning[0] + 1, TOP, burning[2]), "minecraft:glass" if step % 2 == 0 else "minecraft:air")
        game.wait(5)
    after = engine(game, burning)
    passed = after["ticks"] - before["ticks"]
    checks.that("chain: neighbour updates give a burning Stirling engine no fuel back",
                before["burn"] > 0 and passed >= 60 and before["burn"] - after["burn"] == passed, (before, after))
    before = after
    for count in (9, 10, 11, 12):
        game.raw("container", *burning, "minecraft:coal", count, timeout=30)
        game.wait(13)
    after = engine(game, burning)
    passed = after["ticks"] - before["ticks"]
    checks.that("chain: writing its fuel slot gives none back either",
                passed >= 50 and before["burn"] - after["burn"] == passed, (before, after))
    # An outside write takes the one field it changed and leaves the burn as it is.
    game.command(f"data merge block {burning[0]} {burning[1]} {burning[2]} {{Manual:1b}}")
    game.wait(5)
    merged = engine(game, burning)
    checks.that("chain: a `/data merge` of one field keeps the others current",
                merged["manual"] == 1 and after["burn"] - merged["burn"] == merged["ticks"] - after["ticks"],
                (after, merged))

    # The same position in two dimensions: the table is per dimension, so one level's wake must
    # never take the other's engine out of its active set.
    shared = (30, TOP, 30)
    game.set(shared, f"{ENGINE}[type=wood,facing=up]")
    game.set((shared[0], TOP + 1, shared[2]), CONVERTER)
    game.set((shared[0], TOP, shared[2] + 2), "minecraft:stone")
    game.command(f"execute in minecraft:the_nether run forceload add {shared[0]} {shared[2]}")
    game.command(f"execute in minecraft:the_nether run setblock {shared[0]} {TOP} {shared[2] + 2} minecraft:stone")
    game.command(f"execute in minecraft:the_nether run setblock {shared[0]} {TOP} {shared[2]} "
                 f"{ENGINE}[type=wood,facing=up]")
    game.command(f"execute in minecraft:the_nether run setblock {shared[0]} {TOP + 1} {shared[2]} {CONVERTER}")
    game.command(f"execute in minecraft:the_nether run setblock {shared[0]} {TOP - 1} {shared[2]} "
                 "minecraft:redstone_block")
    game.wait(40)
    game.command(f"execute in minecraft:the_nether run tp @s {shared[0] + 0.5} {TOP + 1} {shared[2] + 2.5}")
    game.wait(5)
    nether = engine(game, shared)
    checks.that("chain: a nether engine at an overworld engine's position turns from its own wake",
                nether["pumping"], nether)
    game.command(f"execute in minecraft:overworld run tp @s {shared[0] + 0.5} {TOP + 1} {shared[2] + 2.5}")
    game.wait(30)
    overworld = engine(game, shared)
    checks.that("chain: the overworld engine at the same position did not turn",
                not overworld["pumping"] and overworld["power"] == 0, overworld)
    game.command(f"execute in minecraft:the_nether run setblock {shared[0]} {TOP - 1} {shared[2]} minecraft:air")
    game.set((shared[0], TOP - 1, shared[2]), "minecraft:redstone_block")
    game.wait(40)
    overworld = engine(game, shared)
    checks.that("chain: the overworld engine then turns", overworld["pumping"], overworld)
    game.command(f"execute in minecraft:the_nether run tp @s {shared[0] + 0.5} {TOP + 1} {shared[2] + 2.5}")
    # A redstone engine at 20 C finishes its stroke at 0.005 of one a tick: wait it out.
    game.wait(260)
    nether = engine(game, shared)
    checks.that("chain: the nether engine stopped with its own signal", not nether["pumping"], nether)
    return game.worlds[-1]


def click(game, checks):
    game.new_world("click")
    game.command("gamemode creative")
    # Empty hand, held block, ice and buckets on a combustion engine.
    pos = (3, TOP, 2)
    game.set(pos, f"{ENGINE}[type=iron,facing=up]")
    game.set((pos[0], TOP - 1, pos[2]), "minecraft:redstone_block")
    reset_engine(game, pos)
    set_tank(game, pos, 0, "empty", 0)
    set_tank(game, pos, 1, "empty", 0)
    game.close()
    game.command("clear @s")
    game.stand(pos[0], TOP, pos[2] + 2)
    game.raw("look", 180, 20, timeout=30)
    game.raw("interact", *pos, "south", timeout=30)
    game.wait(3)
    checks.that("click: an empty hand opens the combustion menu", game.menu_open(), game.screen())
    game.close()

    game.raw("give", "minecraft:stone", 5, timeout=20)
    game.wait(2)
    select(game, "minecraft:stone")
    game.wait(2)
    game.raw("interact", *pos, "south", timeout=30)
    game.wait(3)
    checks.that("click: a held block opens the menu instead of placing", game.menu_open(), game.screen())
    held = game.status().get("held")
    checks.that("click: a held block is not used up by the menu click",
                held is not None and held["count"] == 5, held)
    checks.that("click: no block was placed in front of the engine",
                game.block(pos[0], TOP, pos[2] + 1).startswith("minecraft:air"),
                game.block(pos[0], TOP, pos[2] + 1))
    game.close()

    # Ice opens the menu and is not eaten by a plain right click.
    game.command("clear @s")
    game.raw("give", "minecraft:ice", 3, timeout=20)
    game.wait(2)
    select(game, "minecraft:ice")
    game.wait(2)
    before = engine(game, pos)
    game.raw("interact", *pos, "south", timeout=30)
    game.wait(3)
    held = game.status().get("held")
    checks.that("click: ice opens the combustion menu",
                game.menu_open() and held is not None and held["count"] == 3, (game.screen(), held))
    after = engine(game, pos)
    checks.that("click: a plain ice click does not fill the coolant tank",
                before["coolant_amount"] == after["coolant_amount"], (before, after))
    game.close()

    # Shift-clicks follow `BCMenuUtil.moveItemStackTo`: the Stirling fuel slot merges the same
    # item into what it holds, and the FE gear slots take one gear each.
    game.command("gamemode survival")
    merge = (20, TOP, 2)
    game.set(merge, f"{ENGINE}[type=stone,facing=up]")
    game.wait(1)
    put_item(game, merge, "minecraft:coal", 2)
    game.command("clear @s")
    game.raw("give", "minecraft:coal", 3, timeout=20)
    game.wait(2)
    select(game, "minecraft:coal")
    game.wait(2)
    if game.open_menu(merge, "south"):
        shift_click_hotbar(game)
        game.wait(2)
        stacks = [slot for slot in game.items(merge) if slot and slot["item"] == "minecraft:coal"]
        held = game.status().get("held")
        checks.that("click: a shift-clicked Stirling fuel stack merges and leaves none in the hand",
                    sum(slot["count"] for slot in stacks) == 5
                    and (held is None or held["count"] == 0), (stacks, held))
        game.close()
    else:
        checks.that("click: the Stirling menu opens for a fuel shift-click", False, game.screen())
    gears = (24, TOP, 2)
    game.set(gears, f"{ENGINE}[type=fe,facing=up]")
    game.command("clear @s")
    game.raw("give", IRON_GEAR, 3, timeout=20)
    game.wait(2)
    select(game, IRON_GEAR)
    game.wait(2)
    if game.open_menu(gears, "south"):
        shift_click_hotbar(game)
        game.wait(2)
        held = game.status().get("held")
        slots = game.items(gears)
        checks.that("click: a shift-click moves one FE gear and leaves the rest in the hand",
                    sum(1 for slot in slots if slot and slot["item"] == IRON_GEAR) == 1
                    and held is not None and held["count"] == 2, (slots, held))
        game.close()
    else:
        checks.that("click: the FE menu opens for a gear shift-click", False, game.screen())

    # A water bucket in creative fills coolant and leaves the source bucket in hand.
    game.command("gamemode creative")
    game.command("clear @s")
    game.raw("give", "minecraft:water_bucket", 1, timeout=20)
    game.wait(2)
    select(game, "minecraft:water_bucket")
    game.wait(2)
    game.stand(pos[0], TOP, pos[2] + 2)
    game.raw("look", 180, 20, timeout=30)
    game.raw("interact", *pos, "south", timeout=30)
    game.wait(2)
    after = engine(game, pos)
    held = game.status().get("held")
    checks.that("click: a creative water bucket fills coolant without being consumed",
                after["coolant_id"] == "minecraft:water" and after["coolant_amount"] == 1000
                and held is not None and held["item"] == "minecraft:water_bucket",
                (after, held))
    game.command("gamemode survival")
    game.command("clear @s")
    game.raw("give", "buildcraftenergy:oil_bucket", 2, timeout=20)
    game.wait(2)
    select(game, "buildcraftenergy:oil_bucket")
    game.wait(2)
    game.raw("interact", *pos, "south", timeout=30)
    game.wait(2)
    after = engine(game, pos)
    held = game.status().get("held")
    checks.that("click: a survival oil bucket fills fuel and leaves an empty bucket",
                after["fuel_id"] == "buildcraftenergy:oil" and after["fuel_amount"] >= 999
                and held is not None and held["item"] == "minecraft:bucket",
                (after, held))

    # Wrench: plain and sneaking both turn a Stirling engine and set Manual.
    game.command("gamemode creative")
    game.close()
    stone = (8, TOP, 2)
    game.set(stone, f"{ENGINE}[type=stone,facing=up]")
    game.command("clear @s")
    game.raw("give", WRENCH, 1, timeout=20)
    game.wait(2)
    select(game, WRENCH)
    game.stand(stone[0], TOP, stone[2] + 2)
    game.raw("look", 180, 20, timeout=30)
    game.raw("interact", *stone, "south", timeout=30)
    game.wait(3)
    first = engine(game, stone)
    checks.that("click: a plain wrench turns the engine", first["facing"] != "up", first)
    checks.that("click: a wrench turn records Manual", first["manual"] == 1, first)
    game.raw("interact", *stone, "south", "--sneak", timeout=30)
    game.wait(3)
    second = engine(game, stone)
    checks.that("click: a sneaking wrench turns it again", second["facing"] != first["facing"], second)

    # GUI tank click: pick up the bucket and left-click the fuel tank widget.
    tank_engine = (12, TOP, 2)
    game.set(tank_engine, f"{ENGINE}[type=iron,facing=up]")
    reset_engine(game, tank_engine)
    set_tank(game, tank_engine, 0, "empty", 0)
    game.command("clear @s")
    if game.open_menu(tank_engine, "south"):
        game._origin = game.origin((80, 47))
        game.raw("give", "buildcraftenergy:oil_bucket", 1, timeout=20)
        game.wait(2)
        select(game, "buildcraftenergy:oil_bucket")
        game.wait(2)
        slot = game.ui().get("slot-0")
        if slot:
            game.click_screen([round(slot["bounds"][0] + 8), round(slot["bounds"][1] + 8)])
        game.click((34, 48))
        game.wait(3)
        after = engine(game, tank_engine)
        checks.that("click: a bucket click on the fuel tank fills it",
                    after["fuel_id"] == "buildcraftenergy:oil" and after["fuel_amount"] > 0, after)
        game.close()
    else:
        checks.that("click: the combustion menu opens for a tank click", False, game.screen())
    return game.worlds[-1]


def creative(game, checks):
    game.new_world("creative")
    pos = (3, TOP, 2)
    game.set(pos, f"{ENGINE}[type=creative,facing=up]")
    game.command("gamemode creative")
    game.command("clear @s")
    game.raw("give", WRENCH, 1, timeout=20)
    game.wait(2)
    select(game, WRENCH)
    game.stand(pos[0], TOP, pos[2] + 2)
    game.raw("look", 180, 20, timeout=30)
    outputs = [1, 2, 4, 8, 16, 32, 64, 128, 256]
    seen = []
    for index, expected in enumerate(outputs):
        line = engine(game, pos)
        seen.append(line["output_index"])
        checks.that(f"creative: output slot {expected} is selected",
                    line["output_index"] == index,
                    line)
        if index + 1 < len(outputs):
            game.raw("interact", *pos, "south", timeout=30)
            game.wait(2)
    checks.that("creative: a plain wrench walks all nine outputs",
                seen == list(range(len(outputs))), seen)
    # Power it and read the current output and full buffer.
    game.raw("setblock", pos[0], TOP - 1, pos[2], "minecraft:redstone_block", timeout=30)
    game.wait(5)
    powered = engine(game, pos)
    checks.that("creative: the selected output builds the buffer",
                powered["power"] > 0 and powered["output"] == 256 * MICRO, powered)
    # Sneaking with the wrench turns the shell, not the output.
    before = engine(game, pos)
    game.raw("key", "shift", "down", timeout=20)
    game.wait(2)
    game.raw("interact", *pos, "south", timeout=30)
    game.wait(2)
    game.raw("key", "shift", "up", timeout=20)
    game.wait(2)
    after = engine(game, pos)
    checks.that("creative: a sneaking wrench turns instead of changing output",
                after["facing"] != before["facing"] and after["output"] == before["output"], (before, after))
    return game.worlds[-1]


def advancement_text(game):
    return "\n".join(game.command("bc advancement"))


def progress(game, checks):
    game.new_world("progress")
    game.command("gamemode creative")
    # powering_up and lava_power, both on a real placed Stirling engine so it has an owner.
    pos = (4, TOP, 2)
    game.command("clear @s")
    game.raw("give", STIRLING, 1, timeout=20)
    game.wait(2)
    if not game.place(pos, STIRLING):
        raise SystemExit("could not place the Stirling engine for the progress test")
    game.wait(1)
    put_item(game, pos, "minecraft:coal")
    game.set((pos[0], TOP - 1, pos[2]), "minecraft:redstone_block")
    game.wait(30)
    checks.that("progress: powering_up is in the saved progress",
                "buildcraftenergy:powering_up" in advancement_text(game),
                advancement_text(game)[-1000:])

    lava = (8, TOP, 2)
    game.command("clear @s")
    game.raw("give", STIRLING, 1, timeout=20)
    game.wait(2)
    game.place(lava, STIRLING)
    game.wait(1)
    put_item(game, lava, "minecraft:lava_bucket")
    game.set((lava[0], TOP - 1, lava[2]), "minecraft:redstone_block")
    game.wait(20)
    checks.that("progress: lava_power is in the saved progress",
                "buildcraftenergy:lava_power" in advancement_text(game),
                advancement_text(game)[-1000:])

    # free_power: a redstone engine pumping into a converter, owned by the real placement.
    free = (12, TOP, 2)
    game.command("clear @s")
    game.raw("give", REDSTONE, 1, timeout=20)
    game.wait(2)
    game.place(free, REDSTONE)
    game.set((free[0], TOP + 1, free[2]), CONVERTER)
    game.set((free[0], TOP - 1, free[2]), "minecraft:redstone_block")
    game.wait(70)
    checks.that("progress: free_power is in the saved progress",
                "buildcraftcore:free_power" in advancement_text(game),
                (engine(game, free), advancement_text(game)[-1000:]))

    # ice_cool: shift-click ice into the coolant tank, then run it hot.
    ice = (16, TOP, 2)
    game.command("clear @s")
    game.raw("give", IRON, 1, timeout=20)
    game.wait(2)
    game.place(ice, IRON)
    reset_engine(game, ice)
    set_tank(game, ice, 1, "empty", 0)
    if not game.open_menu(ice, "south"):
        raise SystemExit("the combustion menu did not open for ice")
    game.command("clear @s")
    game.raw("give", "minecraft:ice", 2, timeout=20)
    shift_click_hotbar(game)
    game.close()
    game.command(f"data merge block {ice[0]} {ice[1]} {ice[2]} {{Heat:120.0d}}")
    game.set((ice[0], TOP - 1, ice[2]), "minecraft:redstone_block")
    game.wait(10)
    checks.that("progress: ice_cool is in the saved progress",
                "buildcraftenergy:ice_cool" in advancement_text(game),
                (engine(game, ice), advancement_text(game)[-1000:]))

    # to_much_power: an overheat stage and a real wrench click.
    hot = (20, TOP, 2)
    game.set(hot, f"{ENGINE}[type=stone,facing=up]")
    game.set((hot[0], TOP - 1, hot[2]), "minecraft:redstone_block")
    game.command(f"data merge block {hot[0]} {hot[1]} {hot[2]} {{Heat:250.0d,Power:1000000000L,Manual:0b}}")
    game.wait(3)
    game.command("clear @s")
    game.raw("give", WRENCH, 1, timeout=20)
    game.wait(2)
    select(game, WRENCH)
    game.stand(hot[0], TOP, hot[2] + 2)
    game.raw("look", 180, 10, timeout=30)
    game.raw("interact", *hot, "south", timeout=30)
    game.wait(3)
    checks.that("progress: to_much_power is in the saved progress",
                "buildcraftenergy:to_much_power" in advancement_text(game),
                (engine(game, hot), advancement_text(game)[-1000:]))
    return game.worlds[-1]


def ui(game, checks):
    game.new_world("ui")
    # Combustion engine: empty then active with the power ledger open.
    iron_pos = (3, TOP, 2)
    game.set(iron_pos, f"{ENGINE}[type=iron,facing=up]")
    game.close()
    if not game.open_menu(iron_pos, "south"):
        checks.that("ui: the combustion menu opens", False, game.screen())
        return game.worlds[-1]
    game._origin = game.origin((80, 47))
    checks.that("ui: the combustion panel is at (232, 91), GUI scale 2",
                game._origin == [232.0, 91.0], game._origin)
    empty = game.shot("ui-iron-empty.png")
    iron_rects = ui_compare("ui-iron-empty", BASELINE_IRON, empty, IRON_TEXTURE)
    checks.that("ui: the empty combustion panel matches the baseline (>= 0.97 exact)",
                iron_rects[0]["pixel_match"] >= 0.97 and iron_rects[0]["within_8"] >= 0.99, iron_rects[0])
    game.close()
    set_tank(game, iron_pos, 0, "empty", 0)
    set_tank(game, iron_pos, 1, "water", 1000)
    set_tank(game, iron_pos, 2, "empty", 0)
    game.command(f"data merge block {iron_pos[0]} {iron_pos[1]} {iron_pos[2]} {{Power:0L,Heat:20.0d}}")
    if game.open_menu(iron_pos, "south"):
        game._origin = game.origin((80, 47))
        game.click((187, 46), dx=0.4)
        game.wait(20)
        active = game.shot("ui-iron-active.png")
        rects = ui_compare("ui-iron-active", BASELINE_IRON, active, IRON_TEXTURE,
                           extents=(22, 5, 126, 0), rects=((0, 0, 175, 176), (176, 34, 124, 97)),
                           baseline_file="active-window.png", mask=False)
        checks.that("ui: the active combustion panel matches the baseline (>= 0.97)",
                    rects[0]["pixel_match"] >= 0.97 and rects[0]["within_8"] >= 0.97, rects[0])
        checks.that("ui: the open power ledger matches within 8 levels (>= 0.97)",
                    rects[1]["within_8"] >= 0.97, rects[1])
        game.click((187, 15), dx=0.4)
        game.wait(3)
        game.shot("ui-iron-owner-ledger.png")
        game.click((-11, 15), dx=0.4)
        game.wait(3)
        game.shot("ui-iron-help.png")
        game.close()
    else:
        checks.that("ui: the active combustion menu opens", False, game.screen())

    # FE engine: empty and active. There is no active FE baseline; the empty comparison is
    # the acceptance, the active shot is kept for the reviewer.
    fe_pos = (7, TOP, 2)
    game.set(fe_pos, f"{ENGINE}[type=fe,facing=up]")
    game.command("clear @s")
    if game.open_menu(fe_pos, "south"):
        game._origin = game.origin((80, 47))
        # The ledgers are client-side state that outlives a menu; close the iron menu's
        # three open tabs before the empty FE baseline.
        for kind in ("help", "owner", "power"):
            checks.that(f"ui: the {kind} ledger is closed for the empty FE shot",
                        ledger_closed(game, kind), kind)
        empty = game.shot("ui-fe-empty.png")
        rects = ui_compare("ui-fe-empty", BASELINE_FE, empty, FE_TEXTURE)
        checks.that("ui: the empty FE panel matches the baseline (>= 0.97 exact)",
                    rects[0]["pixel_match"] >= 0.97 and rects[0]["within_8"] >= 0.99, rects[0])
        game.close()
    else:
        checks.that("ui: the FE menu opens", False, game.screen())
    game.raw("give", IRON_GEAR, 4, timeout=20)
    game.wait(2)
    if game.open_menu(fe_pos, "south"):
        for _ in range(4):
            shift_click_hotbar(game)
        game.close()
    push_fe(game, fe_pos, 5000)
    game.set((fe_pos[0], TOP - 1, fe_pos[2]), "minecraft:redstone_block")
    game.wait(4)
    if game.open_menu(fe_pos, "south"):
        game._origin = game.origin((80, 47))
        game.click((187, 46), dx=0.4)
        game.wait(4)
        game.shot("ui-fe-active.png")
        game.close()
    else:
        checks.that("ui: the active FE menu opens", False, game.screen())
    return game.worlds[-1]


def persist(game, checks, world):
    game.title()
    game.open_world(world)
    # The UI world already has a combustion and an FE engine. Add a burning Stirling, a
    # creative engine and exact numbers to all of them.
    stone = (11, TOP, 2)
    game.set(stone, f"{ENGINE}[type=stone,facing=west]")
    game.wait(1)
    put_item(game, stone, "minecraft:coal", 3)
    # `data merge block` replaces the local item list with a short one, so it comes after the
    # coal: the menu's five slots are not read back through `container` in this test.
    game.command(f"data merge block {stone[0]} {stone[1]} {stone[2]} {{Manual:1b}}")
    game.set((stone[0] - 1, TOP, stone[2]), CONVERTER)
    game.set((stone[0], TOP - 1, stone[2]), "minecraft:redstone_block")
    game.wait(20)
    creative_pos = (15, TOP, 2)
    game.set(creative_pos, f"{ENGINE}[type=creative,facing=north]")
    game.command(f"data merge block {creative_pos[0]} {creative_pos[1]} {creative_pos[2]} {{CurrentOutputIndex:4}}")
    game.set((creative_pos[0], TOP - 1, creative_pos[2]), "minecraft:redstone_block")
    game.wait(5)
    # The combustion engine is heated along its real path (oil and water, a redstone signal) so
    # the save carries a heat that is not the neutral 20 C.
    set_tank(game, (3, TOP, 2), 0, "oil", 1000)
    set_tank(game, (3, TOP, 2), 1, "water", 1000)
    game.set((3, TOP - 1, 2), "minecraft:redstone_block")
    game.wait(220)
    # Heat the FE engine along its real path too: it only burns FE it holds, so give it a buffer
    # and a few powered ticks. Both engines stay running for the save, as they were in play.
    push_fe(game, (7, TOP, 2), 9000)
    game.set((7, TOP - 1, 2), "minecraft:redstone_block")
    game.wait(20)
    before = {
        "stone": engine(game, stone),
        "iron": engine(game, (3, TOP, 2)),
        "fe": engine(game, (7, TOP, 2)),
        "creative": engine(game, creative_pos),
        "fe_items": game.items((7, TOP, 2)),
    }
    game.title()
    game.stop()
    game.start()
    game.open_world(world)
    game.wait(2)
    after = {
        "stone": engine(game, stone),
        "iron": engine(game, (3, TOP, 2)),
        "fe": engine(game, (7, TOP, 2)),
        "creative": engine(game, creative_pos),
        "fe_items": game.items((7, TOP, 2)),
    }
    # A heat that is not the neutral 20 C is the one worth comparing: the combustion engine was
    # run hot before the save, so a table that lost its heat would read 20 after the reload.
    checks.that("persist: the combustion engine's non-neutral heat survives",
                before["iron"]["heat"] > 20.5
                and abs(after["iron"]["heat"] - before["iron"]["heat"]) < 0.5,
                (before["iron"], after["iron"]))
    checks.that("persist: the Stirling burn time survives the restart's ticks",
                after["stone"]["burn"] > 0
                and 0 <= before["stone"]["burn"] - after["stone"]["burn"] <= 80,
                (before["stone"], after["stone"]))
    checks.that("persist: the Stirling facing and Manual survive",
                after["stone"]["facing"] == before["stone"]["facing"] == "west"
                and after["stone"]["manual"] == 1, (before["stone"], after["stone"]))
    # The engine kept running through the save and the restart's ticks, so the fuel tank may
    # have paid a few whole milli buckets and the residue tank grown by one; the ids and the
    # coolant (it runs below 100 C) are unchanged.
    checks.that("persist: the three combustion tanks survive",
                (after["iron"]["fuel_id"], after["iron"]["coolant_id"], after["iron"]["residue_id"])
                == (before["iron"]["fuel_id"], before["iron"]["coolant_id"], before["iron"]["residue_id"])
                and 0 <= before["iron"]["fuel_amount"] - after["iron"]["fuel_amount"] <= 4
                and after["iron"]["coolant_amount"] == before["iron"]["coolant_amount"]
                and 0 <= after["iron"]["residue_amount"] - before["iron"]["residue_amount"] <= 1,
                (before["iron"], after["iron"]))
    checks.that("persist: the FE buffer and heat survive",
                before["fe"]["heat"] > 20.5 and after["fe"]["heat"] > 20.5
                and after["fe"]["current_fe"] > 0
                and 0 <= before["fe"]["current_fe"] - after["fe"]["current_fe"]
                <= (before["fe"]["output"] // MICRO) * 10
                   * (after["fe"]["ticks"] - before["fe"]["ticks"]) + 240
                and abs(after["fe"]["heat"] - before["fe"]["heat"]) < 2.0, (before["fe"], after["fe"]))
    checks.that("persist: the FE gears survive",
                sum(1 for slot in after["fe_items"] if slot and slot["item"] == IRON_GEAR) == 4,
                after["fe_items"])
    checks.that("persist: the creative output index survives",
                after["creative"]["output_index"] == before["creative"]["output_index"] == 4,
                (before["creative"], after["creative"]))


def pipes_items(game, checks):
    """The Stirling fuel slot as the only engine item handler, through pipes and hoppers."""
    def slots(pos):
        return game.items(pos)

    def count(pos, item=None):
        return sum(slot["count"] for slot in slots(pos)
                   if slot and (item is None or slot["item"] == item))

    def count_in(items, item):
        return sum(slot["count"] for slot in items if slot and slot["item"] == item)

    def has_item(pos, item):
        return any(slot and slot["item"] == item for slot in slots(pos))

    def stats():
        line = game.command("bc stats")[0]
        return {key: int(re.search(rf"{key}=(\d+)", line).group(1))
                for key in ("pipes", "items", "extracted", "delivered", "dropped")}

    def wait_for(condition, ticks=400, step=5):
        for _ in range(max(1, ticks // step)):
            if condition():
                return True
            game.wait(step)
        return condition()

    def connected_sides(pos):
        state = game.block(*pos)
        return {side for side in ("down", "up", "north", "south", "west", "east")
                if f"{side}=true" in state}

    def gametime():
        return int(re.search(r"(\d+)", " ".join(game.command("time query gametime"))).group(1))

    def replace_slot(pos, slot, item, amount=1):
        # The vanilla command writes the block entity's container slot directly, not through
        # the external ITEMS capability, so it can seed a slot no hopper or pipe may reach.
        game.command(f"item replace block {pos[0]} {pos[1]} {pos[2]} container.{slot} with {item} {amount}")

    # 1. Source chest -> wooden pipe (driven by a redstone engine) -> stone pipes -> powered
    # Stirling engine. Only the Stirling engine answers ITEMS, so coal goes in and lights it;
    # cobblestone is refused and must remain accounted for in the chest, pipes or drops.
    game.new_world("pipes_items", span=30)
    src, wood_pipe, stone1, stone2, target, converter = (
        (2, TOP, 2), (3, TOP, 2), (4, TOP, 2), (5, TOP, 2), (6, TOP, 2), (7, TOP, 2))
    driver, driver_power = (3, TOP + 1, 2), (3, TOP + 2, 2)
    game.set(src, "minecraft:chest")
    game.set(driver, f"{ENGINE}[type=wood,facing=down]")
    game.set(driver_power, "minecraft:redstone_block")
    game.set(wood_pipe, "buildcrafttransport:pipe_holder[kind=wood_item]")
    game.set(stone1, "buildcrafttransport:pipe_holder[kind=stone_item]")
    game.set(stone2, "buildcrafttransport:pipe_holder[kind=stone_item]")
    game.set(target, f"{ENGINE}[type=stone,facing=east]")
    game.set((target[0], TOP - 1, target[2]), "minecraft:redstone_block")
    game.set(converter, CONVERTER)
    game.wait(5)
    game.raw("container", *src, "minecraft:coal", 4, timeout=30)
    wait_for(lambda: count(src, "minecraft:coal") == 0 and stats()["items"] == 0, ticks=700, step=10)
    game.wait(5)
    lit = engine(game, target)
    coal_total = count(src, "minecraft:coal") + count(target, "minecraft:coal") + (1 if lit["burn"] > 0 else 0)
    checks.that("pipes_items: coal goes through the wooden pipe into the powered Stirling engine and lights it",
                lit["burn"] > 0 and lit["pumping"] and coal_total == 4 and stats()["dropped"] == 0,
                (lit, coal_total, stats()))

    game.raw("container", *src, "minecraft:cobblestone", 3, timeout=30)
    before_cobble = stats()
    wait_for(lambda: (count(src, "minecraft:cobblestone") == 3 and stats()["items"] == 0)
             or stats()["dropped"] - before_cobble["dropped"] >= 3, ticks=500, step=10)
    after_cobble = stats()
    returned = count(src, "minecraft:cobblestone")
    in_pipes = after_cobble["items"]
    dropped = after_cobble["dropped"] - before_cobble["dropped"]
    refused = not any(slot and slot["item"] == "minecraft:cobblestone" for slot in slots(target))
    checks.that("pipes_items: cobblestone is refused by the Stirling engine and stays in the chest, pipes or drops",
                refused and returned + in_pipes + dropped == 3,
                (refused, returned, in_pipes, dropped, slots(target), before_cobble, after_cobble))

    # 2. A wooden pipe next to the Stirling engine pulls its fuel slot: coal first, then the
    # empty bucket a burnt lava bucket leaves there.
    eng2, wp2, stone3, sink2 = (2, TOP, 8), (1, TOP, 8), (0, TOP, 8), (-1, TOP, 8)
    drv2, drv2_power = (1, TOP, 9), (1, TOP - 1, 9)
    game.set(eng2, f"{ENGINE}[type=stone,facing=south]")
    game.wait(3)
    game.raw("container", *eng2, "minecraft:coal", 2, timeout=30)
    game.set(wp2, "buildcrafttransport:pipe_holder[kind=wood_item]")
    game.set(stone3, "buildcrafttransport:pipe_holder[kind=stone_item]")
    game.set(sink2, "minecraft:chest")
    game.set(drv2, f"{ENGINE}[type=wood,facing=north]")
    game.set(drv2_power, "minecraft:redstone_block")
    wait_for(lambda: count(sink2, "minecraft:coal") == 2, ticks=600, step=10)
    probe = game.raw("command", f"bc pipe {wp2[0]} {wp2[1]} {wp2[2]}")["chat"][0]
    checks.that("pipes_items: a wooden pipe pulls fuel out of the Stirling engine",
                count(sink2, "minecraft:coal") == 2 and count(eng2, "minecraft:coal") == 0
                and "dir=5" in probe and engine(game, eng2)["burn"] == 0,
                (count(sink2, "minecraft:coal"), slots(eng2), probe, engine(game, eng2)))

    game.set(drv2_power, "minecraft:air")
    wait_for(lambda: (lambda found: found["part"] == 0 and found["power"] == 0 and not found["pumping"])(engine(game, drv2)),
             ticks=120, step=5)
    game.raw("container", *eng2, "minecraft:lava_bucket", 1, timeout=30)
    game.set((eng2[0] + 1, TOP, eng2[2]), "minecraft:redstone_block")
    wait_for(lambda: engine(game, eng2)["burn"] > 0 and has_item(eng2, "minecraft:bucket"), ticks=120, step=5)
    burning = engine(game, eng2)
    game.set(drv2_power, "minecraft:redstone_block")
    wait_for(lambda: count(sink2, "minecraft:bucket") == 1, ticks=600, step=10)
    checks.that("pipes_items: the empty bucket left by a lava bucket is pulled out and the engine keeps burning",
                burning["burn"] > 0 and count(sink2, "minecraft:bucket") == 1
                and not has_item(eng2, "minecraft:bucket") and engine(game, eng2)["burn"] > 0,
                (burning, slots(eng2), slots(sink2), engine(game, eng2)))

    # 3. Hopper table for all five engine types. Above: coal goes only into the Stirling fuel
    # slot, a gear goes nowhere (the FE upgrade slots are EnumAccess.NONE). Below: extraction
    # works only from the Stirling fuel slot; FE gears stay, and directly seeded slots in the
    # other three types are not visible to the hopper.
    game.new_world("pipes_items_hoppers", span=20)
    types = ["wood", "stone", "iron", "creative", "fe"]
    table = {}
    for index, kind in enumerate(types):
        x = index * 4 + 1
        coal_engine, coal_hopper = (x, TOP, 2), (x, TOP + 1, 2)
        game.set(coal_engine, f"{ENGINE}[type={kind},facing=north]")
        game.set(coal_hopper, "minecraft:hopper[facing=down]")
        game.wait(3)
        game.raw("container", *coal_hopper, "minecraft:coal", 1, timeout=30)
        game.wait(25)
        gear_engine, gear_hopper = (x, TOP, 6), (x, TOP + 1, 6)
        game.set(gear_engine, f"{ENGINE}[type={kind},facing=north]")
        game.set(gear_hopper, "minecraft:hopper[facing=down]")
        game.wait(3)
        game.raw("container", *gear_hopper, IRON_GEAR, 1, timeout=30)
        game.wait(25)
        pull_engine, pull_hopper = (x, TOP, 10), (x, TOP - 1, 10)
        game.set(pull_engine, f"{ENGINE}[type={kind},facing=north]")
        game.set(pull_hopper, "minecraft:hopper[facing=east]")
        game.wait(3)
        if kind == "stone":
            game.raw("container", *pull_engine, "minecraft:coal", 2, timeout=30)
        elif kind == "fe":
            if not gears_into_fe(game, pull_engine, IRON_GEAR, 4):
                raise SystemExit("the FE menu did not open in the hopper table")
            game.wait(2)
            replace_slot(pull_engine, 0, "minecraft:coal", 1)
        else:
            replace_slot(pull_engine, 0, "minecraft:coal", 1)
        game.wait(30)
        table[kind] = {
            "insert_coal": {"engine": slots(coal_engine), "hopper": slots(coal_hopper)},
            "insert_gear": {"engine": slots(gear_engine), "hopper": slots(gear_hopper)},
            "extract": {"engine": slots(pull_engine), "hopper": slots(pull_hopper)},
        }
    checks.note("pipes_items: hopper table " + json.dumps(table, ensure_ascii=False))

    insert_coal_ok = all(
        (kind == "stone" and count_in(table[kind]["insert_coal"]["engine"], "minecraft:coal") == 1
         and count_in(table[kind]["insert_coal"]["hopper"], "minecraft:coal") == 0)
        or (kind != "stone" and count_in(table[kind]["insert_coal"]["engine"], "minecraft:coal") == 0
            and count_in(table[kind]["insert_coal"]["hopper"], "minecraft:coal") == 1)
        for kind in types)
    checks.that("pipes_items: a hopper above puts coal only into the Stirling engine",
                insert_coal_ok, {kind: table[kind]["insert_coal"] for kind in types})
    insert_gear_ok = all(
        count_in(table[kind]["insert_gear"]["hopper"], IRON_GEAR) == 1
        and not any(slot and slot["item"] == IRON_GEAR for slot in table[kind]["insert_gear"]["engine"])
        for kind in types)
    checks.that("pipes_items: a hopper above puts a gear into no engine, the FE upgrades included",
                insert_gear_ok, {kind: table[kind]["insert_gear"] for kind in types})
    extract_ok = True
    for kind in types:
        engine_slots = table[kind]["extract"]["engine"]
        hopper_slots = table[kind]["extract"]["hopper"]
        if kind == "stone":
            engine_coal, hopper_coal = count_in(engine_slots, "minecraft:coal"), count_in(hopper_slots, "minecraft:coal")
            extract_ok &= hopper_coal >= 1 and engine_coal < 2 and engine_coal + hopper_coal == 2
        elif kind == "fe":
            extract_ok &= all(slot is None for slot in hopper_slots)
            extract_ok &= count_in(engine_slots, "minecraft:coal") == 1
            extract_ok &= count_in(engine_slots, IRON_GEAR) == 4
        else:
            extract_ok &= all(slot is None for slot in hopper_slots)
            extract_ok &= count_in(engine_slots, "minecraft:coal") == 1
    checks.that("pipes_items: a hopper below extracts only from the Stirling fuel slot",
                extract_ok, {kind: table[kind]["extract"] for kind in types})

    lava_engine, lava_above, lava_below = (1, TOP, 16), (1, TOP + 1, 16), (1, TOP - 1, 16)
    game.set(lava_engine, f"{ENGINE}[type=stone,facing=north]")
    game.set(lava_above, "minecraft:hopper[facing=down]")
    game.set((2, TOP, 16), "minecraft:redstone_block")
    game.wait(3)
    game.raw("container", *lava_above, "minecraft:lava_bucket", 1, timeout=30)
    wait_for(lambda: engine(game, lava_engine)["burn"] > 0 and has_item(lava_engine, "minecraft:bucket"),
             ticks=120, step=5)
    game.set(lava_below, "minecraft:hopper[facing=east]")
    wait_for(lambda: count(lava_below, "minecraft:bucket") == 1, ticks=200, step=5)
    checks.that("pipes_items: a hopper wakes a powered Stirling engine and its lava bucket leaves an extractable empty bucket",
                engine(game, lava_engine)["burn"] > 0 and count(lava_below, "minecraft:bucket") == 1
                and not has_item(lava_engine, "minecraft:bucket")
                and all(slot is None for slot in slots(lava_above)),
                (engine(game, lava_engine), slots(lava_engine), slots(lava_below), slots(lava_above)))

    # 4. All five engine types next to an item pipe, in the three placement orders. A Stirling
    # engine is the only one whose face joins; the screenshot shows the single arm and the
    # connections survive leaving and re-opening the world.
    conn_world = game.new_world("pipes_items_conn", span=20)
    pipe_first = []
    for index, kind in enumerate(types):
        pipe_pos, engine_pos = (index * 2, TOP, 4), (index * 2, TOP, 5)
        game.set(pipe_pos, "buildcrafttransport:pipe_holder[kind=stone_item]")
        game.set(engine_pos, f"{ENGINE}[type={kind},facing=north]")
        game.wait(4)
        joined = "south" in connected_sides(pipe_pos)
        checks.that(f"pipes_items: a pipe placed before a {kind} engine joins it only when it is the Stirling engine",
                    joined == (kind == "stone"), (kind, joined, game.block(*pipe_pos)))
        pipe_first.append(pipe_pos)
    game.set((4, TOP + 2, 0), "minecraft:stone")
    game.stand(4, TOP + 3, 0)
    game.raw("look", 0, 46, timeout=30)
    no_toasts(game)
    game.wait(100)
    shot = game.shot("pipes_items-engines.png")
    checks.that("pipes_items: the five-engine pipe connection screenshot is saved",
                shot.exists() and shot.stat().st_size > 10_000, shot.name)

    engine_first = []
    for index, kind in enumerate(types):
        pipe_pos, engine_pos = (index * 2, TOP, 10), (index * 2, TOP, 11)
        game.set(engine_pos, f"{ENGINE}[type={kind},facing=north]")
        game.set(pipe_pos, "buildcrafttransport:pipe_holder[kind=stone_item]")
        game.wait(4)
        joined = "south" in connected_sides(pipe_pos)
        checks.that(f"pipes_items: a pipe placed after a {kind} engine joins it only when it is the Stirling engine",
                    joined == (kind == "stone"), (kind, joined, game.block(*pipe_pos)))
        engine_first.append(pipe_pos)

    changed = []
    for index, kind in enumerate(types):
        pipe_pos, engine_pos = (index * 2, TOP, 16), (index * 2, TOP, 17)
        initial = "fe" if kind != "fe" else "wood"
        game.set(pipe_pos, "buildcrafttransport:pipe_holder[kind=stone_item]")
        game.set(engine_pos, f"{ENGINE}[type={initial},facing=north]")
        game.wait(4)
        before = "south" in connected_sides(pipe_pos)
        game.set(engine_pos, f"{ENGINE}[type={kind},facing=north]")
        game.wait(4)
        joined = "south" in connected_sides(pipe_pos)
        checks.that(f"pipes_items: changing an engine type to {kind} updates the pipe connection",
                    not before and joined == (kind == "stone"),
                    (kind, before, joined, game.block(*pipe_pos)))
        changed.append(pipe_pos)

    recorded = {pos: connected_sides(pos) for pos in pipe_first + engine_first + changed}
    game.title()
    game.open_world(conn_world)
    game.wait(10)
    after_masks = {pos: connected_sides(pos) for pos in pipe_first + engine_first + changed}
    checks.that("pipes_items: pipe connections are the same after leaving and re-entering the world",
                after_masks == recorded, (recorded, after_masks))

    # 5. A burning Stirling engine in a chunk the player walks away from really unloads and
    # comes back; the saved block entity may be at most the 20-tick writeback behind.
    game.new_world("pipes_items_unload", span=20)
    unload_engine = (4, TOP, 4)
    game.set(unload_engine, f"{ENGINE}[type=stone,facing=east]")
    game.set((4, TOP - 1, 4), "minecraft:redstone_block")
    game.raw("container", *unload_engine, "minecraft:coal", 5, timeout=30)
    game.wait(40)
    before = engine(game, unload_engine)
    coal_before = count(unload_engine, "minecraft:coal")
    before_total = before["burn"] + before["burn_total"] * coal_before
    t0 = gametime()
    game.raw("tp", 500.5, 260, 500.5, timeout=30)
    unloaded_at = None
    for _ in range(60):
        lines = game.raw("command", "data get block 4 200 4")["chat"]
        if any("not loaded" in line.lower() for line in lines):
            unloaded_at = gametime()
            break
        game.wait(1)
    unloaded_engine = " ".join(game.raw("command", "bc engine 4 200 4")["chat"])
    game.raw("tp", 4.5, TOP, 4.5, timeout=30)
    after = None
    for _ in range(60):
        lines = game.raw("command", "bc engine 4 200 4")["chat"]
        if lines and lines[0].startswith("type="):
            after = engine(game, unload_engine)
            break
        game.wait(1)
    checks.that("pipes_items: walking away really unloads the engine's chunk and walking back reloads it",
                unloaded_at is not None and "no engine there" in unloaded_engine and after is not None,
                (t0, unloaded_at, unloaded_engine, after))
    if after is not None and unloaded_at is not None:
        coal_after = count(unload_engine, "minecraft:coal")
        after_total = after["burn"] + after["burn_total"] * coal_after
        elapsed = unloaded_at - t0
        burn_error = after["burn"] - (before["burn"] - elapsed)
        total_error = after_total - (before_total - elapsed)
        checks.that("pipes_items: a burning Stirling engine's saved burn time and fuel total are within 20 ticks after a chunk unload",
                    before["burn"] > 0 and after["burn"] > 0
                    and abs(burn_error) <= 20 and abs(total_error) <= 20,
                    (before, after, t0, unloaded_at, elapsed, burn_error, total_error, before_total, after_total))


def perf(game, checks):
    game.new_world("perf", span=20)
    game.stand(20, TOP + 1, 20)
    # 100 redstone engines in a 10 by 10 grid, each on a redstone block and under a converter.
    for z in range(10):
        game.raw("fill", 0, TOP, z, 18, TOP, z, "minecraft:redstone_block", timeout=30)
        for x in range(0, 20, 2):
            game.set((x, TOP + 1, z), f"{ENGINE}[type=wood,facing=up]")
            game.set((x, TOP + 2, z), CONVERTER)
    game.wait(10)
    stats0 = game.command("bc stats")[0]
    game.command("bc perf 110")
    game.wait(115)
    profile = game.command("bc perf")[0]
    stats1 = game.command("bc stats")[0]
    frame = game.raw("bench", 2, "raw", timeout=30)
    converters = [mj(game, (x, TOP + 2, 0))["fe"][0] for x in range(0, 20, 2)]
    checks.that("perf: 100 redstone engines feed their converters",
                all(value > 0 for value in converters), converters)
    mspt0 = float(re.search(r"mspt=([\d.]+)", stats0).group(1))
    mspt1 = float(re.search(r"mspt=([\d.]+)", stats1).group(1))
    checks.that("perf: the server still ticks the 100-engine scene", mspt1 < 50.0, stats1)
    checks.note(f"perf 100 engines: mspt before {mspt0}, after {mspt1}; profile {profile}; "
                f"frame {json.dumps({key: frame.get(key) for key in ('fps', 'frame_ms', 'p50_ms', 'p95_ms', 'p99_ms', 'max_ms')})}")
    # Switch the scene off and let the buffers drain.
    for z in range(10):
        game.raw("fill", 0, TOP, z, 18, TOP, z, "minecraft:air", timeout=30)
    # A redstone engine heats to 80 % of the 20..250 range (204 C) and cools 0.2 C a tick, so
    # 1,000 ticks leave every one of them at 20 C no matter when it was placed.
    game.wait(1000)
    idle_sample = [engine(game, pos) for pos in
                   ((0, TOP + 1, 0), (18, TOP + 1, 0), (0, TOP + 1, 9),
                    (18, TOP + 1, 9), (10, TOP + 1, 4))]
    checks.that("perf: the switched-off engines are idle (20 C, no buffer, no stroke)",
                all(e["heat"] == 20.0 and e["power"] == 0 and not e["pumping"]
                    and e["part"] == 0 for e in idle_sample), idle_sample)
    game.command("bc perf 110")
    game.wait(115)
    idle_profile = game.command("bc perf")[0]
    idle_after = [engine(game, pos) for pos in
                  ((0, TOP + 1, 0), (18, TOP + 1, 0), (0, TOP + 1, 9),
                   (18, TOP + 1, 9), (10, TOP + 1, 4))]
    checks.that("perf: no engine ticked during the idle measurement",
                [e["ticks"] for e in idle_after] == [e["ticks"] for e in idle_sample],
                ([e["ticks"] for e in idle_sample], [e["ticks"] for e in idle_after]))
    stats2 = game.command("bc stats")[0]
    mspt2 = float(re.search(r"mspt=([\d.]+)", stats2).group(1))
    # The empty-scene control: the same world with the engines and converters removed. The idle
    # 100 engines must be close to it; an absolute mspt would only measure the machine's load.
    for z in range(10):
        game.raw("fill", 0, TOP + 1, z, 18, TOP + 2, z, "minecraft:air", timeout=30)
    game.wait(5)
    game.command("bc perf 110")
    game.wait(115)
    empty_profile = game.command("bc perf")[0]
    stats3 = game.command("bc stats")[0]
    mspt3 = float(re.search(r"mspt=([\d.]+)", stats3).group(1))
    running_total, running_ticks, running_per_tick = profile_cost(profile)
    idle_total, idle_ticks, idle_per_tick = profile_cost(idle_profile)
    empty_total, empty_ticks, empty_per_tick = profile_cost(empty_profile)
    idle_extra = idle_per_tick - empty_per_tick
    running_extra = running_per_tick - empty_per_tick
    checks.that("perf: 100 running redstone engines cost at most 3 ms a tick",
                running_extra <= 3.0,
                (running_total, running_ticks, running_per_tick, empty_per_tick, running_extra, profile))
    # The acceptance is the mod's own callback time (`bc perf`), against the same world with the
    # engines and converters removed: the host's work is the machine's load, not the engine's.
    checks.that("perf: 100 idle engines cost almost nothing",
                idle_extra <= 0.1,
                (idle_per_tick, empty_per_tick, idle_extra, idle_profile, empty_profile))
    checks.note(f"perf: mspt running {mspt1}, idle {mspt2}, empty {mspt3}; "
                f"mod callback running {running_total:.2} ms/{running_ticks} ticks "
                f"({running_per_tick:.3} ms/tick), idle {idle_total:.2} ms/{idle_ticks} ticks "
                f"({idle_per_tick:.3} ms/tick), empty {empty_total:.2} ms/{empty_ticks} ticks "
                f"({empty_per_tick:.3} ms/tick), idle extra {idle_extra:.3} ms/tick; "
                f"profiles: {profile} | {idle_profile} | {empty_profile}")
    stopped = stopped_group()
    checks.that("perf: the mod group was not stopped", not stopped, stopped)
    return game.worlds[-1]


def profile_cost(profile):
    """The server-side mod callback milliseconds and ticks in a `bc perf` report.

    Client hooks (rendering, client ticks) run per frame, not per server tick, so they are
    reported in the note but not charged to the engine's tick cost."""
    ticks = int(re.search(r"ticks=(\d+)", profile).group(1))
    server = {"level_tick_post", "block_entity_update_tag", "contents_changed", "block_changed",
              "payload", "block_entity_on_load", "neighbor_changed", "level_save",
              "level_unload", "chunk_unload"}
    total = sum(float(value) for hook, value in
                re.findall(r"([a-z_]+) calls=\d+ total_ms=([\d.]+)", profile) if hook in server)
    return total, ticks, (total / ticks if ticks else float("inf"))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp07"))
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
        env=dict(os.environ, CARGO_BUILD_JOBS="6"),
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
    game.say(f"## wp07 {time.strftime('%Y-%m-%d %H:%M')} load {os.getloadavg()[0]:.1f} parts {','.join(parts)}")
    try:
        game.start()
        if "iron" in parts:
            worlds["iron"] = iron(game, checks)
        if "fe" in parts:
            worlds["fe"] = fe(game, checks)
        if "chain" in parts:
            worlds["chain"] = chain_rows(game, checks)
        if "click" in parts:
            worlds["click"] = click(game, checks)
        if "creative" in parts:
            worlds["creative"] = creative(game, checks)
        if "progress" in parts:
            worlds["progress"] = progress(game, checks)
        if "ui" in parts:
            worlds["ui"] = ui(game, checks)
        if "persist" in parts and worlds.get("ui"):
            persist(game, checks, worlds["ui"])
        if "pipes_items" in parts:
            pipes_items(game, checks)
        if "perf" in parts:
            worlds["perf"] = perf(game, checks)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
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
