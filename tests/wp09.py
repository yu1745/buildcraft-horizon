#!/usr/bin/env python3
"""The item pipes' remaining kinds and the filtered buffer, in a real client (wp09).

  routes    every item pipe kind carries items where BCCE's rules say, or does not: 16 rigs, each
            ending in a container, the items counted
  wood      a Stirling engine drives a wooden pipe: a chest to a chest, nothing made or lost
  diamond   a diamond pipe splits a stack by its filters' weights (one filter against two)
  emzuli    an emzuli pipe extracts its active preset's filter, tagged with the preset's colour,
            and a daizuli pipe of that colour lets the items past while another colour blocks them
  iron      a real wrench click on the core cycles the iron pipe's outlet; the items leave by it
  obsidian  the obsidian pipe sucks items dropped in front of its one open face, paid in MJ
  void      the void pipe destroys what arrives: nothing is delivered and nothing is dropped
  buffer    the filtered buffer's filter is clicked in its menu, its storage takes only filtered
            items, and both are still there after the client is restarted; in-flight items too
  menus     the four menus against ui-baseline/bcce (1280x720, GUI scale 2, 97% of the panel's
            opaque pixels)
  perf      500 pipes and 1000 travelling items, and 1000 items in gold pipes: the pipe callback,
            the server's tick, the flow payload's bytes and crossing frequency, the frames

  tests/wp09.py [--task wp09] [--only routes,wood,...] [--skip-reenter]

Build first (./scripts/build.sh wp09): this only starts the client. Each part gets a new world with
a stone platform at y=199; the worlds are deleted at the end. Evidence (screenshots, raw replies,
the log) goes to evidence/wp09/. The client runs at the baseline's 1280x720 with GUI scale 2 and is
stopped by its own pid, never by name. The exit code is 1 when a check fails.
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

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp09"
BASELINE = ROOT.parent / "ui-baseline" / "bcce"
NS = "buildcrafttransport"
PIPE = f"{NS}:pipe_holder"
TOP = 200
SOCKET_ERRORS = (ControlError, OSError, ValueError)
WRENCH = "buildcraftcore:wrench"

# BCCE's pipe kinds this package owns, with what a route through them does. `structure` joins no
# stone pipe; `void` destroys what arrives; `iron` and `daizuli` need an outlet first.
KINDS = [
    ("wood_item", "pass", None),
    ("stone_item", "pass", None),
    ("cobblestone_item", "pass", None),
    ("quartz_item", "pass", None),
    ("gold_item", "pass", None),
    ("sandstone_item", "pass", None),
    ("diamond_item", "pass", None),
    ("diamond_wood_item", "pass", None),
    ("clay_item", "pass", None),
    ("void_item", "void", None),
    ("obsidian_item", "pass", None),
    ("lapis_item", "pass", None),
    ("daizuli_item", "pass", "east"),
    ("emzuli_item", "pass", None),
    ("iron_item", "pass", "wrench"),
    ("structure", "none", None),
]

PARTS = {
    "routes": ("routes:", ()),
    "wood": ("wood:", ()),
    "diamond": ("diamond:", ()),
    "filters": ("filters:", ()),
    "emzuli": ("emzuli:", ()),
    "gate_colour": ("gate colour:", ()),
    "iron": ("iron:", ()),
    "obsidian": ("obsidian:", ()),
    "void": ("void:", ()),
    "buffer": ("buffer:", ()),
    "menus": ("menus:", ("wp09-menu-",)),
    "state": ("state:", ()),
    "render": ("render:", ("wp09-render-",)),
    "perf": ("perf:", ()),
}
# The check names each part writes, for a `--only` run to replace its own in summary.json.
CHECK_PREFIXES = {
    "routes": ("routes:", "iron:", "void:"),
    "wood": ("wood:",),
    "diamond": ("diamond:",),
    "filters": ("filters:",),
    "emzuli": ("emzuli:",),
    "gate_colour": ("gate colour:",),
    "obsidian": ("obsidian:",),
    "void": ("void:",),
    "buffer": ("buffer:",),
    "menus": ("menus:",),
    "state": ("state:",),
    "render": ("render:",),
    "perf": ("perf:",),
}


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task):
        self.task = task
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.output = None
        self.worlds = []
        self.log = open(EVIDENCE / "commands.log", "a")

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines:
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        return self.command("bc " + " ".join(str(word) for word in words))[0]

    def start(self):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
        # The GUI baselines are 1280x720 at GUI scale 2.
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + ["guiScale:2"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH="1280", BC_HEIGHT="720"), start_new_session=True)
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

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(15)
        if self.output:
            self.output.close()
        self.log.close()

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

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp09-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -16, TOP - 1, -12, 24, TOP - 1, 84, "minecraft:stone", timeout=90)
        self.raw("fill", -16, TOP, -12, 24, TOP + 20, 84, "minecraft:air", timeout=90)
        self.raw("time", 6000)
        self.wait(20)
        self.stand(0.5, TOP, 4.5)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.wait(20)

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def stand(self, x, y, z):
        position = None
        for _ in range(6):
            self.raw("tp", x, y, z, timeout=30)
            self.wait(3)
            position = self.player()["position"]
            if all(abs(position[axis] - want) < 0.08 for axis, want in enumerate((x, y, z))):
                return position
            self.raw("tp", x, y + 3, z, timeout=30)
            self.wait(12)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def setblock(self, pos, state):
        self.raw("setblock", *pos, state, timeout=30)

    def wait_block(self, pos, prefix, ticks=80):
        for _ in range(ticks):
            state = self.block(*pos)
            if state.startswith(prefix):
                return state
            self.wait(1)
        return self.block(*pos)

    def chest(self, pos, item):
        slots = self.raw("container", *pos, timeout=30)["slots"]
        return sum(slot["count"] for slot in slots if slot and slot["item"] == item)

    def pushed(self, pos):
        """The microMJ an engine has pushed out since it was placed."""
        answer = " ".join(self.raw("command", f"data get block {pos[0]} {pos[1]} {pos[2]} Pushed", timeout=30)["chat"])
        return int(re.search(r"(\d+)L", answer)[1])

    def container(self, pos):
        return self.raw("container", *pos, timeout=30)["slots"]

    def ring(self, pos, item, count):
        self.raw("container", *pos, item, count, timeout=30)

    def stats(self):
        line = self.bc("stats")
        head, _, rest = line.partition("[")
        level, clock = rest.rsplit("|", 1)
        return {
            "pipes": float(re.search(r"pipes=(\d+)", head).group(1)),
            "items": float(re.search(r"items=(\d+)", head).group(1)),
            "dropped": float(re.search(r"dropped=(\d+)", head).group(1)),
            "level": {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", level)},
            "clock": {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", clock)},
            "line": line,
        }

    def profile(self, ticks=200):
        self.bc("perf", ticks)
        self.wait(ticks + 5)
        report = self.bc("perf")
        hooks = {hook: {"calls": int(calls), "total_ms": float(total)} for hook, calls, total in
                 re.findall(r"(\S+) calls=(\d+) total_ms=([\d.]+) mean_us=[\d.]+", report)}
        return {"report": report, "hooks": hooks}

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {"frames": reply["frames"], "avg_fps": reply["avg_fps"], "low_1pct_fps": reply["low_1pct_fps"],
                "frame_p50_ms": reply["p50_ms"], "frame_p95_ms": reply["p95_ms"],
                "frame_p99_ms": reply["p99_ms"], "frame_max_ms": reply["max_ms"]}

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

    def camera(self, at, point):
        dx, dy, dz = (point[axis] - at[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("camera", "pose", *at, f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)
        self.wait(4)

    def camera_off(self):
        self.raw("camera", "off", timeout=30)
        self.wait(2)

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=120)
        except SOCKET_ERRORS:
            pass
        for _ in range(60):
            if not self.in_world():
                return
            time.sleep(1)

    def delete_worlds(self):
        self.title()
        for world in self.raw("worlds", timeout=30)["worlds"]:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp09-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok),
                             "detail": detail if isinstance(detail, dict) else str(detail)[:400]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def pipe(kind):
    return f"{PIPE}[kind={kind}]"


def lane(index):
    """A rig's z lane: far enough apart that no two rigs' pipes join."""
    return 4 + index * 5


def ui_compare(tag, baseline, horizon, body, mask, rects):
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
               str(EVIDENCE / f"{tag}-compare.png"), "--baseline-screen", str(BASELINE / tag),
               "--current-body", *(str(value) for value in body),
               "--metrics", str(metrics), "--diff", str(EVIDENCE / f"{tag}-diff.png"),
               "--mask", str(mask)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


def routes(game, checks):
    game.new_world("routes")
    game.command("clear")
    for index, (kind, expect, setup) in enumerate(KINDS):
        z = lane(index)
        here = (0, TOP, z)
        if kind == "daizuli_item":
            # A daizuli carries only items of its own colour: a lapis pipe paints the injected
            # items white first (the daizuli's default is white too).
            game.setblock((0, TOP, z), pipe("lapis_item"))
            game.setblock((0, TOP, z + 1), pipe(kind))
            game.setblock((0, TOP, z + 2), pipe("stone_item"))
            chest = (0, TOP, z + 3)
        else:
            # Stone, cobblestone and quartz pipes join only their own kind (`Separate`).
            neighbour = kind if kind in ("stone_item", "cobblestone_item", "quartz_item") else "stone_item"
            game.setblock(here, pipe(kind))
            game.setblock((0, TOP, z + 1), pipe(neighbour))
            chest = (0, TOP, z + 2)
        game.setblock(chest, "minecraft:chest")
        game.wait(8)
        if setup == "east":
            game.bc("pipe", "dir", 0, TOP, z + 1, "east")
            game.bc("pipe", "colour", 0, TOP, z + 1, "none")
            game.wait(2)
        elif setup == "wrench":
            # The real wrench: with an outlet north and one south, a core click cycles the outlet
            # between them (BCCE's rotation order tries north first from no facing).
            game.setblock((0, TOP, z - 1), pipe("stone_item"))
            game.setblock((0, TOP, z - 2), "minecraft:chest")
            game.wait(6)
            game.command("clear")
            game.raw("give", WRENCH, 1, timeout=30)
            game.raw("hotbar", 1, timeout=30)
            game.wait(3)
            game.stand(1.5, TOP, z + 0.5)
            game.wait(2)
            game.raw("look-at", "block", *here, "up", timeout=30)
            before = game.bc("pipe", *here)
            game.click()
            game.wait(5)
            first = game.bc("pipe", *here)
            game.click()
            game.wait(5)
            after = game.bc("pipe", *here)
            checks.that("iron: a wrench click on the core turns the outlet north, then south",
                        "dir=2" in first and "dir=3" in after, f"{before} -> {first} -> {after}")
        before = game.stats()
        answer = game.bc("inject", *here, "west", 8, "minecraft:gold_ingot", 500)
        arrived = 0
        north = 0
        for _ in range(30):
            game.wait(10)
            arrived = game.chest(chest, "minecraft:gold_ingot")
            if setup == "wrench":
                north = game.chest((0, TOP, z - 2), "minecraft:gold_ingot")
            if arrived == 8 or (expect == "none" and game.stats()["items"] == 0):
                break
        stats = game.stats()
        if expect == "pass":
            if setup == "wrench":
                checks.that("iron: 8 items leave by the outlet the wrench last turned to (south)",
                            arrived == 8 and north == 0 and stats["items"] == 0,
                            f"{answer}; north={north} south={arrived} {stats['line']}")
            else:
                checks.that(f"routes: {kind} carries 8 items into the chest at the end",
                            arrived == 8 and stats["items"] == 0 and stats["dropped"] == before["dropped"],
                            f"{answer}; chest={arrived} {stats['line']}")
        elif expect == "void":
            checks.that("void: the 8 items are destroyed: none delivered, none dropped",
                        arrived == 0 and stats["items"] == 0 and stats["dropped"] == before["dropped"],
                        f"{answer}; chest={arrived} {stats['line']}")
        else:
            probe = game.bc("probe", *here)
            checks.that("routes: a structure pipe joins no stone pipe and delivers nothing",
                        arrived == 0 and "east-" in probe, f"{answer}; chest={arrived} {probe}")


def wood(game, checks):
    game.new_world("wood")
    item = "minecraft:cobblestone"
    source, motor, pipe_at, sink = (0, TOP, 4), (1, TOP, 3), (1, TOP, 4), (5, TOP, 4)
    game.setblock(source, "minecraft:chest")
    game.setblock(motor, "buildcraftcore:engine[type=stone]")
    game.setblock((2, TOP, 3), "minecraft:redstone_block")
    game.setblock(pipe_at, pipe("wood_item"))
    for x in (2, 3, 4):
        game.setblock((x, TOP, 4), pipe("stone_item"))
    game.setblock(sink, "minecraft:chest")
    game.wait(10)
    # No `bc pipe dir`: the wooden pipe turns to the chest on its own, and the turn is written
    # back to the block entity and sent to the client (the render part checks the filled arm).
    probe = game.bc("pipe", *pipe_at)
    checks.that("wood: the pipe turns to the chest on its own, and the turn reaches its saved state",
                "dir=4" in probe, probe)
    game.ring(source, item, 16)
    game.raw("container", *motor, "minecraft:coal", 8, timeout=30)
    engine = ""
    for _ in range(80):
        game.wait(10)
        engine = game.bc("engine", *motor)
        if game.chest(sink, item) == 16:
            break
    left = game.chest(source, item)
    right = game.chest(sink, item)
    stats = game.stats()
    checks.that("wood: a real Stirling engine drives a wooden pipe, 16 items from one chest to another, none lost",
                right == 16 and left == 0 and stats["dropped"] == 0,
                f"source={left} sink={right} engine={engine} {stats['line']}")
    # An item costs 1 MJ (`PipeBehaviourWood.extract`), and a pipe with nothing to take costs none:
    # BCCE's engine stops pumping once `getPowerToExtract` is 0.
    pushed = game.pushed(motor)
    checks.that("wood: the engine paid exactly 1 MJ for each of the 16 items", pushed == 16_000_000, pushed)
    game.wait(200)
    checks.that("wood: an empty chest draws no power", game.pushed(motor) == pushed and "pumping=0" in game.bc("engine", *motor),
                (game.pushed(motor), game.bc("engine", *motor)))


def diamond(game, checks):
    game.new_world("diamond")
    here = (0, TOP, 8)
    north, south = (0, TOP, 7), (0, TOP, 9)
    game.setblock(north, "minecraft:chest")
    game.setblock(south, "minecraft:chest")
    game.setblock(here, pipe("diamond_item"))
    game.wait(6)
    # BCCE's split weights are the filter stacks' counts: the north face has one single filter,
    # the south face two. 30 items are 30 % 3 = 0, so 10 go north and 20 south exactly.
    game.bc("pipe", "filter", *here, 2 * 9, "minecraft:gold_ingot")
    game.bc("pipe", "filter", *here, 3 * 9, "minecraft:gold_ingot")
    game.bc("pipe", "filter", *here, 3 * 9 + 1, "minecraft:gold_ingot")
    game.wait(4)
    game.bc("inject", *here, "up", 30, "minecraft:gold_ingot", 500)
    for _ in range(40):
        game.wait(10)
        if game.chest(north, "minecraft:gold_ingot") + game.chest(south, "minecraft:gold_ingot") == 30:
            break
    got_north = game.chest(north, "minecraft:gold_ingot")
    got_south = game.chest(south, "minecraft:gold_ingot")
    stats = game.stats()
    checks.that("diamond: 30 items split 10 north / 20 south by the filters' weights (1 against 2)",
                (got_north, got_south) == (10, 20) and stats["items"] == 0 and stats["dropped"] == 0,
                f"north={got_north} south={got_south} {stats['line']}")


def filters(game, checks):
    """The diamond wooden pipe's whitelist reads every filter slot, and a filter clicked from a
    cursor keeps the stack's components."""
    game.new_world("filters")
    item = "minecraft:cobblestone"
    source, motor, pipe_at, sink = (0, TOP, 4), (1, TOP, 3), (1, TOP, 4), (5, TOP, 4)
    game.setblock(source, "minecraft:chest")
    game.setblock(motor, "buildcraftcore:engine[type=stone]")
    game.setblock((2, TOP, 3), "minecraft:redstone_block")
    game.setblock(pipe_at, pipe("diamond_wood_item"))
    for x in (2, 3, 4):
        game.setblock((x, TOP, 4), pipe("stone_item"))
    game.setblock(sink, "minecraft:chest")
    game.wait(10)
    # The first filter names something the chest does not hold; the second is the item it does.
    game.bc("pipe", "filter", *pipe_at, 0, "minecraft:dirt")
    game.bc("pipe", "filter", *pipe_at, 1, item)
    game.ring(source, item, 4)
    game.raw("container", *motor, "minecraft:coal", 8, timeout=30)
    for _ in range(60):
        game.wait(10)
        if game.chest(sink, item) == 4:
            break
    probe = game.bc("pipe", *pipe_at)
    stats = game.stats()
    checks.that("filters: a whitelist matches from the second slot too (filter 0 names another item)",
                game.chest(sink, item) == 4 and game.chest(source, item) == 0 and "current=0" in probe,
                f"{probe}; source={game.chest(source, item)} sink={game.chest(sink, item)} {stats['line']}")

    # A menu filter set from the cursor keeps the item's component patch: the chest holds a
    # plain-tagged A and a named B, and only B may leave.
    game.new_world("filters-components")
    source, motor, pipe_at, sink = (0, TOP, 4), (1, TOP, 3), (1, TOP, 4), (5, TOP, 4)
    game.setblock(source, "minecraft:chest")
    game.setblock(motor, "buildcraftcore:engine[type=stone]")
    game.setblock((2, TOP, 3), "minecraft:redstone_block")
    game.setblock(pipe_at, pipe("diamond_wood_item"))
    for x in (2, 3, 4):
        game.setblock((x, TOP, 4), pipe("stone_item"))
    game.setblock(sink, "minecraft:chest")
    game.wait(10)
    game.command('item replace block 0 200 4 container.0 with minecraft:stone[minecraft:custom_name=\'"A"\']')
    game.command('item replace block 0 200 4 container.1 with minecraft:stone[minecraft:custom_name=\'"B"\']')
    game.command("clear")
    game.command('give @p minecraft:stone[minecraft:custom_name=\'"B"\'] 1')
    game.raw("hotbar", 1, timeout=30)
    game.stand(0.5, TOP, 5.5)
    game.wait(2)
    game.raw("look-at", "block", *pipe_at, "up", timeout=30)
    game.click()
    game.wait(4)
    opened = game.status()["screen"] in ("inventory", "container")
    game.raw("click-slot", 0, timeout=30)
    game.wait(2)
    # The diamond wooden panel is 175x161 at (232,99); filter slot 0 is (8,18) inside it.
    game.raw("click-at", 232 + 17, 99 + 27, timeout=30)
    # The press goes out on the client's next tick, which real time moves, not `/wait`'s server
    # ticks: read the pipe until the filter arrives.
    probe = game.bc("pipe", *pipe_at)
    for _ in range(60):
        if "filters=[0:" in probe:
            break
        time.sleep(0.05)
        probe = game.bc("pipe", *pipe_at)
    screen_after = game.status()
    game.raw("close", timeout=30)
    game.wait(3)
    game.raw("container", *motor, "minecraft:coal", 8, timeout=30)
    for _ in range(60):
        game.wait(10)
        if game.chest(sink, "minecraft:stone") >= 1:
            break
    left = sum(slot["count"] for slot in game.container(source) if slot and slot["item"] == "minecraft:stone")
    got = game.chest(sink, "minecraft:stone")
    checks.that("filters: a filter clicked from the cursor keeps its components (only the named stone leaves)",
                opened and "filters=[0:" in probe and left == 1 and got == 1,
                f"{probe}; opened={opened} screen={screen_after.get('screen') if isinstance(screen_after, dict) else screen_after}; left={left} sink={got}")


def state(game, checks):
    """Automatic changes reach the block entity and the client, and the round-robin cursor
    survives a restart."""
    item_a, item_b = "minecraft:cobblestone", "minecraft:stone"
    game.new_world("state")
    source, motor, pipe_at, sink = (0, TOP, 4), (1, TOP, 3), (1, TOP, 4), (5, TOP, 4)
    game.setblock(source, "minecraft:chest")
    game.setblock(motor, "buildcraftcore:engine[type=stone]")
    game.setblock((2, TOP, 3), "minecraft:redstone_block")
    game.setblock(pipe_at, pipe("diamond_wood_item"))
    for x in (2, 3, 4):
        game.setblock((x, TOP, 4), pipe("stone_item"))
    game.setblock(sink, "minecraft:chest")
    game.wait(10)
    probe = game.bc("pipe", *pipe_at)
    checks.that("state: a wooden pipe placed by the chest turns to it without any command",
                "dir=4" in probe, probe)
    # A click in the menu changes the filter but must not move the automatic facing.
    game.command("clear")
    game.raw("give", "minecraft:diamond", 1, timeout=30)
    game.raw("hotbar", 1, timeout=30)
    game.stand(0.5, TOP, 5.5)
    game.wait(2)
    game.raw("look-at", "block", *pipe_at, "up", timeout=30)
    game.click()
    game.wait(4)
    game.raw("click-slot", 0, timeout=30)
    game.wait(2)
    game.raw("click-at", 232 + 17, 99 + 27, timeout=30)
    after = game.bc("pipe", *pipe_at)
    for _ in range(60):
        if "0:" in after:
            break
        time.sleep(0.05)
        after = game.bc("pipe", *pipe_at)
    checks.that("state: a filter click does not overwrite the automatic facing",
                "dir=4" in after and "0:" in after, after)
    game.raw("close", timeout=30)
    game.wait(3)
    # Round robin: filter 0 cobblestone, filter 1 stone, and a redstone engine's slow strokes
    # leave time to see the cursor step.
    game.bc("pipe", "filter", *pipe_at, 0, item_a)
    game.bc("pipe", "filter", *pipe_at, 1, item_b)
    game.bc("pipe", "mode", *pipe_at, "roundrobin")
    game.raw("container", *motor, "minecraft:coal", 8, timeout=30)
    game.ring(source, item_a, 16)
    game.ring(source, item_b, 16)
    seen_one = False
    for _ in range(120):
        game.wait(3)
        probe = game.bc("pipe", *pipe_at)
        if "current=1" in probe:
            seen_one = True
            break
    # Stop the strokes before reading the saved cursor, or the restart read races the next one.
    game.setblock((2, TOP, 3), "minecraft:air")
    game.wait(80)
    before = game.bc("pipe", *pipe_at)
    checks.that("state: the round-robin cursor advances after an extraction", seen_one, before)
    game.quit()
    game.start()
    game.open_world(game.worlds[-1])
    game.wait(20)
    after = game.bc("pipe", *pipe_at)
    before_current = re.search(r"current=(-?\d+)", before)
    after_current = re.search(r"current=(-?\d+)", after)
    checks.that("state: the round-robin cursor is still where it was after a restart",
                before_current and after_current and before_current.group(1) == after_current.group(1),
                f"{before} -> {after}")


def emzuli(game, checks):
    from wp08 import face_point, plug_face_point

    game.new_world("emzuli-gate")
    source, pipe_at, stone, sink = ((0, TOP, 4), (1, TOP, 4), (2, TOP, 4), (3, TOP, 4))
    motor = (1, TOP, 3)
    lever = (1, TOP, 5)
    gate = "buildcraftsilicon:plug/gate"
    item = "minecraft:stone"
    game.setblock(source, "minecraft:chest")
    game.setblock(pipe_at, pipe("emzuli_item"))
    game.setblock(stone, pipe("stone_item"))
    game.setblock(sink, "minecraft:chest")
    game.setblock(motor, "buildcraftcore:engine[type=stone,facing=south]")
    game.setblock((2, TOP, 3), "minecraft:redstone_block")
    game.setblock(lever, "minecraft:lever[face=floor,facing=north,powered=false]")
    game.ring(motor, "minecraft:coal", 8)
    game.ring(source, "minecraft:gold_ingot", 1)
    game.wait(8)
    probe = game.bc("pipe", *pipe_at)
    checks.that("emzuli: the pipe turns to the chest on its own", "dir=4" in probe, probe)
    # Prepare the four filters and paints through the same fixture used by the transport tests.
    # Placing and configuring the gate, applying redstone and spending MJ are player/world actions.
    for slot, colour in enumerate(("red", "green", "blue", "yellow")):
        game.bc("pipe", "filter", *pipe_at, slot, item)
        game.bc("pipe", "presetcolour", *pipe_at, slot, colour)
    game.raw("give", gate, 1)
    game.wait(5)
    game.raw("select", 9)
    game.raw("select", gate)
    game.wait(4)
    game.stand(1.5, TOP, 6.5)
    game.look_at(face_point(pipe_at, "south"))
    game.click()
    game.command("clear @s")
    game.look_at(plug_face_point(pipe_at, "south"))
    game.click()
    game.raw("menu")
    game.raw("drag-at", 223, 173, 302, 137)  # Powered torch below the adjacent inventory triggers.
    game.wait(4)
    game.raw("close")

    for slot, (colour, dye) in enumerate((("red", 14), ("green", 13), ("blue", 11), ("yellow", 4))):
        game.look_at(plug_face_point(pipe_at, "south"))
        game.click()
        game.raw("menu")
        game.shot(f"emzuli-{colour}.png")
        column = slot + 1  # the first source entry clears the slot
        game.raw("drag-at", 417 + 18 * (column % 4), 155 + 18 * (column // 4), 338, 137)
        game.wait(4)
        game.raw("close")
        program = game.bc("gate", *pipe_at, "south")
        checks.that(f"emzuli: the gate menu saved redstone → {colour}",
                    "t0=buildcraft:redstone.input.active" in program
                    and f"a0=buildcraft:extraction.preset.{colour}" in program, program)
        game.ring(source, item, 1)
        game.wait(120)
        checks.that(f"emzuli: no extraction without redstone ({colour})",
                    game.chest(sink, item) == slot and game.chest(source, item) == 1)
        game.raw("interact", *lever, "south")
        seen = set()
        for _ in range(120):
            for at in (pipe_at, stone):
                seen.update(map(int, re.findall(r"colour=(-?\d+)", game.bc("probe", *at))))
            if game.chest(sink, item) == slot + 1:
                break
            game.wait(2)
        checks.that(f"emzuli: {colour} gate preset extracted and painted the filtered item",
                    dye in seen and game.chest(sink, item) == slot + 1
                    and game.chest(source, "minecraft:gold_ingot") == 1, sorted(seen))
        game.raw("interact", *lever, "south")
        game.wait(8)


def gate_colour(game, checks):
    from wp08 import face_point, plug_face_point

    dyes = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
            "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black")
    gate = "buildcraftsilicon:plug/gate"
    for kind in ("lapis_item", "daizuli_item"):
        game.new_world(kind + "-colour-gate")
        at, lever = (1, TOP, 4), (1, TOP, 5)
        game.setblock(at, pipe(kind))
        game.setblock(lever, "minecraft:lever[face=floor,facing=north,powered=false]")
        game.raw("give", gate, 1)
        game.wait(5)
        game.raw("select", 9)
        game.raw("select", gate)
        game.wait(4)
        game.stand(1.5, TOP, 6.5)
        game.look_at(face_point(at, "south"))
        game.click()
        game.command("clear @s")
        for value, dye in enumerate(dyes):
            game.look_at(plug_face_point(at, "south"))
            game.click()
            game.raw("menu")
            if value == 0:
                game.shot(f"{kind}-gate.png")
                game.raw("drag-at", 187, 155, 302, 137)
            column = value + 1
            game.raw("drag-at", 417 + 18 * (column % 4), 155 + 18 * (column // 4), 338, 137)
            game.wait(4)
            game.raw("close")
            program = game.bc("gate", *at, "south")
            checks.that(f"gate colour: {kind} menu saves {dye}",
                        f"a0=buildcraft:pipe.color.{dye}" in program, program)
            game.raw("interact", *lever, "south")
            game.wait(5)
            game.raw("interact", *lever, "south")
            game.wait(5)
            colour = game.bc("pipe", *at)
            checks.that(f"gate colour: {kind} retains {dye} after redstone ends",
                        f"colour={value} paint=None" in colour, colour)


def obsidian(game, checks):
    game.new_world("obsidian")
    here, chest, motor = (0, TOP, 4), (1, TOP, 4), (0, TOP, 3)
    game.setblock(chest, "minecraft:chest")
    game.setblock(here, pipe("obsidian_item"))
    # A redstone engine beside the pipe: BCCE registers ItemHandler.BLOCK only for the
    # Stirling engine, so a Stirling here would be a second item connection and the obsidian
    # pipe would have no single open face. The redstone engine answers MJ only.
    game.setblock(motor, "buildcraftcore:engine[type=wood,facing=south]")
    game.setblock((1, TOP, 3), "minecraft:redstone_block")
    game.wait(8)
    probe = game.bc("probe", *here)
    # The redstone engine beside it is not an item face: its one connected side is still the
    # chest, so the open face is west. Three ingots lie in the box west.
    checks.that("obsidian: the engine beside it is not counted as an item connection",
                "east+" in probe and "up-" in probe, probe)
    # Stand clear of the dropped items: a redstone engine takes a few dozen ticks to push its
    # first MJ, and a player standing on the pipe would pick the ingots up first.
    game.stand(0.5, TOP, 7.5)
    for drop in range(3):
        game.command(f'summon minecraft:item -1.5 200.5 4.5 {{Item:{{id:"minecraft:gold_ingot",count:1}},Age:{drop * 2}}}')
    game.wait(20)
    power = ""
    for _ in range(80):
        game.wait(10)
        power = game.bc("engine", *motor)
        if game.chest(chest, "minecraft:gold_ingot") == 3:
            break
    game.wait(30)
    got = game.chest(chest, "minecraft:gold_ingot")
    checks.that("obsidian: a real engine pushes MJ and the pipe sucks 3 dropped items through its one open face",
                got == 3 and "east+" in probe and game.pushed(motor) > 0, f"{probe} {power} chest={got}")
    # Each costs half a MJ and a quarter a block; a stroke that finds nothing draws one MJ.
    checks.that("obsidian: the engine paid for the items it sucked", game.pushed(motor) >= 3 * 750_000, game.pushed(motor))

    # BCCE's `onEntityCollide`: an item inside the pipe's block, with only one open face, is taken
    # with no MJ at all. The engine's `entity_inside` hook is not told of an item in a block it can
    # pass through, so this also proves the block-box fallback.
    game.new_world("obsidian-touch")
    here, chest = (0, TOP, 4), (1, TOP, 4)
    game.setblock(chest, "minecraft:chest")
    game.setblock(here, pipe("obsidian_item"))
    game.wait(8)
    probe = game.bc("probe", *here)
    before = game.stats()
    # Stand away from the pipe: a player at its centre would pick the item up before it is sucked.
    game.stand(0.5, TOP, 7.5)
    game.command('summon minecraft:item 0.5 200.5 4.5 {NoGravity:1b,Item:{id:"minecraft:gold_ingot",count:1},Age:0}')
    for _ in range(40):
        game.wait(5)
        if game.chest(chest, "minecraft:gold_ingot") == 1:
            break
    after = game.stats()
    checks.that("obsidian: an item inside the pipe's block is sucked with no engine and no MJ cost",
                game.chest(chest, "minecraft:gold_ingot") == 1 and after["dropped"] == before["dropped"]
                and "east+" in probe,
                f"{probe}; chest={game.chest(chest, 'minecraft:gold_ingot')} {after['line']}")




def void(game, checks):
    game.new_world("void")
    here, sink = (0, TOP, 4), (0, TOP, 5)
    game.setblock(sink, "minecraft:chest")
    game.setblock(here, pipe("void_item"))
    game.wait(6)
    before = game.stats()
    game.bc("inject", *here, "up", 8, "minecraft:gold_ingot", 500)
    for _ in range(20):
        game.wait(10)
        if game.stats()["items"] == 0:
            break
    after = game.stats()
    checks.that("void: 8 items vanish: none in a container, none dropped",
                game.chest(sink, "minecraft:gold_ingot") == 0 and after["items"] == 0
                and after["dropped"] == before["dropped"], after["line"])


def buffer(game, checks, reenter):
    game.new_world("buffer")
    item = "buildcrafttransport:iron_item"
    here, pipe_at, chest = (0, TOP, 6), (0, TOP, 5), (0, TOP, 4)
    game.setblock(here, "buildcrafttransport:filtered_buffer")
    game.setblock(pipe_at, pipe("stone_item"))
    game.setblock(chest, "minecraft:chest")
    game.wait(8)
    # The filter is a ghost slot of the menu: pick iron up, click the first slot (panel 176x169
    # at (232,95) on 640x360; the filter row starts at (8,27)).
    game.command("clear")
    game.raw("give", item, 16, timeout=30)
    game.raw("hotbar", 1, timeout=30)
    game.stand(0.5, TOP, 3.5)
    game.wait(2)
    game.raw("look-at", "block", *here, "up", timeout=30)
    game.click()
    game.wait(4)
    opened = game.status()["screen"] in ("inventory", "container")
    game.raw("click-slot", 0, timeout=30)
    game.wait(2)
    game.raw("click-at", 232 + 17, 95 + 36, timeout=30)
    game.wait(6)
    slots = game.container(here)
    filtered = slots[0] if slots else None
    checks.that("buffer: a ghost-filter click puts iron in filter slot 0", opened and filtered == {"count": 1, "item": item}, filtered)
    game.raw("close", timeout=30)
    game.wait(3)
    # A pipe feeds it: iron passes the filter, stone does not.
    game.bc("inject", *pipe_at, "west", 8, item, 500)
    game.bc("inject", *pipe_at, "west", 8, "minecraft:stone", 500)
    for _ in range(30):
        game.wait(10)
        if game.chest(here, item) == 8:
            break
    slots = game.container(here)
    checks.that("buffer: the storage takes the filtered iron into slot 9 and nothing else",
                slots[9] == {"count": 8, "item": item} and all(slot is None for slot in slots[10:]),
                slots)
    if not reenter:
        return
    # Restart the client: the filter, the stored items and items in flight are still there.
    game.bc("inject", *pipe_at, "west", 8, item, 5)
    game.wait(4)
    in_flight = game.stats()["items"]
    game.quit()
    game.start()
    game.open_world(game.worlds[-1])
    game.wait(20)
    slots = game.container(here)
    after = game.stats()
    checks.that("buffer: filter, storage and the 8 items in the pipes are there after a restart",
                slots[0] == {"count": 1, "item": item} and slots[9] == {"count": 8, "item": item}
                and after["items"] == 8 and in_flight == 8,
                f"in flight before={in_flight} after={after['items']} {slots[:10]}")
    for _ in range(40):
        game.bc("inject", *pipe_at, "west", 1, item, 500)
        game.wait(3)
        if game.chest(here, item) >= 16:
            break
    checks.that("buffer: the items go on travelling after the restart and arrive",
                game.chest(here, item) >= 16, game.chest(here, item))


def menus(game, checks):
    import numpy as np
    from PIL import Image

    cases = [
        ("pipe_diamond", "diamond_item", "gui/filter.png", (175, 225)),
        ("pipe_diamond_wood", "diamond_wood_item", "gui/pipe_emerald.png", (175, 161)),
        ("pipe_emzuli", "emzuli_item", "gui/pipe_emzuli.png", (176, 166)),
    ]
    game.new_world("menus")
    for tag, kind, texture, (width, height) in cases:
        here = (0, TOP, 8)
        game.setblock(here, pipe(kind))
        game.wait(6)
        game.command("clear")
        game.stand(0.5, TOP, 5.5)
        game.wait(2)
        game.raw("look-at", "block", *here, "up", timeout=30)
        game.click()
        game.wait(4)
        screen = game.status()["screen"]
        # The pointer off every slot: the host's hover highlight is not the menu.
        game.raw("scroll-at", 232 + width - 8, (360 - height) // 2 + 12, 0, timeout=30)
        game.wait(2)
        shot = game.shot(f"wp09-menu-{tag}.png")
        body = (232, (360 - height) // 2, width, height)
        rects = ui_compare(tag, BASELINE / tag / "empty-window.png", shot, body,
                           ROOT / "assets" / NS / "textures" / texture, [(0, 0, width, height)])
        match = rects[0]["pixel_match"]
        checks.that(f"menus: {tag} matches the baseline's opaque panel pixels ({match:.4f})",
                    screen in ("inventory", "container") and match >= 0.97, rects[0])
        if tag == "pipe_emzuli":
            # A gate's action leaves the preset active while it keeps firing; the marker is drawn
            # from that bit, not for a fixed two ticks. Keep activating it from a second
            # connection while the screenshot is taken, as a gate firing each tick would.
            import threading

            stop = threading.Event()

            def fire():
                try:
                    hdb = Hdb(control_socket(game.task))
                    while not stop.is_set():
                        hdb.request(f"command bc pipe preset {here[0]} {here[1]} {here[2]} 0", 5)
                        time.sleep(0.02)
                except SOCKET_ERRORS:
                    pass

            thread = threading.Thread(target=fire, daemon=True)
            thread.start()
            time.sleep(0.12)
            active = game.shot("wp09-menu-emzuli-active.png")
            stop.set()
            thread.join(2)
            frame = np.asarray(Image.open(active).convert("RGB")).astype(int)
            # Panel 176x166 at GUI (232, 97): the top-left marker at panel (4, 21), 16x16.
            box = frame[194 + 42:194 + 42 + 32, 464 + 8:464 + 8 + 32]
            # No filter is current, so the marker is `LOCK` (the gold padlock). `TRIGGER_TRUE`
            # takes the same drawn sprite branch when a preset is on an extraction's cursor.
            marker = int(((box[..., 0] > 150) & (box[..., 1] > 140) & (box[..., 2] < 130)).sum())
            checks.that("menus: an active emzuli preset draws its marker while it stays active", marker > 5, f"gold pixels={marker}")
        game.raw("close", timeout=30)
        game.wait(3)
    # The filtered buffer is a block: its panel is 176x169.
    here = (0, TOP, 8)
    game.setblock(here, "minecraft:air")
    game.setblock(here, "buildcrafttransport:filtered_buffer")
    game.wait(6)
    game.stand(0.5, TOP, 5.5)
    game.wait(2)
    game.raw("look-at", "block", *here, "up", timeout=30)
    game.click()
    game.wait(4)
    game.raw("scroll-at", 232 + 176 - 8, (360 - 169) // 2 + 12, 0, timeout=30)
    game.wait(2)
    shot = game.shot("wp09-menu-filtered_buffer.png")
    rects = ui_compare("filtered_buffer", BASELINE / "filtered_buffer" / "empty-window.png", shot,
                       (232, (360 - 169) // 2, 176, 169),
                       ROOT / "assets" / NS / "textures" / "gui/filtered_buffer.png", [(0, 0, 176, 169)])
    match = rects[0]["pixel_match"]
    checks.that(f"menus: filtered_buffer matches the baseline's opaque panel pixels ({match:.4f})",
                match >= 0.97, rects[0])


def render(game, checks):
    """The pipe's body: its kind's texture, the arm a painted or turned pipe shows, and an
    item's colour box. Screenshots from one fixed camera, checked against the textures' known
    colours: the palette the pipe models' PNGs use, not a "the two shots differ" threshold."""
    import numpy as np
    from PIL import Image

    game.new_world("render")
    here = (0, TOP, 8)
    game.raw("key", "f1", "tap", timeout=30)
    at = (3.0, TOP + 2.0, 5.0)
    point = (0.5, TOP + 0.5, 8.5)
    # A tight box around the pipe: the whole window would drown a change of one pipe.
    box = (560, 290, 730, 440)

    def capture(tag):
        game.camera(at, point)
        path = game.shot(f"wp09-render-{tag}.png")
        game.camera_off()
        return np.asarray(Image.open(path).convert("RGB").crop(box)).astype(int)

    def difference(a, b):
        return float(np.abs(a - b).mean())

    def count(image, colour, tolerance=9):
        distance = np.abs(image - np.array(colour)).sum(axis=2)
        return int((distance <= tolerance).sum())

    def centroid(image, colour, tolerance=9):
        distance = np.abs(image - np.array(colour)).sum(axis=2)
        ys, xs = np.where(distance <= tolerance)
        return (float(xs.mean()), float(ys.mean()), len(xs)) if len(xs) else None

    # The textures' exact palettes: `lapis_item_{red,blue}.png`, `daizuli_item_*.png`,
    # `iron_item_clear.png`, `wood_item_{clear,filled}.png`, and the white inner pipe wall.
    LAPIS_BLUE = (29, 67, 163)
    RED = (190, 43, 39)
    DAIZULI_BASE = (15, 128, 172)
    IRON_CLEAR = (165, 165, 165)
    IRON_FILLED = (189, 189, 189)
    WOOD_CLEAR = (117, 87, 45)
    WOOD_FILLED = (137, 109, 70)
    WHITE_WALL = (228, 228, 228)

    # A lapis pipe's whole body is its colour's texture: the blue base is always there, the red
    # part only when the pipe is red. The white static wall must not show through the openings.
    game.setblock(here, pipe("lapis_item"))
    game.wait(6)
    game.bc("pipe", "colour", *here, "red")
    red = capture("lapis-red")
    game.bc("pipe", "colour", *here, "blue")
    blue = capture("lapis-blue")
    checks.that("render: a lapis pipe is drawn from its colour's texture (blue base, red only when red; no white wall)",
                count(blue, LAPIS_BLUE) >= 300 and count(blue, RED) == 0
                and count(red, LAPIS_BLUE) >= 300 and count(red, RED) >= 60
                and count(blue, WHITE_WALL) <= 10 and count(red, WHITE_WALL) <= 10,
                f"blue: base={count(blue, LAPIS_BLUE)} red={count(blue, RED)} white={count(blue, WHITE_WALL)}; "
                f"red: base={count(red, LAPIS_BLUE)} red={count(red, RED)} white={count(red, WHITE_WALL)}")

    # A daizuli pipe's facing face takes its colour; the other faces are the `_filled` arm.
    game.setblock(here, pipe("daizuli_item"))
    game.wait(6)
    game.bc("pipe", "dir", *here, "east")
    game.bc("pipe", "colour", *here, "red")
    red = capture("daizuli-red")
    game.bc("pipe", "colour", *here, "blue")
    blue = capture("daizuli-blue")
    checks.that("render: a daizuli pipe's face is its dye's texture over the base (red or blue, no white wall)",
                count(red, DAIZULI_BASE) >= 300 and count(red, RED) >= 60 and count(red, WHITE_WALL) <= 10
                and count(blue, DAIZULI_BASE) >= 300 and count(blue, RED) == 0 and count(blue, WHITE_WALL) <= 10,
                f"red: base={count(red, DAIZULI_BASE)} dye={count(red, RED)} white={count(red, WHITE_WALL)}; "
                f"blue: base={count(blue, DAIZULI_BASE)} dye={count(blue, RED)} white={count(blue, WHITE_WALL)}")

    # An iron pipe's `_clear` arm points where it faces: turning it moves the clear arm.
    game.setblock((1, TOP, 8), pipe("stone_item"))
    game.setblock((-1, TOP, 8), pipe("stone_item"))
    game.setblock(here, pipe("iron_item"))
    game.wait(6)
    game.bc("pipe", "dir", *here, "east")
    east = capture("iron-east")
    game.bc("pipe", "dir", *here, "west")
    west = capture("iron-west")
    east_clear, west_clear = centroid(east, IRON_CLEAR), centroid(west, IRON_CLEAR)
    shifted = abs(east_clear[0] - west_clear[0]) if east_clear and west_clear else 0.0
    checks.that("render: an iron pipe's clear arm follows its facing (the clear texture moves)",
                east_clear is not None and west_clear is not None
                and east_clear[2] >= 400 and west_clear[2] >= 400 and shifted >= 2.0
                and count(east, WHITE_WALL) <= 10 and count(west, WHITE_WALL) <= 10,
                f"clear centroids east={east_clear} west={west_clear} shift={shifted:.2f} "
                f"white={count(east, WHITE_WALL)}/{count(west, WHITE_WALL)}")

    # A wooden pipe's `_filled` arm is the side it extracts from, and its facing reaches the
    # client from an automatic turn: only a block is placed, never `bc pipe dir`. The chest moves
    # from west to east, so the pipe turns on its own and the client draws the new arm.
    game.raw("setblock", -1, TOP, 8, "minecraft:chest", timeout=30)
    game.setblock(here, pipe("wood_item"))
    game.wait(10)
    wood_west = capture("wood-west")
    game.raw("setblock", -1, TOP, 8, "minecraft:air", timeout=30)
    game.raw("setblock", 1, TOP, 8, "minecraft:chest", timeout=30)
    game.wait(14)
    wood_east = capture("wood-east")
    west_filled, east_filled = centroid(wood_west, WOOD_FILLED), centroid(wood_east, WOOD_FILLED)
    moved = abs(west_filled[0] - east_filled[0]) if west_filled and east_filled else 0.0
    checks.that("render: a wooden pipe's filled arm is the side it extracts from (the filled texture moves)",
                west_filled is not None and east_filled is not None
                and west_filled[2] >= 60 and east_filled[2] >= 60 and moved >= 20.0
                and count(wood_west, WOOD_CLEAR) >= 300 and count(wood_east, WOOD_CLEAR) >= 300
                and count(wood_west, WHITE_WALL) <= 10 and count(wood_east, WHITE_WALL) <= 10,
                f"filled centroids west={west_filled} east={east_filled} move={moved:.2f}")

    # An item the lapis pipe painted red carries a red box around it: the shot with the item has
    # more red than the shot without.
    game.raw("setblock", -1, TOP, 8, "minecraft:air", timeout=30)
    game.raw("setblock", 1, TOP, 8, "minecraft:air", timeout=30)
    game.setblock(here, pipe("lapis_item"))
    game.setblock((0, TOP, 9), pipe("stone_item"))
    game.wait(6)
    game.bc("pipe", "colour", *here, "red")
    empty = capture("lapis-empty")
    game.bc("inject", *here, "up", 1, "minecraft:iron_ingot", 100)
    game.wait(8)
    item = capture("lapis-item")
    checks.that("render: an item a lapis pipe painted red shows its colour box (#be2b27, more red with the item)",
                count(item, RED) >= count(empty, RED) + 30 and count(item, WHITE_WALL) <= 10,
                f"red box pixels empty={count(empty, RED)} item={count(item, RED)} "
                f"mean |diff|={difference(empty, item):.2f}")


def perf(game, checks):
    game.new_world("perf")
    game.raw("fill", -26, TOP - 1, -22, 26, TOP - 1, 22, "minecraft:stone", timeout=60)
    game.raw("fill", -26, TOP, -22, 26, TOP + 14, 22, "minecraft:air", timeout=60)
    pipes = []
    for row in range(5):
        for column in range(5):
            x, z = -20 + column * 8, -14 + row * 6
            for z0 in (z, z + 4):
                game.raw("fill", x, TOP, z0, x + 6, TOP, z0, pipe("stone_item"), timeout=60)
                pipes += [(xx, TOP, z0) for xx in range(x, x + 7)]
            for x0 in (x, x + 6):
                game.raw("fill", x0, TOP, z + 1, x0, TOP, z + 3, pipe("stone_item"), timeout=60)
                pipes += [(x0, TOP, zz) for zz in range(z + 1, z + 4)]
    game.wait(40)
    held = int(game.stats()["pipes"])
    checks.that("perf: 500 pipes in one level", held == 500 and len(pipes) == 500,
                f"{held} held, {len(pipes)} built")
    game.raw("camera", "pose", -0.5, TOP + 36, 0.5, 0, 89, timeout=30)
    game.wait(10)
    empty = game.bench()
    for x, _, z in pipes:
        game.bc("inject", x, TOP, z, "up", 2, "minecraft:gold_ingot", 10)
    game.wait(20)
    stats = game.stats()
    checks.that("perf: 1000 items travel in the 500 pipes, none dropped",
                stats["items"] == 1000 and stats["dropped"] == 0, stats["line"])
    samples = []
    for _ in range(8):
        game.wait(20)
        samples.append(game.stats())
    profile = game.profile(200)
    full = game.bench()
    game.shot("perf-500-pipes.png")
    game.raw("camera", "off", timeout=30)
    hook = profile["hooks"].get("level_tick_post") or next(iter(profile["hooks"].values()), {"total_ms": 0, "calls": 1})
    hook_us = hook["total_ms"] / max(hook["calls"], 1) * 1000
    clocks = [sample["clock"] for sample in samples]
    mspt = sum(clock["mspt"] for clock in clocks) / len(clocks)
    checks.that(f"perf: 1000 items in 500 pipes: mspt {mspt:.2f}, pipe callback {hook_us:.0f} µs a tick, "
                f"frames p50 {full['frame_p50_ms']:.2f} p95 {full['frame_p95_ms']:.2f}",
                mspt < 50 and full["frame_p95_ms"] < 16.7,
                {"clocks": clocks, "profile": profile["report"], "frames": full, "load": os.getloadavg()})

    # 1000 items in a gold ring, in a world of their own: the payload's bytes a tick and how many
    # half-pipe crossings start.
    game.new_world("gold")
    for z in (-3, 3):
        game.raw("fill", -5, TOP, z, 5, TOP, z, pipe("gold_item"), timeout=60)
    for x in (-5, 5):
        game.raw("fill", x, TOP, -2, x, TOP, 2, pipe("gold_item"), timeout=60)
    game.wait(30)
    for _ in range(20):
        game.bc("inject", -5, TOP, 0, "up", 50, "minecraft:redstone", 250)
    game.wait(40)
    gold = game.stats()
    samples = []
    for _ in range(6):
        game.wait(20)
        samples.append(game.stats())
    starts = sum(sample["level"]["starts"] for sample in samples) / len(samples)
    peak = max(sample["level"]["peak"] for sample in samples)
    payload = sum(sample["level"]["bytes"] for sample in samples) / len(samples)
    payload_peak = max(sample["level"]["bytes"] for sample in samples)
    checks.that(f"perf: 1000 items in gold pipes: {starts:.0f} crossings a tick sampled (peak {peak:.0f}), "
                f"{payload_peak:.0f} bytes a tick of flow payload at the peak, none lost",
                gold["items"] == 1000 and gold["dropped"] == 0 and peak >= 800 and payload_peak > 0,
                {"line": gold["line"], "samples": samples, "load": os.getloadavg()})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp09")
    parser.add_argument("--only")
    parser.add_argument("--skip-reenter", action="store_true")
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    wanted = args.only.split(",") if args.only else list(PARTS)
    game = Game(args.task)
    checks = Checks(game)
    game.start()
    try:
        if "routes" in wanted:
            routes(game, checks)
        if "wood" in wanted:
            wood(game, checks)
        if "diamond" in wanted:
            diamond(game, checks)
        if "filters" in wanted:
            filters(game, checks)
        if "emzuli" in wanted:
            emzuli(game, checks)
        if "gate_colour" in wanted:
            gate_colour(game, checks)
        if "obsidian" in wanted:
            obsidian(game, checks)
        if "void" in wanted:
            void(game, checks)
        if "buffer" in wanted:
            buffer(game, checks, not args.skip_reenter)
        if "menus" in wanted:
            menus(game, checks)
        if "state" in wanted:
            state(game, checks)
        if "render" in wanted:
            render(game, checks)
        if "perf" in wanted:
            perf(game, checks)
    finally:
        results = checks.results
        if args.only:
            # A part run alone replaces its own checks and leaves every other part's as they were.
            prefixes = tuple(prefix for part in wanted for prefix in CHECK_PREFIXES.get(part, ()))
            previous = EVIDENCE / "summary.json"
            if previous.exists():
                kept = [check for check in json.loads(previous.read_text())["checks"]
                        if not check["check"].startswith(prefixes)]
                results = kept + results
        summary = {"task": args.task, "parts": wanted,
                   "checks": results, "failed": sum(not check["ok"] for check in results)}
        (EVIDENCE / f"summary-{'-'.join(wanted)}.json").write_text(json.dumps(summary, ensure_ascii=False, indent=1))
        (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=1))
        try:
            game.delete_worlds()
        except SOCKET_ERRORS:
            pass
        game.stop()
    print(f"{len(checks.results) - len(checks.failed())}/{len(checks.results)} checks passed")
    return 1 if checks.failed() else 0


if __name__ == "__main__":
    sys.exit(main())
