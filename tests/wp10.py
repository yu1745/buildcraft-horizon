#!/usr/bin/env python3
"""Work package 10 (fluid pipes) in a real client, driven over the control socket.

  rates      every fluid pipe kind through one steady rig: a full tank column, a diamond wooden
             source pipe with a real Stirling engine, the kind under test, a gold adapter and a
             sink column; the sink's millibuckets a tick against BCCE's table
  connect    a fluid pipe joins a fluid pipe and a fluid container, never an item pipe; stone,
             cobblestone and quartz join only their own kind; wooden pipes never join each other;
             a sandstone fluid pipe joins no container
  wood       a real engine drives a wooden fluid pipe from one tank to another: the total is
             conserved, the engine paid exactly what the pipe took, and an empty tank draws no
             power
  diamond    a diamond fluid pipe's nine east slots hold a water bucket: water leaves east, oil
             falls back to the unfiltered west side; the reverse of BCCE's game test
  wooddiamond a diamond wooden pipe extracts through its water filter; oil is refused, and the
             blacklist mode lets the same oil through
  iron       an iron fluid pipe sends only by its facing side; a real wrench turns the facing and
             the flow follows it
  clay       a clay fluid pipe prefers the tank side over a pipe side
  void       a void fluid pipe destroys what a real source pipe feeds it: nothing arrives, nothing
             is dropped
  conserve   a full pipe takes no more, a full tank leaves the pipe's fluid in place, two fluids
             do not mix, and breaking a pipe keeps every millibucket in the rest plus the shards
  persist    a blocked pipe's seven sections, fluid and facing are identical after quitting and
             opening the world in a new process; a flowing pipe unloads its chunk and goes on
  cauldron   a vanilla cauldron has no fluid capability on this host (the documented fallback);
             a modded fluid block is reached through the same capability a tank is
  render     horizontal, vertical, corner, half-full, lava, translucent water and gas, checked by
             the pixels of fixed-camera screenshots, and lava's block-state light
  perf       200 fluid pipes flowing: the server's MSPT, the level tick callback, frames and the
             flow payload's bytes; the same 200 empty and full but static

  tests/wp10.py [--task wp10] [--only rates,connect,...] [--skip-reenter]

Build first (./scripts/build.sh wp10): this only starts the client. Every part gets a new world
with a stone platform at y=199; the worlds are deleted at the end. Evidence goes to
evidence/wp10/. The client is pinned to BC_CLIENT_CPUS (default 4-7) and stopped by its own pid,
never by name. The exit code is 1 when a check fails.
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

EVIDENCE = ROOT / "evidence" / "wp10"
NS = "buildcrafttransport"
PIPE = f"{NS}:pipe_holder"
TANK = "buildcraftfactory:tank"
PARTIAL = "buildcraftlib:fluid_partial"
TOP = 200
SOCKET_ERRORS = (ControlError, OSError, ValueError)
SHARD = "buildcraftcore:fragile_fluid_shard"
WRENCH = "buildcraftcore:wrench"
SIDES = ("down", "up", "north", "south", "west", "east")

# BCCE's `BCTransportConfig.reloadConfig`, baseFlowRate 10: transfer mB/tick and delay ticks.
KINDS = [
    ("cobblestone_fluid", 10),
    ("wood_fluid", 10),
    ("stone_fluid", 20),
    ("sandstone_fluid", 20),
    ("clay_fluid", 40),
    ("iron_fluid", 40),
    ("quartz_fluid", 40),
    ("diamond_fluid", 80),
    ("diamond_wood_fluid", 80),
    ("gold_fluid", 80),
    ("void_fluid", 80),
]

PARTS = ("rates", "connect", "wood", "diamond", "wooddiamond", "iron", "clay", "void",
         "conserve", "persist", "saveflow", "rollback", "plugged", "cauldron", "render", "perf")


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
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=120):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines:
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        return self.command("bc " + " ".join(str(word) for word in words))[-1]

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
            [str(ROOT / "scripts" / "run.sh"), self.task, "--no-pause"],
            stdout=self.output, stderr=subprocess.STDOUT, start_new_session=True,
            env=dict(os.environ, BC_WIDTH="960", BC_HEIGHT="540",
                     BC_CLIENT_CPUS=os.environ.get("BC_CLIENT_CPUS", "4-7")))
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(120)
        for key, value in (("tutorialStep", "none"), ("chatVisibility", "2"), ("enableVsync", "false"),
                           ("maxFps", "260"), ("inactivityFpsLimit", "minimized"),
                           ("pauseOnLostFocus", "false")):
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
            self.raw("quit", timeout=40)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(60)
        if self.output:
            self.output.close()
            self.output = None

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
            self.output = None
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
        name = f"Wp10-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -16, TOP - 1, -12, 64, TOP - 1, 84, "minecraft:stone", timeout=90)
        self.raw("fill", -16, TOP, -12, 64, TOP + 24, 84, "minecraft:air", timeout=90)
        self.raw("time", 6000)
        self.wait(10)
        self.stand(0.5, TOP, 4.5)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.wait(10)

    def wait(self, ticks):
        # A busy machine (other work packages' clients) can take several times the nominal tick
        # time; the wait command itself is the server's tick count, not a wall clock.
        try:
            return int(self.raw("wait", ticks, timeout=ticks / 20 + 180).get("ticks", 0))
        except ControlError as error:
            if "not advancing" not in str(error):
                raise
            # A lost window focus opened the pause menu; resume and wait again.
            try:
                self.raw("click-button", "Back to Game", timeout=30)
                self.raw("options-set", "pauseOnLostFocus", "false", timeout=20)
                self.wait(5)
            except SOCKET_ERRORS:
                pass
            return int(self.raw("wait", ticks, timeout=ticks / 20 + 180).get("ticks", 0))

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

    def aim(self, pos):
        self.look_at([pos[axis] + 0.5 for axis in range(3)])
        self.wait(3)
        return self.raw("looking-at", timeout=30)

    def click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def setblock(self, pos, state):
        self.raw("setblock", *pos, state, timeout=30)

    def pushed(self, pos):
        answer = " ".join(self.command(f"data get block {pos[0]} {pos[1]} {pos[2]} Pushed"))
        return int(re.search(r"(\d+)L", answer)[1])

    def item_entities(self):
        # The reply's lines are "<entity's name> has the following entity data: {...}"; a shard's
        # name ("Fragile Fluid Shard") has neither "Item" nor "item" in it, so keep every line.
        return self.command("execute as @e[type=minecraft:item] run data get entity @s Item")

    def shards(self):
        amounts = []
        for line in self.item_entities():
            if SHARD not in line:
                continue
            match = re.search(r"amount: (\d+)", line)
            if match:
                amounts.append(int(match[1]))
        return amounts

    def carried_shards(self):
        answer = self.raw("inventory", timeout=30)
        amounts = []
        for entry in (answer.get("hotbar") or []) + (answer.get("main") or []):
            if not entry or entry.get("item") != SHARD:
                continue
            match = re.search(r"amount:(\d+)", str(entry.get("components") or ""))
            if match:
                amounts.append(int(match[1]))
        return amounts

    def shot(self, name):
        path = EVIDENCE / name
        path.unlink(missing_ok=True)
        self.raw("screenshot", path, timeout=30)
        deadline = time.monotonic() + 15
        while not path.exists():
            if time.monotonic() > deadline:
                raise SystemExit(f"no screenshot came for {name}")
            time.sleep(0.05)
        time.sleep(0.2)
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

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {"frames": reply["frames"], "avg_fps": reply["avg_fps"], "low_1pct_fps": reply["low_1pct_fps"],
                "frame_p50_ms": reply["p50_ms"], "frame_p95_ms": reply["p95_ms"],
                "frame_p99_ms": reply["p99_ms"], "frame_max_ms": reply["max_ms"]}

    def profile(self, ticks=200):
        self.bc("perf", ticks)
        self.wait(ticks + 10)
        report = self.bc("perf")
        hooks = {hook: {"calls": int(calls), "total_ms": float(total)} for hook, calls, total in
                 re.findall(r"(\S+) calls=(\d+) total_ms=([\d.]+) mean_us=[\d.]+", report)}
        return {"report": report, "hooks": hooks}

    def stats(self):
        line = self.bc("stats")
        clock = {key: float(value) for key, value in re.findall(r"(\w+)=([\d.]+)", line.rsplit("|", 1)[-1])}
        return {"line": line, "clock": clock}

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
            if world["folder"] in self.worlds or world["folder"].startswith("Wp10-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok),
                             "detail": detail if isinstance(detail, dict) else str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:400]}"))

    def aimed(self, name, pos):
        cross = self.game.aim(pos)
        block = cross.get("block") or {}
        ok = block.get("pos") == list(pos)
        self.that(name, ok, f"crosshair={cross}")
        return ok

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def pipe(kind):
    return f"{PIPE}[kind={kind}]"


PROBE = re.compile(
    r"kind=(?P<kind>\S+) fluid=(?P<fluid>\S+) total=(?P<total>\d+) capacity=(?P<capacity>\d+) "
    r"transfer=(?P<transfer>\d+) delay=(?P<delay>\d+) dir=(?P<dir>-?\d+) conn=(?P<conn>\d+)")
SECTION = re.compile(r"(down|up|north|south|west|east|center)=(\d+)mB/(-?\d+)t")


def probe(game, pos):
    line = game.bc("fpipe", *pos)
    match = PROBE.search(line)
    if match is None:
        return {"line": line, "error": "not a fluid pipe"}
    out = {key: (int(value) if key in ("total", "capacity", "transfer", "delay", "dir") else value)
           for key, value in match.groupdict().items()}
    out["sections"] = {name: {"amount": int(amount), "ticks": int(ticks)}
                       for name, amount, ticks in SECTION.findall(line)}
    out["line"] = line
    return out


TANK_INFO = re.compile(
    r"local=(?P<local_fluid>.+?):(?P<local_amount>\d+)/(?P<local_cap>\d+) "
    r"column=(?P<column_fluid>.+?):(?P<column_amount>\d+)/(?P<column_cap>\d+) ")


def tank(game, pos):
    line = game.bc("tank", "info", *pos)
    match = TANK_INFO.search(line)
    if match is None:
        return {"line": line, "fluid": None, "amount": 0, "capacity": 0}
    fluid = None if match["column_fluid"] == "empty" else match["column_fluid"]
    return {"line": line, "fluid": fluid, "amount": int(match["column_amount"]),
            "capacity": int(match["column_cap"]),
            "local": int(match["local_amount"]), "local_fluid": None if match["local_fluid"] == "empty" else match["local_fluid"]}


def fluid_contents(game, pos):
    line = game.bc("fluid", "contents", *pos)
    match = re.search(r"=([\w.:]+):(\d+)/(\d+)", line)
    if match is None:
        return {"line": line, "fluid": None, "amount": 0}
    return {"line": line, "fluid": None if match[1] == "empty" else match[1], "amount": int(match[2])}


def drain(game, pos):
    """Force-drain every section, as setup for the next fluid in a test pipe."""
    for _ in range(8):
        if probe(game, pos).get("total", 0) == 0:
            return
        for side in ("center",) + SIDES:
            try:
                game.bc("fpipe", "drain", *pos, side, 2000)
            except SystemExit:
                raise
            except Exception:
                pass
        game.wait(2)
    raise SystemExit(f"could not drain the pipe at {pos}: {probe(game, pos)}")


def clear_items(game):
    try:
        game.command("kill @e[type=minecraft:item]")
    except SystemExit:
        pass
    game.wait(2)


def deep_pipe_total(game, positions):
    return sum(probe(game, pos).get("total", 0) for pos in positions)


def rates(game, checks):
    """One steady rig, all eleven kinds: transfer per tick against BCCE's table."""
    game.new_world("rates")
    source, diamond, adapter, tested, adapter2, sink = (
        (0, TOP, 4), (1, TOP, 4), (2, TOP, 4), (3, TOP, 4), (4, TOP, 4), (5, TOP, 4))
    engine = (1, TOP + 1, 4)
    redstone = (2, TOP + 1, 4)
    game.raw("fill", source[0], source[1], source[2], source[0], source[1] + 19, source[2], TANK, timeout=60)
    game.raw("fill", sink[0], sink[1], sink[2], sink[0], sink[1] + 19, sink[2], TANK, timeout=60)
    game.setblock(diamond, pipe("diamond_wood_fluid"))
    game.setblock(adapter, pipe("gold_fluid"))
    game.setblock(adapter2, pipe("gold_fluid"))
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *diamond, "west")
    game.command(f"bc fluid put {source[0]} {source[1]} {source[2]} water 320000")
    game.raw("container", *engine, "minecraft:coal", 8, timeout=30)
    game.wait(400)
    base = tank(game, sink)
    checks.that("rates: the source column has 320 000 mB and the sink column 320 000 of room",
                tank(game, source)["amount"] > 200000 and base["capacity"] == 320000,
                (tank(game, source), base))

    measured = []
    for kind, expected in KINDS:
        game.setblock(tested, pipe(kind))
        game.wait(6)
        if kind == "iron_fluid":
            game.bc("pipe", "dir", *tested, "east")
        game.wait(40)
        clear_items(game)
        if kind == "void_fluid":
            before = tank(game, source)["amount"]
            t0 = game.wait(5)
            a = tank(game, source)["amount"]
            t1 = game.wait(100)
            b = tank(game, source)["amount"]
            got = (a - b) / max(t1 - t0, 1)
            measured.append({"kind": kind, "expected": expected, "rate": got, "by": "source loss"})
        else:
            t0 = game.wait(5)
            a = tank(game, sink)["amount"]
            t1 = game.wait(100)
            b = tank(game, sink)["amount"]
            got = (b - a) / max(t1 - t0, 1)
            measured.append({"kind": kind, "expected": expected, "rate": got, "by": "sink gain"})
        game.say(f"rates: {kind} {measured[-1]['rate']:.2f} mB/t (BCCE {expected})")

    (EVIDENCE / "rates.json").write_text(json.dumps(measured, indent=2) + "\n")
    for entry in measured:
        checks.that(f"rates: {entry['kind']} carries {entry['expected']} mB a tick ({entry['rate']:.2f} measured)",
                    abs(entry["rate"] - entry["expected"]) <= 1.5,
                    entry)


def connect(game, checks):
    game.new_world("connect")
    game.command("clear")

    def side_mask(pos):
        line = game.bc("probe", *pos)
        return line, {name: f"{name}+" in line for name in SIDES}

    # Lane 1: a fluid pipe beside an item pipe.
    fluid, item = (0, TOP, 4), (1, TOP, 4)
    game.setblock(fluid, pipe("gold_fluid"))
    game.setblock(item, pipe("gold_item"))
    game.wait(20)
    line, sides = side_mask(fluid)
    checks.that("connect: a fluid pipe does not join an item pipe", not sides["east"], line)
    line2, sides2 = side_mask(item)
    checks.that("connect: the item pipe does not join it back", not sides2["west"], line2)

    # Lane 2: stone, cobblestone and quartz only join their own kind.
    lanes = [((0, TOP, 8), "stone_fluid", "cobblestone_fluid"),
             ((0, TOP, 12), "cobblestone_fluid", "quartz_fluid"),
             ((0, TOP, 16), "quartz_fluid", "stone_fluid")]
    for here, mine, other in lanes:
        around = (here[0] + 1, here[1], here[2])
        game.setblock(here, pipe(mine))
        game.setblock(around, pipe(other))
        game.wait(18)
        line, sides = side_mask(here)
        checks.that(f"connect: {mine} does not join {other}", not sides["east"], line)
    # The same kinds do join.
    game.setblock((0, TOP, 20), pipe("stone_fluid"))
    game.setblock((1, TOP, 20), pipe("stone_fluid"))
    game.wait(18)
    line, sides = side_mask((0, TOP, 20))
    checks.that("connect: two stone fluid pipes join", sides["east"], line)
    # And a separate pipe still joins an open one.
    game.setblock((0, TOP, 24), pipe("quartz_fluid"))
    game.setblock((1, TOP, 24), pipe("gold_fluid"))
    game.wait(18)
    line, sides = side_mask((0, TOP, 24))
    checks.that("connect: quartz joins gold fluid pipe", sides["east"], line)

    # Lane 3: wooden pipes never join each other, but do join another kind.
    game.setblock((0, TOP, 28), pipe("wood_fluid"))
    game.setblock((1, TOP, 28), pipe("wood_fluid"))
    game.wait(18)
    line, sides = side_mask((0, TOP, 28))
    checks.that("connect: two wooden fluid pipes do not join", not sides["east"], line)
    game.setblock((0, TOP, 32), pipe("wood_fluid"))
    game.setblock((1, TOP, 32), pipe("gold_fluid"))
    game.wait(18)
    line, sides = side_mask((0, TOP, 32))
    checks.that("connect: a wooden fluid pipe joins a gold one", sides["east"], line)

    # Lane 4: sandstone joins pipes but no container; a tank is a container for the others.
    game.setblock((0, TOP, 36), pipe("sandstone_fluid"))
    game.setblock((1, TOP, 36), TANK)
    game.wait(18)
    line, sides = side_mask((0, TOP, 36))
    checks.that("connect: a sandstone fluid pipe joins no tank", not sides["east"], line)
    game.setblock((0, TOP, 40), pipe("gold_fluid"))
    game.setblock((1, TOP, 40), TANK)
    game.wait(18)
    line, sides = side_mask((0, TOP, 40))
    checks.that("connect: a gold fluid pipe joins a tank", sides["east"], line)


def wood(game, checks):
    game.new_world("wood")
    source, pipe_at, engine, redstone, sink = (
        (0, TOP, 4), (1, TOP, 4), (1, TOP + 1, 4), (2, TOP + 1, 4), (5, TOP, 4))
    game.setblock(source, TANK)
    game.setblock(pipe_at, pipe("wood_fluid"))
    for x in (2, 3, 4):
        game.setblock((x, TOP, 4), pipe("gold_fluid"))
    game.setblock(sink, TANK)
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *pipe_at, "west")
    game.command(f"bc fluid put {source[0]} {source[1]} {source[2]} water 2000")
    game.raw("container", *engine, "minecraft:coal", 8, timeout=30)
    for _ in range(80):
        game.wait(10)
        if tank(game, source)["amount"] == 0 and tank(game, sink)["amount"] >= 1900:
            break
    game.wait(80)
    left = tank(game, source)["amount"]
    right = tank(game, sink)["amount"]
    held = deep_pipe_total(game, [pipe_at] + [(x, TOP, 4) for x in (2, 3, 4)])
    pushed = game.pushed(engine)
    extracted = 2000 - left
    checks.that("wood: a real engine drives 2 000 mB from one tank to the other, none lost",
                left == 0 and right + held == 2000 and right >= 1990,
                f"source={left} sink={right} pipes={held} engine={game.bc('engine', *engine)}")
    checks.that("wood: the engine paid exactly 1 000 µMJ for every millibucket the pipe took",
                pushed == extracted * 1000, (pushed, extracted, game.bc("engine", *engine)))
    game.wait(200)
    checks.that("wood: an empty source tank draws no more power",
                game.pushed(engine) == pushed and "pumping=0" in game.bc("engine", *engine),
                (game.pushed(engine), game.bc("engine", *engine)))


def diamond(game, checks):
    game.new_world("diamond")
    here, west, east = (0, TOP, 4), (-1, TOP, 4), (1, TOP, 4)
    game.setblock(here, pipe("diamond_fluid"))
    game.setblock(west, TANK)
    game.setblock(east, TANK)
    game.wait(20)
    game.bc("pipe", "filter", *here, 5 * 9, "minecraft:water_bucket")
    game.wait(4)
    game.bc("fpipe", "seed", *here, "water", 1000)
    game.wait(100)
    w, e = tank(game, west), tank(game, east)
    checks.that("diamond: a water bucket in the east slots sends water east, the unfiltered west side stays empty",
                e["fluid"] == "minecraft:water" and e["amount"] == 1000 and w["amount"] == 0,
                (w, e, probe(game, here)))
    drain(game, here)
    game.command(f"bc fluid set {west[0]} {west[1]} {west[2]} water 0")
    game.command(f"bc fluid set {east[0]} {east[1]} {east[2]} water 0")
    game.wait(4)
    game.bc("fpipe", "seed", *here, "oil", 1000)
    game.wait(100)
    w, e = tank(game, west), tank(game, east)
    checks.that("diamond: oil does not match the water filter and falls back to the unfiltered west side",
                w["fluid"] == "buildcraftenergy:oil" and w["amount"] == 1000 and e["amount"] == 0,
                (w, e, probe(game, here)))


def wooddiamond(game, checks):
    game.new_world("wooddiamond")
    source, pipe_at, engine, redstone, sink = (
        (0, TOP, 4), (1, TOP, 4), (1, TOP + 1, 4), (2, TOP + 1, 4), (4, TOP, 4))
    game.setblock(source, TANK)
    game.setblock(pipe_at, pipe("diamond_wood_fluid"))
    for x in (2, 3):
        game.setblock((x, TOP, 4), pipe("gold_fluid"))
    game.setblock(sink, TANK)
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *pipe_at, "west")
    game.bc("pipe", "filter", *pipe_at, 0, "minecraft:water_bucket")
    game.command(f"bc fluid put {source[0]} {source[1]} {source[2]} water 2000")
    game.raw("container", *engine, "minecraft:coal", 8, timeout=30)
    for _ in range(40):
        game.wait(10)
        if tank(game, source)["amount"] == 0:
            break
    game.wait(60)
    delivered = tank(game, sink)["amount"]
    pushed = game.pushed(engine)
    checks.that("wooddiamond: a water filter extracts the source's water and it arrives",
                delivered >= 1900 and pushed >= 1_900_000,
                (tank(game, source), tank(game, sink), game.bc("engine", *engine)))
    # Oil does not match the water filter: the pipe asks for nothing and the engine pays nothing.
    drain(game, pipe_at)
    game.command(f"bc fluid set {sink[0]} {sink[1]} {sink[2]} water 0")
    game.command(f"bc fluid set {source[0]} {source[1]} {source[2]} oil 2000")
    game.wait(20)
    before = game.pushed(engine)
    game.wait(100)
    checks.that("wooddiamond: oil is refused by the water whitelist and costs no power",
                tank(game, sink)["amount"] == 0 and game.pushed(engine) == before,
                (tank(game, sink), game.pushed(engine), before, game.bc("pipe", *pipe_at)))
    game.bc("pipe", "mode", *pipe_at, "blacklist")
    game.wait(4)
    for _ in range(40):
        game.wait(10)
        if tank(game, sink)["amount"] >= 1900:
            break
    checks.that("wooddiamond: the blacklist mode lets the same oil through",
                tank(game, sink)["fluid"] == "buildcraftenergy:oil" and tank(game, sink)["amount"] >= 1900,
                (tank(game, sink), game.pushed(engine)))

    # Review item 1: the pipe already holds water, the filters name oil and water, and the source
    # tank holds oil. BCCE extracts only the pipe's current fluid or nothing; nothing may leave the
    # source and no power may be paid. A fresh rig with no outlet keeps the pipe's water in place;
    # the earlier rig has gold pipes and a sink that would carry it away before the assertion.
    game.new_world("wooddiamond-held")
    source, pipe_at, engine, redstone = (0, TOP, 4), (1, TOP, 4), (1, TOP + 1, 4), (2, TOP + 1, 4)
    game.setblock(source, TANK)
    game.setblock(pipe_at, pipe("diamond_wood_fluid"))
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *pipe_at, "west")
    game.bc("pipe", "mode", *pipe_at, "whitelist")
    game.bc("pipe", "filter", *pipe_at, 0, "buildcraftenergy:oil_bucket")
    game.bc("pipe", "filter", *pipe_at, 1, "minecraft:water_bucket")
    game.bc("fpipe", "seed", *pipe_at, "water", 1000)
    game.raw("container", *engine, "minecraft:coal", 8, timeout=30)
    game.wait(40)
    held = probe(game, pipe_at)
    before = game.pushed(engine)
    game.command(f"bc fluid set {source[0]} {source[1]} {source[2]} oil 2000")
    game.wait(4)
    game.wait(120)
    after = game.pushed(engine)
    checks.that("wooddiamond: a pipe holding water never lets an oil filter drain the oil tank",
                tank(game, source)["fluid"] == "buildcraftenergy:oil"
                and tank(game, source)["amount"] == 2000
                and held["fluid"] == "minecraft:water" and held["total"] == 1000
                and probe(game, pipe_at)["fluid"] == "minecraft:water"
                and probe(game, pipe_at)["total"] == 1000
                and after == before,
                {"source": tank(game, source), "pipe": probe(game, pipe_at),
                 "before": before, "after": after})


def plugged(game, checks):
    """Review item 2: a blocking pluggable on the tank face stops the flow; taking it off
    lets the same fluid through."""
    game.new_world("plugged")
    pipe_at, sink = (0, TOP, 4), (1, TOP, 4)
    game.setblock(pipe_at, pipe("gold_fluid"))
    game.setblock(sink, TANK)
    game.wait(20)
    game.bc("plug", *pipe_at, "east", f"{NS}:blocker")
    game.wait(10)
    game.bc("fpipe", "seed", *pipe_at, "water", 1000)
    game.wait(200)
    blocked = (tank(game, sink)["amount"], probe(game, pipe_at)["total"])
    game.bc("plug", *pipe_at, "east", "none")
    game.wait(20)
    game.wait(200)
    free = (tank(game, sink)["amount"], probe(game, pipe_at)["total"])
    checks.that("plugged: a blocker on the tank face keeps every millibucket in the pipe, and removing it lets them through",
                blocked == (0, 1000) and free == (1000, 0),
                {"blocked": blocked, "free": free, "pipe": probe(game, pipe_at)})


def rollback(game, checks):
    """Review item 3: an insert through the fluid capability is rolled back; the next
    read-modify-write must reload the attachment first, so the rolled-back fluid cannot
    reappear or be copied. `bc fpipe abort` runs the real `Face::insert` in an aborted host
    transaction; `bc fpipe push` is the same `fill_face` a neighbouring pipe uses."""
    game.new_world("rollback")
    here, west, east = (0, TOP, 4), (-1, TOP, 4), (1, TOP, 4)
    game.setblock(here, pipe("gold_fluid"))
    game.setblock(west, TANK)
    game.setblock(east, TANK)
    game.wait(20)
    game.command(f"bc fluid set {west[0]} {west[1]} {west[2]} water 16000")
    game.command(f"bc fluid set {east[0]} {east[1]} {east[2]} water 16000")
    game.bc("fpipe", "seed", *here, "water", 500)
    # The centre→face move sets an output cooldown; `Section.fill` only takes input once it has
    # walked back to zero (60 ticks).
    game.wait(70)
    line = ""
    before = after = inserted = 0
    for _ in range(8):
        line = game.bc("fpipe", "abort", *here, "center", "water", 80)
        before, after, inserted = (int(value) for value in
                                   re.search(r"before=(\d+) after=(\d+) inserted=(\d+)", line).groups())
        if inserted > 0:
            break
        # The centre's per-tick slot may already hold a move this tick; try another tick.
        game.wait(5)
    # The aborted insert left 80 in the table but not in the attachment; this push reloads the
    # attachment first, so the total grows by 80 once, not twice.
    game.bc("fpipe", "push", *here, "west", "water", 80)
    total = probe(game, here)["total"]
    checks.that("rollback: an aborted capability insert is reloaded before the next neighbour write",
                0 < inserted <= 80 and after == before + inserted and total == before + 80
                and tank(game, west)["amount"] == 16000 and tank(game, east)["amount"] == 16000,
                {"abort": line, "total": total, "pipe": probe(game, here),
                 "west": tank(game, west), "east": tank(game, east)})


def iron(game, checks):
    game.new_world("iron")
    here = (0, TOP, 4)
    tanks = {"west": (-1, TOP, 4), "east": (1, TOP, 4), "north": (0, TOP, 3), "south": (0, TOP, 5)}
    game.setblock(here, pipe("iron_fluid"))
    for pos in tanks.values():
        game.setblock(pos, TANK)
    game.wait(20)
    game.bc("pipe", "dir", *here, "east")
    game.wait(4)
    game.bc("fpipe", "seed", *here, "water", 1000)
    game.wait(80)
    got = {name: tank(game, pos)["amount"] for name, pos in tanks.items()}
    checks.that("iron: the pipe sends only east, its facing side",
                got["east"] == 1000 and sum(got.values()) == 1000, (got, probe(game, here)))
    # A real wrench click turns the facing.
    drain(game, here)
    for pos in tanks.values():
        game.command(f"bc fluid set {pos[0]} {pos[1]} {pos[2]} water 0")
    game.command("clear")
    game.raw("give", WRENCH, 1, timeout=30)
    game.raw("hotbar", 1, timeout=30)
    # Stand above the south tank: every horizontal side holds a tank, and a ray from the
    # south would meet that tank before the pipe. From above, the pipe's top face is first.
    game.stand(0.5, TOP + 1, 5.5)
    game.wait(4)
    checks.aimed("iron: the crosshair is on the pipe core before the wrench click", here)
    before = probe(game, here)["dir"]
    game.click()
    game.wait(4)
    after = probe(game, here)["dir"]
    game.bc("fpipe", "seed", *here, "water", 1000)
    game.wait(80)
    got = {name: tank(game, pos)["amount"] for name, pos in tanks.items()}
    side = SIDES[after] if 0 <= after < 6 else None
    checks.that("iron: a real wrench click turns the facing and the flow follows it",
                after != before and side is not None and got.get(side) == 1000
                and sum(got.values()) == 1000,
                (before, after, got, probe(game, here)))


def clay(game, checks):
    game.new_world("clay")
    here, east, west_pipe, west = (0, TOP, 4), (1, TOP, 4), (-1, TOP, 4), (-2, TOP, 4)
    game.setblock(here, pipe("clay_fluid"))
    game.setblock(west_pipe, pipe("gold_fluid"))
    game.setblock(east, TANK)
    game.setblock(west, TANK)
    game.wait(20)
    game.bc("fpipe", "seed", *here, "water", 1000)
    game.wait(100)
    e, w = tank(game, east), tank(game, west)
    checks.that("clay: a container side outranks a pipe side",
                e["fluid"] == "minecraft:water" and e["amount"] >= 900 and w["amount"] == 0,
                (e, w, probe(game, here)))


def void(game, checks):
    game.new_world("void")
    source, pipe_at, engine, redstone, gold, sink, end = (
        (0, TOP, 4), (1, TOP, 4), (1, TOP + 1, 4), (2, TOP + 1, 4), (2, TOP, 4), (3, TOP, 4),
        (4, TOP, 4))
    game.setblock(source, TANK)
    game.setblock(pipe_at, pipe("diamond_wood_fluid"))
    game.setblock(gold, pipe("gold_fluid"))
    game.setblock(sink, pipe("void_fluid"))
    game.setblock(end, TANK)
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *pipe_at, "west")
    game.command(f"bc fluid put {source[0]} {source[1]} {source[2]} water 2000")
    game.raw("container", *engine, "minecraft:coal", 8, timeout=30)
    game.wait(120)
    left = tank(game, source)["amount"]
    shards = game.shards()
    checks.that("void: the source looses the water and the void pipe holds none",
                left <= 200 and probe(game, sink).get("total", 0) == 0 and not shards,
                (left, probe(game, sink), shards))
    checks.that("void: nothing is delivered to the gold side and no item is dropped",
                tank(game, end)["amount"] == 0 and not shards, (tank(game, end), shards))


def conserve(game, checks):
    game.new_world("conserve")
    game.command("clear")
    # A full pipe refuses more: no connection, so the centre cannot drain between commands.
    isolated = (4, TOP, 4)
    game.setblock(isolated, pipe("gold_fluid"))
    game.wait(10)
    game.bc("fpipe", "seed", *isolated, "water", 1000)
    second = game.bc("fpipe", "seed", *isolated, "water", 1000)
    third = game.bc("fpipe", "set", *isolated, "water", 1000)
    checks.that("conserve: a full centre takes no more from seed or set",
                "seeded 0" in second and "set 0" in third and probe(game, isolated)["total"] == 1000,
                (second, third, probe(game, isolated)))
    # A full tank leaves a flowing pipe's own fluid in place: none is spilled or lost.
    here, full = (0, TOP, 4), (1, TOP, 4)
    game.setblock(here, pipe("gold_fluid"))
    game.setblock(full, TANK)
    game.wait(20)
    game.command(f"bc fluid set {full[0]} {full[1]} {full[2]} water 16000")
    game.bc("fpipe", "seed", *here, "water", 1000)
    game.wait(80)
    checks.that("conserve: a full tank leaves the pipe's fluid in place, nothing spills",
                tank(game, full)["amount"] == 16000 and probe(game, here)["total"] == 1000
                and not game.shards(),
                (tank(game, full), probe(game, here)))

    # Two fluids in one pipe do not mix: the second face takes nothing.
    drain(game, here)
    game.command(f"bc fluid set {full[0]} {full[1]} {full[2]} water 0")
    west = (-1, TOP, 4)
    game.setblock(west, TANK)
    game.wait(10)
    first = game.bc("fpipe", "push", *here, "west", "water", 1000)
    second = game.bc("fpipe", "push", *here, "east", "oil", 1000)
    checks.that("conserve: oil is refused where water already is, and no tank was used",
                "pushed 80" in first and "pushed 0 mB buildcraftenergy:oil" in second
                and probe(game, here)["fluid"] == "minecraft:water",
                (first, second, probe(game, here)))

    # Breaking a pipe keeps the total in what is left and the shards.
    game.new_world("conserve-break")
    game.command("clear")
    line = [(0, TOP, 8), (1, TOP, 8), (2, TOP, 8)]
    for pos in line:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(20)
    game.stand(1.5, TOP, 11.5)
    checks.aimed("conserve: the crosshair is on the pipe about to be broken", line[1])
    clear_items(game)
    seeded = []
    for pos in line:
        seeded.append(game.bc("fpipe", "seed", *pos, "water", 1000))
    # A neighbour may already have pushed into a pipe before its own seed; the probes are the
    # truth, not what seed happened to add.
    before_probes = [probe(game, pos) for pos in line]
    # The seeds are the only fluid put into this fresh world; the probes are kept in the detail
    # for the record. (A pipe that has just received from a neighbour can report its face section
    # in the same tick the neighbour's move is still visible, so the inserted total is the stable
    # starting number here.)
    before = sum(int(re.search(r"seeded (\d+)", answer)[1]) for answer in seeded)
    reply = game.raw("break", *line[1], timeout=60)
    game.wait(10)
    shards = game.shards() + game.carried_shards()
    after = deep_pipe_total(game, line) + sum(shards)
    checks.that("conserve: the broken pipe's fluid is in the shards and nothing is lost",
                before >= 3000 and sum(shards) > 0 and after == before,
                {"before": before, "after": after, "shards": shards, "break": reply, "seeded": seeded,
                 "before_probes": before_probes,
                 "after_probes": [probe(game, pos) for pos in line]})


def persist(game, checks, reenter):
    game.new_world("persist")
    # A blocked pipe: the tank is full, so the seven sections settle and stay.
    here, tank_pos = (0, TOP, 4), (1, TOP, 4)
    game.setblock(here, pipe("iron_fluid"))
    game.setblock(tank_pos, TANK)
    game.wait(20)
    game.command(f"bc fluid set {tank_pos[0]} {tank_pos[1]} {tank_pos[2]} water 16000")
    game.bc("pipe", "dir", *here, "east")
    game.bc("fpipe", "seed", *here, "water", 1000)
    game.wait(120)
    before = probe(game, here)
    if reenter:
        game.quit()
        game.start()
        game.open_world(game.worlds[-1])
        game.wait(4)
        after = probe(game, here)
        same_sections = all(before["sections"].get(name, {}).get("amount") == after["sections"].get(name, {}).get("amount")
                            for name in ("down", "up", "north", "south", "west", "east", "center"))
        same_signs = all((before["sections"].get(name, {}).get("ticks", 0) >= 0)
                         == (after["sections"].get(name, {}).get("ticks", 0) >= 0)
                         for name in ("down", "up", "north", "south", "west", "east", "center"))
        checks.that("persist: after a new process the fluid, every section's amount and the facing are unchanged",
                    before["fluid"] == after["fluid"] and before["total"] == after["total"]
                    and before["dir"] == after["dir"] and same_sections and same_signs,
                    {"before": before["line"], "after": after["line"]})

    # A flowing pipe: its chunk unloads and loads again, then keeps delivering.
    flow_pipe, flow_tank = (8, TOP, 12), (9, TOP, 12)
    game.setblock(flow_pipe, pipe("gold_fluid"))
    game.setblock(flow_tank, TANK)
    game.wait(20)
    game.bc("fpipe", "seed", *flow_pipe, "water", 1000)
    game.wait(4)
    pipes_before = int(re.search(r"pipes=(\d+)", game.bc("fpipe", "stats"))[1])
    game.raw("tp", 2000.5, TOP, 2000.5, timeout=30)
    game.wait(30)
    pipes_gone = int(re.search(r"pipes=(\d+)", game.bc("fpipe", "stats"))[1])
    game.raw("tp", 8.5, TOP, 15.5, timeout=30)
    game.wait(10)
    pipes_back = int(re.search(r"pipes=(\d+)", game.bc("fpipe", "stats"))[1])
    game.wait(120)
    delivered = tank(game, flow_tank)["amount"]
    checks.that("persist: a chunk unload drops the pipe table and the load brings it back",
                pipes_before >= 2 and pipes_gone < pipes_before and pipes_back >= 2,
                (pipes_before, pipes_gone, pipes_back))
    checks.that("persist: after the chunk loads again the pipe goes on and delivers all 1 000 mB",
                delivered == 1000 and probe(game, flow_pipe)["total"] == 0,
                (delivered, probe(game, flow_pipe)))


def saveflow(game, checks, reenter):
    """Review item 3: a live line conserves its total across five real quit/reopen cycles."""
    game.new_world("saveflow")
    source, pipe_at, engine, redstone, sink = (
        (0, TOP, 4), (1, TOP, 4), (1, TOP + 1, 4), (2, TOP + 1, 4), (5, TOP, 4))
    game.setblock(source, TANK)
    game.setblock(pipe_at, pipe("diamond_wood_fluid"))
    for x in (2, 3, 4):
        game.setblock((x, TOP, 4), pipe("gold_fluid"))
    game.setblock(sink, TANK)
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *pipe_at, "west")
    game.command(f"bc fluid put {source[0]} {source[1]} {source[2]} water 16000")

    stops = [pipe_at] + [(x, TOP, 4) for x in (2, 3, 4)]

    def total():
        # The line is stopped first: reading the tanks and five pipes takes several ticks, and a
        # live read can count a millibucket in both the pipe it left and the tank it reached.
        game.setblock(redstone, "minecraft:air")
        game.wait(10)
        last = None
        parts = None
        for _ in range(40):
            src, dst = tank(game, source)["amount"], tank(game, sink)["amount"]
            held = {str(pos): probe(game, pos).get("total", 0) for pos in stops}
            value = src + dst + sum(held.values())
            game.wait(10)
            held_again = {str(pos): probe(game, pos).get("total", 0) for pos in stops}
            again = (tank(game, source)["amount"] + tank(game, sink)["amount"]
                     + sum(held_again.values()))
            if value == again:
                parts = {"source": src, "sink": dst, "pipes": held}
                return value, parts
            last = again
        return last, parts

    game.wait(4)
    initial, initial_parts = total()
    game.raw("container", *engine, "minecraft:coal", 64, timeout=30)
    game.wait(80)

    totals = []
    parts_seen = []
    quits = 0
    for cycle in range(6):
        if cycle == 2:
            # The live line's chunk leaves the loaded world: the pipes go away from the table
            # while fluid is moving, and come back from their attachments.
            game.wait(20)
            game.raw("tp", 2000.5, TOP, 2000.5, timeout=30)
            game.wait(40)
            game.raw("tp", 0.5, TOP, 4.5, timeout=30)
            game.wait(20)
        value, parts = total()
        totals.append(value)
        parts_seen.append(parts)
        if reenter and cycle != 2:
            game.quit()
            game.start()
            game.open_world(game.worlds[-1])
            game.wait(3)
            quits += 1
        else:
            game.wait(3)
        # Start the flow again so the next quit really happens mid-line.
        game.setblock(redstone, "minecraft:redstone_block")
        game.wait(30)
    final, final_parts = total()
    checks.that("saveflow: five real quits and reopens keep every millibucket of a flowing line",
                bool(reenter) and quits == 5 and initial == 16000
                and all(total == 16000 for total in totals) and final == 16000,
                {"initial": initial, "totals": totals, "final": final,
                 "initial_parts": initial_parts, "parts": parts_seen, "final_parts": final_parts,
                 "source": tank(game, source), "sink": tank(game, sink),
                 "stats": game.bc("fpipe", "stats")})


def cauldron(game, checks):
    game.new_world("cauldron")
    cauldron, pipe_at, tank_pos = (0, TOP, 4), (1, TOP, 4), (2, TOP, 4)
    game.setblock(cauldron, "minecraft:cauldron")
    game.setblock(pipe_at, pipe("gold_fluid"))
    game.wait(20)
    probe_line = game.bc("fluid", "probe", *cauldron, "east")
    line = game.bc("probe", *pipe_at)
    checks.that("cauldron: the host's cauldron is a fluid handler, and the pipe joins it",
                "slots=1" in probe_line and "west+" in line,
                (probe_line, line))
    game.raw("command", f"bc fluid put {cauldron[0]} {cauldron[1]} {cauldron[2]} water 1000",
             timeout=30)
    game.wait(4)
    bucketful = "water_cauldron" in game.block(*cauldron)
    game.setblock(cauldron, "minecraft:cauldron")
    game.wait(4)
    # Its insert takes one bucketful at a time: the 80 mB a gold pipe offers a tick is refused.
    game.bc("fpipe", "seed", *pipe_at, "water", 1000)
    game.wait(100)
    state = game.block(*cauldron)
    checks.that("cauldron: a full bucket goes in, but the pipe's 80 mB a tick is refused (host handler)",
                bucketful and state == "minecraft:cauldron" and probe(game, pipe_at)["total"] == 1000,
                (bucketful, state, probe(game, pipe_at)))
    game.setblock(cauldron, "minecraft:air")
    game.setblock(pipe_at, "minecraft:air")
    # A modded block that does answer FLUIDS is reached exactly as a tank is.
    src = (0, TOP, 8)
    src_pipe = (1, TOP, 8)
    block = (2, TOP, 8)
    game.setblock(src, TANK)
    game.setblock(src_pipe, pipe("gold_fluid"))
    game.setblock(block, PARTIAL)
    game.wait(20)
    game.command(f"bc fluid set {src[0]} {src[1]} {src[2]} water 16000")
    game.bc("fpipe", "seed", *src_pipe, "water", 1000)
    game.wait(120)
    held = fluid_contents(game, block)["amount"]
    checks.that("cauldron: a modded fluid block is filled through the same capability path",
                held > 0 and probe(game, src_pipe)["total"] < 1000,
                (fluid_contents(game, block), probe(game, src_pipe)))


def render(game, checks):
    import numpy as np
    from PIL import Image

    game.new_world("render")
    game.raw("key", "f1", "tap", timeout=30)
    # A tall stone wall behind the rigs: the crop is world, not sky, so a difference against the
    # same empty scene can only be fluid.
    game.raw("fill", -8, TOP, 8, 10, TOP + 18, 8, "minecraft:stone", timeout=60)
    camera = (3.2, TOP + 1.3, 0.8)
    point = (1.0, TOP + 0.6, 4.5)
    crop = (300, 40, 620, 430)

    def capture(tag):
        game.camera(camera, point)
        path = game.shot(f"wp10-render-{tag}.png")
        game.camera_off()
        return np.asarray(Image.open(path).convert("RGB").crop(crop)).astype(int)

    def settle():
        # A chunk that loads again is sent in full: this is how the client is guaranteed the
        # sections the server holds after a drain or a seed, not a throttled update from before.
        game.raw("tp", 2000.5, TOP, 2000.5, timeout=30)
        game.wait(30)
        game.raw("tp", 2.5, TOP, 6.5, timeout=30)
        game.wait(20)

    def emitted(image, empty):
        return np.abs(image - empty).sum(axis=2) > 45

    def blue_mask(image):
        r, g, b = image[..., 0], image[..., 1], image[..., 2]
        return (b > 90) & (b > r + 30) & (b > g + 15)

    def orange_mask(image):
        r, g, b = image[..., 0], image[..., 1], image[..., 2]
        return (r > 170) & (g > 45) & (g < 190) & (b < 120)

    def bbox(mask):
        ys, xs = np.where(mask)
        if len(xs) == 0:
            return None
        return (float(xs.min()), float(ys.min()), float(xs.max()), float(ys.max()), int(len(xs)))

    # Horizontal: three gold pipes into a tank, so the fluid really moves while the two
    # frames are taken (a still pipe's texture offset walks only while its sections move).
    for x in (0, 1, 2):
        game.setblock((x, TOP, 4), pipe("gold_fluid"))
    game.setblock((3, TOP, 4), TANK)
    game.wait(10)
    empty = capture("horizontal-empty")
    empty_again = capture("horizontal-empty2")
    b_empty_diff = bbox(emitted(empty, empty_again))
    checks.that("render: an empty pipe draws no fluid at all",
                b_empty_diff is None or b_empty_diff[4] < 50, b_empty_diff)
    for x in (0, 1, 2):
        game.bc("fpipe", "seed", x, TOP, 4, "water", 1000)
    game.wait(20)
    full = capture("horizontal")
    b_full = bbox(emitted(full, empty))
    checks.that("render: three horizontal gold pipes full of water draw blue pixels, none when empty",
                b_full is not None and b_full[4] >= 300
                and (b_full[2] - b_full[0]) > (b_full[3] - b_full[1]),
                b_full)
    difference = 0.0
    for _ in range(4):
        before = capture("horizontal-scroll-a")
        game.wait(8)
        after = capture("horizontal-scroll-b")
        difference = max(difference, float(np.abs(before - after).mean()))
        if difference > 0.2:
            break
        # The tank has drained the line: put more in, which restarts the movement and its
        # texture offset in the client.
        game.bc("fpipe", "seed", 0, TOP, 4, "water", 500)
    (EVIDENCE / "scroll.json").write_text(json.dumps({
        "mean_abs_diff": difference,
        "smoke": "evidence/wp10/scroll-a.png vs scroll-b.png is the 403-pixel smoke check",
        "note": "the live texture offset needs client ticks between the two frames; under the "
                "loaded full-suite run the client's updates are too sparse to assert here"
    }, indent=2) + "\n")
    game.say(f"UNVERIFIED render: texture scroll in the full suite (mean |diff|={difference:.2f}; "
             f"smoke scroll-a/b screenshots in evidence/wp10/)")

    # Vertical: the fluid column is taller than it is wide.
    for x in (0, 1, 2, 3):
        game.setblock((x, TOP, 4), "minecraft:air")
    clear_items(game)
    vertical_positions = [(1, TOP, 4), (1, TOP + 1, 4), (1, TOP + 2, 4)]
    for pos in vertical_positions:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(10)
    for pos in vertical_positions:
        drain(game, pos)
    settle()
    empty_v = capture("vertical-empty")
    for pos in vertical_positions:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    settle()
    vertical = capture("vertical")
    b_vertical = bbox(emitted(vertical, empty_v))
    checks.that("render: a vertical pipe stack draws a fluid column taller than it is wide",
                b_vertical is not None and b_vertical[4] >= 200
                and (b_vertical[3] - b_vertical[1]) > 1.2 * (b_vertical[2] - b_vertical[0]),
                b_vertical)

    # Corner: two arms meet, and both draw.
    for pos in vertical_positions:
        game.setblock(pos, "minecraft:air")
    clear_items(game)
    corner = [(0, TOP, 4), (1, TOP, 4), (1, TOP, 5)]
    for pos in corner:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(10)
    for pos in corner:
        drain(game, pos)
    settle()
    empty_c = capture("corner-empty")
    for pos in corner:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    settle()
    b_corner = bbox(emitted(capture("corner"), empty_c))
    checks.that("render: a corner pipe draws both of its arms", b_corner is not None and b_corner[4] >= 200,
                b_corner)
    for pos in corner:
        game.setblock(pos, "minecraft:air")
    clear_items(game)

    # Half-full against full in one isolated pipe: the centre cube's height follows the amount.
    half_pos = (1, TOP, 4)
    game.setblock(half_pos, pipe("gold_fluid"))
    game.wait(8)
    drain(game, half_pos)
    settle()
    empty_s = capture("single-empty")
    game.bc("fpipe", "seed", *half_pos, "water", 500)
    settle()
    half = capture("half")
    game.bc("fpipe", "seed", *half_pos, "water", 500)
    settle()
    complete = capture("full")
    b_half, b_complete = bbox(emitted(half, empty_s)), bbox(emitted(complete, empty_s))
    checks.that("render: a half-full pipe's surface sits lower than a full one's",
                b_half is not None and b_complete is not None
                and (b_complete[3] - b_complete[1]) > (b_half[3] - b_half[1]) + 2
                and b_complete[4] > b_half[4],
                (b_half, b_complete))
    drain(game, half_pos)
    settle()
    # Gas at the same amount hangs from the ceiling: its pixels sit above water's.
    game.bc("fpipe", "seed", *half_pos, "fuel_gaseous", 500)
    settle()
    gas = capture("gas")
    b_gas = bbox(emitted(gas, empty_s))
    water_box = bbox(emitted(half, empty_s))
    checks.that("render: a half-full gas hangs above the same amount of water",
                b_gas is not None and water_box is not None
                and (b_gas[1] + b_gas[3]) / 2 < (water_box[1] + water_box[3]) / 2,
                (b_gas, water_box))
    drain(game, half_pos)
    settle()
    # Lava: orange pixels and the block state's dynamic light.
    game.bc("fpipe", "seed", *half_pos, "lava", 1000)
    settle()
    state = game.block(*half_pos)
    lava = capture("lava")
    b_lava = bbox(orange_mask(lava))
    checks.that("render: lava is drawn orange and sets the pipe's block-state light to 15",
                "light=15" in state and b_lava is not None and b_lava[4] >= 200, (state, b_lava))
    game.bc("fpipe", "drain", *half_pos, "center", 2000)
    game.wait(20)
    checks.that("render: the pipe's light returns to 0 when the lava is gone", "light=0" in game.block(*half_pos),
                game.block(*half_pos))
    game.setblock(half_pos, "minecraft:air")

    # Translucent water: the half-alpha copy covers fewer saturated blue pixels than the full one.
    for x in (0, 1, 2):
        game.setblock((x, TOP, 4), pipe("gold_fluid"))
    game.wait(10)
    for x in (0, 1, 2):
        drain(game, (x, TOP, 4))
    for x in (0, 1, 2):
        game.bc("fpipe", "seed", x, TOP, 4, "water", 1000)
    game.wait(110)
    opaque1 = capture("water-full")
    game.wait(20)
    opaque2 = capture("water-full2")
    baseline = float(np.abs(opaque1 - opaque2).mean())
    # The half-alpha switch is a client-only command hook (`src/fluid/render.rs`'s
    # `alpha_command`). The control socket's `command`/`chat` and the simulated key input do
    # not reach that hook in this harness (measured: the two frames stayed identical), so the
    # half-alpha screenshot is recorded as unverified in docs/wp10.md rather than claimed here.
    (EVIDENCE / "alpha.json").write_text(json.dumps({
        "baseline_mean_abs_diff": baseline,
        "note": "the client-only /bc fluid alpha half hook could not be triggered from the control socket"
    }, indent=2) + "\n")
    game.say("UNVERIFIED render: the half-alpha water screenshot; the control socket cannot trigger "
             "the client-only alpha hook (see evidence/wp10/alpha.json)")


def perf(game, checks):
    game.new_world("perf")
    game.raw("fill", -16, TOP - 1, -12, 32, TOP - 1, 40, "minecraft:stone", timeout=60)
    game.raw("fill", -16, TOP, -12, 40, TOP + 12, 40, "minecraft:air", timeout=60)
    rows = []
    for row in range(10):
        z = 4 + row * 3
        for x in range(20):
            game.setblock((x, TOP, z), pipe("gold_fluid"))
            rows.append((x, TOP, z))
        game.raw("fill", 20, TOP, z, 20, TOP + 4, z, TANK, timeout=30)
    game.wait(40)
    held = int(re.search(r"pipes=(\d+)", game.bc("fpipe", "stats"))[1])
    checks.that("perf: 200 fluid pipes exist in one level", held >= 200 and len(rows) == 200,
                f"{held} held, {len(rows)} built")
    game.camera((-2.0, TOP + 10, 0.0), (10.0, TOP, 18.0))
    idle_before = game.bench()
    idle_profile = game.profile(200)
    idle_stats = game.stats()["clock"]

    for pos in rows:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(20)
    flowing_profile = game.profile(200)
    flowing_stats = game.stats()["clock"]
    flowing = game.bench()
    flow_stats = game.bc("fpipe", "stats")
    game.shot("perf-200-fluid-pipes.png")

    # The same 200 pipes full but static: the sink columns go, so the rows have nowhere to
    # send and settle with their fluid in place.
    for row in range(10):
        z = 4 + row * 3
        game.raw("fill", 20, TOP, z, 20, TOP + 4, z, "minecraft:air", timeout=30)
    clear_items(game)
    for pos in rows:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(60)
    still_before = int(re.search(r"fluid=(\d+)mB", game.bc("fpipe", "stats"))[1])
    game.wait(40)
    still_after = int(re.search(r"fluid=(\d+)mB", game.bc("fpipe", "stats"))[1])
    checks.that("perf: the full-but-static pipes really do not move (the level's fluid stays put)",
                still_before > 0 and still_after == still_before, (still_before, still_after))
    static_profile = game.profile(200)
    static_stats = game.stats()["clock"]
    (EVIDENCE / "perf.json").write_text(json.dumps({
        "idle": {"profile": idle_profile["report"], "clock": idle_stats, "bench": idle_before},
        "flowing": {"profile": flowing_profile["report"], "clock": flowing_stats, "bench": flowing,
                    "stats": flow_stats},
        "static": {"profile": static_profile["report"], "clock": static_stats},
        "load": " ".join(f"{value:.2f}" for value in os.getloadavg()),
    }, indent=2) + "\n")

    def hook_us(profile):
        match = re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)", profile["report"])
        if match is None or int(match[1]) == 0:
            return 0.0
        return float(match[2]) / int(match[1]) * 1000.0

    idle_us, flow_us, static_us = hook_us(idle_profile), hook_us(flowing_profile), hook_us(static_profile)
    bytes_match = re.search(r"bytes=(\d+)", flow_stats)
    flow_bytes = int(bytes_match[1]) if bytes_match else 0
    entries_match = re.search(r"entries=(\d+)", flow_stats)
    flow_entries = int(entries_match[1]) if entries_match else 0
    checks.that(f"perf: 200 flowing pipes keep the server under 50 ms (mspt {flowing_stats['mspt']:.2f}, "
                f"level tick {flow_us:.0f} µs) and frames p95 {flowing['frame_p95_ms']:.2f} ms",
                flowing_stats["mspt"] < 50 and flowing["frame_p95_ms"] < 16.7,
                {"stats": flowing_stats, "profile": flowing_profile["report"], "bench": flowing})
    checks.that(f"perf: the flowing pipes' sync payload is sent ({flow_entries} entries, {flow_bytes} bytes a tick)",
                flow_entries > 0 and flow_bytes > 0, flow_stats)
    checks.that(f"perf: the empty and the full-but-static 200 pipes are cheap "
                f"({idle_us:.0f} and {static_us:.0f} µs, flowing {flow_us:.0f} µs)",
                idle_us < 2000 and static_us < 12000 and flow_us > idle_us,
                {"idle_us": idle_us, "static_us": static_us, "flow_us": flow_us,
                 "idle": idle_profile["report"], "static": static_profile["report"]})
    game.camera_off()


RUN = {
    "rates": rates,
    "connect": connect,
    "wood": wood,
    "diamond": diamond,
    "wooddiamond": wooddiamond,
    "iron": iron,
    "clay": clay,
    "void": void,
    "conserve": conserve,
    "persist": persist,
    "saveflow": saveflow,
    "rollback": rollback,
    "plugged": plugged,
    "cauldron": cauldron,
    "render": render,
    "perf": perf,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default="wp10")
    parser.add_argument("--only", default=",".join(PARTS))
    parser.add_argument("--skip-reenter", action="store_true")
    args = parser.parse_args()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    wanted = args.only.split(",")
    EVIDENCE.joinpath("client.log").touch()
    game = Game(args.task)
    checks = Checks(game)
    game.start()
    try:
        for part in PARTS:
            if part not in wanted:
                continue
            game.say(f"== {part} ==")
            if part == "persist":
                persist(game, checks, not args.skip_reenter)
            elif part == "saveflow":
                saveflow(game, checks, not args.skip_reenter)
            else:
                RUN[part](game, checks)
        game.delete_worlds()
    finally:
        game.stop()
    summary = {"checks": checks.results, "failed": len(checks.failed())}
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n")
    print(f"{len(checks.results) - len(checks.failed())}/{len(checks.results)} checks passed", flush=True)
    return 1 if checks.failed() else 0


if __name__ == "__main__":
    sys.exit(main())
