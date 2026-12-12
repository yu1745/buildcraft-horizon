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

  tests/slice1.py [--task R0] [--only engines,gui,pipes,perf,gold] [--skip-reenter]

The package is built first (./scripts/build.sh). Each part gets a new world with a stone platform at
y=199; the worlds are deleted at the end. Screenshots, comparisons, raw numbers and every command
with its reply go to evidence/slice1/. The exit code is 1 when a check fails. The client is started
here and stopped by its own pid, never by name.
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


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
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
        return self.raw("command", text)["chat"]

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
        # An unfocused window would be held to 30 frames a second, and the toast would be in shots.
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "none")):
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
            if world["folder"] in self.worlds or world["folder"] in ("Smoke", "R0check"):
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
    game.new_world("engines")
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
    moving = game.shots(3, "engine-piston", 6)
    strip(moving, box, "engine-piston-strip.png")
    steps = [changed(moving[0], moving[1], box), changed(moving[1], moving[2], box)]
    checks.that("piston: the piston moves while the engine is powered",
                all(step > 0.01 for step in steps), f"pixels changed between frames: {steps[0]:.4f}, {steps[1]:.4f}")
    game.raw("setblock", 1, TOP, 2, "minecraft:air", timeout=30)
    # The stroke it is on is finished (`TileEngineBase_BC8.engineUpdate`), then it rests.
    line = wait_engine(game, engine, lambda line: line["pumping"] == "0", ticks=10)
    checks.that(f"redstone: without the redstone block the engine stops pumping (after its stroke)",
                line["signal"] == "0" and line["pumping"] == "0", line)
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
    engine = (3, TOP, 2)
    # Set, not placed: the player's inventory stays empty, as the baseline's is.
    game.raw("setblock", *engine, f"{ENGINE}[type=stone,facing=up]", timeout=30)
    state = game.wait_block(*engine, ENGINE)
    checks.that("gui: the Stirling engine stands there", "type=stone" in state and "facing=up" in state, state)
    game.raw("container", *engine, "minecraft:coal", 7, timeout=30)
    opened = game.open_engine(engine)
    checks.that("gui: a right click opens the menu", opened, game.screen())
    if not opened:
        return
    empty = game.shot("engine-stone-empty.png")
    rect = ui_compare("engine-stone-empty", BASELINE / "empty-window.png", empty, (22, 5, 24, 0),
                      rects=[(0, 0, 175, 166)], mask=True)[0]
    checks.that(f"gui: the empty menu matches the baseline's opaque panel pixels ({rect['pixel_match']:.4f})",
                rect["pixel_match"] >= 0.97, rect)
    game.raw("close", timeout=30)

    # The baseline's state (ui-baseline active-state.json): 7 coal, one just lit (1593 of 1600
    # ticks left, so the flame is whole), the power ledger open.
    game.freeze(engine, True)
    game.command(f"data merge block {engine[0]} {engine[1]} {engine[2]} "
                 "{Pumping:1b,Heat:27.82d,Power:35000000L,Output:1000000L,Burn:1593,Total:1600}")
    checks.that("gui: the menu opens again", game.open_engine(engine), game.screen())
    game.raw("click-at", *POWER_TAB, timeout=30)
    game.wait(7)
    active = game.shot("engine-stone-active.png")
    rects = ui_compare("engine-stone-active", BASELINE / "active-ledger-window.png", active, (22, 5, 126, 0),
                       rects=[(0, 0, 175, 166), (176, 34, 124, 97)])
    panel, ledger = rects[0]["pixel_match"], rects[1]["pixel_match"]
    checks.that(f"gui: with the power ledger open, the panel matches ({panel:.4f})", panel >= 0.97, rects[0])
    checks.that(f"gui: the open power ledger matches the baseline ({ledger:.4f})", ledger >= 0.97, rects[1])
    game.raw("click-at", *HELP_TAB, timeout=30)
    game.wait(7)
    game.shot("engine-stone-help.png")
    game.raw("close", timeout=30)
    game.freeze(engine, False)


def pipes(game, checks, reenter):
    game.new_world("pipes")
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
    game.raw("container", *motor, "minecraft:coal", 4, timeout=30)
    game.fill_chest(source, item, 3)
    total = game.chest(source, item)
    checks.that("pipes: the source chest holds 192 items", total == 192, total)

    hud(game)
    game.raw("camera", "pose", 0.5, TOP + 5.5, 4.5, 0, 72, timeout=30)
    frames, counts = [], []
    started = time.monotonic()
    for _ in range(180):
        game.wait(20)
        left, right = game.chest(source, item), game.chest(sink, item)
        stats = game.stats()
        counts.append(left + right + stats["items"])
        if stats["items"] and len(frames) < 60:
            frames.append(game.shot(f"pipe-frame-{len(frames):02d}.png"))
        if right == total:
            break
    game.raw("camera", "off", timeout=30)
    hud(game)
    left, right = game.chest(source, item), game.chest(sink, item)
    checks.that(f"pipes: 192 items go chest, wooden pipe, three stone pipes, chest ({time.monotonic() - started:.0f} s)",
                right == total and left == 0, f"source={left} sink={right}")
    checks.that(f"pipes: nothing is lost or made on the way ({len(counts)} samples)",
                bool(counts) and all(count == total for count in counts), sorted(set(counts)))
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
                game.chest(sink, item) == 192 and stats["pipes"] == 4, stats["line"])


def perf(game, checks):
    game.new_world("perf")
    rows = list(range(-10, 11))
    for index, z in enumerate(rows):
        game.raw("fill", -11, TOP, z, 11, TOP, z, STONE_PIPE, timeout=60)
        if index < len(rows) - 1 and index % 5 != 4:
            game.raw("setblock", 12 if index % 2 == 0 else -12, TOP, z, STONE_PIPE, timeout=30)
    game.wait(40)
    pipes = game.stats()["pipes"]
    checks.that("perf: 500 pipes in one level", pipes == 500, pipes)
    hud(game)
    game.raw("camera", "pose", 0.5, TOP + 38, 0.5, 0, 89, timeout=30)
    game.wait(10)
    empty = game.bench()

    # Two items into each pipe, by relative coordinates: 1000 travelling items spread over the field.
    answer = ""
    for z in rows:
        for x in range(-11, 12):
            answer = game.bc("inject", f"~{x}", f"~{TOP}", f"~{z}", "up", 2, "minecraft:gold_ingot", 10)
    game.wait(20)
    stats = game.stats()
    checks.that("perf: 1000 items are travelling", stats["items"] == 1000 and "injected" in answer, f"{stats['line']} {answer}")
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
    game.new_world("gold")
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
        answer = game.bc("inject", "~-5", f"~{TOP}", "~0", "up", 1, "minecraft:redstone", 250)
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


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "R0"))
    parser.add_argument("--only", default="engines,gui,pipes,perf,gold")
    parser.add_argument("--skip-reenter", action="store_true", help="without the save-and-reopen part of pipes")
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    for old in EVIDENCE.glob("*.png"):
        old.unlink()
    game = Game(args.task, open(EVIDENCE / "run.log", "w"))
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        for part in args.only.split(","):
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
    summary = {"seconds": round(time.monotonic() - started), "checks": checks.results, "failed": len(failed)}
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {summary['seconds']} s")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
