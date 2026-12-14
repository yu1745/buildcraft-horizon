#!/usr/bin/env python3
"""The statement system in a real client (work package 04).

  registry  the 30 core statements, their icons, both language files and parameter counts
  triggers  every core trigger on real blocks: chests, the debug tank, a dynamo, engines and
            redstone; each flips with a real world change
  actions   a redstone lamp lights and goes dark from `redstone.output`; `machine.off` freezes
            a real engine and `machine.on` starts it again
  params    a real menu click puts a filter item into a parameter and takes it out; the cursor
            keeps its stack; a GateSideOnly popup switches the parameter both ways
  persist   statements, sides, parameters, control and work survive quitting and a new client
  unknown   an unknown saved statement id reads as empty instead of stopping the mod
  ui        the statement slot and icon compared pixel by pixel with ui-baseline/bcce/gate
  perf      64 gates x 8 inventory statements, and the idle cost after clearing them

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
TARGET = (4, TOP, 3)
LAMP = (3, TOP, 2)
ABOVE = (3, TOP + 1, 3)
NORTH = (3, TOP, 2)
EAST = (4, TOP, 3)
DYNAMO = (5, TOP, 3)
REDSTONE = (4, TOP, 4)
MICRO = 1_000_000
SCREEN_ERRORS = (ControlError, OSError, ValueError)

PARTS = ("registry", "triggers", "actions", "params", "persist", "unknown", "ui", "perf")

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

    def show(self):
        line = self.bc("statement", "show", *DEMO)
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


def registry(game, checks):
    line = game.bc("statement", "list")
    found = {}
    for body in re.findall(r"(\S+?)\[([TA]);(\d+)-(\d+)\]", line):
        found[body[0]] = (body[1], int(body[2]), int(body[3]))
    checks.that("registry: the core set is the 30 BCCE statements in BCCE order",
                list(found) == list(EXPECTED), {"found": len(found), "line": line[:500]})
    checks.that("registry: every class, minimum and maximum parameter count matches",
                found == EXPECTED, {key: (found.get(key), want) for key, want in EXPECTED.items() if found.get(key) != want})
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
    checks.that("registry: gate names exist in English and Chinese (109 keys, both files)",
                sum(key.startswith("gate.") for key in english) == 109
                and sum(key.startswith("gate.") for key in chinese) == 109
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

    # Machine control on a real Stirling engine: it stops and starts.
    game.setblock(TARGET, "buildcraftcore:engine[type=stone]")
    game.setblock(DYNAMO, "buildcraftenergy:mj_dynamo")
    game.setblock(REDSTONE, "minecraft:redstone_block")
    game.raw("container", *TARGET, "minecraft:coal", 8, timeout=30)
    running = None
    for _ in range(80):
        game.wait(5)
        state = game.engine(TARGET)
        if state.get("pumping") == "1" and state.get("frozen") == "0":
            running = state
            break
    checks.that("actions: the real Stirling engine is pumping before the control action",
                running is not None, running or game.engine(TARGET))
    game.trigger("buildcraftcore:trigger.true")
    game.action("buildcraft:machine.off", "east")
    game.wait(3)
    stopped = game.engine(TARGET)
    game.wait(10)
    still = game.engine(TARGET)
    checks.that("actions: machine.off freezes the real engine: progress and power stop",
                stopped.get("frozen") == "1" and still.get("frozen") == "1"
                and stopped.get("progress") == still.get("progress")
                and stopped.get("power") == still.get("power"),
                {"stopped": stopped, "after10": still})
    game.trigger("buildcraft:work.done")
    game.wait(4)
    checks.on("triggers: work.done is true once the engine is stopped", True)
    game.action("buildcraft:machine.on", "east")
    resumed = None
    for _ in range(40):
        game.wait(5)
        resumed = game.engine(TARGET)
        if resumed.get("pumping") == "1" and resumed.get("frozen") == "0":
            break
    checks.that("actions: machine.on starts the engine again: it is unfrozen and moving",
                resumed.get("frozen") == "0" and resumed.get("progress") != still.get("progress"),
                {"stopped": still, "resumed": resumed})
    game.trigger("buildcraft:work.scheduled")
    game.wait(4)
    checks.on("triggers: work.scheduled is true while the engine works", True)
    game.trigger("buildcraft:work.done")
    game.wait(4)
    checks.on("triggers: work.done is false while the engine works", False)
    game.setblock(TARGET, "minecraft:air")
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
    game.click(28 + 9, 26 + 9)
    game.wait(3)
    game.click(28 + 9, 26 + 9)
    line = game.await_show("params=side:true")
    checks.that("params: the popup sets GateSideOnly to the specific side", "params=side:true" in line, line)
    game.wait(6)
    game.click(28 + 9, 26 + 9)
    game.wait(3)
    game.click(28 + 9, 26 + 9)
    line = game.await_show("params=side:false")
    checks.that("params: the popup switches GateSideOnly back to any side", "params=side:false" in line, line)

    game.click(78 + 30, 26 + 7)
    once = game.show()["control"]
    game.wait(5)
    game.click(78 + 30, 26 + 7)
    twice = game.show()["control"]
    game.wait(5)
    game.click(78 + 30, 44 + 7)
    state = game.show()
    checks.that("params: the Control and Work buttons reach the server (control 2, work 1)",
                once == 1 and twice == 2 and state["control"] == 2 and state["work"] == 1,
                {"once": once, "twice": twice, "state": state})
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
    before = game.show()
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
    (EVIDENCE / "ui-metrics.json").write_text(json.dumps(
        {"frame": frame, "param": param, "icon": share, "origin": game.origin,
         "scale": scale, "trigger_box": trigger_box, "param_box": param_box}, indent=2) + "\n")
    game.close_menu()


def perf(game, checks):
    game.clear_rule()
    game.clear_target()
    game.setblock((0, TOP, 4), "minecraft:chest")
    game.bc("statement", "stress", 0, TOP, 4, 64)
    busy = game.profile(200)
    hooks = busy["hooks"]
    tick = hooks.get("level_tick_post")
    checks.that("perf: 64 gates x 8 statements resolve in level_tick_post under 20 ms a tick",
                tick is not None and tick["mean_us"] < 20_000, {"hook": tick, "report": busy["report"]})
    game.bc("statement", "stress", "clear")
    idle = game.profile(200)
    calm = idle["hooks"].get("level_tick_post")
    checks.that("perf: without statements level_tick_post is a near-zero early return",
                calm is not None and calm["mean_us"] < 500, {"hook": calm, "report": idle["report"]})
    (EVIDENCE / "perf.json").write_text(json.dumps({"busy": busy, "idle": idle}, indent=2) + "\n")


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
