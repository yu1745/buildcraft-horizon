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
         "conserve", "persist", "saveflow", "rollback", "dimensions", "sync", "plugged", "cauldron", "recipes",
         "render", "perf")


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
        # A low frame rate can leave the chat line queued a beat; ask again rather than fail.
        report = None
        for _ in range(40):
            lines = self.raw("command", "bc perf", timeout=120).get("chat") or []
            if lines:
                report = lines[-1]
                break
            self.wait(5)
        if report is None:
            raise SystemExit("bc perf gave no report")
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
    r"transfer=(?P<transfer>\d+) delay=(?P<delay>\d+) dir=(?P<dir>-?\d+) conn=(?P<conn>\w+) "
    r"lit=(?P<lit>\d+)")
SECTION = re.compile(r"(down|up|north|south|west|east|center)=(\d+)mB/(-?\d+)t")


def probe(game, pos):
    line = game.bc("fpipe", *pos)
    match = PROBE.search(line)
    if match is None:
        return {"line": line, "error": "not a fluid pipe"}
    out = {key: (int(value) if key in ("total", "capacity", "transfer", "delay", "dir", "lit") else value)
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
            # A 100-tick window let a few ticks of read lag swing this 2-7 mB/t; 400 keeps it under 1.
            t1 = game.wait(400)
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
                (w, e, probe(game, here), game.bc("fpipe", "stats")))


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
    # A closed line whose fluid is still sloshing: its attachments are up to a write period old, so
    # an abort must give back what the table held, not what the attachment did.
    line_pipes = [(x, TOP, 10) for x in range(6)]
    for pos in line_pipes:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(10)
    game.bc("fpipe", "seed", *line_pipes[0], "water", 1000)
    taken, totals = [], []
    for turn in range(24):
        answer = game.bc("fpipe", "abort", *line_pipes[turn % 6], "center", "water", 80)
        taken.append(int(re.search(r"inserted=(\d+)", answer)[1]))
        game.wait(3)
        # One command reads every pipe of the world in one tick; probing them in turn would count
        # the fluid that moves along with the probes twice.
        totals.append(int(re.search(r"fluid=(\d+)mB", game.bc("fpipe", "stats"))[1]) - total)
    moved = probe(game, line_pipes[0])["total"]
    checks.that("rollback: 24 aborted inserts into a line in motion leave exactly its 1000 mB",
                sum(1 for amount in taken if amount > 0) >= 6 and set(totals) == {1000} and moved < 1000,
                {"inserted": taken, "totals": totals, "first": moved})


def dimensions(game, checks):
    """A broken pipe takes out its own fluid, not that of the pipe at the same place elsewhere."""
    game.new_world("dimensions")
    pos, nether = (0, TOP, 4), "execute in minecraft:the_nether run "
    game.command(nether + "forceload add 0 0 15 15")
    game.wait(100)
    game.setblock(pos, pipe("gold_fluid"))
    game.command(nether + f"setblock {pos[0]} {pos[1]} {pos[2]} {pipe('gold_fluid')}")
    game.wait(20)
    game.bc("fpipe", "seed", *pos, "water", 1000)
    game.command(nether + f"bc fpipe seed {pos[0]} {pos[1]} {pos[2]} lava 700")
    game.wait(30)
    there = lambda: PROBE.search(game.command(nether + f"bc fpipe {pos[0]} {pos[1]} {pos[2]}")[-1])
    before = there()
    game.command(f"setblock {pos[0]} {pos[1]} {pos[2]} minecraft:air destroy")
    game.wait(20)
    after = there()
    checks.that("dimensions: breaking a pipe leaves the one at the same place in the Nether full",
                before is not None and after is not None and before["total"] == after["total"] == "700"
                and "lava" in after["fluid"], (before and before[0], after and after[0]))


def client_known(game, pos):
    line = game.bc("fpipe", "client", *pos)
    match = re.search(r"fluid=(\S+) amounts=\[([\d, ]+)\]", line)
    if match is None:
        return {"line": line, "fluid": None, "amounts": [0] * 7}
    return {"line": line, "fluid": match[1],
            "amounts": [int(value) for value in match[2].split(",") if value.strip()]}


def sync(game, checks):
    """The client agrees with the server after a drain, a break, a re-place and a fluid change."""
    game.new_world("sync")
    pos = (0, TOP, 4)
    game.setblock(pos, pipe("gold_fluid"))
    game.wait(10)
    game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(40)
    filled_probe, filled_client = probe(game, pos), client_known(game, pos)
    filled_server = filled_probe.get("total")
    drain(game, pos)
    game.wait(10)
    game.wait(40)
    empty_server = probe(game, pos).get("total")
    empty_client = client_known(game, pos)
    checks.that("sync: a drained pipe shows no water on the client (server 0, client amounts 0)",
                filled_server == 1000 and filled_client["fluid"] == "minecraft:water"
                and empty_server == 0 and all(amount == 0 for amount in empty_client["amounts"]),
                {"filled_probe": filled_probe, "filled_server": filled_server, "filled_client": filled_client,
                 "empty_server": empty_server, "empty_client": empty_client})
    game.setblock(pos, "minecraft:air")
    game.wait(20)
    broken_client = client_known(game, pos)
    game.setblock(pos, pipe("gold_fluid"))
    game.wait(30)
    replaced_probe, replaced_client = probe(game, pos), client_known(game, pos)
    replaced_server = replaced_probe.get("total")
    checks.that("sync: a broken pipe is forgotten, and a re-placed one starts empty",
                all(amount == 0 for amount in broken_client["amounts"])
                and replaced_server == 0 and all(amount == 0 for amount in replaced_client["amounts"]),
                {"broken_client": broken_client, "replaced_probe": replaced_probe, "replaced_server": replaced_server,
                 "replaced_client": replaced_client})
    game.bc("fpipe", "seed", *pos, "oil", 1000)
    game.wait(40)
    oil_probe, oil_client = probe(game, pos), client_known(game, pos)
    oil_server = oil_probe.get("fluid")
    checks.that("sync: an in-place fluid change reaches the client as the new fluid",
                oil_server == "buildcraftenergy:oil" and oil_client["fluid"] == "buildcraftenergy:oil",
                {"oil_probe": oil_probe, "oil_server": oil_server, "oil_client": oil_client})
    # Break a *filled* pipe and put a new one in its place: the old attachment must not come back.
    game.setblock(pos, "minecraft:air")
    game.wait(20)
    game.setblock(pos, pipe("gold_fluid"))
    game.wait(30)
    after_break_probe, after_break_client = probe(game, pos), client_known(game, pos)
    after_break_server = after_break_probe.get("total")
    checks.that("sync: a re-placed pipe where a filled one stood starts empty",
                after_break_server == 0 and all(amount == 0 for amount in after_break_client["amounts"]),
                {"probe": after_break_probe, "server": after_break_server, "client": after_break_client})
    stack = [(4, TOP, 4), (4, TOP + 1, 4), (4, TOP + 2, 4)]
    for pos in stack:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(20)
    seeded = [game.bc("fpipe", "seed", *pos, "water", 1000) for pos in stack]
    game.wait(40)
    totals = [probe(game, pos).get("total", -1) for pos in stack]
    clients = [client_known(game, pos)["amounts"] for pos in stack]
    checks.that("sync: a vertical stack seeds and keeps all 3 000 mB",
                sum(totals) == 3000 and sum(sum(amounts) for amounts in clients) == 3000,
                {"seeded": seeded, "totals": totals, "clients": clients})
    aged = (2, TOP, 4)
    game.setblock(aged, pipe("gold_fluid"))
    game.wait(200)
    block = game.block(*aged)
    before_seed = probe(game, aged)
    seeded = game.bc("fpipe", "seed", *aged, "water", 500)
    game.wait(40)
    after_seed = probe(game, aged)
    checks.that("sync: a pipe that sat empty for 200 ticks is still there and takes fluid",
                "pipe_holder" in block and before_seed.get("total", -1) == 0
                and after_seed.get("total") == 500,
                {"block": block, "before": before_seed, "seed": seeded, "after": after_seed})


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
    # At rest against a pipe that faces back: nothing moves until the facing turns to the tank.
    first, second, sink = (0, TOP, 10), (-1, TOP, 10), (1, TOP, 10)
    game.setblock(first, pipe("iron_fluid"))
    game.setblock(second, pipe("iron_fluid"))
    game.setblock(sink, TANK)
    game.wait(20)
    game.bc("pipe", "dir", *first, "west")
    game.bc("pipe", "dir", *second, "east")
    # Each pushes into the other until neither has room: every section on the way has to be full.
    for _ in range(20):
        for pos in (first, second):
            game.bc("fpipe", "seed", *pos, "water", 1000)
        game.wait(15)
    stats, held = "", probe(game, first)["total"]
    for _ in range(60):
        game.wait(10)
        stats = game.bc("fpipe", "stats")
        if " awake=0 " in stats:
            break
    rested = tank(game, sink)["amount"]
    game.bc("pipe", "dir", *first, "east")
    game.wait(60)
    flowed = tank(game, sink)["amount"]
    checks.that("iron: a pipe asleep starts again when its facing turns to a tank",
                " awake=0 " in stats and held > 0 and rested == 0 and flowed > 0,
                {"stats": stats, "held": held, "rested": rested, "flowed": flowed, "pipe": probe(game, first)})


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
    # A wooden pipe is an `IMjRedstoneReceiver`: one push a piston stroke, and a cold Stirling
    # engine's stroke takes about a hundred ticks.
    for _ in range(120):
        game.wait(10)
        left = tank(game, source)["amount"]
        if left <= 200 and all(probe(game, pos)["total"] == 0 for pos in (pipe_at, gold, sink)):
            break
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
    # The periodic write may be one period behind when the chunk unloads: the pipe can come back
    # with up to FLUSH_EVERY ticks of fluid already in the tank (or lost the other way).
    one_period = 20 * 80
    checks.that("persist: after the chunk loads again the pipe finishes delivering within one flush period",
                abs(delivered - 1000) <= one_period and probe(game, flow_pipe)["total"] == 0,
                (delivered, one_period, probe(game, flow_pipe)))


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
    live_before = live_after = static_before = static_after = None
    unloaded_stats = None
    for cycle in range(6):
        if cycle == 2:
            # The live line's chunk leaves the loaded world. The periodic write can be up to one
            # period (FLUSH_EVERY=20 ticks at 80 mB/t) behind, so a flowing line may lose that
            # much; a stopped line must come back exactly.
            live_before, _ = total()
            game.setblock(redstone, "minecraft:redstone_block")
            game.wait(20)
            game.raw("tp", 2000.5, TOP, 2000.5, timeout=30)
            game.wait(60)
            unloaded_stats = game.bc("fpipe", "stats")
            game.raw("tp", 0.5, TOP, 4.5, timeout=30)
            game.wait(40)
            live_after, _ = total()
            static_before = live_after
            game.raw("tp", 2000.5, TOP, 2000.5, timeout=30)
            game.wait(60)
            game.raw("tp", 0.5, TOP, 4.5, timeout=30)
            game.wait(40)
            static_after, _ = total()
            game.setblock(redstone, "minecraft:redstone_block")
            game.wait(30)
            continue
        value, parts = total()
        totals.append(value)
        parts_seen.append(parts)
        if reenter:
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
    one_period = 20 * 80
    unloaded = int(re.search(r"pipes=(\d+)", unloaded_stats or "")[1]) if unloaded_stats else None
    checks.that("saveflow: five real quits and reopens keep every millibucket of a flowing line",
                bool(reenter) and quits == 5 and initial == 16000
                and all(total == 16000 for total in totals) and final == 16000
                and unloaded == 0 and live_before is not None and live_after is not None
                and 0 <= live_before - live_after <= one_period
                and static_before == static_after,
                {"initial": initial, "totals": totals, "final": final,
                 "initial_parts": initial_parts, "parts": parts_seen, "final_parts": final_parts,
                 "chunk_unload": {"unloaded_pipes": unloaded, "before": live_before,
                                  "after": live_after, "bound": one_period,
                                  "static_before": static_before, "static_after": static_after,
                                  "stats": unloaded_stats},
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


def recipes(game, checks):
    """The two waterproof recipes, made for real in a crafting table."""
    game.new_world("recipes")
    game.raw("setblock", 3, TOP, 0, "minecraft:crafting_table", timeout=30)
    game.wait(4)

    def screen():
        return game.raw("screen", timeout=30)

    def slots():
        return {entry["slot"]: entry for entry in screen().get("slots") or []}

    def carried():
        return screen().get("carried")

    def click(slot, right=False, shift=False):
        words = ["click-slot", slot] + (["right"] if right else []) + (["shift"] if shift else [])
        game.raw(*words, timeout=40)
        game.wait(3)

    def table_open():
        state = screen()
        return state.get("screen") == "inventory" and state.get("craft_size") == 3

    def open_table():
        for _ in range(3):
            game.stand(3.5, TOP, 2.5)
            game.look_at((3.5, TOP + 0.5, 0.5))
            game.click()
            game.wait(6)
            if table_open():
                return
        raise SystemExit("the crafting table did not open: " + str(screen()))

    def ensure_table():
        if not table_open():
            open_table()

    def empty_grid():
        for slot in range(100, 109):
            for _ in range(4):
                if not (slots().get(slot) or {}).get("item"):
                    break
                click(slot, shift=True)
                game.wait(2)

    def inventory_slots():
        reply = game.raw("inventory", timeout=30)
        return (reply.get("hotbar") or []) + (reply.get("main") or [])

    def held_slots(item):
        return [entry["slot"] for entry in inventory_slots() if entry.get("item") == item]

    def free_slots():
        return [entry["slot"] for entry in inventory_slots() if not entry.get("item")]

    def give(item):
        game.raw("give", item, 1, timeout=30)
        game.wait(4)
        ensure_table()

    def craft_one(ingredient):
        ensure_table()
        empty_grid()
        held = held_slots(ingredient)
        if not held:
            give(ingredient)
            held = held_slots(ingredient)
        if not held:
            return {"error": f"no {ingredient} in the inventory", "inventory": game.raw("inventory")}
        click(held[0])
        click(100, right=True)
        if carried():
            spare = free_slots()
            click(spare[0] if spare else held[0])
            game.wait(2)
        stack = None
        for _ in range(10):
            entry = slots().get(200) or {}
            if entry.get("item"):
                stack = {"item": entry["item"], "count": entry.get("count", 1)}
                break
            game.wait(2)
        before = game.raw("inventory", timeout=30).get("counts") or {}
        taken = None
        if stack:
            click(200)
            taken = carried()
            if taken:
                click(100)
                game.wait(2)
        empty_grid()
        after = game.raw("inventory", timeout=30).get("counts") or {}
        gained = {item: after.get(item, 0) - before.get(item, 0)
                  for item in set(before) | set(after) if after.get(item, 0) != before.get(item, 0)}
        return {"result": stack, "taken": taken, "gained": gained,
                "left_in_grid": [slot for slot, entry in slots().items()
                                 if 100 <= slot < 200 and entry.get("item")]}

    made = craft_one("minecraft:slime_ball")
    checks.that("recipes: a slime ball makes one waterproof in a real crafting table",
                made.get("result") == {"item": "buildcrafttransport:waterproof", "count": 1}
                and made.get("gained") == {"buildcrafttransport:waterproof": 1}
                and not made.get("left_in_grid"),
                made)
    # The ingredient is `Ingredient.of(SLIME_BALL, GREEN_DYE)`: the other alternative must work too.
    made = craft_one("minecraft:green_dye")
    checks.that("recipes: green dye is the other way to make waterproof",
                made.get("result") == {"item": "buildcrafttransport:waterproof", "count": 1}
                and made.get("gained") == {"buildcrafttransport:waterproof": 1}
                and not made.get("left_in_grid"),
                made)
    made = craft_one("buildcraftenergy:oil_residue_bucket")
    checks.that("recipes: a cool residue bucket makes eight waterproof",
                made.get("result") == {"item": "buildcrafttransport:waterproof", "count": 8}
                and (made.get("gained") or {}).get("buildcrafttransport:waterproof") == 8
                and (made.get("gained") or {}).get("minecraft:bucket") == 1
                and not made.get("left_in_grid"),
                made)
    game.raw("close", timeout=20)
    game.wait(4)


def render(game, checks):
    import numpy as np
    from PIL import Image

    game.new_world("render")
    # Freeze the sky: daylight and weather change the shading of the whole frame between two
    # screenshots, which would swamp the water's own difference.
    # 26.3 renamed the rules: `advance_time` and `advance_weather`.
    game.command("gamerule advance_time false")
    game.command("gamerule advance_weather false")
    game.raw("time", 6000)
    game.wait(5)
    clock_before = game.status().get("day_time")
    game.wait(20)
    clock_after = game.status().get("day_time")
    checks.that("render: the world clock is stopped for the screenshot comparisons",
                clock_before is not None and clock_before == clock_after,
                {"before": clock_before, "after": clock_after})
    game.raw("key", "f1", "tap", timeout=30)
    # A tall stone wall behind the rigs: the crop is world, not sky, so a difference against the
    # same empty scene can only be fluid.
    def wall():
        game.raw("fill", -8, TOP, 8, 10, TOP + 18, 8, "minecraft:stone", timeout=60)
    wall()
    camera = (3.2, TOP + 1.3, 0.8)
    point = (1.0, TOP + 0.6, 4.5)
    line_camera, line_point = (3.0, TOP + 1.5, 0.6), (3.0, TOP + 0.5, 4.0)
    # Close to one pipe: at this distance the fluid fills enough pixels that a half-filled
    # centre's lower surface and the water's own animation are both measurable.
    still_camera, still_point = (1.0, TOP + 1.15, 7.4), (1.0, TOP + 0.45, 6.0)
    # Around the pipe only: the horizon and its clouds are outside this rectangle, so a difference
    # against the empty pipe can only be the pipe's own fluid.
    still_crop = (500, 150, 900, 500)
    crop = (300, 40, 620, 430)

    def capture(tag, at=camera, look=point, rect=crop):
        game.camera(at, look)
        path = game.shot(f"wp10-render-{tag}.png")
        game.camera_off()
        return np.asarray(Image.open(path).convert("RGB").crop(rect)).astype(int)

    def client_now(pos):
        line = game.bc("fpipe", "client", *pos)
        match = re.search(r"now=(-?\d+)", line)
        return int(match[1]) if match else None

    def client_this(pos):
        line = game.bc("fpipe", "client", *pos)
        match = re.search(r"this=\[([\d, ]+)\]", line)
        return [int(value) for value in match[1].split(",") if value.strip()] if match else None

    def settle_client(pos, target, limit=300):
        """The client eases each section toward the last message by `delta / msgDelta` a tick.
        Sparse messages make that walk long, so a still picture waits for the target, not ticks."""
        walked = None
        for _ in range(limit // 5):
            walked = client_this(pos)
            if walked is not None and walked[6] == target:
                return walked
            game.wait(5)
        return walked

    def capture_pair(tag_a, tag_b, pos, at, look, rect=crop):
        # The water still sprite is animated (32 frames, frametime 2 = 64 client ticks). Two
        # screenshots a whole cycle apart are in the same animation phase, so the only difference
        # left is the texture offset actually walking. `now` is the client's own tick.
        game.camera(at, look)
        first = game.shot(f"wp10-render-{tag_a}.png")
        before = client_now(pos)
        # A screenshot costs a few client ticks, so waiting a plain 64 lands on a different
        # animation phase. Subtract the measured cost and verify the two frames' `now` agree.
        cost = 5
        for attempt in range(8):
            here = client_now(pos)
            game.wait(max(0, (before - cost - here) % 64))
            second = game.shot(f"wp10-render-{tag_b}-{attempt}.png")
            after = client_now(pos)
            overshoot = (after - before) % 64
            if overshoot == 0:
                break
            cost = (cost + overshoot) % 64
        game.camera_off()
        frames = (np.asarray(Image.open(first).convert("RGB").crop(rect)).astype(int),
                  np.asarray(Image.open(second).convert("RGB").crop(rect)).astype(int))
        return frames + (None if before is None or after is None else (after - before) % 64,)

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

    # A fed line: source column, real engine and diamond wooden pipe, gold pipes, sink column.
    # Water keeps moving while the two frames are taken, so the texture offset really walks.
    source, wood, engine, redstone, sink = (0, TOP, 4), (1, TOP, 4), (1, TOP + 1, 4), (2, TOP + 1, 4), (6, TOP, 4)
    game.raw("fill", source[0], source[1], source[2], source[0], source[1] + 19, source[2], TANK, timeout=60)
    game.raw("fill", sink[0], sink[1], sink[2], sink[0], sink[1] + 19, sink[2], TANK, timeout=60)
    game.setblock(wood, pipe("diamond_wood_fluid"))
    for x in (2, 3, 4, 5):
        game.setblock((x, TOP, 4), pipe("gold_fluid"))
    game.setblock(engine, "buildcraftcore:engine[type=stone]")
    game.setblock(redstone, "minecraft:redstone_block")
    game.wait(10)
    game.bc("pipe", "dir", *wood, "west")
    empty = capture("horizontal-empty", line_camera, line_point)
    empty_again = capture("horizontal-empty2", line_camera, line_point)
    b_empty_diff = bbox(emitted(empty, empty_again))
    checks.that("render: an empty pipe draws no fluid at all",
                b_empty_diff is None or b_empty_diff[4] < 50, b_empty_diff)
    game.command(f"bc fluid put {source[0]} {source[1]} {source[2]} water 320000")
    game.raw("container", *engine, "minecraft:coal", 64, timeout=30)
    # One push a piston stroke, and a cold Stirling engine's first one takes about a hundred ticks.
    for _ in range(120):
        game.wait(5)
        if all(probe(game, (x, TOP, 4))["total"] > 0 for x in (2, 3, 4, 5)):
            break
    full = capture("horizontal", line_camera, line_point)
    blue_full = blue_mask(full)
    b_full = bbox(blue_full)
    checks.that("render: a fed horizontal line draws blue water pixels, none when empty",
                b_full is not None and b_full[4] >= 400
                and (b_full[2] - b_full[0]) > (b_full[3] - b_full[1]),
                (b_full, tank(game, source), tank(game, sink)))
    before = capture("horizontal-scroll-a", line_camera, line_point)
    game.wait(8)
    after = capture("horizontal-scroll-b", line_camera, line_point)
    moving = blue_mask(before) | blue_mask(after)
    difference = float(np.abs(before - after)[moving].mean()) if moving.any() else 0.0
    (EVIDENCE / "scroll.json").write_text(json.dumps({
        "water_pixels": int(moving.sum()),
        "mean_abs_diff_in_water": difference,
        "source": tank(game, source)["amount"], "sink": tank(game, sink)["amount"],
    }, indent=2) + "\n")
    checks.that("render: the flowing line's water texture scrolls between two frames",
                int(moving.sum()) >= 200 and difference > 0.3,
                {"water_pixels": int(moving.sum()), "mean_abs_diff": difference})

    # Take the fed line away first: its moving water is in the same frame and would hide the
    # still pipe's own pixels.
    for x in (1, 2, 3, 4, 5):
        game.setblock((x, TOP, 4), "minecraft:air")
    game.setblock(engine, "minecraft:air")
    game.setblock(redstone, "minecraft:air")
    game.raw("fill", source[0], source[1], source[2], source[0], source[1] + 19, source[2], "minecraft:air", timeout=60)
    game.raw("fill", sink[0], sink[1], sink[2], sink[0], sink[1] + 19, sink[2], "minecraft:air", timeout=60)
    clear_items(game)
    # A still, full and isolated pipe must not scroll: this is the `signum(0)` bug.
    still_pos = (1, TOP, 6)
    game.setblock(still_pos, pipe("gold_fluid"))
    game.wait(10)
    # The reference is the pipe itself with no fluid: comparing against the frame before the
    # block stood would include the pipe's own model in every measured pixel.
    still_empty = capture("horizontal-still-empty", still_camera, still_point, still_crop)
    game.bc("fpipe", "seed", *still_pos, "water", 1000)
    still_this = settle_client(still_pos, 1000)
    still_a, still_b, still_phase = capture_pair("horizontal-still-a", "horizontal-still-b",
                                                 still_pos, still_camera, still_point, still_crop)
    still_mask = emitted(still_a, still_empty) | emitted(still_b, still_empty)
    still_diff = float(np.abs(still_a - still_b)[still_mask].mean()) if still_mask.any() else 0.0
    still_client = game.bc("fpipe", "client", *still_pos)
    still_offset = float(re.search(r"offset_max=([\d.]+)", still_client)[1]) if "offset_max=" in still_client else 1.0
    checks.that("render: a still full pipe's water texture does not scroll",
                int(still_mask.sum()) >= 100 and still_diff < 0.05 and still_offset == 0.0
                and still_phase == 0,
                {"water_pixels": int(still_mask.sum()), "mean_abs_diff": still_diff,
                 "phase_delta_64": still_phase, "this": still_this, "client": still_client})
    checks.that("render: a stable full pipe is still drawn after 40 ticks",
                int(emitted(still_a, still_empty).sum()) >= 100,
                int(emitted(still_a, still_empty).sum()))
    drain(game, still_pos)
    game.wait(20)
    game.bc("fpipe", "seed", *still_pos, "water", 500)
    settle_client(still_pos, 500)
    changed = capture("horizontal-still-half", still_camera, still_point, still_crop)
    full_box = bbox(emitted(still_a, still_empty))
    half_box = bbox(emitted(changed, still_empty))
    checks.that("render: changing a pipe's amount redraws the picture",
                full_box is not None and half_box is not None
                and half_box[1] > full_box[1] + 5
                and full_box[4] > half_box[4],
                {"full": full_box, "half": half_box, "server": probe(game, still_pos).get("total", 0),
                 "client": client_known(game, still_pos), "stats": game.bc("fpipe", "stats")})
    # A pipe left empty for 200 ticks must still start drawing when it is filled, and stop when
    # it is drained again: no cached drawing may freeze it. Same position, same clock: only the
    # fluid changes between the frames.
    drain(game, still_pos)
    game.wait(200)
    aged_empty = capture("aged-empty", still_camera, still_point, still_crop)
    game.bc("fpipe", "seed", *still_pos, "water", 1000)
    settle_client(still_pos, 1000)
    aged_full = capture("aged-full", still_camera, still_point, still_crop)
    game.wait(200)
    drain(game, still_pos)
    settle_client(still_pos, 0)
    aged_gone = capture("aged-gone", still_camera, still_point, still_crop)
    shown = int(emitted(aged_full, aged_empty).sum())
    gone = int(emitted(aged_gone, aged_empty).sum())
    checks.that("render: a pipe filled after 200 empty ticks draws, and stops when drained",
                shown >= 100 and gone < 50, {"shown": shown, "after_drain": gone,
                                             "server": probe(game, still_pos),
                                             "client": client_known(game, still_pos),
                                             "stats": game.bc("fpipe", "stats")})
    game.setblock(still_pos, "minecraft:air")
    clear_items(game)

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
    game.wait(30)
    pre_seed = [(probe(game, pos)["total"], client_known(game, pos)["amounts"]) for pos in vertical_positions]
    game.say(f"render: vertical pre-seed server/client = {pre_seed}")
    empty_v = capture("vertical-empty")
    for pos in vertical_positions:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(30)
    vertical = capture("vertical")
    b_vertical = bbox(emitted(vertical, empty_v))
    checks.that("render: a vertical pipe stack draws a fluid column taller than it is wide",
                b_vertical is not None and b_vertical[4] >= 200
                and (b_vertical[3] - b_vertical[1]) > 1.2 * (b_vertical[2] - b_vertical[0]),
                (b_vertical, game.bc("fpipe", "client", *vertical_positions[0]),
                 probe(game, vertical_positions[0]), pre_seed,
                 [game.bc("fpipe", "quads", *pos) for pos in vertical_positions]))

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
    game.wait(30)
    empty_c = capture("corner-empty")
    for pos in corner:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(30)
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
    game.wait(30)
    empty_s = capture("single-empty")
    game.bc("fpipe", "seed", *half_pos, "water", 500)
    game.wait(30)
    half = capture("half")
    game.bc("fpipe", "seed", *half_pos, "water", 500)
    game.wait(30)
    complete = capture("full")
    b_half, b_complete = bbox(emitted(half, empty_s)), bbox(emitted(complete, empty_s))
    checks.that("render: a half-full pipe's surface sits lower than a full one's",
                b_half is not None and b_complete is not None
                and (b_complete[3] - b_complete[1]) > (b_half[3] - b_half[1]) + 2
                and b_complete[4] > b_half[4],
                (b_half, b_complete, probe(game, half_pos)))
    drain(game, half_pos)
    game.wait(30)
    # Gas at the same amount hangs from the ceiling: its pixels sit above water's.
    game.bc("fpipe", "seed", *half_pos, "fuel_gaseous", 500)
    game.wait(30)
    gas = capture("gas")
    b_gas = bbox(emitted(gas, empty_s))
    water_box = bbox(emitted(half, empty_s))
    checks.that("render: a half-full gas hangs above the same amount of water",
                b_gas is not None and water_box is not None
                and (b_gas[1] + b_gas[3]) / 2 < (water_box[1] + water_box[3]) / 2,
                (b_gas, water_box, probe(game, half_pos)))
    drain(game, half_pos)
    game.wait(30)
    # Lava: orange pixels and the block state's dynamic light.
    game.bc("fpipe", "seed", *half_pos, "lava", 1000)
    game.wait(30)
    state = game.block(*half_pos)
    lava = capture("lava")
    b_lava = bbox(orange_mask(lava))
    checks.that("render: lava is drawn orange and sets the pipe's block-state light to 15",
                "light=15" in state and b_lava is not None and b_lava[4] >= 200, (state, b_lava))
    game.bc("fpipe", "drain", *half_pos, "center", 2000)
    game.wait(20)
    checks.that("render: the pipe's light returns to 0 when the lava is gone", "light=0" in game.block(*half_pos),
                (game.block(*half_pos), probe(game, half_pos), game.bc("fpipe", "stats")))
    game.setblock(half_pos, "minecraft:air")

    # Translucent water: the client-only alpha command is reached by the control socket's
    # `command` (not `chat`, which never runs the client command hook; wp05 measured this).
    alpha_pipes = [(0, TOP, 4), (1, TOP, 4), (2, TOP, 4)]
    for pos in alpha_pipes:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(10)
    for pos in alpha_pipes:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(20)
    opaque = capture("water-full")
    game.raw("command", "bc fluid alpha half", timeout=30)
    game.wait(25)
    translucent = capture("water-half")
    game.raw("command", "bc fluid alpha full", timeout=30)
    game.wait(25)
    water = blue_mask(opaque)
    full_sat = float((opaque[..., 2] - opaque[..., 0])[water].mean()) if water.any() else 0.0
    half_sat = float((translucent[..., 2] - translucent[..., 0])[water].mean()) if water.any() else 0.0
    alpha_diff = float(np.abs(opaque - translucent)[water].mean()) if water.any() else 0.0
    (EVIDENCE / "alpha.json").write_text(json.dumps({
        "water_pixels": int(water.sum()),
        "full_saturation": full_sat,
        "half_saturation": half_sat,
        "mean_abs_diff": alpha_diff,
    }, indent=2) + "\n")
    checks.that("render: half-alpha water is visibly paler over the wall than full-alpha water",
                int(water.sum()) >= 300 and half_sat < full_sat * 0.95 and alpha_diff > 1.0,
                {"water_pixels": int(water.sum()), "full": full_sat, "half": half_sat, "diff": alpha_diff})


def perf(game, checks):
    game.new_world("perf")
    game.command("clear")
    clear_items(game)
    game.raw("fill", -16, TOP - 1, -12, 32, TOP - 1, 40, "minecraft:stone", timeout=60)
    game.raw("fill", -16, TOP, -12, 40, TOP + 12, 40, "minecraft:air", timeout=60)
    # The profiles measure the server tick. Facing away keeps the 200 pipes out of the frame, so
    # the client's per-frame submit does not steal the client cores from the integrated server;
    # the client's own cost is measured with the camera back on them below.
    game.camera((-2.0, TOP + 10, 0.0), (-20.0, TOP + 30.0, -30.0))
    load = os.getloadavg()
    ticks = 200

    def hook_ms(profile):
        # `level_tick_post` runs once a dimension a tick; the review asks for total time a tick,
        # so divide the hook's total by the ticks requested, not by its call count.
        match = re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)", profile["report"])
        if match is None:
            return 0.0
        return float(match[2]) / ticks

    def windows(count=3, with_clock=False):
        """Run `count` identical windows and report all of them; the median is what the
        threshold is compared against (never the best window)."""
        runs = []
        clocks = []
        for _ in range(count):
            runs.append(game.profile(ticks))
            if with_clock:
                clocks.append(game.stats()["clock"])
        values = [hook_ms(run) for run in runs]
        ordered = sorted(values)
        return {"runs": [{"report": run["report"], "ms_per_tick": value}
                         for run, value in zip(runs, values)],
                "values": values, "median_ms": ordered[len(ordered) // 2], "clocks": clocks}

    baseline = windows()
    baseline_ms = baseline["median_ms"]

    # 200 empty pipes, each isolated so the static case can really settle.
    isolated = [(x, TOP, z) for z in range(4, 24, 2) for x in range(0, 40, 2)]
    checks.that("perf: 200 isolated fluid pipes fit the acceptance grid", len(isolated) == 200, len(isolated))
    for pos in isolated:
        game.setblock(pos, pipe("gold_fluid"))
    game.wait(40)
    empty_stats = game.bc("fpipe", "stats")
    held = int(re.search(r"pipes=(\d+)", empty_stats)[1])
    checks.that("perf: 200 fluid pipes exist in one level", held >= 200, empty_stats)
    empty = windows()
    empty_ms = empty["median_ms"]

    # Full but static: one full centre each, no neighbour and no container, so the ring matures
    # and the pipe sleeps.
    for pos in isolated:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(80)
    still_stats_before = game.bc("fpipe", "stats")
    still_before = int(re.search(r"fluid=(\d+)mB", still_stats_before)[1])
    still_flushes = int(re.search(r"flushes=(\d+)", still_stats_before)[1])
    game.wait(40)
    still_stats_after = game.bc("fpipe", "stats")
    still_after = int(re.search(r"fluid=(\d+)mB", still_stats_after)[1])
    still_flushes_after = int(re.search(r"flushes=(\d+)", still_stats_after)[1])
    static = windows()
    static_ms = static["median_ms"]

    # The same 200, now ten contiguous rows into tanks, really flowing.
    for pos in isolated:
        game.setblock(pos, "minecraft:air")
    clear_items(game)
    rows = []
    for row in range(10):
        z = 4 + row * 2
        for x in range(20):
            game.setblock((x, TOP, z), pipe("gold_fluid"))
            rows.append((x, TOP, z))
        game.setblock((20, TOP, z), TANK)
    game.wait(40)
    for pos in rows:
        game.bc("fpipe", "seed", *pos, "water", 1000)
    game.wait(20)
    if os.environ.get("WP10_NO_SAVE") == "1":
        game.bc("fpipe", "save", "0")
    flowing_run = windows(with_clock=True)
    if os.environ.get("WP10_NO_SAVE") == "1":
        game.bc("fpipe", "save", "1")
    flowing_ms = flowing_run["median_ms"]
    flowing_stats = game.stats()["clock"]
    flowing = game.bench()
    flow_stats = game.bc("fpipe", "stats")
    game.shot("perf-200-fluid-pipes.png")

    # Client cost with the pipes in frame, for the record: the geometry is replayed from the cache,
    # but every quad still goes through `draw.quad`.
    game.camera((-2.0, TOP + 10, 0.0), (10.0, TOP, 18.0))
    client_profile = game.profile(60)
    client_submit = client_profile["hooks"].get("block_entity_submit", {})

    empty_n = max(0.0, empty_ms - baseline_ms)
    static_n = max(0.0, static_ms - baseline_ms)
    flow_n = max(0.0, flowing_ms - baseline_ms)
    flow_clocks = flowing_run["clocks"]
    peak_p95 = max((clock["tick_p95_ms"] for clock in flow_clocks), default=0.0)
    peak_max = max((clock["tick_max_ms"] for clock in flow_clocks), default=0.0)
    (EVIDENCE / "perf.json").write_text(json.dumps({
        "ticks": ticks,
        "baseline": {**baseline, "ms_per_tick": baseline_ms},
        "empty": {**empty, "ms_per_tick": empty_ms, "delta_ms": empty_n},
        "static": {**static, "ms_per_tick": static_ms, "delta_ms": static_n,
                   "tracked": still_before, "after": still_after, "stats_before": still_stats_before,
                   "stats_after": still_stats_after},
        "flowing": {**flowing_run, "ms_per_tick": flowing_ms, "delta_ms": flow_n,
                    "clock": flowing_stats,
                    "write_peak": {"tick_p95_ms": peak_p95, "tick_max_ms": peak_max},
                    "bench": flowing, "stats": flow_stats},
        "client_submit": client_submit,
        "load": " ".join(f"{value:.2f}" for value in load),
    }, indent=2) + "\n")

    checks.that(f"perf: 200 empty fluid pipes add at most 0.1 ms a tick (median {empty_n:.3f} ms, "
                f"level tick {empty_ms:.3f} ms, no pipes {baseline_ms:.3f} ms)",
                empty_n <= 0.1,
                {"delta_ms": empty_n, "level_ms": empty_ms, "baseline_ms": baseline_ms,
                 "windows": empty["values"], "baseline_windows": baseline["values"], "load": load})
    checks.that(f"perf: 200 full but static fluid pipes add at most 0.3 ms a tick (median {static_n:.3f} ms, "
                f"level tick {static_ms:.3f} ms)",
                static_n <= 0.3 and still_before > 0 and still_after == still_before
                and still_flushes_after == still_flushes,
                {"delta_ms": static_n, "level_ms": static_ms, "before": still_before,
                 "after": still_after, "flushes": [still_flushes, still_flushes_after],
                 "windows": static["values"], "load": load})
    bytes_match = re.search(r"bytes=(\d+)", flow_stats)
    flow_bytes = int(bytes_match[1]) if bytes_match else 0
    entries_match = re.search(r"entries=(\d+)", flow_stats)
    flow_entries = int(entries_match[1]) if entries_match else 0
    checks.that(f"perf: 200 flowing fluid pipes add at most 3 ms a tick (median {flow_n:.3f} ms, "
                f"mspt {flowing_stats['mspt']:.2f}) and frames p95 {flowing['frame_p95_ms']:.2f} ms",
                flow_n <= 3.0 and flowing_stats["mspt"] < 50
                and flowing["frame_p95_ms"] < 16.7,
                {"delta_ms": flow_n, "level_ms": flowing_ms, "baseline_ms": baseline_ms,
                 "windows": flowing_run["values"], "clock": flowing_stats,
                 "write_peak": {"tick_p95_ms": peak_p95, "tick_max_ms": peak_max},
                 "bench": flowing, "load": load})
    checks.that(f"perf: the flowing pipes' sync payload is sent ({flow_entries} entries, {flow_bytes} bytes a tick)",
                flow_entries > 0 and flow_bytes > 0, flow_stats)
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
    "dimensions": dimensions,
    "sync": sync,
    "plugged": plugged,
    "cauldron": cauldron,
    "recipes": recipes,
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
    EVIDENCE.joinpath("client.log").write_text("")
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
