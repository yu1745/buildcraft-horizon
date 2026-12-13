#!/usr/bin/env python3
"""A pipe's parts in a real client, driven over the control socket (wp08).

  plugs     a blocker goes on each of the six faces by a click and is hit where it is aimed at from
            the side; the wrench in hand turns nothing on a pipe and a break takes off the one part
            aimed at; a blocking one opens the pipe's join; a pipe broken whole drops every part with it
  collide   what a player stands on and walks into: a bare pipe, one with a pluggable, one with a wire
  wires     wires laid on the corners by a click and carried on to the next pipe by a click on
            one, running along the pipes, each colour apart, powered and not; taken off again by
            their corner or by a segment of them
  redstone  what the pipe reads from the blocks beyond its faces and gives to the one beyond a
            face: a lamp lights
  save      the parts as they were after the client quit and opened the world again
  perf      1000 pipes, each with a blocker and five wires, all in view: frames and the server's tick

  tests/wp08.py [--task wp08] [--only plugs,collide,wires,redstone,save,perf] [--skip-reenter]

Build first (./scripts/build.sh wp08): this only starts the client. Each part gets a new world with a stone platform
at y=199; the worlds are deleted at the end. Screenshots, raw numbers and every command with its reply
go to evidence/wp08/. The exit code is 1 when a check fails. The client is started here and stopped by
its own pid, never by name.

The whole set is a fresh record of evidence/wp08/summary.json. Parts run alone (`--only perf`, say on
a machine that was too busy for its numbers the first time) take the place of their own checks in the
summary and leave every other part's as it was; their command trace goes to run-<parts>.log.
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

EVIDENCE = ROOT / "evidence" / "wp08"
NS = "buildcrafttransport"
PIPE = f"{NS}:pipe_holder"
STONE_PIPE = PIPE + "[kind=stone_item]"
BLOCKER = f"{NS}:plug_blocker"
BLOCKER_ID = f"{NS}:blocker"
RED_WIRE = f"{NS}:wire/red"
BLUE_WIRE = f"{NS}:wire/blue"
# 01's wrench, the real item: BCCE's `ItemWrench`, which only ever rotates a block.
WRENCH = "buildcraftcore:wrench"
TOP = 200
# Which way a face points: its axis and its sign.
WAYS = {"down": (1, -1), "up": (1, 1), "north": (2, -1), "south": (2, 1), "west": (0, -1), "east": (0, 1)}
# A wire's corner: bit 2 is +x, bit 1 is +y, bit 0 is +z.
CORNERS = {"---": 0, "--+": 1, "-+-": 2, "-++": 3, "+--": 4, "+-+": 5, "++-": 6, "+++": 7}
SOCKET_ERRORS = (ControlError, OSError, ValueError)
# Each part: the first words of its checks, and the prefix of its pictures.
PARTS = {
    "plugs": (("plugs:",), ("wp08-plugs-",)),
    "collide": (("collide:",), ("wp08-collide-",)),
    "wires": (("wires:",), ("wp08-wires-",)),
    "redstone": (("redstone:",), ("wp08-redstone-",)),
    "save": (("save:",), ()),
    "perf": (("perf:",), ("wp08-perf-",)),
}
LINE = re.compile(
    r"\[([^\]]*)\] kind=(\w+) joined=\[([^\]]*)\] plugs=\[([^\]]*)\] wires=\[([^\]]*)\] "
    r"powered=0b([01]+) outputs=\[([^\]]*)\] signal=\[([^\]]*)\] epoch=(\d+)")


class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None
        self.counting = False
        self.counted = {}

    def trace(self, command, reply):
        if self.counting:
            kind = re.sub(r"-?\d+", "N", " ".join(command.split()[:6]))
            self.counted[kind] = self.counted.get(kind, 0) + 1
            return
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def count_only(self, counting=True):
        """From now on commands are counted by kind and not written line by line, until called
        with False again: the perf part lays 6000 parts by command, and a line each says nothing
        their count does not."""
        self.counting = counting
        if not counting and self.counted:
            self.log.write(f"## {sum(self.counted.values())} commands, counted by kind and not written line by line: {self.counted}\n")
            self.log.flush()
            self.counted = {}

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")
        self.log.flush()

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        """The chat lines a `/command` answers; none at all for `bc` is the mod's group stopped."""
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines and text.startswith("bc "):
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
        """`bc ...`'s one line of answer ('' when it answers nothing)."""
        lines = self.command("bc " + " ".join(str(word) for word in words))
        return lines[0] if lines else ""

    def start(self):
        if self.running():
            raise SystemExit("the client is running")
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running; stop it first")
        self.output = open(EVIDENCE / "client.log", "a")
        # `scripts/run.sh` binds the client to cores 4-7 (the port's rule for every client); the
        # perf part's frame times are measured there.
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            start_new_session=True)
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

    def player(self):
        """The player as the control's `state` tells them: position, eye, health."""
        return self.raw("state", timeout=30)["player"]

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp08-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        # This engine's name for `doMobSpawning`.
        answer = self.command("gamerule minecraft:spawn_mobs false")
        if any("Incorrect" in line for line in answer):
            raise SystemExit(f"the mob spawning rule is not switched off: {answer}")
        self.raw("fill", -16, TOP - 1, -16, 80, TOP - 1, 48, "minecraft:stone", timeout=90)
        self.raw("fill", -16, TOP, -16, 80, TOP + 50, 48, "minecraft:air", timeout=90)
        self.raw("time", 6000)
        self.wait(20)
        self.stand(0.5, TOP, 8.5)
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
        self.wait(20)
        self.stand(0.5, TOP, 8.5)

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def stand(self, x, y, z):
        """The player's feet at (`x`, `y`, `z`), checked: a teleport that a load or a landing
        refuses is tried again from higher up."""
        position = None
        for _ in range(6):
            self.raw("tp", x, y, z, timeout=30)
            self.wait(3)
            position = self.player()["position"]
            if all(abs(position[axis] - want) < 0.08 for axis, want in enumerate((x, y, z))):
                return position
            self.raw("tp", x, y + 3, z, timeout=30)
            self.wait(3)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def look_at(self, point):
        """The player looks from their eye at `point`, in the world."""
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def click(self):
        """A right click where the crosshair is. (The control's `interact x y z face` turns the view
        to the middle of that face first, which is not where the player was made to look.) The
        client's target is the last frame's: two ticks are waited, so it is the new view's, and
        two more, so the click has been made before whatever comes next (a teleport right after
        it took the player away before the click was dealt with)."""
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def parts(self, pos):
        """What the server holds for the pipe at `pos` (`bc plug`): its pluggables by face, its
        wires by corner (None for none), and its powered mask."""
        line = self.bc("plug", *pos)
        match = LINE.fullmatch(line.strip())
        if match is None:
            self.count_only(False)
            raise SystemExit(f"bc plug {pos} answered something else: {line!r}")
        plugs = {}
        for item in match[4].split():
            face, _, rest = item.partition("=")
            plugs[face] = "?" if rest == "?" else rest.rsplit(":", 1)[0]
        wires = [None if colour == "-" else colour for colour in match[5].split(",")]
        return {"plugs": plugs, "wires": wires, "powered": int(match[6], 2), "outputs": match[7].split(),
                "signal": [int(value) for value in match[8].split(",")], "joined": match[3].split(","),
                "line": match[0]}

    def inventory(self):
        return self.raw("inventory", timeout=30)["counts"]

    def holdings(self):
        """What the player has and what lies near them, by item: a part taken off a pipe drops at
        the pipe's centre and is pushed out of the core, so it is not always picked up at once."""
        counts = dict(self.inventory())
        for item, count in self.on_ground().items():
            counts[item] = counts.get(item, 0) + count
        return counts

    def on_ground(self, radius=48):
        """The item entities near the player, by item."""
        found = {}
        for entity in self.raw("entities", radius, timeout=30)["entities"]:
            if entity.get("kind") == "item":
                found[entity["item"]["item"]] = found.get(entity["item"]["item"], 0) + entity["item"]["count"]
        return found

    def mine(self, gone, rounds=8, ticks=8):
        """The left button held until `gone()` holds, asked every `ticks` ticks and at most
        `rounds` times: whether it came to hold. What a player does to break something. (A break
        is told no point: the server follows its own copy of the view, which a turn takes a tick
        to reach, so two ticks are waited first.)"""
        self.wait(2)
        self.raw("mouse", "left", "down", timeout=30)
        try:
            for _ in range(rounds):
                self.wait(ticks)
                if gone():
                    return True
            return False
        finally:
            self.raw("mouse", "left", "up", timeout=30)
            self.wait(4)

    def mode(self, name):
        self.command(f"gamemode {name}")
        self.wait(5)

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

    def bench(self, seconds=5):
        reply = self.raw("bench", seconds, "raw", timeout=seconds + 60)
        return {"frames": reply["frames"], "avg_fps": reply["avg_fps"], "low_1pct_fps": reply["low_1pct_fps"],
                "frame_p50_ms": reply["p50_ms"], "frame_p95_ms": reply["p95_ms"],
                "frame_p99_ms": reply["p99_ms"], "frame_max_ms": reply["max_ms"]}

    def steady(self, rounds=8, seconds=2):
        """`bench` again until two in a row are within a quarter of each other: a world just
        opened is still loading and meshing chunks. Then the measure itself, 5 seconds."""
        first = self.bench(seconds)
        for _ in range(rounds):
            second = self.bench(seconds)
            if max(first["frame_p95_ms"], second["frame_p95_ms"]) <= 4.0 * min(first["frame_p95_ms"], second["frame_p95_ms"]):
                break
            first = second
        return self.bench()

    def clocks(self, samples=6):
        """The server's own clock (`bc stats`), `samples` reads a second apart."""
        found = []
        for _ in range(samples):
            self.wait(20)
            fields = re.findall(r"(\w+)=([\d.]+)", self.bc("stats").rsplit("|", 1)[-1])
            found.append({key: float(value) for key, value in fields})
        return found

    def load(self):
        return " ".join(f"{value:.2f}" for value in os.getloadavg())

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
            # A run that was cut short leaves its worlds behind; every `Wp08-*` is a test's.
            if world["folder"] in self.worlds or world["folder"].startswith("Wp08-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        # A check's own numbers go whole into the record; a text is cut for it.
        self.results.append({"check": name, "ok": bool(ok), "detail": detail if isinstance(detail, dict) else str(detail)[:400]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def face_point(pos, face, out=0.25):
    """A point at the centre of the pipe core's `face` at `pos`: `out` blocks off the cell's centre
    (the core's faces are a quarter block in)."""
    axis, sign = WAYS[face]
    point = [pos[index] + 0.5 for index in range(3)]
    point[axis] += sign * out
    return point


def top_point(pos, x, z):
    """A point on the core's top at `pos`, `x` and `z` across the cell (0 to 1)."""
    return [pos[0] + x, pos[1] + 0.75, pos[2] + z]


def wire_point(pos, corner):
    """The centre of the wire cube on the corner `corner` of the pipe at `pos`."""
    return [pos[axis] + (12.5 if corner >> (2 - axis) & 1 else 3.5) / 16 for axis in range(3)]


def blocker_side_point(pos, face, side):
    """The centre of the blocker on `face`'s `side` face: where a ray from that side meets it.
    A blocker is the core's cross-section, 2 px deep from the face."""
    point = [pos[index] + 0.5 for index in range(3)]
    axis, sign = WAYS[face]
    point[axis] += sign * (0.5 - 1 / 16)
    axis, sign = WAYS[side]
    point[axis] += sign * 0.25
    return point


def plug_face_point(pos, face):
    """The centre of the outer face of the blocker on `face` of the pipe at `pos`."""
    point = [pos[index] + 0.5 for index in range(3)]
    axis, sign = WAYS[face]
    point[axis] += sign * (0.5 - 1 / 16)
    return point


def wire_side_point(pos, corner, side):
    """The centre of the `side` face of the wire cube on the corner `corner` of the pipe at
    `pos`: where a ray coming from that side meets the cube."""
    point = wire_point(pos, corner)
    axis, sign = WAYS[side]
    point[axis] += sign * 0.5 / 16
    return point


def segment_point(pos, corner, axis, leave=False):
    """A point on the top of the wire segment that runs along `axis` away from the corner
    `corner` of the pipe at `pos`: the one inside the block, or the one on to the face if
    `leave`."""
    point = wire_point(pos, corner)
    point[axis] = pos[axis] + (14.5 if leave else 8) / 16
    return point


def gained(before, after):
    """What `after` holds other than `before`, by item."""
    return {item: count - before.get(item, 0) for item, count in after.items() if count != before.get(item, 0)}


def input_level(answer):
    """The signal a `bc input` answer reports."""
    match = re.search(r"input (\d+)", answer)
    return match and match[1]


# Where the player stands to aim at a blocker on `face` from its `side`.
OBLIQUE = {
    "north": ((2.5, TOP, -2.5), "east"),
    "south": ((-2.5, TOP, 2.5), "west"),
    "west": ((-2.5, TOP, 2.5), "south"),
    "east": ((2.5, TOP, -2.5), "north"),
    "up": ((2.5, TOP, 2.5), "south"),
}


def changed(first, second, box):
    """The share of pixels of `box` that differ between two captures."""
    a = Image.open(first).convert("RGB").crop(box)
    b = Image.open(second).convert("RGB").crop(box)
    histogram = ImageChops.difference(a, b).convert("L").histogram()
    return 1 - (histogram[0] + histogram[1]) / (a.width * a.height)


def hud(game):
    game.raw("key", "f1", "tap", timeout=30)


def plugs(game, checks):
    game.new_world("plugs")
    game.raw("give", BLOCKER, 16, timeout=30)
    game.raw("give", RED_WIRE, 4, timeout=30)
    game.raw("select", BLOCKER, timeout=30)
    lone, low = (0, TOP, 0), (0, TOP + 2, 6)
    pair, whole = ((5, TOP, 0), (6, TOP, 0)), (9, TOP, 0)
    for pos in (lone, low, *pair, whole):
        game.raw("setblock", *pos, STONE_PIPE, timeout=30)
    game.wait(20)
    before = game.inventory()

    # Six faces by a click: five on the pipe on the floor, the sixth on one a player looks up under.
    for face, stand in (("north", (0.5, TOP, -2.5)), ("south", (0.5, TOP, 2.5)), ("west", (-2.5, TOP, 0.5)),
                        ("east", (2.5, TOP, 0.5)), ("up", (0.5, TOP, 2.5))):
        game.stand(*stand)
        game.look_at(face_point(lone, face))
        game.click()
        game.wait(4)
        held = game.parts(lone)["plugs"]
        checks.that(f"plugs: a click with the blocker puts it on the {face} face",
                    held.get(face) == BLOCKER_ID, f"{held} {game.block(*lone)}")
    game.stand(0.5, TOP, 8.5)
    game.look_at(face_point(low, "down"))
    game.click()
    game.wait(4)
    held = game.parts(low)["plugs"]
    checks.that("plugs: a click with the blocker puts it on the down face of a pipe the player looks up under",
                held.get("down") == BLOCKER_ID, f"{held} {game.block(*low)}")
    state = game.block(*lone)
    checks.that("plugs: the pipe's block says it holds a pluggable, and a creative player was not asked for one",
                "plug=true" in state and game.inventory().get(BLOCKER) == before.get(BLOCKER, 0),
                f"{state} {game.inventory()}")
    game.stand(2.5, TOP, 2.5)
    game.look_at((0.5, TOP + 0.5, 0.5))
    game.shot("wp08-plugs-six-faces.png")

    # Hit from the side with the real wrench (01's `buildcraftcore:wrench`) in hand. BCCE's
    # `ItemWrench.useOn` only ever calls `BlockInteractionRuntime.rotate`, and a pipe has no rotation
    # handler, so the click leaves every part where it was. What takes a part off is the break aimed
    # at it — the wrench makes no difference there, as a bare hand does it too.
    # Given and taken in hand while still creative: a survival `give` of a stack limit 1 into a
    # full-enough hotbar is not the point of this check.
    # `give` runs a server console command and answers at once, so the item lands a tick or two
    # later: the same wait the brush probe takes.
    game.raw("give", WRENCH, 1, timeout=30)
    game.wait(4)
    game.raw("select", WRENCH, timeout=30)
    game.wait(2)
    hand = game.raw("inventory", timeout=30)
    checks.that("plugs: the wrench 01 ships is a real item a player can hold",
                (hand.get("held") or {}).get("item") == WRENCH, f"{hand.get('held')} {hand.get('counts')}")
    game.mode("survival")
    game.wait(4)
    checks.that("plugs: the wrench is still in hand after the switch to survival",
                (game.raw("inventory", timeout=30).get("held") or {}).get("item") == WRENCH,
                game.raw("inventory", timeout=30).get("held"))
    had = game.holdings()
    for face, (stand, side) in OBLIQUE.items():
        game.stand(*stand)
        game.look_at(blocker_side_point(lone, face, side))
        game.wait(6)
        if face == "north":
            game.shot("wp08-plugs-outline-north.png")
        clicked = game.parts(lone)["plugs"]
        game.click()
        game.wait(4)
        held = game.parts(lone)["plugs"]
        checks.that(f"plugs: the wrench in hand turns nothing on a pipe: aimed at the {face} blocker, the click leaves every part as it was",
                    held == clicked and held.get(face) == BLOCKER_ID, f"{clicked} -> {held} {game.block(*lone)}")
        broke = game.mine(lambda: face not in game.parts(lone)["plugs"])
        held = game.parts(lone)["plugs"]
        seen = game.raw("state", timeout=30)
        cross = (seen.get("looking_at") or {}).get("block") or {}
        checks.that(f"plugs: a break aimed at the {face} blocker beside the others takes that one and no other",
                    broke and face not in held and all(value == BLOCKER_ID for value in held.values()),
                    f"broke={broke} {held} aim={game.bc('aim', *lone)!r} crosshair={cross.get('pos')} "
                    f"{cross.get('face')} {cross.get('point')} eye={seen['player']['eye']}")
    checks.that("plugs: with every blocker taken off the pipe is whole and bare, and the five breaks gave one each to the player",
                game.parts(lone)["plugs"] == {} and "plug=false" in game.block(*lone)
                and gained(had, game.holdings()) == {BLOCKER: 5},
                f"{game.parts(lone)['line']} {gained(had, game.holdings())}")
    game.stand(2.5, TOP, 2.5)
    game.look_at(face_point(lone, "up"))
    game.wait(3)
    game.click()
    game.wait(4)
    checks.that("plugs: the wrench does nothing on the pipe's core",
                "plug=false" in game.block(*lone) and game.parts(lone)["plugs"] == {},
                f"{game.parts(lone)['line']} {game.block(*lone)}")
    # The same wrench on blocks that turn, which is what shows the item's click reaches the server
    # at all: a click that changed nothing on the pipe above would also be one that never arrived.
    # A block with no use of its own takes the wrench on a plain click; one whose own use opens a
    # menu (a furnace) needs the sneak, which is how vanilla and NeoForge let an item past it —
    # BCCE's `ItemWrench.doesSneakBypassUse` returns true so the wrench still works there.
    for label, state, sneak, turned in (
        ("stairs", "minecraft:oak_stairs[facing=north,half=bottom,shape=straight]", False, "facing=east"),
        ("observer", "minecraft:observer[facing=north]", False, "facing=up"),
        ("furnace", "minecraft:furnace[facing=north]", True, "facing=east"),
    ):
        game.raw("setblock", -4, TOP, 0, state, timeout=30)
        game.wait(4)
        game.stand(-4.5, TOP, 3.5)
        game.look_at((-3.5, TOP + 0.5, 0.5))
        before_state = game.block(-4, TOP, 0)
        if sneak:
            game.raw("key", "shift", "down", timeout=30)
            game.wait(2)
        game.click()
        if sneak:
            game.raw("key", "shift", "up", timeout=30)
            game.wait(2)
        after_state = game.block(-4, TOP, 0)
        checks.that(f"plugs: the wrench turns a {label} on a {'sneaking' if sneak else 'plain'} click, "
                    f"so the real item's click does reach the server",
                    turned in after_state and turned not in before_state,
                    f"{before_state} -> {after_state}")
    game.raw("setblock", -4, TOP, 0, "minecraft:air", timeout=30)

    game.mode("creative")
    game.raw("select", BLOCKER, timeout=30)

    # In survival a click costs the item. What the breaks above dropped may still lie here and be
    # picked up meanwhile, so the ground is counted too.
    had = game.holdings()
    game.mode("survival")
    game.stand(0.5, TOP, 2.5)
    game.look_at(face_point(lone, "south"))
    game.click()
    game.wait(6)
    game.raw("select", RED_WIRE, timeout=30)
    game.look_at(top_point(lone, 0.3, 0.7))
    game.click()
    game.wait(6)
    game.raw("select", BLOCKER, timeout=30)
    held = game.parts(lone)
    checks.that("plugs: in survival a click puts a blocker on the south face and a red wire on the -++ corner, and costs the item",
                held["plugs"] == {"south": BLOCKER_ID} and held["wires"][CORNERS["-++"]] == "red"
                and game.holdings().get(BLOCKER) == had.get(BLOCKER, 0) - 1
                and game.holdings().get(RED_WIRE, 0) == had.get(RED_WIRE, 0) - 1,
                f"{held['line']} {gained(had, game.holdings())}")

    # Without the wrench a break takes the part aimed at off and drops it, and leaves the pipe.
    had = game.holdings()
    game.stand(0.5, TOP, 2.2)
    game.look_at(plug_face_point(lone, "south"))
    broke = game.mine(lambda: game.parts(lone)["plugs"] == {})
    held, state = game.parts(lone), game.block(*lone)
    checks.that("plugs: without the wrench, a break aimed at the blocker takes that one off and drops it; the pipe and the wire stay",
                broke and "plug=false" in state and held["wires"][CORNERS["-++"]] == "red"
                and gained(had, game.holdings()) == {BLOCKER: 1},
                f"broke={broke} {held['line']} {state} {gained(had, game.holdings())}")
    had = game.holdings()
    game.stand(1.3, TOP, 2.2)
    game.look_at(wire_point(lone, CORNERS["-++"]))
    broke = game.mine(lambda: game.parts(lone)["wires"][CORNERS["-++"]] is None)
    held, state = game.parts(lone), game.block(*lone)
    checks.that("plugs: a break aimed at the wire's corner cube takes that corner off and drops the wire; the pipe is bare again",
                broke and held["wires"] == [None] * 8 and "wire=false" in state and "plug=false" in state
                and gained(had, game.holdings()) == {RED_WIRE: 1},
                f"broke={broke} {held['line']} {state} {gained(had, game.holdings())}")
    game.mode("creative")

    # A blocking pluggable opens the join it stands on: both pipes let go.
    left, right = pair
    joined = (game.block(*left), game.block(*right))
    game.raw("select", BLOCKER, timeout=30)
    game.stand(5.875, TOP, 2.2)
    game.look_at((5.875, TOP + 0.75, 0.6))
    game.click()
    game.wait(20)
    opened = (game.block(*left), game.block(*right))
    checks.that("plugs: two pipes in a row are joined, and a blocker clicked onto the arm between them opens the join",
                "east=true" in joined[0] and "west=true" in joined[1] and "east=false" in opened[0]
                and "west=false" in opened[1] and game.parts(left)["plugs"].get("east") == BLOCKER_ID,
                f"{joined} -> {opened}")
    game.bc("plug", *left, "east", "none")
    game.wait(20)
    closed = (game.block(*left), game.block(*right))
    checks.that("plugs: taken off, the pipes join again", "east=true" in closed[0] and "west=true" in closed[1], closed)

    # Broken whole, every part drops with the pipe. BCCE's pipe asks for no tool, so by hand.
    for face in ("north", "up", "west"):
        game.bc("plug", *whole, face, BLOCKER_ID)
    for corner in ("+++", "-++", "---"):
        game.bc("wire", *whole, CORNERS[corner], "red")
    game.bc("wire", *whole, CORNERS["+--"], "blue")
    game.wait(20)
    held = game.parts(whole)
    had = game.holdings()
    game.mode("survival")
    game.stand(9.5, TOP, 2.2)
    game.look_at(face_point(whole, "south"))
    broke = game.mine(lambda: game.block(*whole) == "minecraft:air")
    trace = game.bc("trace")
    game.wait(60)
    got = gained(had, game.holdings())
    last = trace[trace.rfind("drops"):]
    want = {BLOCKER: 3, RED_WIRE: 3, BLUE_WIRE: 1, f"{NS}:stone_item": 1}
    checks.that("plugs: a pipe with three blockers and four wires, broken whole in survival by hand, drops them all with the pipe",
                len(held["plugs"]) == 3 and broke and got == want
                and "before=1 entity=true added=3plugs+4wires after=8" in last,
                f"{got} (wanted {want}) {last}")
    game.mode("creative")


def collide(game, checks):
    game.new_world("collide")
    bare, plugged, wired = (4, TOP, -3), (8, TOP, -3), (6, TOP, -3)
    for pos, state in ((bare, STONE_PIPE), (plugged, f"{PIPE}[kind=stone_item,plug=true]"),
                       (wired, f"{PIPE}[kind=stone_item,wire=true]")):
        game.raw("setblock", *pos, state, timeout=30)
    game.mode("survival")
    game.wait(30)
    for pos, label, top, stop in ((bare, "a bare pipe", TOP + 0.75, -1.95),
                                  (plugged, "a pipe with a pluggable", TOP + 1.0, -1.70),
                                  (wired, "a pipe with a wire", TOP + 0.8125, -1.8875)):
        game.raw("tp", pos[0] + 0.5, TOP + 2.5, pos[2] + 0.5, timeout=30)
        game.wait(45)
        stood = game.player()["position"]
        game.stand(pos[0] + 0.5, TOP, -1.2)
        game.raw("look", 180, 0, timeout=30)
        game.raw("move", "forward", 0.7, timeout=30)
        game.wait(10)
        walked = game.player()["position"]
        checks.that(f"collide: on {label} the player stands at y={top:.4f} and walking into its cell stops at z={stop:.4f}",
                    abs(stood[1] - top) < 1e-3 and abs(walked[2] - stop) < 1e-3,
                    f"stood at {stood}, stopped at {walked}")
    game.mode("creative")


def wires(game, checks):
    game.new_world("wires")
    row = [(12, TOP, 4), (13, TOP, 4), (14, TOP, 4)]
    game.raw("fill", 12, TOP, 4, 14, TOP, 4, STONE_PIPE, timeout=30)
    game.wait(20)
    first = row[0]
    game.raw("give", RED_WIRE, 16, timeout=30)
    game.raw("give", BLUE_WIRE, 16, timeout=30)
    # A wire goes on the corner of the point the click reaches on the pipe's top.
    for colour, item, pos, corner, stand, point in (
            ("red", RED_WIRE, first, "+++", (12.9, TOP, 7.5), top_point(first, 0.7, 0.7)),
            ("red", RED_WIRE, first, "++-", (12.9, TOP, 1.5), top_point(first, 0.7, 0.3)),
            ("blue", BLUE_WIRE, first, "-++", (11.6, TOP, 7.5), top_point(first, 0.3, 0.7))):
        game.raw("select", item, timeout=30)
        game.stand(*stand)
        game.look_at(point)
        game.click()
        game.wait(6)
        held = game.parts(pos)
        checks.that(f"wires: a click with the {colour} wire where the top's {corner} corner is lays it on that corner",
                    held["wires"][CORNERS[corner]] == colour and "wire=true" in game.block(*pos),
                    f"{held['line']} {game.block(*pos)}")
    # A click on a wire's cube, coming from one of its sides, lays the next corner on from that
    # side: here the one east of it, in the next pipe.
    game.raw("select", RED_WIRE, timeout=30)
    game.stand(15.2, TOP, 5.9)
    game.look_at(wire_side_point(first, CORNERS["+++"], "east"))
    game.click()
    game.wait(6)
    held = game.parts(row[1])
    checks.that("wires: a click on a wire's cube, coming from its east side, lays the next corner east of it, in the next pipe",
                held["wires"][CORNERS["-++"]] == "red" and held["wires"][CORNERS["+++"]] is None,
                f"{held['line']} {game.parts(first)['line']}")
    game.stand(13.9, TOP, 7.5)
    game.look_at(top_point(row[1], 0.7, 0.7))
    game.click()
    game.stand(16.2, TOP, 5.9)
    game.look_at(wire_side_point(row[1], CORNERS["+++"], "east"))
    game.click()
    game.wait(20)
    laid = [game.parts(pos)["wires"] for pos in row]
    checks.that("wires: the red wire runs along the first pipe's top east edge, crosses to the next pipe and on along its top north edge and across again",
                laid[0][CORNERS["++-"]] == laid[0][CORNERS["+++"]] == "red"
                and laid[1][CORNERS["-++"]] == laid[1][CORNERS["+++"]] == "red" and laid[2][CORNERS["-++"]] == "red"
                and laid[0][CORNERS["-++"]] == "blue", f"{laid} {game.bc('aim', *row[1])}")

    game.stand(15.5, TOP, 8.5)
    game.look_at((13.5, TOP + 0.6, 4.5))
    game.wait(10)
    quiet = game.shot("wp08-wires-quiet.png")
    on = game.bc("emit", *first, "up", "red", "on")
    game.wait(30)
    powered = [game.parts(pos)["powered"] for pos in row]
    lit = game.shot("wp08-wires-powered.png")
    checks.that("wires: one output powers every red wire it is joined to, over three pipes, and no blue one",
                powered == [0b11000000, 0b10001000, 0b00001000] and "outputs=[up:red ]" in on, f"{powered} {on}")
    blue = game.bc("emit", *first, "up", "blue", "on")
    game.wait(30)
    checks.that("wires: an output of another colour powers that colour's wire only",
                game.parts(first)["powered"] == 0b11001000 and game.parts(row[1])["powered"] == 0b10001000,
                f"{blue} {game.parts(first)['line']}")
    game.bc("emit", *first, "up", "blue", "off")
    game.bc("emit", *first, "up", "red", "off")
    game.wait(30)
    checks.that("wires: with the outputs off nothing is powered",
                [game.parts(pos)["powered"] for pos in row] == [0, 0, 0], [game.parts(pos)["line"] for pos in row])
    difference = changed(quiet, lit, (240, 135, 720, 405))
    checks.that("wires: the pictures differ where the wires are", difference > 0.001, difference)

    # Taken off, in survival: the corner cube aimed at, its wire dropped; the red ones stay.
    game.mode("survival")
    game.wait(10)
    had = game.holdings()
    game.stand(11.9, TOP, 6.4)
    game.look_at(wire_point(first, CORNERS["-++"]))
    broke = game.mine(lambda: game.parts(first)["wires"][CORNERS["-++"]] is None)
    held = game.parts(first)
    checks.that("wires: a break aimed at the blue corner cube takes that wire off and drops it; the red ones stay",
                broke and held["wires"][CORNERS["+++"]] == held["wires"][CORNERS["++-"]] == "red"
                and gained(had, game.holdings()) == {BLUE_WIRE: 1},
                f"broke={broke} {held['line']} {gained(had, game.holdings())}")
    # A segment that crosses to the next pipe is its near corner's: one wire. One inside a block
    # is both its corners': two.
    had = game.holdings()
    game.stand(13.5, TOP, 6.5)
    game.look_at(segment_point(first, CORNERS["+++"], 0, leave=True))
    broke = game.mine(lambda: game.parts(first)["wires"][CORNERS["+++"]] is None)
    held = (game.parts(first), game.parts(row[1]))
    checks.that("wires: a break aimed at the segment that crosses to the next pipe takes off the corner on this side of it and drops one wire; the far corner stays",
                broke and held[0]["wires"][CORNERS["++-"]] == "red" and held[1]["wires"][CORNERS["-++"]] == "red"
                and gained(had, game.holdings()) == {RED_WIRE: 1},
                f"broke={broke} {held[0]['line']} {held[1]['line']} {gained(had, game.holdings())}")
    had = game.holdings()
    game.stand(13.9, TOP, 6.5)
    game.look_at(segment_point(row[1], CORNERS["-++"], 0))
    broke = game.mine(lambda: game.parts(row[1])["wires"] == [None] * 8)
    checks.that("wires: a break aimed at a segment inside one pipe takes both its corners off and drops two wires; the pipe holds no wire",
                broke and "wire=false" in game.block(*row[1]) and gained(had, game.holdings()) == {RED_WIRE: 2},
                f"broke={broke} {game.parts(row[1])['line']} {game.block(*row[1])} {gained(had, game.holdings())}")
    game.mode("creative")


def redstone(game, checks):
    game.new_world("redstone")
    pipe = (0, TOP, 0)
    game.raw("setblock", *pipe, STONE_PIPE, timeout=30)
    game.raw("setblock", 0, TOP + 1, 0, "minecraft:redstone_lamp", timeout=30)
    game.raw("setblock", 0, TOP, 1, "minecraft:redstone_lamp", timeout=30)
    game.raw("setblock", -1, TOP, 0, "minecraft:redstone_block", timeout=30)
    game.wait(20)
    game.stand(2.5, TOP, 3.5)
    game.look_at((0.5, TOP + 1.0, 0.5))
    game.wait(10)
    dark = game.shot("wp08-redstone-dark.png")
    read = [input_level(game.bc("input", *pipe, side)) for side in ("west", "south")]
    line = game.bc("signal", *pipe, "up", 15)
    game.wait(10)
    lit = game.shot("wp08-redstone-lit.png")
    difference = changed(dark, lit, (240, 135, 720, 405))
    checks.that("redstone: the pipe reads what the blocks beyond its faces give (15 west, 0 south) and gives 15 beyond its up face, where the lamp lights; the one south stays dark",
                read == ["15", "0"] and "lit=true" in game.block(0, TOP + 1, 0) and "lit=false" in game.block(0, TOP, 1)
                and "signal=[0, 15, 0, 0, 0, 0]" in line and difference > 0.001,
                f"read={read} {game.block(0, TOP + 1, 0)} {game.block(0, TOP, 1)} {line} changed={difference}")
    game.bc("signal", *pipe, "up", 0)
    game.wait(10)
    checks.that("redstone: with the output back to 0 the lamp goes dark", "lit=false" in game.block(0, TOP + 1, 0),
                game.block(0, TOP + 1, 0))


def snapshot(game, pipes):
    return {str(pos): [game.block(*pos), game.parts(pos)["line"]] for pos in pipes}


def save(game, checks, reenter):
    name = game.new_world("save")
    line = [(16, TOP, 4), (17, TOP, 4), (18, TOP, 4)]
    game.raw("fill", 16, TOP, 4, 18, TOP, 4, STONE_PIPE, timeout=30)
    game.wait(20)
    for pos in line:
        game.bc("plug", *pos, "up", BLOCKER_ID)
        game.bc("plug", *pos, "north", BLOCKER_ID)
        for corner in ("+++", "++-", "-+-"):
            game.bc("wire", *pos, CORNERS[corner], "red")
        game.bc("wire", *pos, CORNERS["-++"], "lime")
    game.bc("plug", *line[1], "east", BLOCKER_ID)
    game.bc("emit", *line[0], "up", "red", "on")
    game.wait(40)
    before = snapshot(game, line)
    checks.that("save: three pipes hold blockers, one of them blocking on a join, red and lime wires, and a "
                "powered red system on the first two",
                "powered=0b11000100" in before[str(line[0])][1] and "powered=0b11000100" in before[str(line[1])][1]
                and "powered=0b00000000" in before[str(line[2])][1] and "east=false" in before[str(line[1])][0],
                before)
    if not reenter:
        return
    game.quit()
    game.start()
    game.open_world(name)
    game.wait(40)
    after = snapshot(game, line)
    moved = "\n".join(f"{pos}: {before[pos]} -> {after[pos]}" for pos in before if before[pos] != after[pos])
    checks.that("save: after the client quit and opened the world again every pipe holds the same parts, "
                "power, output and joins", after == before, moved or "identical")
    # The table is the saved one's: a change still goes through after the reopen.
    game.bc("emit", *line[0], "up", "red", "off")
    game.wait(30)
    checks.that("save: after the reopen the wires still answer to an output",
                game.parts(line[0])["powered"] == 0 and game.parts(line[1])["powered"] == 0,
                f"{game.parts(line[0])['line']} {game.parts(line[1])['line']}")


def perf(game, checks):
    game.new_world("perf")
    # 20 lines of 50 pipes, two apart, one up from the floor: 1000 pipes in one view from above their middle.
    lines = [[(x, TOP + 2, 2 * row) for x in range(50)] for row in range(20)]
    for row in range(20):
        game.raw("fill", 0, TOP + 2, 2 * row, 49, TOP + 2, 2 * row, STONE_PIPE, timeout=90)
    game.raw("setblock", 25, TOP + 39, 19, "minecraft:stone", timeout=30)
    game.wait(60)
    hud(game)
    game.stand(25.5, TOP + 40, 19.5)
    game.raw("look", 180, 89, timeout=30)
    game.wait(20)
    bare = game.steady()
    bare_clocks = game.clocks(4)
    started = time.monotonic()
    laid = 0
    game.count_only()
    try:
        for line in lines:
            for pos in line:
                game.bc("plug", *pos, "up", BLOCKER_ID)
                for corner in ("+++", "++-", "-+-", "-++"):
                    game.bc("wire", *pos, CORNERS[corner], "red")
                game.bc("wire", *pos, CORNERS["---"], "blue")
                laid += 1
    finally:
        # Written even where a command is left without its answer: how far the laying got.
        game.log.write(f"## laid {laid} of 1000 pipes\n")
        game.log.flush()
    seconds = time.monotonic() - started
    game.count_only(False)
    game.wait(120)
    corners = (lines[0][0], lines[0][-1], lines[-1][0], lines[-1][-1])
    sample = [game.parts(pos)["wires"] for pos in corners]
    held = all("plug=true" in game.block(*pos) and wires.count("red") == 4 and "blue" in wires
               for pos, wires in zip(corners, sample))
    checks.that(f"perf: 1000 pipes each hold a blocker and five wires (laid by command in {seconds:.0f} s)",
                laid == 1000 and held, sample[0])
    clocks = game.clocks(6)
    game.bc("perf", 200)
    game.wait(205)
    profile = game.bc("perf")
    full = game.bench()
    game.shot("wp08-perf-1000.png")
    hud(game)
    hook = re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)", profile)
    mean_tick = sum(clock["mspt"] for clock in clocks) / len(clocks)
    bare_tick = sum(clock["mspt"] for clock in bare_clocks) / len(bare_clocks)
    worst = max(clock["tick_max_ms"] for clock in clocks)
    load = game.load()
    checks.that(
        f"perf: 1000 pipes with parts in view: frames p50 {full['frame_p50_ms']:.2f} ms, p95 {full['frame_p95_ms']:.2f} ms, "
        f"p99 {full['frame_p99_ms']:.2f} ms, max {full['frame_max_ms']:.2f} ms, {full['avg_fps']:.0f} fps "
        f"(the same pipes bare: p95 {bare['frame_p95_ms']:.2f} ms, {bare['avg_fps']:.0f} fps); server mspt "
        f"{mean_tick:.2f}, worst tick {worst:.1f} ms (bare: {bare_tick:.2f}); load {load}",
        hook is not None and worst < 50 and full["frame_p95_ms"] < 16.7,
        {"frames": full, "bare_frames": bare, "clocks": clocks, "bare_clocks": bare_clocks,
         "profile": profile, "load": load, "laid_seconds": round(seconds)})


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
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp08"))
    parser.add_argument("--only", default=",".join(PARTS), help="the parts to run")
    parser.add_argument("--skip-reenter", action="store_true", help="without the quit-and-reopen of save")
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
            if part == "save":
                save(game, checks, not args.skip_reenter)
            else:
                {"plugs": plugs, "collide": collide, "wires": wires, "redstone": redstone, "perf": perf}[part](game, checks)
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
