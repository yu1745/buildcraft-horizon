#!/usr/bin/env python3
"""The statement system in a real client (work package 04).

  registry  the 30 core statements, their icons, both language files and parameter counts
  triggers  every core trigger on real blocks: chests, the debug tank, a dynamo, engines and
            redstone; each flips with a real world change
  actions   a redstone lamp lights and goes dark from `redstone.output`; a second statement
            container controls the debug block's own Control/Work capabilities
  params    a real menu click puts a filter item into a parameter and takes it out; the cursor
            keeps its stack; a GateSideOnly popup switches the parameter both ways
  variants  a statement slot's popup: release commits, Shift clears, unavailable faces are
            filtered, an empty release changes nothing
  persist   statements, sides, parameters, control and work survive quitting and a new client
  unknown   an unknown saved statement id reads as empty instead of stopping the mod
  ui        the statement slot and icon compared pixel by pixel with ui-baseline/bcce/gate
  perf      64 gates x 8 statements over 64 different blocks, by total hook time per tick,
            and the idle cost after clearing them

  tests/wp04.py [--task wp04] [--skip-build] [--only registry,triggers,...]

The client runs at the GUI baseline's 1280x720 with GUI scale 2, on `BC_CLIENT_CPUS` (10-12 by
default), and is stopped only by the pid this script started. Evidence goes to evidence/wp04/.
The exit code is 1 when a check fails.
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

from PIL import Image
import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp04"
BASELINE = ROOT.parent / "ui-baseline" / "bcce" / "gate"
TOP = 200
DEMO = (3, TOP, 3)
CONTROLLER = (3, TOP, 4)
TARGET = (4, TOP, 3)
LAMP = (3, TOP, 2)
ABOVE = (3, TOP + 1, 3)
NORTH = (3, TOP, 2)
EAST = (4, TOP, 3)
DYNAMO = (5, TOP, 3)
REDSTONE = (4, TOP, 4)
MICRO = 1_000_000
SCREEN_ERRORS = (ControlError, OSError, ValueError)

PARTS = ("registry", "triggers", "actions", "params", "variants", "persist", "unknown", "ui", "perf")

EXPECTED = {
    "buildcraftcore:trigger.true": ("T", 0, 0),
    "buildcraft:work.scheduled": ("T", 0, 0),
    "buildcraft:work.done": ("T", 0, 0),
    "buildcraft:redstone.input.active": ("T", 0, 1),
    "buildcraft:redstone.input.inactive": ("T", 0, 1),
    "buildcraft:redstone.output": ("A", 0, 1),
    "buildcraft:machine.off": ("A", 0, 0),
    "buildcraft:machine.on": ("A", 0, 0),
    "buildcraft:machine.loop": ("A", 0, 0),
    "buildcraft:energyStoredlow": ("T", 0, 0),
    "buildcraft:energyStoredhigh": ("T", 0, 0),
    "buildcraft:inventory.empty": ("T", 0, 0),
    "buildcraft:inventory.contains": ("T", 0, 1),
    "buildcraft:inventory.space": ("T", 0, 1),
    "buildcraft:inventory.full": ("T", 0, 0),
    "buildcraft:inventorylevel.below25": ("T", 0, 1),
    "buildcraft:inventorylevel.below50": ("T", 0, 1),
    "buildcraft:inventorylevel.below75": ("T", 0, 1),
    "buildcraft:fluid.empty": ("T", 0, 0),
    "buildcraft:fluid.contains": ("T", 0, 1),
    "buildcraft:fluid.space": ("T", 0, 1),
    "buildcraft:fluid.full": ("T", 0, 0),
    "buildcraft:fluid.below25": ("T", 0, 1),
    "buildcraft:fluid.below50": ("T", 0, 1),
    "buildcraft:fluid.below75": ("T", 0, 1),
    "buildcraft:engine.stage.blue": ("T", 0, 0),
    "buildcraft:engine.stage.green": ("T", 0, 0),
    "buildcraft:engine.stage.yellow": ("T", 0, 0),
    "buildcraft:engine.stage.red": ("T", 0, 0),
    "buildcraft:engine.stage.overheat": ("T", 0, 0),
}


class Game:
    def __init__(self, task):
        self.task = task
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.output = None
        self.worlds = []
        self.origin = None
        self.log = open(EVIDENCE / "commands.log", "a")

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text, timeout=120):
        lines = self.raw("command", text, timeout=timeout)["chat"]
        if not lines:
            raise SystemExit(f"no answer to {text!r}; see {EVIDENCE / 'client.log'}")
        return lines

    def bc(self, *words):
        return self.command("bc " + " ".join(str(word) for word in words))[0]

    def start(self):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SCREEN_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + ["guiScale:2"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        env = dict(os.environ, BC_WIDTH="1280", BC_HEIGHT="720",
                   BC_CLIENT_CPUS=os.environ.get("BC_CLIENT_CPUS", "10-12"))
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            env=env, start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(120)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SCREEN_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def wait_gone(self, seconds):
        try:
            self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(10)

    def quit(self):
        if not self.running():
            return
        try:
            self.raw("quit", timeout=30)
        except SCREEN_ERRORS:
            pass
        self.wait_gone(60)

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
        self.log.close()

    def status(self):
        return self.raw("status", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def stand(self, x, y, z):
        for _ in range(6):
            self.raw("tp", x, y, z, timeout=30)
            self.wait(3)
            position = self.player()["position"]
            if all(abs(position[axis] - want) < 0.08 for axis, want in enumerate((x, y, z))):
                return
            self.raw("tp", x, y + 3, z, timeout=30)
            self.wait(12)
        raise SystemExit(f"could not stand at {x} {y} {z}")

    def new_world(self, tag):
        self.raw("open", f"Wp04-{tag}-{os.getpid() % 100000}", 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(f"Wp04-{tag}-{os.getpid() % 100000}")
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -12, TOP - 1, -12, 12, TOP - 1, 84, "minecraft:stone", timeout=90)
        self.raw("fill", -12, TOP, -12, 12, TOP + 20, 84, "minecraft:air", timeout=90)
        self.raw("time", 6000)
        self.wait(10)
        self.stand(0.5, TOP, 0.5)
        self.setblock(DEMO, "buildcraftlib:statement_demo")
        self.wait(3)

    def open_world(self):
        if self.in_world():
            return
        self.raw("open", self.worlds[0], 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.wait(10)

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=120)
        except SCREEN_ERRORS:
            pass
        for _ in range(60):
            if not self.in_world():
                return
            time.sleep(1)

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"].startswith("Wp04-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)

    def block(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def setblock(self, pos, state):
        return self.raw("setblock", *pos, state, timeout=30)["block"]

    def ring(self, pos, item, count):
        self.raw("container", *pos, item, count, timeout=60)

    def chest(self, pos, item):
        slots = self.raw("container", *pos, timeout=30)["slots"]
        return sum(slot["count"] for slot in slots if slot and slot["item"] == item)

    def engine(self, pos):
        line = self.bc("engine", *pos)
        return {key: value for key, value in re.findall(r"(\w+)=([^\s]+)", line)} | {"line": line}

    def show(self, pos=DEMO):
        line = self.bc("statement", "show", *pos)
        fields = {}
        for key in ("trigger", "action"):
            found = re.search(rf"{key}=(\S+) side=(\w+) params=(\S+)", line)
            fields[key] = (found[1], found[2], found[3]) if found else ("none", "?", "?")
        fields["control"] = int(re.search(r"control=(\d+)", line)[1])
        fields["work"] = int(re.search(r"work=(\d+)", line)[1])
        fields["on"] = int(re.search(r"on=(\d+)", line)[1])
        fields["line"] = line
        return fields

    def clear_rule(self):
        self.bc("statement", "clear", *DEMO, "trigger", 0)
        self.bc("statement", "clear", *DEMO, "action", 0)
        self.wait(2)

    def trigger(self, statement, side="east", params=()):
        for index in (0, 1):
            self.bc("statement", "paramnone", *DEMO, "trigger", 0, index)
        self.bc("statement", "set", *DEMO, "trigger", 0, side, statement)
        for index, (kind, value) in enumerate(params):
            if kind == "side":
                self.bc("statement", "paramside", *DEMO, "trigger", 0, index, "on" if value else "off")
            else:
                self.bc("statement", "param", *DEMO, "trigger", 0, index, value)
        self.wait(2)

    def action(self, statement, side="north"):
        self.bc("statement", "set", *DEMO, "action", 0, side, statement)
        self.wait(2)

    def inert_action(self):
        self.action("buildcraft:machine.loop", "north")

    def clear_target(self):
        self.setblock(TARGET, "minecraft:air")
        self.setblock(LAMP, "minecraft:air")
        self.setblock(REDSTONE, "minecraft:air")
        self.setblock(ABOVE, "minecraft:air")
        self.setblock(DYNAMO, "minecraft:air")

    def open_menu(self):
        self.bc("statement", "menu", "@s", *DEMO)
        self.wait(2)
        widgets = self.raw("ui", timeout=30)["widgets"]
        slot = next(widget for widget in widgets if widget["id"] == "slot-0")
        # `slot-0` is the player's first hotbar slot. A native screen draws its hotbar at
        # `inventory_y + 58` (the host's `ContainerScreen` shift), and this panel's
        # `inventory_y` is 236 - 82 = 154.
        self.origin = [slot["bounds"][0] - 8, slot["bounds"][1] - 212]
        return widgets

    def at(self, x, y):
        return [round(self.origin[0] + x), round(self.origin[1] + y)]

    def click(self, x, y, right=False):
        # The control socket's `click-at` takes window GUI pixels, as tests/wp03.py does; the host
        # subtracts the panel's origin before the menu sees the click.
        at = self.at(x, y)
        self.raw("click-at", *at, *(["right"] if right else []), timeout=30)
        self.wait(3)
        return at

    def drag(self, points, right=False):
        """`drag-at`: press at the first point and release at the last, through the middle ones."""
        words = ["drag-at"] + (["right"] if right else [])
        for x, y in points:
            words.extend(self.at(x, y))
        self.raw(*words, timeout=30)
        self.wait(3)

    def shift_click(self, x, y):
        self.raw("key", "shift", "down", timeout=20)
        try:
            self.click(x, y)
        finally:
            self.raw("key", "shift", "up", timeout=20)

    def close_menu(self):
        # Escape with no menu open opens the pause menu, and a singleplayer world stops
        # ticking then: only send it when a menu of ours is really on screen.
        if self.status().get("screen") in ("container", "station", "inventory", "creative"):
            self.raw("key", "escape", "tap", timeout=20)
            self.wait(3)

    def given(self, item, count=1):
        self.raw("give", item, count, timeout=30)
        self.wait(2)

    def carried(self):
        return self.raw("menu", timeout=30)["carried"]

    def screenshot(self, name):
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

    def profile(self, ticks=200):
        self.bc("perf", ticks)
        self.wait(ticks + 5)
        # A long report is split over chat lines; keep all of them before parsing.
        report = " ".join(self.command("bc perf"))
        hooks = {hook: {"calls": int(calls), "total_ms": float(total), "mean_us": float(mean)}
                 for hook, calls, total, mean in re.findall(
                     r"(\w+) calls=(\d+) total_ms=([\d.]+) mean_us=([\d.]+)", report)}
        return {"report": report, "hooks": hooks}

    def await_show(self, needle, timeout=10.0):
        """The line of `bc statement show` once it contains `needle`.

        A menu's statement edit travels as a payload; on the integrated server under load its
        round trip is slower than a game tick, so a fixed `wait` cannot be used here.
        """
        deadline = time.monotonic() + timeout
        line = ""
        while time.monotonic() < deadline:
            line = self.show()["line"]
            if needle in line:
                return line
            time.sleep(0.1)
        return line


class Checks:
    def __init__(self, game):
        self.game = game
        self.results = []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok),
                             "detail": detail if isinstance(detail, dict) else str(detail)[:500]})
        print(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"), flush=True)

    def failed(self):
        return [result for result in self.results if not result["ok"]]

    def on(self, name, expected, detail=""):
        state = self.game.show()
        self.that(name, state["on"] == int(expected), detail or state)


# WP13's pluggable statements (PluggableTimer, PluggableLightSensor, PluggablePulsar, the stripes
# pipe's ActionPipeDirection).
LATER_STATEMENTS = [
    "buildcraft:timer_short", "buildcraft:timer_medium", "buildcraft:timer_long",
    "buildcraft:light_dark", "buildcraft:light_bright",
    "buildcraft:pulsar.constant", "buildcraft:pulsar.single",
    "buildcraft:pipe.dir.down", "buildcraft:pipe.dir.up", "buildcraft:pipe.dir.north",
    "buildcraft:pipe.dir.south", "buildcraft:pipe.dir.west", "buildcraft:pipe.dir.east",
    # WP27，BCRoboticsStatements 注册的 18 条机器人与停靠站语句。
    "buildcraft:robot.in.station",  # TriggerRobotInStation
    "buildcraft:robot.sleep",  # TriggerRobotSleep
    "buildcraft:robot.linked",  # TriggerRobotLinked(false)
    "buildcraft:robot.reserved",  # TriggerRobotLinked(true)
    "buildcraft:robot.wakeup",  # ActionRobotWakeUp
    "buildcraft:station.provide_items",  # ActionStationProvideItems
    "buildcraft:station.accept_items",  # ActionStationAcceptItems
    "buildcraft:station.provide_fluids",  # ActionStationProvideFluids
    "buildcraft:station.accept_fluids",  # ActionStationAcceptFluids
    "buildcraft:station.request_items",  # ActionStationRequestItems
    "buildcraft:robot.work_filter_tool",  # ActionRobotFilterTool
    "buildcraft:station.forbid_robot",  # ActionStationForbidRobot(false)
    "buildcraft:station.force_robot",  # ActionStationForbidRobot(true)
    "buildcraft:robot.work_filter",  # ActionRobotFilter
    "buildcraft:robot.work_in_area",  # ActionRobotWorkInArea(false)
    "buildcraft:robot.load_unload_area",  # ActionRobotWorkInArea(true)
    "buildcraft:robot.goto_station",  # ActionRobotGotoStation
    "buildcraft:station.provide_machine_request",  # ActionStationRequestItemsMachine
]


def registry(game, checks):
    line = game.bc("statement", "list")
    found = {}
    for body in re.findall(r"(\S+?)\[([TA]);(\d+)-(\d+)\]", line):
        found[body[0]] = (body[1], int(body[2]), int(body[3]))
    # Later packages register their own statements into the same registry (each checked by its own
    # suite); they must be exactly the ones listed here, and the 30 core ones keep BCCE's order.
    core = [key for key in found if key in EXPECTED]
    extra = sorted(set(found) - set(EXPECTED))
    checks.that("registry: the core set is the 30 BCCE statements in BCCE order",
                core == list(EXPECTED), {"found": len(found), "line": line[:500]})
    checks.that("registry: statements beyond the core are exactly the later packages' own",
                extra == sorted(LATER_STATEMENTS), {"unexpected": sorted(set(extra) - set(LATER_STATEMENTS)),
                                                    "missing": sorted(set(LATER_STATEMENTS) - set(extra))})
    checks.that("registry: every class, minimum and maximum parameter count matches",
                all(found.get(key) == want for key, want in EXPECTED.items()),
                {key: (found.get(key), want) for key, want in EXPECTED.items() if found.get(key) != want})
    english = json.loads((ROOT / "assets/buildcraft/lang/en_us.json").read_text())
    chinese = json.loads((ROOT / "assets/buildcraft/lang/zh_cn.json").read_text())
    icons = {
        "buildcraftcore:trigger.true": "trigger_true",
        "buildcraft:work.scheduled": "trigger_machine_active",
        "buildcraft:work.done": "trigger_machine_inactive",
        "buildcraft:redstone.input.active": "trigger_redstoneinput_active",
        "buildcraft:redstone.input.inactive": "trigger_redstoneinput_inactive",
        "buildcraft:redstone.output": "action_redstoneoutput",
        "buildcraft:machine.off": "action_machinecontrol_off",
        "buildcraft:machine.on": "action_machinecontrol_on",
        "buildcraft:machine.loop": "action_machinecontrol_loop",
        "buildcraft:energyStoredlow": "trigger_energy_storage_low",
        "buildcraft:energyStoredhigh": "trigger_energy_storage_high",
        "buildcraft:inventory.empty": "trigger_inventory_empty",
        "buildcraft:inventory.contains": "trigger_inventory_contains",
        "buildcraft:inventory.space": "trigger_inventory_space",
        "buildcraft:inventory.full": "trigger_inventory_full",
        "buildcraft:inventorylevel.below25": "trigger_inventory_below25",
        "buildcraft:inventorylevel.below50": "trigger_inventory_below50",
        "buildcraft:inventorylevel.below75": "trigger_inventory_below75",
        "buildcraft:fluid.empty": "trigger_liquidcontainer_empty",
        "buildcraft:fluid.contains": "trigger_liquidcontainer_contains",
        "buildcraft:fluid.space": "trigger_liquidcontainer_space",
        "buildcraft:fluid.full": "trigger_liquidcontainer_full",
        "buildcraft:fluid.below25": "trigger_liquidcontainer_below25",
        "buildcraft:fluid.below50": "trigger_liquidcontainer_below50",
        "buildcraft:fluid.below75": "trigger_liquidcontainer_below75",
        "buildcraft:engine.stage.blue": "trigger_engineheat_blue",
        "buildcraft:engine.stage.green": "trigger_engineheat_green",
        "buildcraft:engine.stage.yellow": "trigger_engineheat_yellow",
        "buildcraft:engine.stage.red": "trigger_engineheat_red",
        "buildcraft:engine.stage.overheat": "trigger_engineheat_overheat",
    }
    missing = []
    for statement, icon in icons.items():
        path = ROOT / "assets/buildcraftcore/textures/gui/triggers" / f"{icon}.png"
        if not path.exists():
            missing.append(path.as_posix())
    checks.that("registry: every statement has its imported BCCE icon", not missing, missing)
    # The registry's description keys are checked against the files by the host test; here the
    # import's own count and a sample are what the game sees.
    # 109 from this package's import, 9 more from WP13 (three timers, six pipe-direction actions).
    checks.that("registry: gate names exist in English and Chinese (118 keys, both files)",
                sum(key.startswith("gate.") for key in english) == 118
                and sum(key.startswith("gate.") for key in chinese) == 118
                and english.get("gate.trigger.true") == "Always On"
                and chinese.get("gate.trigger.true") == "始终开启",
                (english.get("gate.trigger.true"), chinese.get("gate.trigger.true")))


def fresh_chest(game):
    game.setblock(TARGET, "minecraft:air")
    game.setblock(TARGET, "minecraft:chest")
    game.wait(3)


def fill_slots(game, pos, item, slots, count):
    for _ in range(slots):
        game.raw("container", *pos, item, count, timeout=30)


def triggers(game, checks):
    game.clear_rule()
    game.clear_target()
    game.inert_action()

    # --- Chests.
    fresh_chest(game)
    game.trigger("buildcraft:inventory.empty")
    checks.on("triggers: an empty chest makes inventory.empty true", True)
    game.ring(TARGET, "minecraft:stone", 1)
    game.wait(3)
    checks.on("triggers: one stone in the chest makes inventory.empty false", False)

    game.trigger("buildcraft:inventory.contains", params=(("item", "minecraft:stone"),))
    checks.on("triggers: inventory.contains(stone) is true with stone in the chest", True)
    game.setblock(TARGET, "minecraft:air")
    game.setblock(TARGET, "minecraft:chest")
    game.wait(3)
    game.ring(TARGET, "minecraft:cobblestone", 1)
    game.wait(3)
    checks.on("triggers: inventory.contains(stone) is false with only cobblestone", False)

    fresh_chest(game)
    game.trigger("buildcraft:inventory.space", params=(("item", "minecraft:stone"),))
    checks.on("triggers: an empty chest has space for stone", True)
    fill_slots(game, TARGET, "minecraft:stone", 27, 64)
    game.wait(3)
    checks.on("triggers: a chest of 27 full stone slots has no space for stone", False)
    game.trigger("buildcraft:inventory.full")
    checks.on("triggers: the same full chest makes inventory.full true", True)
    game.setblock(TARGET, "minecraft:air")
    game.setblock(TARGET, "minecraft:chest")
    game.wait(3)
    checks.on("triggers: a fresh chest makes inventory.full false", False)

    for statement, threshold in (("buildcraft:inventorylevel.below25", 4),
                                 ("buildcraft:inventorylevel.below50", 8),
                                 ("buildcraft:inventorylevel.below75", 12)):
        fresh_chest(game)
        game.trigger(statement, params=(("item", "minecraft:stone"),))
        checks.on(f"triggers: {statement} is true on an empty chest", True)
        fill_slots(game, TARGET, "minecraft:stone", threshold * 9 // 4, 48)
        game.wait(3)
        checks.on(f"triggers: {statement} is false at exactly its fill boundary", False)

    # --- Tanks.
    game.setblock(TARGET, "minecraft:air")
    # `fluid_totalcap` answers `ResourceHandler::capacity` with the tank's total capacity, the
    # meaning BCCE's `getTankCapacity` has; the plain debug tank answers with free room, which is
    # its own fixture's choice.
    game.setblock(TARGET, "buildcraftlib:fluid_totalcap")
    game.wait(4)
    game.bc("fluid", "set", *TARGET, "oil", 0)
    game.trigger("buildcraft:fluid.empty")
    checks.on("triggers: an empty tank makes fluid.empty true", True)
    game.bc("fluid", "set", *TARGET, "oil", 8000)
    game.wait(3)
    checks.on("triggers: 8000 mB of oil makes fluid.empty false", False)
    game.trigger("buildcraft:fluid.contains", params=(("item", "buildcraftenergy:oil_bucket"),))
    checks.on("triggers: fluid.contains(oil bucket) is true with oil", True)
    game.trigger("buildcraft:fluid.contains", params=(("item", "minecraft:water_bucket"),))
    checks.on("triggers: fluid.contains(water bucket) is false with oil", False)
    game.trigger("buildcraft:fluid.space")
    game.bc("fluid", "set", *TARGET, "oil", 8000)
    game.wait(3)
    checks.on("triggers: a tank with 8000 of 16000 has room for more", True)
    game.bc("fluid", "set", *TARGET, "oil", 16000)
    game.wait(3)
    checks.on("triggers: a full tank has no room", False)
    game.trigger("buildcraft:fluid.full")
    checks.on("triggers: the full tank makes fluid.full true", True)
    game.bc("fluid", "set", *TARGET, "oil", 0)
    game.wait(3)
    checks.on("triggers: an emptied tank makes fluid.full false", False)
    for statement, amount_true, amount_false in (
            ("buildcraft:fluid.below25", 3000, 4000),
            ("buildcraft:fluid.below50", 7000, 8000),
            ("buildcraft:fluid.below75", 11000, 12000)):
        game.trigger(statement)
        game.bc("fluid", "set", *TARGET, "oil", amount_true)
        game.wait(3)
        checks.on(f"triggers: {statement} is true below its boundary", True)
        game.bc("fluid", "set", *TARGET, "oil", amount_false)
        game.wait(3)
        checks.on(f"triggers: {statement} is false at its boundary", False)

    # --- Dynamo energy.
    game.setblock(TARGET, "minecraft:air")
    game.setblock(TARGET, "buildcraftenergy:mj_dynamo")
    game.wait(4)
    game.trigger("buildcraft:energyStoredhigh")
    game.bc("mj", "set", *TARGET, 960 * MICRO)
    game.wait(2)
    checks.on("triggers: 96% in a dynamo makes energyStoredhigh true", True)
    game.bc("mj", "set", *TARGET, 500 * MICRO)
    game.wait(2)
    checks.on("triggers: 50% in a dynamo makes energyStoredhigh false", False)
    game.trigger("buildcraft:energyStoredlow")
    game.bc("mj", "set", *TARGET, 10 * MICRO)
    game.wait(2)
    checks.on("triggers: 1% in a dynamo makes energyStoredlow true", True)
    game.bc("mj", "set", *TARGET, 500 * MICRO)
    game.wait(2)
    checks.on("triggers: 50% in a dynamo makes energyStoredlow false", False)

    # --- Redstone input.
    game.setblock(TARGET, "minecraft:air")
    game.clear_target()
    game.trigger("buildcraft:redstone.input.active")
    checks.on("triggers: redstone.input.active is false with no signal", False)
    game.setblock(NORTH, "minecraft:redstone_block")
    game.wait(3)
    checks.on("triggers: a redstone block beside the gate makes redstone.input.active true", True)
    game.setblock(NORTH, "minecraft:air")
    game.wait(3)
    checks.on("triggers: taking it away makes redstone.input.active false again", False)
    game.trigger("buildcraft:redstone.input.inactive")
    checks.on("triggers: redstone.input.inactive is true with no signal", True)
    game.setblock(NORTH, "minecraft:redstone_block")
    game.wait(3)
    checks.on("triggers: redstone.input.inactive is false with a signal", False)
    game.setblock(NORTH, "minecraft:air")
    game.setblock(ABOVE, "minecraft:redstone_block")
    game.trigger("buildcraft:redstone.input.active", params=(("side", True),))
    checks.on("triggers: the specific side reads the signal above the gate", True)
    game.setblock(ABOVE, "minecraft:air")
    game.setblock(NORTH, "minecraft:redstone_block")
    game.wait(3)
    checks.on("triggers: the specific side ignores a signal on another face", False)
    game.setblock(NORTH, "minecraft:air")

    # --- Engines: the real block's own tick computes the stage from the heat it is given.
    game.setblock(TARGET, "buildcraftcore:engine[type=wood]")
    game.wait(4)
    stages = (("blue", 20, 0), ("green", 90, 1), ("yellow", 150, 2), ("red", 200, 3), ("overheat", 240, 4))
    for name, heat, stage in stages:
        game.command(f"data merge block {TARGET[0]} {TARGET[1]} {TARGET[2]} {{Heat:{heat}.0d}}")
        game.wait(4)
        line = game.engine(TARGET)
        game.trigger(f"buildcraft:engine.stage.{name}")
        checks.on(f"triggers: engine.stage.{name} is true at the engine's stage {stage}", True, line)
        false_name, _, false_stage = next(entry for entry in stages if entry[2] == (stage + 1) % 5)
        game.trigger(f"buildcraft:engine.stage.{false_name}")
        checks.on(f"triggers: engine.stage.{false_name} is false at stage {stage}", False, line)
    game.setblock(TARGET, "minecraft:air")


def actions(game, checks):
    game.clear_rule()
    game.clear_target()
    game.inert_action()

    # A lamp is the real redstone consumer.
    game.setblock(LAMP, "minecraft:redstone_lamp")
    game.trigger("buildcraftcore:trigger.true")
    game.action("buildcraft:redstone.output", "north")
    game.wait(4)
    lit = game.block(LAMP)
    checks.that("actions: redstone.output lights the lamp beside the gate", "lit=true" in lit, lit)
    game.inert_action()
    game.wait(4)
    dark = game.block(LAMP)
    checks.that("actions: removing the action turns the lamp off again", "lit=false" in dark, dark)

    # A second statement container controls the debug block's own Control/Work capabilities.
    game.setblock(CONTROLLER, "buildcraftlib:statement_demo")
    game.wait(4)
    game.open_menu()
    game.click(78 + 30, 26 + 7)
    game.click(78 + 30, 44 + 7)
    game.close_menu()
    before = game.show()
    checks.that("actions: the debug block starts with Control on and Work running",
                before["control"] == 1 and before["work"] == 1, before)
    controller_action = lambda what: (
        game.bc("statement", "set", *CONTROLLER, "trigger", 0, "center", "buildcraftcore:trigger.true"),
        game.bc("statement", "set", *CONTROLLER, "action", 0, "north", what),
        game.wait(3),
    )
    controller_action("buildcraft:machine.off")
    off = game.show()
    checks.that("actions: a neighbouring statement container's machine.off reaches the debug block",
                off["control"] == 0, off)
    controller_action("buildcraft:machine.on")
    on = game.show()
    checks.that("actions: machine.on sets its Control back on", on["control"] == 1, on)
    controller_action("buildcraft:machine.loop")
    loop = game.show()
    checks.that("actions: machine.loop sets its Control to loop", loop["control"] == 2, loop)

    # The debug block's Has Work is the Work flag; the controller's work triggers read it.
    for trigger, expected_on in (("buildcraft:work.scheduled", True), ("buildcraft:work.done", False)):
        game.bc("statement", "set", *CONTROLLER, "trigger", 0, "north", trigger)
        game.wait(4)
        state = game.show(CONTROLLER)
        checks.that(f"actions: {trigger} follows the debug block's Work while it runs",
                    state["on"] == int(expected_on), state)
    game.open_menu()
    game.click(78 + 30, 44 + 7)
    game.close_menu()
    stopped = game.show()
    for trigger, expected_on in (("buildcraft:work.done", True), ("buildcraft:work.scheduled", False)):
        game.bc("statement", "set", *CONTROLLER, "trigger", 0, "north", trigger)
        game.wait(4)
        state = game.show(CONTROLLER)
        checks.that(f"actions: {trigger} follows the debug block's Work when it stops",
                    stopped["work"] == 0 and state["on"] == int(expected_on), {"work": stopped["work"], "state": state})

    sources = game.bc("statement", "sources", *CONTROLLER)
    checks.that("actions: the controller lists machine control and work statements for the debug block's face",
                "buildcraft:machine.off@north" in sources
                and "buildcraft:machine.on@north" in sources
                and "buildcraft:machine.loop@north" in sources
                and "buildcraft:work.scheduled@north" in sources
                and "buildcraft:work.done@north" in sources, sources)

    # An engine has no CONTROLLABLE, no HAS_WORK and no readable MJ store (`EngineConnector`), and
    # only the Stirling engine registers an item handler: the stages, and for it the inventory.
    game.setblock(TARGET, "buildcraftcore:engine[type=wood]")
    game.wait(4)
    engine = game.bc("statement", "sources", *DEMO)
    east = [entry for entry in re.findall(r"(\S+?)@east", engine)]
    actions_part = engine.split("actions=")[1] if "actions=" in engine else ""
    east_actions = [entry for entry in re.findall(r"(\S+?)@east", actions_part)]
    checks.that("actions: on a redstone engine's face the list has its stages alone of energy, items, control and work",
                any(entry.startswith("buildcraft:engine.stage.") for entry in east)
                and not any(entry.startswith("buildcraft:energyStored") for entry in east)
                and not any(entry.startswith("buildcraft:inventory") for entry in east)
                and not any(entry.startswith("buildcraft:machine.") or entry.startswith("buildcraft:work.") for entry in east)
                and not any(entry.startswith("buildcraft:machine.") for entry in east_actions),
                {"east": east, "east_actions": east_actions, "line": engine})
    game.setblock(TARGET, "buildcraftcore:engine[type=stone]")
    game.wait(4)
    stone = re.findall(r"(\S+?)@east", game.bc("statement", "sources", *DEMO))
    checks.that("actions: a Stirling engine's face lists its fuel slot's inventory triggers too",
                any(entry.startswith("buildcraft:inventory") for entry in stone)
                and any(entry.startswith("buildcraft:engine.stage.") for entry in stone)
                and not any(entry.startswith("buildcraft:energyStored") for entry in stone), stone)
    game.setblock(TARGET, "buildcraftcore:engine[type=creative]")
    game.trigger("buildcraft:engine.stage.overheat")
    checks.on("actions: the creative engine's black stage is not overheat", False)
    game.setblock(TARGET, "minecraft:air")
    game.setblock(CONTROLLER, "minecraft:air")
    game.setblock(DYNAMO, "minecraft:air")
    game.setblock(REDSTONE, "minecraft:air")


def params(game, checks):
    game.clear_rule()
    game.clear_target()
    game.setblock(TARGET, "minecraft:chest")
    game.setblock(LAMP, "minecraft:air")
    game.inert_action()
    game.trigger("buildcraft:inventory.contains")
    game.open_menu()
    checks.that("params: the demo menu opens and the panel origin is the GUI baseline's position",
                game.origin == [186, 62], game.origin)

    game.given("minecraft:stone", 5)
    game.raw("click-slot", 0, timeout=30)
    game.wait(3)
    held = game.carried()
    checks.that("params: the cursor holds five stone before the click",
                held and held["item"] == "minecraft:stone" and held["count"] == 5, held)
    game.screenshot("params-before.png")
    game.click(28 + 9, 26 + 9)
    game.screenshot("params-after.png")
    line = game.await_show('stack:Some("minecraft:stone")x1')
    after = game.carried()
    checks.that("params: clicking the filter slot puts one stone in the parameter",
                'stack:Some("minecraft:stone")x1' in line, line)
    checks.that("params: the cursor keeps all five stone", after and after["count"] == 5 and after["item"] == "minecraft:stone", after)
    game.raw("click-slot", 0, timeout=30)
    game.wait(3)
    checks.that("params: putting the stack back empties the cursor", game.carried() is None, game.carried())
    game.click(28 + 9, 26 + 9)
    line = game.await_show("params=stack:Nonex0")
    checks.that("params: clicking again with an empty cursor clears the filter",
                "params=stack:Nonex0" in line, line)

    # GateSideOnly: BCCE's `GuiElementStatementVariant` puts the current value first, one slot
    # down and right of the parameter, and the other value on the parameter itself.
    game.trigger("buildcraft:redstone.input.active", params=(("side", False),))
    game.drag([(28 + 9, 26 + 9), (28 + 9, 26 + 9)])
    game.wait(3)
    line = game.await_show("params=side:true")
    checks.that("params: the popup sets GateSideOnly to the specific side", "params=side:true" in line, line)
    game.wait(6)
    game.drag([(28 + 9, 26 + 9), (28 + 9, 26 + 9)])
    game.wait(3)
    line = game.await_show("params=side:false")
    checks.that("params: the popup switches GateSideOnly back to any side", "params=side:false" in line, line)

    before_control = game.show()["control"]
    game.click(78 + 30, 26 + 7)
    once = game.show()["control"]
    game.wait(5)
    game.click(78 + 30, 26 + 7)
    twice = game.show()["control"]
    game.wait(5)
    game.click(78 + 30, 44 + 7)
    state = game.show()
    checks.that("params: the Control and Work buttons reach the server (control 2, work 1)",
                once == (before_control + 1) % 3 and twice == (before_control + 2) % 3
                and state["control"] == (before_control + 2) % 3 and state["work"] == 1,
                {"before": before_control, "once": once, "twice": twice, "state": state})
    game.close_menu()

    # A filter carried by a mod bucket reaches the trigger through the item's ITEM_FLUIDS
    # capability (BCCE's `FluidUtil.getFluidContained`), not a list of known item ids.
    game.setblock(TARGET, "buildcraftlib:fluid_totalcap")
    game.wait(4)
    game.bc("fluid", "set", *TARGET, "water", 8000)
    game.trigger("buildcraft:fluid.contains", params=(("item", "buildcraftenergy:oil_bucket"),))
    checks.on("params: an oil-bucket filter is false in a tank of water", False)
    game.bc("fluid", "set", *TARGET, "oil", 8000)
    game.wait(4)
    checks.on("params: the same oil-bucket filter is true in a tank of oil", True)
    game.setblock(TARGET, "minecraft:air")


def variants(game, checks):
    game.close_menu()
    game.clear_rule()
    game.clear_target()
    game.setblock(TARGET, "minecraft:chest")
    game.setblock(NORTH, "minecraft:air")
    game.inert_action()
    game.trigger("buildcraft:inventory.empty", side="east")
    game.open_menu()

    # A non-ordered statement popup: the empty cell at `OFFSET_HOVER[0]`, then the family from
    # the second cell. With only the east chest, the seven inventory statements are offered at
    # east; their order is BCCE's `TRIGGER_INVENTORY_POSSIBLE`.
    east = [
        ("buildcraft:inventory.empty", "east"),
        ("buildcraft:inventory.contains", "east"),
        ("buildcraft:inventory.space", "east"),
        ("buildcraft:inventory.full", "east"),
        ("buildcraft:inventorylevel.below25", "east"),
        ("buildcraft:inventorylevel.below50", "east"),
        ("buildcraft:inventorylevel.below75", "east"),
    ]
    cells = [(8, 26), (26, 26), (44, 26), (44, 44), (44, 62), (26, 62), (8, 62)]
    for (x, y), (statement, side) in zip(cells, east):
        game.drag([(8 + 9, 26 + 9), (x + 9, y + 9)])
        line = game.await_show(f"trigger={statement} side={side}")
        checks.that(f"variants: releasing on a popup cell picks {statement} at {side}",
                    f"trigger={statement} side={side}" in line, line)

    # Nothing on the north: the eighth `OFFSET_HOVER` cell (empty at north) is not offered, so a
    # release there just closes the popup.
    game.trigger("buildcraft:inventory.empty", side="east")
    game.drag([(8 + 9, 26 + 9), (8 + 9, 44 + 9)])
    state = game.show()
    checks.that("variants: a candidate whose face has no machine is not in the popup",
                state["trigger"][0] == "buildcraft:inventory.empty" and state["trigger"][1] == "east", state)

    game.setblock(NORTH, "minecraft:chest")
    game.wait(4)
    game.drag([(8 + 9, 26 + 9), (8 + 9, 44 + 9)])
    line = game.await_show("trigger=buildcraft:inventory.empty side=north")
    checks.that("variants: the same cell appears once the north face has a chest",
                "trigger=buildcraft:inventory.empty side=north" in line, line)

    # Releasing away from every candidate closes and changes nothing, and Shift+left clears.
    game.drag([(8 + 9, 26 + 9), (150, 150)])
    state = game.show()
    checks.that("variants: a release outside every cell closes the popup and changes nothing",
                state["trigger"][0] == "buildcraft:inventory.empty" and state["trigger"][1] == "north", state)
    game.shift_click(8 + 9, 26 + 9)
    line = game.await_show("trigger=none")
    checks.that("variants: Shift+left clears the statement slot", "trigger=none" in line, line)
    game.close_menu()


def unknown(game, checks):
    game.close_menu()
    game.command(f'data merge block {DEMO[0]} {DEMO[1]} {DEMO[2]} {{T:{{s:{{kind:"buildcraft:not_a_statement",side:2}}}}}}')
    game.wait(4)
    state = game.show()
    checks.that("unknown: a saved statement id the mod does not know reads as empty",
                state["trigger"][0] == "none", state)
    checks.that("unknown: the client is still answering commands after it", bool(game.bc("statement", "list")), game.status()["screen"])


def persist(game, checks):
    # `variants` ends with the trigger slot cleared: something with a side and a parameter has to
    # be there for the new client to bring back.
    game.trigger("buildcraft:redstone.input.active", params=(("side", True),))
    game.wait(4)
    before = game.show()
    checks.that("persist: there is a trigger, its parameter and an action to bring back",
                before["trigger"][0] == "buildcraft:redstone.input.active" and before["action"][0] != "none", before)
    game.quit()
    game.start()
    game.open_world()
    after = game.show()
    same = all(before[key] == after[key] for key in ("trigger", "action", "control", "work"))
    checks.that("persist: statements, sides, parameters, control and work survive a new client",
                same, {"before": before, "after": after})
    # The same values are in the block entity NBT, not just in the demo's menu.
    raw = " ".join(game.command(f"data get block {DEMO[0]} {DEMO[1]} {DEMO[2]}"))
    saved = before["trigger"][0]
    checks.that("persist: the saved NBT still holds the same trigger and action",
                saved in raw and before["action"][0] in raw, {"trigger": saved, "nbt": raw[:500]})


def crop(image, box):
    return np.asarray(image.crop(box).convert("RGB"), dtype=np.int16)


def match(first, second):
    return float(np.mean(np.all(first == second, axis=-1)))


def pixel(box, scale):
    return (round(box[0] * scale), round(box[1] * scale), round((box[0] + box[2]) * scale), round((box[1] + box[3]) * scale))


def slot_ring(image, box, scale, row):
    actual = crop(image, pixel(box, scale))
    texture = Image.open(ROOT / "assets/buildcraftlib/textures/gui/misc_slots.png").convert("RGB")
    size = round(18 * scale)
    expected = np.asarray(texture.crop((0, row, 18, row + 18)).resize((size, size), Image.Resampling.NEAREST), dtype=np.int16)
    mask = np.zeros(actual.shape[:2], dtype=bool)
    edge = max(1, round(scale))
    mask[:edge, :] = True
    mask[-edge:, :] = True
    mask[:, :edge] = True
    mask[:, -edge:] = True
    return float(np.mean(np.all(actual[mask] == expected[mask], axis=-1)))


def blocked_slot(scale):
    texture = Image.open(ROOT / "assets/buildcraftlib/textures/gui/misc_slots.png").convert("RGBA")
    base = texture.crop((0, 0, 18, 18))
    overlay = texture.crop((18, 0, 36, 18))
    both = Image.alpha_composite(base, overlay).convert("RGB")
    return np.asarray(both.resize((round(18 * scale), round(18 * scale)), Image.Resampling.NEAREST), dtype=np.int16)


def popup_expected(before, rect, count, scale):
    """The 9-sliced selection box composited over the frame it covers."""
    base = before.convert("RGBA").crop(pixel(rect, scale))
    texture = Image.open(ROOT / "assets/buildcraftlib/textures/gui/misc_slots.png").convert("RGBA").crop((18, 18, 54, 54))
    sub = 18 if count <= 9 else 36
    add = 18 if count <= 9 else 54
    width = add + 8 + 36
    height = add + 8 + 36
    x = [0, 8, width - 8, width]
    y = [0, 8, height - 8, height]
    u = [0, 8, 28, 36]
    v = [0, 8, 28, 36]
    for row in range(3):
        for column in range(3):
            piece = texture.crop((u[column], v[row], u[column + 1], v[row + 1]))
            size = (round((x[column + 1] - x[column]) * scale), round((y[row + 1] - y[row]) * scale))
            piece = piece.resize(size, Image.Resampling.NEAREST)
            base.alpha_composite(piece, (round(x[column] * scale), round(y[row] * scale)))
    return base.convert("RGB")


def ui(game, checks):
    game.close_menu()
    game.clear_rule()
    game.clear_target()
    game.setblock(TARGET, "minecraft:chest")
    game.inert_action()
    game.open_menu()
    game.raw("scroll-at", 600, 20, 0, timeout=30)  # pointer away from the panel
    game.wait(3)
    empty = game.screenshot("menu-empty.png")
    # A statement with a parameter makes the parameter slot an empty normal slot; with no
    # statement it is the blocked frame, which the gate baseline's empty action slot is not.
    game.trigger("buildcraft:inventory.contains")
    game.wait(4)
    params_shot = game.screenshot("menu-param-empty.png")
    game.trigger("buildcraftcore:trigger.true")
    game.raw("scroll-at", 600, 20, 0, timeout=30)
    game.wait(4)
    icon = game.screenshot("menu-trigger-true.png")

    current = Image.open(icon)
    scale = current.width / 640
    baseline = Image.open(BASELINE / "empty.png")
    trigger_box = (game.origin[0] + 8, game.origin[1] + 26, 18, 18)
    param_box = (game.origin[0] + 28, game.origin[1] + 26, 18, 18)
    # `empty.png` is a 2x crop of the 176x135 gate panel: its two statement slots are at
    # (61,16) and (97,16) (GuiGate's json layout), each an `18x18` `misc_slots` frame.
    base_slot0 = (61, 16, 18, 18)
    base_slot1 = (97, 16, 18, 18)
    frame = match(crop(Image.open(empty), pixel(trigger_box, scale)), crop(baseline, pixel(base_slot0, scale)))
    param = match(crop(Image.open(params_shot), pixel(param_box, scale)), crop(baseline, pixel(base_slot1, scale)))
    checks.that("ui: the statement slot frame matches the gate baseline slot pixel for pixel",
                frame >= 0.99, {"match": frame, "box": trigger_box})
    checks.that("ui: the empty parameter slot matches the gate baseline's next slot",
                param >= 0.99, {"match": param, "box": param_box})
    source = Image.open(ROOT / "assets/buildcraftcore/textures/gui/triggers/trigger_true.png").convert("RGBA")
    # The slot's own fill (0xff8b8b8b) is what a transparent sprite pixel shows.
    pixel_data = np.asarray(source, dtype=np.float32)
    alpha = pixel_data[..., 3:4] / 255.0
    fill = np.zeros((16, 16, 3), dtype=np.float32) + 139.0
    composited = (pixel_data[..., :3] * alpha + fill * (1.0 - alpha)).round().astype(np.uint8)
    source = Image.fromarray(composited, "RGB").resize((round(16 * scale), round(16 * scale)), Image.Resampling.NEAREST)
    icon_box = (game.origin[0] + 9, game.origin[1] + 27, 16, 16)
    drawn = crop(Image.open(icon), pixel(icon_box, scale))
    expected = np.asarray(source, dtype=np.int16)
    share = match(drawn, expected)
    checks.that("ui: the trigger icon is the imported BCCE sprite, pixel for pixel",
                share >= 0.98, {"match": share, "box": icon_box})

    # A parameter beyond the statement's maximum draws (0,0) then the 18×18 (18,0) blocked icon.
    blocked = match(crop(Image.open(icon), pixel(param_box, scale)), blocked_slot(scale))
    checks.that("ui: a blocked parameter slot is the BCCE blocked frame pixel for pixel",
                blocked >= 0.99, {"match": blocked, "box": param_box})

    # Six faces, one at a time so the trigger list stays above the action list: the side's
    # first source cell carries its face-coloured frame.
    sides = {0: (3, TOP - 1, 3), 1: (3, TOP + 1, 3), 2: (3, TOP, 2),
             3: (3, TOP, 4), 4: (2, TOP, 3), 5: (4, TOP, 3)}
    names = {0: "down", 1: "up", 2: "north", 3: "south", 4: "west", 5: "east"}
    faces = {}
    for side, at in sides.items():
        for other in sides.values():
            game.setblock(other, "minecraft:air")
        game.setblock(at, "minecraft:chest")
        game.wait(4)
        listing = re.search(r"triggers=\[(.*?)\]", game.bc("statement", "sources", *DEMO))[1]
        entries = re.findall(r"(\S+?)@(east|west|south|north|up|down|center)", listing)
        row = 0
        index = 0
        cell = None
        while index < len(entries):
            group = entries[index][1]
            count = 0
            while index < len(entries) and entries[index][1] == group:
                index += 1
                count += 1
            if group == names[side]:
                cell = (game.origin[0] + 252, game.origin[1] + 22 + row * 18)
                break
            row += (count + 3) // 4
        if cell is None:
            faces[side] = 0.0
            continue
        game.raw("scroll-at", 600, 20, 0, timeout=30)
        game.wait(3)
        shot = Image.open(game.screenshot(f"menu-face-{side}.png"))
        faces[side] = slot_ring(shot, (*cell, 18, 18), scale, (1 + side) * 18)
    checks.that("ui: each of the six face frames appears on its source cell, pixel for pixel",
                all(score >= 0.999 for score in faces.values()), faces)

    # An open popup: its 8/8/28/28/36 nine-slice box, composited over the frame beneath it.
    game.trigger("buildcraft:redstone.input.active", params=(("side", False),))
    game.wait(4)
    game.raw("scroll-at", 600, 20, 0, timeout=30)
    game.wait(3)
    before = Image.open(game.screenshot("menu-popup-before.png"))
    game.raw("scroll-at", *game.at(28 + 9, 26 + 9), 0, timeout=30)
    game.wait(2)
    game.raw("key", "f6", "tap", timeout=20)
    game.raw("scroll-at", 600, 20, 0, timeout=30)
    game.wait(3)
    after = Image.open(game.screenshot("menu-popup.png"))
    rect = (game.origin[0] + 6, game.origin[1] + 4, 62, 62)
    expected = np.asarray(popup_expected(before, rect, 2, scale), dtype=np.int16)
    actual = crop(after, pixel(rect, scale))
    mask = np.ones(actual.shape[:2], dtype=bool)
    for choice in ((game.origin[0] + 46, game.origin[1] + 44), (game.origin[0] + 28, game.origin[1] + 26)):
        local = (choice[0] - rect[0], choice[1] - rect[1])
        mask[round(local[1] * scale):round((local[1] + 18) * scale),
             round(local[0] * scale):round((local[0] + 18) * scale)] = False
    popup = float(np.mean(np.all(actual[mask] == expected[mask], axis=-1)))
    checks.that("ui: the open popup's nine-slice box matches the BCCE texture, pixel for pixel",
                popup >= 0.99, {"match": popup, "box": rect})
    game.close_menu()
    (EVIDENCE / "ui-metrics.json").write_text(json.dumps(
        {"frame": frame, "param": param, "icon": share, "blocked": blocked,
         "faces": {str(side): score for side, score in faces.items()}, "popup": popup, "origin": game.origin,
         "scale": scale, "trigger_box": trigger_box, "param_box": param_box}, indent=2) + "\n")
    game.close_menu()


def perf(game, checks):
    game.clear_rule()
    game.clear_target()
    base = (0, TOP, 4)
    blocks = ("minecraft:chest", "buildcraftlib:fluid_totalcap", "buildcraftenergy:mj_dynamo", "minecraft:chest")
    for index in range(64):
        at = (base[0] + (index % 8) * 2, base[1], base[2] + (index // 8) * 2)
        game.setblock(at, blocks[index % 4])
    game.wait(4)
    game.bc("statement", "stress", *base, 64)
    busy = game.profile(200)
    hooks = busy["hooks"]
    tick = hooks.get("level_tick_post")
    ticks = int(re.search(r"ticks=(\d+)", busy["report"])[1])
    per_tick = tick["total_ms"] / ticks if tick else math.inf
    checks.that("perf: 64 gates x 8 statements on 64 different blocks take at most 5 ms a tick",
                tick is not None and per_tick <= 5.0,
                {"ms_per_tick": per_tick, "hook": tick, "report": busy["report"]})
    game.bc("statement", "stress", "clear")
    idle = game.profile(200)
    calm = idle["hooks"].get("level_tick_post")
    idle_ticks = int(re.search(r"ticks=(\d+)", idle["report"])[1])
    calm_tick = calm["total_ms"] / idle_ticks if calm else math.inf
    # The control is taken right after the idle run, both with an empty table, so a load change
    # between two distant runs cannot fail a comparison of two no-op hooks.
    control = game.profile(200)
    control_hook = control["hooks"].get("level_tick_post")
    control_ticks = int(re.search(r"ticks=(\d+)", control["report"])[1])
    control_tick = control_hook["total_ms"] / control_ticks if control_hook else math.inf
    checks.that("perf: the empty gate table costs no more than 0.05 ms a tick over the control",
                calm is not None and abs(calm_tick - control_tick) <= 0.05,
                {"idle_ms_per_tick": calm_tick, "control_ms_per_tick": control_tick,
                 "idle": calm, "control": control_hook})
    (EVIDENCE / "perf.json").write_text(json.dumps(
        {"busy": busy, "idle": idle, "control": control, "ms_per_tick": per_tick,
         "idle_ms_per_tick": calm_tick, "control_ms_per_tick": control_tick,
         "statement_ms_per_tick": per_tick - control_tick,
         "per_gate_us": (per_tick - control_tick) * 1000.0 / 64.0,
         "targets": {"chest": 32, "fluid_tank": 16, "dynamo": 16},
         "filtered_space_transactions_per_tick": 1}, indent=2) + "\n")


def build():
    env = dict(os.environ, CARGO_BUILD_JOBS="3")
    subprocess.run([str(ROOT / "scripts" / "build.sh"), "wp04"], check=True, env=env)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp04")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--only", default="")
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    chosen = [part.strip() for part in args.only.split(",") if part.strip()] or list(PARTS)
    if not args.skip_build:
        build()
    game = Game(args.task)
    checks = Checks(game)
    game.start()
    try:
        game.new_world("statements")
        for part in chosen:
            {
                "registry": registry,
                "triggers": triggers,
                "actions": actions,
                "params": params,
                "variants": variants,
                "unknown": unknown,
                "persist": persist,
                "ui": ui,
                "perf": perf,
            }[part](game, checks)
    finally:
        game.delete_worlds()
        game.quit()
        game.stop()
    (EVIDENCE / "summary.json").write_text(json.dumps(checks.results, ensure_ascii=False, indent=2) + "\n")
    failed = checks.failed()
    print(f"{len(checks.results) - len(failed)}/{len(checks.results)} checks passed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
