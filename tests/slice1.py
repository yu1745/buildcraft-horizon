#!/usr/bin/env python3
"""The first slice in a real client, driven over the control socket.

  engines     an engine set against nothing faces up, turns to a wooden pipe, and one placed beside
              a pipe faces it at once; the piston moves while the engine is powered and rests when it
              is not; the five heat stages follow the heat
  gui         the Stirling engine's menu beside ui-baseline/bcce/engine_stone (empty, power ledger open)
  pipes       a Stirling engine drives a wooden pipe: 192 items go from a chest through three stone
              pipes into another chest, and nothing is lost on the way; what is in the pipes when the
              client quits is still there when it opens the world again
  perf        500 stone pipes and 1000 travelling items: server tick, the mod's own callback, frames
  gold        32 gold pipes in a ring with 200 items: the same numbers at gold speed

  tests/slice1.py [--task R0] [--only gui,engines,pipes,perf,gold] [--skip-reenter]

The package is built first (./scripts/build.sh). Each part gets a new world with a stone platform at
y=199; the worlds are deleted at the end. Screenshots, comparisons, raw numbers and every command
with its reply go to evidence/slice1/. The exit code is 1 when a check fails. The client is started
here and stopped by its own pid, never by name.

The whole set is a fresh record of evidence/slice1. Parts run alone (`--only perf,gold`, say on a
machine that was too busy for their numbers the first time) take the place of their own checks and
pictures in summary.json and leave every other part's as it was; their command trace goes to
run-<parts>.log, and `runs` in the summary says which parts each record came from.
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

EVIDENCE = ROOT / "evidence" / "slice1"
BASELINE = ROOT.parent / "ui-baseline" / "bcce" / "engine_stone"
PANEL_TEXTURE = ROOT / "assets/buildcraftenergy/textures/gui/steam_engine_gui.png"
ENGINE = "buildcraftcore:engine"
REDSTONE_ENGINE = "buildcraftcore:engine_redstone"
STIRLING_ENGINE = "buildcraftenergy:engine_stone"
WOOD_PIPE = "buildcrafttransport:wood_item"
PIPE = "buildcrafttransport:pipe_holder"
STONE_PIPE = PIPE + "[kind=stone_item]"
GOLD_PIPE = PIPE + "[kind=gold_item]"
TOP = 200
# The Stirling engine's menu at 1280x720 and GUI scale 2, in GUI pixels.
PANEL = (232, 97, 176, 166)
POWER_TAB = (418, 143)
HELP_TAB = (221, 112)
NEUTRAL = (240, 112)
STAGES = ("blue", "green", "yellow", "red", "overheat")
SOCKET_ERRORS = (ControlError, OSError, ValueError)
# Each part: the first words of its checks, and the names of its pictures.
PARTS = {
    "gui": (("gui:",), ("engine-stone-",)),
    "engines": (("place:", "facing:", "redstone:", "piston:", "heat:"), ("engine-piston-", "engine-still-")),
    "pipes": (("pipes:", "save:"), ("pipe-",)),
    "perf": (("perf:",), ("perf-",)),
    "gold": (("gold:",), ("gold-",)),
}


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.used = False
        self.output = None

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:700]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text)["chat"]
        if not lines:
            # No answer at all: the mod's hooks are no longer run (its group was stopped: a
            # callback ran past its budget, which a heavily loaded machine causes).
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        """The one line `bc ...` answers."""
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
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + ["guiScale:2"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH="1280", BC_HEIGHT="720"), start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(60)
        # An unfocused window would be held to 30 frames a second after a while, and the toast
        # would be in shots.
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized")):
            try:
                self.raw("options-set", key, value, timeout=20)
            except SOCKET_ERRORS:
                pass

    def running(self):
        return self.process is not None and self.process.poll() is None

    def quit(self):
        """The client's own `quit`: the world is saved before it goes."""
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
        return self.raw("status", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Slice1-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule doMobSpawning false")
        self.raw("fill", -14, TOP - 1, -14, 22, TOP - 1, 22, "minecraft:stone", timeout=60)
        self.raw("fill", -14, TOP, -14, 22, TOP + 14, 22, "minecraft:air", timeout=60)
        self.raw("time", 6000)
        self.stand(0, TOP, 0)
        return name

    def world_for(self, tag):
        """A world for one part: the one the client opened for the first part, else a new one."""
        if self.used or not self.in_world():
            self.new_world(tag)
        self.used = True

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=60)
        try:
            self.hdb.loaded(300)
        except TimeoutError:
            widgets = json.dumps(self.raw("ui", timeout=30))
            raise SystemExit(f"{name} did not open: " + (
                "a Missing mods dialog is up; it was left alone" if "open-without-a-backup" in widgets else widgets[:400]))
        self.wait(10)
        self.stand(0, TOP, 0)

    def stand(self, x, y, z):
        """The player on the block `pos`, looking south and a little down."""
        for attempt in range(5):
            self.raw("tp", x + 0.5, y, z + 0.5, timeout=30)
            self.wait(2)
            position = self.status()["player"]["position"]
            if abs(position[0] - x - 0.5) < 0.6 and abs(position[2] - z - 0.5) < 0.6 and abs(position[1] - y) < 1.6:
                self.raw("look", 0, 20, timeout=30)
                return
            # A path or a landing inside something is refused: go up first.
            self.raw("tp", x + 0.5, y + 30, z + 0.5, timeout=30)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def place(self, pos, item):
        """The control's `place`: the item goes at `pos` as a right click puts it. The control only
        acts where the camera sees the face to click, so the player stands east of the spot and looks
        down at the floor under it."""
        self.stand(pos[0] + 1, pos[1], pos[2])
        self.raw("look", 90, 45, timeout=30)
        self.raw("place", *pos, "--item", item, timeout=30)

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def block(self, x, y, z):
        return self.raw("getblock", x, y, z, timeout=30)["block"]

    def wait_block(self, x, y, z, prefix, ticks=80):
        """The state at `pos` once it begins with `prefix`, asked again a tick at a time."""
        for _ in range(ticks):
            state = self.block(x, y, z)
            if state.startswith(prefix):
                return state
            self.wait(1)
        return self.block(x, y, z)

    def chest(self, pos, item):
        slots = self.raw("container", *pos, timeout=30)["slots"]
        return sum(slot["count"] for slot in slots if slot and slot["item"] == item)

    def fill_chest(self, pos, item, stacks):
        for _ in range(stacks):
            self.raw("container", *pos, item, 64, timeout=30)

    def screen(self):
        return self.status()["screen"]

    def open_engine(self, pos):
        """Opens the engine's menu the way a player does; False when it does not open."""
        self.stand(pos[0], pos[1], pos[2] - 1)
        for _ in range(4):
            self.raw("interact", *pos, "north", "--hold", 0.3, timeout=30)
            self.wait(2)
            if self.screen() not in (None, "none", "playing"):
                # The cursor off every slot: an empty corner of the panel.
                self.raw("click-at", *NEUTRAL, timeout=30)
                self.wait(2)
                return True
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
        time.sleep(0.3)
        return path

    def shots(self, count, name, ticks):
        """`count` screenshots `ticks` apart."""
        paths = []
        for index in range(count):
            self.wait(ticks)
            paths.append(self.shot(f"{name}-{index}.png"))
        return paths

    def stats(self):
        """`bc stats`: the counters, the level's line and the server's clock."""
        line = self.bc("stats")
        head, _, rest = line.partition("[")
        level, clock = rest.rsplit("|", 1)
        return {"pipes": float(re.search(r"pipes=(\d+)", head).group(1)),
                "items": float(re.search(r"items=(\d+)", head).group(1)),
                "dropped": float(re.search(r"dropped=(\d+)", head).group(1)),
                "level": {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", level)},
                "clock": {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", clock)},
                "line": line}

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {"frames": reply["frames"], "avg_fps": reply["avg_fps"], "low_1pct_fps": reply["low_1pct_fps"],
                "cpu": reply["cpu"], "gpu": reply["gpu"], "phases_avg_ms": reply["phases_avg_ms"],
                "frame_p50_ms": reply["p50_ms"], "frame_p95_ms": reply["p95_ms"],
                "frame_p99_ms": reply["p99_ms"], "frame_max_ms": reply["max_ms"]}

    def profile(self, ticks=200):
        self.bc("perf", ticks)
        self.wait(ticks + 5)
        report = self.bc("perf")
        hooks = {hook: {"calls": int(calls), "total_ms": float(total)} for hook, calls, total in
                 re.findall(r"(\S+) calls=(\d+) total_ms=([\d.]+) mean_us=[\d.]+", report)}
        return {"report": report, "hooks": hooks}

    def freeze(self, pos, frozen):
        line = self.bc("engine", *pos)
        if f"frozen={int(frozen)}" not in line:
            self.bc("freeze", *pos)

    def title(self):
        """Back to the title screen, the world saved."""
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
            # A run that was cut short leaves its worlds behind; every `Slice1-*` is a test's.
            if world["folder"] in self.worlds or world["folder"].startswith("Slice1-") or world["folder"] in ("Smoke", "R0check"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": str(detail)[:400]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def strip(paths, box, out):
    """Frames side by side, each cut to `box` of the window."""
    frames = [Image.open(path).convert("RGB").crop(box) for path in paths]
    width, height = frames[0].size
    picture = Image.new("RGB", ((width + 6) * len(frames) - 6, height), "#2c2c2c")
    for index, frame in enumerate(frames):
        picture.paste(frame, (index * (width + 6), 0))
    picture.save(EVIDENCE / out)


def changed(first, second, box):
    """The share of pixels of `box` that differ between two captures."""
    a = Image.open(first).convert("RGB").crop(box)
    b = Image.open(second).convert("RGB").crop(box)
    histogram = ImageChops.difference(a, b).convert("L").histogram()
    return 1 - (histogram[0] + histogram[1]) / (a.width * a.height)


def ui_compare(tag, baseline, horizon, extents, rects=(), mask=False):
    """tools/ui-compare on one capture: the picture beside the baseline, and each rect's numbers."""
    metrics = EVIDENCE / f"{tag}.json"
    command = [sys.executable, str(ROOT / "tools" / "ui-compare"), str(baseline), str(horizon),
               str(EVIDENCE / f"{tag}-compare.png"), "--baseline-screen", str(BASELINE),
               "--current-body", *(str(value) for value in PANEL), "--extents", *(str(value) for value in extents),
               "--metrics", str(metrics),
               "--diff", str(EVIDENCE / f"{tag}-diff.png")]
    if mask:
        command += ["--mask", str(PANEL_TEXTURE)]
    for rect in rects:
        command += ["--rect", *(str(value) for value in rect)]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    return json.loads(metrics.read_text())["rects"]


def hud(game):
    game.raw("key", "f1", "tap", timeout=30)


def engine_line(game, pos):
    """`bc engine` as a dictionary of its numbers and words."""
    return {key: value for key, value in re.findall(r"(\w+)=([-\w./]+)", game.bc("engine", *pos))}


def wait_engine(game, pos, predicate, ticks=40, limit=30):
    """Polls the engine every `ticks` up to `limit` times until `predicate(line)` holds."""
    for _ in range(limit):
        line = engine_line(game, pos)
        if predicate(line):
            return line
        game.wait(ticks)
    return engine_line(game, pos)


def engines(game, checks):
    game.world_for("engines")
    engine = (0, TOP, 2)
    game.raw("give", REDSTONE_ENGINE, 4, timeout=30)
    game.raw("give", WOOD_PIPE, 1, timeout=30)
    # `place` goes by the item, as a player's right click does.
    game.place(engine, REDSTONE_ENGINE)
    state = game.wait_block(*engine, ENGINE)
    checks.that("place: the redstone engine's item places the engine, facing up with nothing to power",
                "type=wood" in state and "facing=up" in state, state)
    game.place((0, TOP, 3), WOOD_PIPE)
    state = game.wait_block(*engine, f"{ENGINE}[facing=south")
    checks.that("facing: the engine turns to a wooden pipe placed beside it", "facing=south" in state, state)
    game.place((1, TOP, 3), REDSTONE_ENGINE)
    state = game.wait_block(1, TOP, 3, ENGINE)
    checks.that("facing: an engine placed next to the pipe faces it at once", "facing=west" in state, state)
    game.raw("setblock", 1, TOP, 3, "minecraft:air", timeout=30)

    # The piston. An engine strokes only when its power can leave it (`TileEngineBase_BC8`), so the
    # wooden pipe has a chest to take from: one item a stroke, for as long as the engine is powered.
    chest = (-1, TOP, 3)
    game.raw("setblock", *chest, "minecraft:chest", timeout=30)
    game.raw("container", *chest, "minecraft:cobblestone", 64, timeout=30)
    game.raw("setblock", 1, TOP, 2, "minecraft:redstone_block", timeout=30)
    line = wait_engine(game, engine, lambda line: line["signal"] == "1" and line["pumping"] == "1" and float(line["heat"]) >= 50)
    checks.that(f"redstone: powered, the engine pumps into the wooden pipe (heat {line['heat']} °C, stage {STAGES[int(line['stage'])]})",
                line["signal"] == "1" and line["pumping"] == "1" and float(line["heat"]) >= 50, line)
    hud(game)
    game.raw("camera", "pose", 0.5, TOP + 0.9, 0.7, 0, 14, timeout=30)
    game.wait(5)
    box = (460, 250, 820, 500)
    # Out and back pass the same place: two of three frames can show the piston there (seen on a
    # machine that keeps exact time), so every pair counts, not only neighbours.
    moving = game.shots(3, "engine-piston", 6)
    strip(moving, box, "engine-piston-strip.png")
    steps = [changed(moving[a], moving[b], box) for a, b in ((0, 1), (1, 2), (0, 2))]
    checks.that("piston: the piston moves while the engine is powered",
                sum(step > 0.01 for step in steps) >= 2, f"pixels changed between frames: {', '.join(f'{step:.4f}' for step in steps)}")
    game.raw("setblock", 1, TOP, 2, "minecraft:air", timeout=30)
    # The stroke it is on is finished (`TileEngineBase_BC8.engineUpdate`), then it rests.
    line = wait_engine(game, engine, lambda line: line["pumping"] == "0", ticks=10)
    checks.that(f"redstone: without the redstone block the engine stops pumping (after its stroke)",
                line["signal"] == "0" and line["pumping"] == "0", line)
    # The client may have begun another stroke before the stop reached it, as BCCE's
    # ClientPistonAnimation does: up to 69 ticks were measured until it rests (docs/wp03.md 3.3).
    game.wait(90)
    still = game.shots(2, "engine-still", 30)
    rest = changed(still[0], still[1], box)
    checks.that("piston: it rests when the power goes", rest < 0.002, f"pixels changed: {rest:.4f}")
    game.raw("camera", "off", timeout=30)
    hud(game)

    # The heat stages: the heat is set in the saved data, and a tick puts the engine in its stage.
    seen = []
    for heat in (30, 100, 150, 200, 225):
        game.freeze(engine, True)
        game.command(f"data merge block {engine[0]} {engine[1]} {engine[2]} {{Heat:{heat}.0d}}")
        game.freeze(engine, False)
        game.wait(3)
        seen.append(engine_line(game, engine)["stage"])
    names = [STAGES[int(value)] if int(value) < len(STAGES) else value for value in seen]
    checks.that("heat: the stages follow the heat 30, 100, 150, 200, 225 °C (blue, green, yellow, red, overheat)",
                names == list(STAGES), names)
    game.freeze(engine, True)


def gui(game, checks):
    game.world_for("gui")
    engine = (3, TOP, 2)
    # Placed by the player, as the baseline's was: its owner's ledger is the first tab then. The
    # items the placement needed leave the inventory again, which is empty in the baseline.
    game.raw("give", STIRLING_ENGINE, 1, timeout=30)
    game.place(engine, STIRLING_ENGINE)
    state = game.wait_block(*engine, ENGINE)
    checks.that("gui: the Stirling engine is placed, facing up", "type=stone" in state and "facing=up" in state, state)
    game.command("clear")
    opened = game.open_engine(engine)
    checks.that("gui: a right click opens the menu", opened, game.screen())
    if not opened:
        return
    empty = game.shot("engine-stone-empty.png")
    rect = ui_compare("engine-stone-empty", BASELINE / "empty-window.png", empty, (22, 5, 24, 0),
                      rects=[(0, 0, 175, 166)], mask=True)[0]
    checks.that(f"gui: the empty menu matches the baseline's opaque panel pixels ({rect['pixel_match']:.4f})",
                rect["pixel_match"] >= 0.97, rect)

    # The baseline's state (ui-baseline active-state.json): 7 coal, one just lit (1593 of 1600
    # ticks left, so the flame is whole), the power ledger open. As in the baseline the menu was
    # opened by an engine holding nothing, and the values arrived while it stayed open: a ledger is
    # sized once, when the menu opens (`LedgerEngine` calls `calculateMaxSize` in its constructor).
    game.freeze(engine, True)
    game.command(f"data merge block {engine[0]} {engine[1]} {engine[2]} "
                 "{Pumping:1b,Heat:27.82d,Power:35000000L,Output:1000000L,Burn:1593,Total:1600}")
    # The engine adopts an outside write on its next tick, which also restores the five menu
    # slots the trimmed item list lost in the merge (`block_entity_update_tag` -> wake).
    game.wait(2)
    game.raw("container", *engine, "minecraft:coal", 7, timeout=30)
    game.wait(5)
    game.raw("click-at", *POWER_TAB, timeout=30)
    # Open after a few ticks; the title's tooltip shows only until then, as in BCCE.
    game.wait(10)
    game.raw("click-at", *NEUTRAL, timeout=30)
    game.wait(2)
    active = game.shot("engine-stone-active.png")
    rects = ui_compare("engine-stone-active", BASELINE / "active-ledger-window.png", active, (22, 5, 126, 0),
                       rects=[(0, 0, 175, 166), (176, 34, 124, 97)])
    # The baseline draws the text and the icon of an open ledger about one percent darker than
    # their colours (a difference no eye sees), so the open state is judged within 8 levels a
    # channel; the share of pixels equal in every channel is in the detail.
    panel, ledger = rects[0]["within_8"], rects[1]["within_8"]
    checks.that(f"gui: with the power ledger open, the panel matches within 8 levels ({panel:.4f}; "
                f"exactly {rects[0]['pixel_match']:.4f})", panel >= 0.97, rects[0])
    checks.that(f"gui: the open power ledger matches the baseline within 8 levels ({ledger:.4f}; "
                f"exactly {rects[1]['pixel_match']:.4f})", ledger >= 0.97, rects[1])
    game.raw("click-at", *HELP_TAB, timeout=30)
    game.wait(10)
    game.raw("click-at", *NEUTRAL, timeout=30)
    game.wait(2)
    game.shot("engine-stone-help.png")
    game.raw("close", timeout=30)
    game.freeze(engine, False)


def pipes(game, checks, reenter):
    game.world_for("pipes")
    item = "minecraft:cobblestone"
    source, sink, motor = (-2, TOP, 4), (3, TOP, 4), (-1, TOP, 3)
    game.raw("setblock", *source, "minecraft:chest", timeout=30)
    game.raw("give", WOOD_PIPE, 1, timeout=30)
    game.raw("give", STIRLING_ENGINE, 1, timeout=30)
    game.place((-1, TOP, 4), WOOD_PIPE)
    game.place(motor, STIRLING_ENGINE)
    state = game.wait_block(*motor, f"{ENGINE}[facing=south")
    checks.that("pipes: the engine faces the wooden pipe", "facing=south" in state, state)
    for x in (0, 1, 2):
        game.raw("setblock", x, TOP, 4, STONE_PIPE, timeout=30)
    game.raw("setblock", *sink, "minecraft:chest", timeout=30)
    game.wait(5)
    stats = game.stats()
    checks.that("pipes: the manager holds the four pipes", stats["pipes"] == 4, stats["line"])
    # A Stirling engine burns only while it has a redstone signal (`TileEngineStone_BC8.burn`), and
    # hands a wooden pipe one MJ a stroke: one item each.
    game.raw("setblock", -2, TOP, 3, "minecraft:redstone_block", timeout=30)
    game.raw("container", *motor, "minecraft:coal", 4, timeout=30)
    game.raw("container", *source, item, 32, timeout=30)
    total = game.chest(source, item)
    checks.that("pipes: the source chest holds 32 items", total == 32, total)

    hud(game)
    game.raw("camera", "pose", 0.5, TOP + 5.5, 4.5, 0, 72, timeout=30)
    frames, counts = [], []
    started = time.monotonic()
    for _ in range(180):
        game.wait(20)
        # Read in this order (source, pipes, sink): an item taken between two reads is then counted
        # twice for a moment, never not at all.
        left = game.chest(source, item)
        stats = game.stats()
        right = game.chest(sink, item)
        counts.append((left + right + stats["items"], stats["dropped"]))
        if stats["items"] and len(frames) < 60:
            frames.append(game.shot(f"pipe-frame-{len(frames):02d}.png"))
        if right == total:
            break
    game.raw("camera", "off", timeout=30)
    hud(game)
    left, right = game.chest(source, item), game.chest(sink, item)
    checks.that(f"pipes: 32 items go chest, wooden pipe, three stone pipes, chest ({time.monotonic() - started:.0f} s)",
                right == total and left == 0, f"source={left} sink={right}")
    checks.that(f"pipes: nothing is lost or made on the way ({len(counts)} samples, none dropped)",
                bool(counts) and all(total <= count <= total + 2 and dropped == 0 for count, dropped in counts),
                sorted(set(counts)))
    checks.that("pipes: the items were seen in the pipes", len(frames) >= 3, f"{len(frames)} frames")
    if len(frames) >= 3:
        strip([frames[len(frames) * index // 3] for index in (0, 1, 2)], (440, 240, 840, 480), "pipe-travel-strip.png")
    for path in EVIDENCE.glob("pipe-frame-*.png"):
        path.unlink()

    if not reenter:
        return
    # In transit when the client quits, still there when it opens the world again.
    iron = "minecraft:iron_ingot"
    game.bc("inject", 0, TOP, 4, "west", 8, iron, 10)
    game.wait(60)
    before = game.stats()["items"]
    game.quit()
    game.start()
    game.open_world(game.worlds[-1])
    game.wait(30)
    after = game.stats()["items"]
    checks.that("save: the items that were in the pipes are still there after the client was restarted",
                before == 8 and after == 8, f"before={before} after={after}")
    for _ in range(120):
        game.wait(20)
        if game.chest(sink, iron) == 8:
            break
    arrived = game.chest(sink, iron)
    stats = game.stats()
    checks.that("save: they go on travelling and arrive (8 iron ingots)", arrived == 8, f"the sink holds {arrived}")
    checks.that("save: the chests and the pipes are as they were",
                game.chest(sink, item) == 32 and stats["pipes"] == 4, stats["line"])


def perf(game, checks):
    game.world_for("perf")
    game.raw("fill", -26, TOP - 1, -20, 26, TOP - 1, 20, "minecraft:stone", timeout=60)
    game.raw("fill", -26, TOP, -20, 26, TOP + 14, 20, "minecraft:air", timeout=60)
    # 25 rings of 20 pipes (7 by 5), five apart each way: a ring keeps its items for as long as
    # the test runs, and nothing falls out of an open end.
    pipes = []
    for row in range(5):
        for column in range(5):
            x, z = -20 + column * 8, -14 + row * 6
            for z0, z1 in ((z, z), (z + 4, z + 4)):
                game.raw("fill", x, TOP, z0, x + 6, TOP, z1, STONE_PIPE, timeout=60)
                pipes += [(xx, TOP, z0) for xx in range(x, x + 7)]
            for x0 in (x, x + 6):
                game.raw("fill", x0, TOP, z + 1, x0, TOP, z + 3, STONE_PIPE, timeout=60)
                pipes += [(x0, TOP, zz) for zz in range(z + 1, z + 4)]
    game.wait(40)
    held = game.stats()["pipes"]
    checks.that("perf: 500 pipes in one level", held == 500 and len(pipes) == 500, f"{held} held, {len(pipes)} built")
    hud(game)
    game.raw("camera", "pose", -0.5, TOP + 36, 0.5, 0, 89, timeout=30)
    game.wait(10)
    empty = game.bench()

    # Two items into each pipe, by coordinates relative to the player at the origin: 1000 travelling
    # items spread over the field.
    answer = ""
    for x, _, z in pipes:
        answer = game.bc("inject", f"~{x}", "~", f"~{z}", "up", 2, "minecraft:gold_ingot", 10)
    game.wait(20)
    stats = game.stats()
    checks.that("perf: 1000 items are travelling in the 500 pipes, none dropped",
                stats["items"] == 1000 and stats["dropped"] == 0 and "injected" in answer, f"{stats['line']} {answer}")
    samples = []
    for _ in range(8):
        game.wait(20)
        samples.append(game.stats())
    profile = game.profile(200)
    full = game.bench()
    game.shot("perf-500-pipes.png")
    game.raw("camera", "off", timeout=30)
    hud(game)
    clocks = [sample["clock"] for sample in samples]
    hook = profile["hooks"].get("level_tick_post")
    checks.that(
        f"perf: 1000 items in 500 pipes: server mspt {mean(clocks, 'mspt'):.2f}, p95 {max(c['tick_p95_ms'] for c in clocks):.2f}, "
        f"max {max(c['tick_max_ms'] for c in clocks):.2f}; the pipe callback "
        f"{hook['total_ms'] / max(hook['calls'], 1) * 1000:.0f} µs a tick; frames p50 {full['frame_p50_ms']:.2f} ms, "
        f"p95 {full['frame_p95_ms']:.2f} ms, max {full['frame_max_ms']:.2f} ms, {full['avg_fps']:.0f} fps "
        f"(pipes only: p95 {empty['frame_p95_ms']:.2f} ms, {empty['avg_fps']:.0f} fps)",
        hook is not None and max(c["tick_max_ms"] for c in clocks) < 50 and full["frame_p95_ms"] < 16.7,
        {"clocks": clocks, "level": samples[-1]["level"], "profile": profile["report"], "frames": full,
         "pipes_only_frames": empty})


def gold(game, checks):
    game.world_for("gold")
    for z in (-3, 3):
        game.raw("fill", -5, TOP, z, 5, TOP, z, GOLD_PIPE, timeout=60)
    for x in (-5, 5):
        game.raw("fill", x, TOP, -2, x, TOP, 2, GOLD_PIPE, timeout=60)
    game.wait(40)
    pipes = game.stats()["pipes"]
    checks.that("gold: 32 gold pipes in a ring", pipes == 32, pipes)
    hud(game)
    game.raw("camera", "pose", 0.5, TOP + 16, 0.5, 0, 89, timeout=30)
    game.wait(10)
    empty = game.bench()
    answer = ""
    for _ in range(200):
        answer = game.bc("inject", "~-5", "~", "~0", "up", 1, "minecraft:redstone", 250)
    game.wait(40)
    stats = game.stats()
    checks.that("gold: 200 items are going round", stats["items"] == 200 and "injected" in answer, f"{stats['line']} {answer}")
    samples = []
    for _ in range(6):
        game.wait(20)
        samples.append(game.stats())
    profile = game.profile(200)
    full = game.bench()
    frames = game.shots(6, "gold-frame", 3)
    game.raw("camera", "off", timeout=30)
    hud(game)
    strip(frames, (380, 200, 900, 500), "gold-travel-strip.png")
    for path in frames:
        path.unlink()
    clocks = [sample["clock"] for sample in samples]
    hook = profile["hooks"].get("level_tick_post")
    stats = game.stats()
    checks.that(
        f"gold: 200 items at gold speed: {mean([s['level']['starts'] for s in samples], ''):.0f} half-pipe crossings a tick, "
        f"payload {mean([s['level']['bytes'] for s in samples], '') / 1024:.1f} KiB a tick; server mspt "
        f"{mean(clocks, 'mspt'):.2f}, max {max(c['tick_max_ms'] for c in clocks):.2f}; the pipe callback "
        f"{hook['total_ms'] / max(hook['calls'], 1) * 1000:.0f} µs a tick; frames p50 {full['frame_p50_ms']:.2f} ms, "
        f"p95 {full['frame_p95_ms']:.2f} ms, max {full['frame_max_ms']:.2f} ms, {full['avg_fps']:.0f} fps "
        f"(ring only: p95 {empty['frame_p95_ms']:.2f} ms, {empty['avg_fps']:.0f} fps)",
        hook is not None and max(c["tick_max_ms"] for c in clocks) < 50 and full["frame_p95_ms"] < 16.7,
        {"clocks": clocks, "level": samples[-1]["level"], "profile": profile["report"], "frames": full,
         "ring_only_frames": empty, "final": stats["line"]})
    checks.that("gold: nothing was dropped or lost going round", stats["dropped"] == 0 and stats["items"] == 200, stats["line"])


def mean(values, key):
    values = [value[key] for value in values] if key else values
    return sum(values) / len(values) if values else 0


def belongs(check, part):
    return check.startswith(PARTS[part][0])


def merged(previous, parts, results):
    """`previous` checks with those of `parts` replaced by `results`, each part in its place."""
    kept = [check for check in previous if not any(belongs(check["check"], part) for part in parts)]
    checks = []
    for part in PARTS:
        fresh = [check for check in results if belongs(check["check"], part)] if part in parts else []
        checks += fresh or [check for check in kept if belongs(check["check"], part)]
    return checks


def drop_pictures(parts):
    """The pictures of `parts`, which a run takes again."""
    for path in EVIDENCE.glob("*.png"):
        if any(path.name.startswith(PARTS[part][1]) for part in parts):
            path.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "R0"))
    parser.add_argument("--only", default="gui,engines,pipes,perf,gold",
                        help="the parts to run; gui comes first, while the player's inventory is empty")
    parser.add_argument("--skip-reenter", action="store_true", help="without the save-and-reopen part of pipes")
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error(f"unknown part(s) {', '.join(unknown)}; known: {', '.join(PARTS)}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    whole = set(parts) == set(PARTS)
    trace = "run.log" if whole else f"run-{','.join(parts)}.log"
    if whole:
        drop_pictures(list(PARTS))
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        for part in parts:
            if part == "pipes":
                pipes(game, checks, not args.skip_reenter)
            else:
                {"engines": engines, "gui": gui, "perf": perf, "gold": gold}[part](game, checks)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
    failed = checks.failed()
    record = EVIDENCE / "summary.json"
    previous = json.loads(record.read_text()) if record.exists() else {}
    results = checks.results if whole else merged(previous.get("checks", []), parts, checks.results)
    runs = [{"parts": parts, "log": trace, "at": time.strftime("%Y-%m-%d %H:%M"),
             "seconds": round(time.monotonic() - started)}]
    summary = {"checks": results, "failed": sum(not check["ok"] for check in results),
               "runs": [] if whole else previous.get("runs", []) + runs}
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {runs[0]['seconds']} s; "
             f"the record holds {len(results)} checks, {summary['failed']} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
