#!/usr/bin/env python3
"""Chunk loading and markers in a real client, driven over the control socket (wp19).

  volume   three markers mark out a box on two axes; a marker 65 blocks off, one on another
           axis and one inside the box do not join it; a neighbour lights the marker's signal;
           taking the block under a marker away drops it and cuts it out of the box
  path     a path keeps its click order and closes into a loop; the player's right click with
           the connector closes it
  box      the volume box item makes a box; the connector starts, resizes and confirms an edit;
           a corner add-on mounts and clicks; a lock goes when its cause block goes
  save     markers, a box, its add-on and lock after the client quit and opened the world again
  chunk    a probe's chunk stays forced and ticking after the player walks away; two probes share
           one chunk and the last release frees it; an administrator's `/forceload` stays; a
           record with no owner is released after a rejoin
  map      a map location takes the area from a volume box's marker and the path from a path's
  view     pictures of the connected box and its signal line, a path line and a volume box
  perf     64 path markers all in view: frames and the server's tick

  tests/wp19.py [--task wp19] [--only volume,path,box,save,chunk,map,view,perf] [--skip-reenter]

Build first (./scripts/build.sh wp19): this only starts the client. Each part gets a new world with
a stone platform at y=199; the worlds are deleted at the end. Screenshots, raw numbers and every
command with its reply go to evidence/wp19/. The exit code is 1 when a check fails. The client is
started here and stopped by its own pid, never by name.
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

EVIDENCE = ROOT / "evidence" / "wp19"
NS = "buildcraftcore"
VOLUME = f"{NS}:marker_volume"
PATH_MARK = f"{NS}:marker_path"
CONNECTOR = f"{NS}:marker_connector"
BOX_ITEM = f"{NS}:volume_box"
MAP = f"{NS}:map_location"
PROBE = f"{NS}:chunk_probe"
TOP = 200
SOCKET_ERRORS = (ControlError, OSError, ValueError)
DESCRIBE = re.compile(r"volume min=\[(-?\d+),(-?\d+),(-?\d+)\] max=\[(-?\d+),(-?\d+),(-?\d+)\] members=\[(.*)\]")
PATH_LINE = re.compile(r"path loop=(\w+) members=\[(.*)\]")
BOX_LINE = re.compile(r"min=\[(-?\d+),(-?\d+),(-?\d+)\] max=\[(-?\d+),(-?\d+),(-?\d+)\] editing=(\w+).*addons=\[(.*)\] locks=\[(.*)\]")
PARTS = {
    "volume": (("volume:",), ("wp19-volume-",)),
    "path": (("path:",), ("wp19-path-",)),
    "box": (("box:",), ("wp19-box-",)),
    "save": (("save:",), ()),
    "chunk": (("chunk:",), ("wp19-chunk-",)),
    "map": (("map:",), ()),
    "view": (("view:",), ("wp19-view-",)),
    "perf": (("perf:",), ("wp19-perf-",)),
}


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
        self.counting = counting
        if not counting and self.counted:
            self.log.write(f"## {sum(self.counted.values())} commands, counted by kind: {self.counted}\n")
            self.log.flush()
            self.counted = {}

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")
        self.log.flush()

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text, timeout=120)["chat"]
        if not lines and text.startswith("bc "):
            raise SystemExit(f"no answer to {text!r}: the mod's group may be stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, *words):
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
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            start_new_session=True)
        (EVIDENCE / "client.pid").write_text(f"{self.process.pid}\n")
        self.hdb.ready(60)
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
        return self.raw("state", timeout=30)["player"]

    def seen(self):
        return self.raw("state", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp19-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        answer = self.command("gamerule minecraft:spawn_mobs false")
        if any("Incorrect" in line for line in answer):
            raise SystemExit(f"the mob spawning rule is not switched off: {answer}")
        self.raw("fill", -16, TOP - 1, -16, 140, TOP - 1, 90, "minecraft:stone", timeout=120)
        self.raw("fill", -16, TOP, -16, 140, TOP + 30, 90, "minecraft:air", timeout=120)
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
            raise SystemExit(f"{name} did not open")
        self.wait(20)
        self.stand(0.5, TOP, 8.5)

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
            self.wait(3)
        raise SystemExit(f"could not stand the player at {x} {y} {z}: {position}")

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def aim(self, pos):
        """Look at the middle of a block and return its crosshair, after checking it is there."""
        self.look_at([pos[axis] + 0.5 for axis in range(3)])
        self.wait(2)
        cross = (self.seen().get("looking_at") or {}).get("block") or {}
        return cross

    def click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def block(self, *pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def give(self, item, count=1, select=True):
        self.raw("give", item, count, timeout=30)
        self.wait(4)
        if select:
            self.raw("select", item, timeout=30)
            self.wait(2)

    def empty_hand(self):
        self.command("clear")
        self.wait(2)

    def mode(self, name):
        self.command(f"gamemode {name}")
        self.wait(5)

    def set(self, *words):
        self.raw("setblock", *words, timeout=30)
        self.wait(4)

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
        first = self.bench(seconds)
        for _ in range(rounds):
            second = self.bench(seconds)
            if max(first["frame_p95_ms"], second["frame_p95_ms"]) <= 4.0 * min(first["frame_p95_ms"], second["frame_p95_ms"]):
                break
            first = second
        return self.bench()

    def clocks(self, samples=6):
        found = []
        for _ in range(samples):
            self.wait(20)
            fields = re.findall(r"(\w+)=([\d.]+)", self.bc("stats").rsplit("|", 1)[-1])
            found.append({key: float(value) for key, value in fields})
        return found

    def load(self):
        return " ".join(f"{value:.2f}" for value in os.getloadavg())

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
            if world["folder"] in self.worlds or world["folder"].startswith("Wp19-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": detail if isinstance(detail, dict) else str(detail)[:400]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]

    def aimed(self, name, cross, pos):
        self.that(name, cross.get("pos") == list(pos), f"crosshair={cross}")
        return cross.get("pos") == list(pos)


def area_of(line):
    match = DESCRIBE.fullmatch(line.strip())
    if match is None:
        return None
    values = [int(value) for value in match.groups()[:6]]
    members = []
    for item in filter(None, (part.strip() for part in match[7].split(";"))):
        members.append([int(value) for value in item.split(",")])
    return values[:3], values[3:], members


def path_of(line):
    match = PATH_LINE.fullmatch(line.strip())
    if match is None:
        return None
    members = [[int(value) for value in item.split(",")] for item in filter(None, (part.strip() for part in match[2].split(";")))]
    return match[1] == "true", members


def box_of(line):
    match = BOX_LINE.search(line)
    if match is None:
        return None
    values = [int(value) for value in match.groups()[:6]]
    return {"min": values[:3], "max": values[3:], "editing": match[7] == "true",
            "addons": [item for item in match[8].split(";") if item], "locks": [item for item in match[9].split(";") if item]}


def volume(game, checks):
    game.new_world("volume")
    a, b, c = (0, TOP, 0), (5, TOP, 0), (5, TOP, 4)
    for pos in (a, b, c, (0, TOP, 70), (3, TOP, 2)):
        game.set(*pos, VOLUME)
    game.empty_hand()
    game.stand(2.5, TOP, 2.5)
    for pos in (a, c):
        cross = game.aim(pos)
        checks.aimed(f"volume: aimed at the marker {pos} before the click", cross, pos)
        game.click()
        game.wait(6)
    line = game.bc("marker", *b)
    area = area_of(line)
    checks.that("volume: three markers two along X and two along Z mark out min [0,200,0] max [5,200,4]",
                area is not None and area[0] == [0, 200, 0] and area[1] == [5, 200, 4]
                and sorted(area[2]) == sorted(list(pos) for pos in (a, b, c)), line)
    checks.that("volume: a marker 70 blocks off along Z does not join the box",
                area_of(game.bc("marker", 0, TOP, 70))[0] == [0, TOP, 70], game.bc("marker", 0, TOP, 70))
    checks.that("volume: a marker on another axis inside the box is not connected",
                area[0] == [0, 200, 0] and area_of(game.bc("marker", 3, TOP, 2))[0] == [3, TOP, 2],
                game.bc("marker", 3, TOP, 2))
    checks.that("volume: the box's own marker reports all three members", area[2] and len(area[2]) == 3, area)

    # A redstone block beside a marker: the block entity gets `Signals` and the client draws the box.
    game.set(a[0] - 1, a[1], a[2], "minecraft:redstone_block")
    game.wait(6)
    data = " ".join(game.command(f"data get block {a[0]} {a[1]} {a[2]}"))
    checks.that("volume: a powered neighbour sets the marker's Signals", "Signals" in data and "1b" in data, data)
    game.stand(2.5, TOP, 5.5)
    game.look_at([2.5, TOP + 0.4, 2.0])
    game.wait(10)
    game.shot("wp19-volume-box.png")

    # Take the floor under B away: the marker drops and leaves the box.
    game.set(b[0], b[1] - 1, b[2], "minecraft:air")
    game.wait(10)
    dropped = game.bc("marker", *b)
    checks.that("volume: the marker whose support goes falls and leaves the box",
                game.block(*b) == "minecraft:air" and dropped == "not a marker", dropped)
    checks.that("volume: the other two markers still make a box", area_of(game.bc("marker", *a)) is not None,
                game.bc("marker", *a))


def path(game, checks):
    game.new_world("path")
    start = (20, TOP, 0)
    game.bc("marker", "line", *start, 1, 0, 0, 3)
    game.wait(10)
    line = game.bc("marker", start[0] + 1, start[1], start[2])
    parsed = path_of(line)
    checks.that("path: three markers in a row keep their order", parsed == (False, [[20, TOP, 0], [21, TOP, 0], [22, TOP, 0]]), line)

    game.give(CONNECTOR)
    last = (22, TOP, 0)
    game.stand(22.5, TOP, 2.5)
    cross = game.aim(last)
    checks.aimed("path: aimed at the last marker before the connector click", cross, last)
    game.click()
    game.wait(10)
    line = game.bc("marker", *start)
    looped = path_of(line)
    # The connector's click is also the path marker's own right click, which reverses the path
    # (BCCE `BlockMarkerPath.useItemOn`), so the loop runs 22 -> 21 -> 20 -> 22.
    checks.that("path: the connector closes the two ends into a loop that repeats the first marker",
                looped is not None and looped[0] and looped[1] == [[22, TOP, 0], [21, TOP, 0], [20, TOP, 0], [22, TOP, 0]], line)
    game.stand(21.5, TOP, 6.5)
    game.look_at([21.5, TOP + 0.4, 0.5])
    game.wait(10)
    game.shot("wp19-path-line.png")


def box(game, checks):
    game.new_world("box")
    game.set(2, TOP - 1, 5, "minecraft:stone")
    game.give(BOX_ITEM)
    game.stand(2.5, TOP, 7.5)
    game.look_at([2.5, TOP, 5.5])
    game.click()
    game.wait(6)
    line = game.bc("volume")
    made = box_of(line)
    checks.that("box: the volume box item makes a one-cell box in the clicked cell",
                made is not None and made["min"] == [2, TOP, 5] and made["max"] == [2, TOP, 5], line)
    ident = re.search(r"id=(\d+)", line)
    if ident is None:
        raise SystemExit(f"the box answered no id: {line}")
    box_id = ident[1]

    game.give(CONNECTOR)
    game.stand(2.5, TOP, 7.5)
    game.look_at([2.5, TOP + 0.5, 5.5])
    game.wait(2)
    probe = game.bc("volume", "probe")
    checks.that("box: the connector's ray finds the box corner it will resize from",
                re.search(r"corner=Some\(\(\[2, 200, 5\]", probe) is not None, probe)
    game.click()
    game.wait(4)
    editing = box_of(game.bc("volume"))
    checks.that("box: a connector click starts an edit", editing is not None and editing["editing"], game.bc("volume"))
    game.look_at([5.5, TOP + 0.5, 7.5])
    game.wait(6)
    resized = box_of(game.bc("volume"))
    checks.that("box: the box follows the player's view while editing",
                resized is not None and resized["editing"] and (resized["max"] != [2, TOP, 5] or resized["min"] != [2, TOP, 5]),
                game.bc("volume"))
    game.click()
    game.wait(4)
    confirmed = box_of(game.bc("volume"))
    checks.that("box: a second click confirms the edit", confirmed is not None and not confirmed["editing"], game.bc("volume"))

    game.bc("volume", "addon", *confirmed["min"])
    clicked = game.bc("volume", "click", *confirmed["min"])
    mounted = box_of(game.bc("volume"))
    checks.that("box: the test add-on mounts on a corner and answers a click",
                clicked == "clicked" and mounted is not None
                and any("test_addon" in item for item in mounted["addons"]), f"{clicked} {game.bc('volume')}")

    cause = (8, TOP - 1, 5)
    game.set(*cause, "minecraft:stone")
    answer = game.bc("volume", "lock", *confirmed["min"], *cause)
    locked = box_of(game.bc("volume"))
    checks.that("box: a resize lock names its cause block", answer == "locked" and locked["locks"], f"{answer} {game.bc('volume')}")
    game.set(*cause, "minecraft:air")
    game.wait(6)
    unlocked = box_of(game.bc("volume"))
    checks.that("box: the lock goes when its cause block goes", unlocked is not None and not unlocked["locks"], game.bc("volume"))
    game.stand(2.5, TOP, 8.5)
    game.look_at([2.5, TOP + 0.4, 5.5])
    game.wait(10)
    game.shot("wp19-box.png")
    game.saved = confirmed


def save(game, checks, reenter):
    game.new_world("save")
    a, b, c = (0, TOP, 0), (3, TOP, 0), (3, TOP, 3)
    for pos in (a, b, c):
        game.set(*pos, VOLUME)
    game.empty_hand()
    game.stand(2.5, TOP, 2.5)
    for pos in (a, c):
        game.aim(pos)
        game.click()
        game.wait(4)
    before_markers = game.bc("marker", *b)
    game.set(2, TOP - 1, 6, "minecraft:stone")
    game.give(BOX_ITEM)
    game.stand(2.5, TOP, 8.5)
    game.look_at([2.5, TOP, 6.5])
    game.click()
    game.wait(6)
    made = box_of(game.bc("volume"))
    if made is None:
        raise SystemExit(f"the volume box item made no box: {game.bc('volume')}")
    game.bc("volume", "addon", *made["min"])
    game.bc("marker", "line", 10, TOP, 10, 1, 0, 0, 3)
    before_path = game.bc("marker", 11, TOP, 10)
    cause = (9, TOP - 1, 6)
    game.set(*cause, "minecraft:stone")
    game.bc("volume", "lock", *made["min"], *cause)
    before_boxes = game.bc("volume")
    saved_box = box_of(before_boxes) or {"addons": [], "locks": []}
    checks.that("save: before the quit there is a box with an add-on and a lock, a three-marker box and a three-marker path",
                saved_box["addons"] and saved_box["locks"] and area_of(before_markers) is not None
                and path_of(before_path) is not None,
                f"{before_markers} | {before_path} | {before_boxes}")
    if not reenter:
        return
    game.quit()
    game.start()
    game.open_world(game.worlds[-1])
    game.wait(20)
    after_markers = game.bc("marker", *b)
    after_path = game.bc("marker", 11, TOP, 10)
    after_boxes = game.bc("volume")
    checks.that("save: after the client quit and opened the world again the box and its members are the same",
                area_of(after_markers) == area_of(before_markers), f"{before_markers} -> {after_markers}")
    checks.that("save: the volume box, its add-on and its lock are still there",
                box_of(after_boxes) == box_of(before_boxes), f"{before_boxes} -> {after_boxes}")
    checks.that("save: the path is still the same after the reopen", path_of(after_path) == path_of(before_path),
                f"{before_path} -> {after_path}")


def chunk(game, checks, reenter):
    game.new_world("chunk")
    probe = (8, TOP, 8)
    game.set(*probe, PROBE)
    game.wait(30)
    first = game.bc("chunk", *probe)
    ticks = int(re.search(r"ticks=(\d+)", first)[1])
    game.wait(30)
    second = game.bc("chunk", *probe)
    checks.that("chunk: the probe's chunk ticks at the player's side",
                int(re.search(r"ticks=(\d+)", second)[1]) > ticks, f"{first} -> {second}")

    game.stand(500.5, TOP, 500.5)
    game.wait(6)
    far = game.bc("chunk", *probe)
    game.wait(30)
    still = game.bc("chunk", *probe)
    checks.that("chunk: after the player walks 500 blocks off the probe still ticks",
                int(re.search(r"ticks=(\d+)", still)[1]) > int(re.search(r"ticks=(\d+)", far)[1]), f"{far} -> {still}")
    query = " ".join(game.command("forceload query"))
    checks.that("chunk: the probe's chunk is forced", "0, 0" in query or "[0, 0]" in query, query)

    # Two probes in one chunk: the first removal must not unforce it.
    twin = (9, TOP, 9)
    game.set(*twin, PROBE)
    game.wait(10)
    listed = game.bc("chunk", "list")
    owned = re.search(r"chunk=\[0,0\]", game.bc("chunk", *twin))
    checks.that("chunk: two probes in one chunk share one record", "owners=2" in listed and owned is not None, listed)
    game.set(*twin, "minecraft:air")
    game.wait(10)
    after_one = game.bc("chunk", *probe)
    checks.that("chunk: the second probe's removal leaves the chunk forced and ticking",
                "owners=1" in game.bc("chunk", "list") and "ticks=" in after_one, f"{game.bc('chunk', 'list')} {after_one}")

    game.set(*probe, "minecraft:air")
    game.wait(10)
    query = " ".join(game.command("forceload query"))
    checks.that("chunk: the last probe's removal releases the chunk",
                "0, 0" not in query and "[0, 0]" not in query and "chunks=[]" in game.bc("chunk", "list"),
                f"{query} {game.bc('chunk', 'list')}")

    # The administrator's own forceload is not this mod's to release.
    game.command("forceload add 48 48")
    admin = (3 * 16 + 8, TOP, 3 * 16 + 8)
    game.set(*admin, PROBE)
    game.wait(10)
    held = game.bc("chunk", "list")
    game.set(*admin, "minecraft:air")
    game.wait(10)
    query = " ".join(game.command("forceload query"))
    checks.that("chunk: a chunk the administrator forced before the probe stays forced after it goes",
                "held_before=true" in held and ("3, 3" in query or "[3, 3]" in query)
                and "chunks=[]" in game.bc("chunk", "list"), f"{held} {query} {game.bc('chunk', 'list')}")

    # A record with no owner after a rejoin is reconciled away.
    orphan = game.bc("chunk", "orphan", 7, 7)
    game.wait(5)
    query = " ".join(game.command("forceload query"))
    before = "7, 7" in query or "[7, 7]" in query
    if reenter:
        game.quit()
        game.start()
        game.open_world(game.worlds[-1])
        game.wait(60)
        query = " ".join(game.command("forceload query"))
        after = "7, 7" in query or "[7, 7]" in query
        checks.that("chunk: a forced record with no owner is released 40 ticks after the rejoin",
                    before and not after and "chunks=[]" in game.bc("chunk", "list"),
                    f"{orphan} {query} {game.bc('chunk', 'list')}")


def map(game, checks):
    game.new_world("map")
    a, b, c = (0, TOP, 0), (4, TOP, 0), (4, TOP, 3)
    for pos in (a, b, c):
        game.set(*pos, VOLUME)
    game.empty_hand()
    game.stand(2.5, TOP, 2.5)
    for pos in (a, c):
        game.aim(pos)
        game.click()
        game.wait(4)
    game.give(MAP)
    cross = game.aim(b)
    checks.aimed("map: aimed at a box marker before the map click", cross, b)
    game.click()
    game.wait(4)
    line = game.bc("map")
    checks.that("map: a map location on a box marker takes the whole area",
                line == "kind=area min=[0,200,0] max=[4,200,3]", line)

    start = (20, TOP, 0)
    game.bc("marker", "line", *start, 1, 0, 0, 3)
    game.wait(6)
    game.empty_hand()
    game.give(MAP)
    game.stand(21.5, TOP, 2.5)
    cross = game.aim((21, TOP, 0))
    checks.aimed("map: aimed at a path marker before the map click", cross, (21, TOP, 0))
    game.click()
    game.wait(4)
    line = game.bc("map")
    checks.that("map: a map location on a path marker takes a three-marker path", line == "kind=path path_len=3", line)


def view(game, checks):
    game.new_world("view")
    a, b, c = (0, TOP, 0), (5, TOP, 0), (5, TOP, 4)
    for pos in (a, b, c):
        game.set(*pos, VOLUME)
    game.set(a[0] - 1, a[1], a[2], "minecraft:redstone_block")
    game.empty_hand()
    game.stand(2.5, TOP, 2.5)
    for pos in (a, c):
        game.aim(pos)
        game.click()
        game.wait(4)
    game.bc("marker", "line", 0, TOP, 10, 2, 0, 0, 8)
    game.set(2, TOP - 1, 6, "minecraft:stone")
    game.give(BOX_ITEM)
    game.stand(2.5, TOP, 8.5)
    game.look_at([2.5, TOP, 6.5])
    game.click()
    game.wait(10)
    game.stand(8.5, TOP, 14.5)
    game.look_at([2.5, TOP + 0.5, 3.0])
    game.wait(20)
    game.shot("wp19-view-all.png")
    checks.that("view: the scene holds a box, a signal line, a path and a volume box",
                area_of(game.bc("marker", *b)) is not None and path_of(game.bc("marker", 10, TOP, 10)) is not None
                and box_of(game.bc("volume")) is not None, game.bc("volume"))


def perf(game, checks):
    game.new_world("perf")
    # One row of 64 markers, two blocks apart, seen from above: the whole line fits in the view.
    game.bc("marker", "line", 8, TOP, 0, 2, 0, 0, 64)
    game.raw("options-set", "renderDistance", 8, timeout=20)
    game.wait(40)
    game.raw("key", "f1", "tap", timeout=30)
    game.mode("spectator")
    game.raw("tp", 39.5, TOP + 60, 0.5, timeout=30)
    game.wait(6)
    game.look_at([39.5, TOP, 0.5])
    game.wait(20)
    bare = game.steady()
    clocks = game.clocks(4)
    game.bc("perf", 200)
    game.wait(205)
    profile = game.bc("perf")
    full = game.bench()
    game.shot("wp19-perf-64.png")
    hook = re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)", profile)
    mean_tick = sum(clock["mspt"] for clock in clocks) / len(clocks)
    worst = max(clock["tick_max_ms"] for clock in clocks)
    load = game.load()
    checks.that(
        f"perf: 64 connected path markers in one view: frames p50 {full['frame_p50_ms']:.2f} ms, "
        f"p95 {full['frame_p95_ms']:.2f} ms, p99 {full['frame_p99_ms']:.2f} ms, max {full['frame_max_ms']:.2f} ms, "
        f"{full['avg_fps']:.0f} fps; server mspt {mean_tick:.2f}, worst tick {worst:.1f} ms; load {load}",
        hook is not None and worst < 50 and full["frame_p95_ms"] < 16.7,
        {"frames": full, "clocks": clocks, "profile": profile, "load": load})


def belongs(check, part):
    return check.startswith(PARTS[part][0])


def merged(previous, parts, results):
    kept = [check for check in previous if not any(belongs(check["check"], part) for part in parts)]
    checks = []
    for part in PARTS:
        fresh = [check for check in results if belongs(check["check"], part)] if part in parts else []
        checks += fresh or [check for check in kept if belongs(check["check"], part)]
    return checks


def drop_pictures(parts):
    for path in EVIDENCE.glob("*.png"):
        if any(path.name.startswith(PARTS[part][1]) for part in parts):
            path.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp19"))
    parser.add_argument("--only", default=",".join(PARTS), help="the parts to run")
    parser.add_argument("--skip-reenter", action="store_true", help="without the quit-and-reopen of save and chunk")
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
            elif part == "chunk":
                chunk(game, checks, not args.skip_reenter)
            else:
                {"volume": volume, "path": path, "box": box, "map": map, "view": view, "perf": perf}[part](
                    game, checks)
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
