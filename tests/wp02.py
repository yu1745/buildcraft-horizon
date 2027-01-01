#!/usr/bin/env python3
"""Work package 02 (inventories, transactions and filters) in a real client, driven over the control socket.

  rules       what each side of the test block reaches: the insert-only side, the extract-only
              side, the centre alone, the filtered slots and the phantom ones, and the slot limit
  tx          a move that is undone leaves both ends as they were in each case the task names
              (the destination takes only part, the destination is full, the source runs dry),
              and sixty moves and undone moves between four containers lose and copy nothing
  components  items carrying components (enchantments, a custom name, damage) come back from a
              round trip exactly as they went in
  persist     the client quits and comes back: every container holds what it held
  storage     the fallback routes, each on its own: a storage handler that cannot answer, and
              one that answers by kind but cannot be listed
  craft       what the engine makes of a crafting grid, with its remainders

  tests/wp02.py [--task wp02] [--only rules,tx,components,persist,storage,craft]

The package is built first (./scripts/build.sh wp02). Every part gets a new world with a stone
platform at y=200; the worlds are deleted at the end. Every command with its reply, the raw
numbers and summary.json go to evidence/wp02/. The exit code is 1 when a check fails. The
client is started here and stopped by its own pid, never by name.
"""
import argparse
import json
import os
import random
import re
import signal
import subprocess
import sys
import time
import traceback
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from hdb import ControlError, Hdb, control_socket, game_dir  # noqa: E402

EVIDENCE = ROOT / "evidence" / "wp02"
BLOCK = "buildcraftlib:inv_test"
TOP = 200
PARTS = ("rules", "tx", "components", "persist", "storage", "craft")
SOCKET_ERRORS = (ControlError, OSError, ValueError)
# The kinds of stack the moves carry: the same item with other components is another kind.
KINDS = {
    "apple": "minecraft:apple",
    "sword": "minecraft:diamond_sword[minecraft:damage=5]",
    "stick": 'minecraft:stick[minecraft:custom_name="a stick"]',
    "planks": "minecraft:oak_planks",
}
# Where this run's part of evidence/wp02/client.log begins: set in main.
LOG_FROM = 0


def at(pos):
    return f"{pos[0]} {pos[1]} {pos[2]}"


def compound_end(text, start):
    """The index after the compound (or list) that starts at text[start], quotes and escapes read."""
    depth, index, quote = 0, start, None
    while index < len(text):
        char = text[index]
        if quote:
            if char == "\\":
                index += 2
                continue
            if char == quote:
                quote = None
        elif char in "\"'":
            quote = char
        elif char in "{[":
            depth += 1
        elif char in "}]":
            depth -= 1
            if depth == 0:
                return index + 1
        index += 1
    raise ValueError(f"an unterminated compound at {start}: {text[start:start + 60]!r}")


def parse_dump(line):
    """The entries of a bc inv dump line: (slot, handler or None, the stack's SNBT or None)."""
    body = line[line.index("[") + 1:]
    entries, entry = [], re.compile(r"\s*(\d+)(?:@(\d+)/(\w+))?:")
    index = 0
    while True:
        found = entry.match(body, index)
        if not found:
            break
        index = found.end()
        if body[index] == "-":
            entries.append((int(found.group(1)), found.group(3), None))
            index += 1
        elif body[index] == "{":
            end = compound_end(body, index)
            entries.append((int(found.group(1)), found.group(3), body[index:end]))
            index = end
        else:
            raise ValueError(f"what is this in a dump: {body[index:index + 40]!r}")
    return entries


def tag_value(text):
    """An SNBT value as Python reads it: a number's suffix (b, s, L, f, d) is dropped."""
    if text.startswith("{") or text.startswith("["):
        return json.loads(text)
    if text.startswith('"') or text.startswith("'"):
        return json.loads('"' + text[1:-1].replace('"', '\\"') + '"')
    if text in ("true", "false"):
        return text == "true"
    if text[-1:] in "bsL":
        return int(text[:-1])
    if text[-1:] in "fd":
        return float(text[:-1])
    try:
        return int(text)
    except ValueError:
        return float(text)


def kind_of(snbt):
    """What a stack is, the count apart: its item and every component, as a comparable key."""
    stack = tag_value(snbt)
    rest = {key: value for key, value in stack.items() if key != "count"}
    return json.dumps(rest, sort_keys=True, ensure_ascii=False)


def count_of(snbt):
    return int(tag_value(snbt)["count"])


def totals(entries):
    """How many of each kind the entries hold."""
    held = Counter()
    for _, _, snbt in entries:
        if snbt:
            held[kind_of(snbt)] += count_of(snbt)
    return held


def multiset(entries):
    """Every stack of the entries, the slot it is in apart."""
    return Counter(snbt for _, _, snbt in entries if snbt)



class Game:
    """The task's client: started, driven and stopped here."""

    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None
        self.most = 0

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:4000]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text)["chat"]
        if not lines:
            # No answer at all: the mod's hooks are no longer run (its group was stopped).
            raise SystemExit(f"no answer to {text!r}: the mod's group may have been stopped "
                             f"(see {EVIDENCE / 'client.log'})")
        return lines

    def bc(self, text):
        """A bc command: its one line of answer."""
        lines = self.command(text)
        return lines[-1] if len(lines) == 1 else " | ".join(lines)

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
        """The client's own quit: the world is saved before it goes."""
        if not self.running():
            return
        try:
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(40)
        self.stop()

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(15)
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

    def wait(self, ticks):
        self.raw("wait", ticks, timeout=ticks / 20 + 60)

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp02-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.worlds.append(name)
        self.raw("fill", -8, TOP - 1, -8, 14, TOP - 1, 8, "minecraft:stone", timeout=60)
        self.raw("fill", -8, TOP, -8, 14, TOP + 6, 8, "minecraft:air", timeout=60)
        self.raw("tp", 0.5, TOP, 5.5, timeout=30)
        self.wait(5)
        return name

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=60)
        self.hdb.loaded(300)
        self.wait(10)
        self.raw("tp", 0.5, TOP, 5.5, timeout=30)
        self.wait(5)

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
            # A run that was cut short leaves its worlds behind; every Wp02- is a test's.
            if world["folder"] in self.worlds or world["folder"].startswith("Wp02-"):
                self.raw("world-delete", world["folder"], "--confirm", timeout=120)

    def place(self, pos, block):
        self.command(f"setblock {at(pos)} {block}")

    def dump(self, pos):
        """The line bc inv dump answers for the block at pos."""
        return self.bc(f"bc inv dump {at(pos)}")

    def entries(self, pos):
        return parse_dump(self.dump(pos))

    def put(self, pos, slot, item, count=1):
        return self.bc(f"bc inv put {at(pos)} {slot} {item} {count}")

    def fill(self, pos, side, item, count):
        return self.bc(f"bc inv fill {at(pos)} {side} {item} {count}")

    def move(self, src, src_side, dst, dst_side, most, mode="auto", kind=None, undo=False):
        text = f"bc inv {'abort' if undo else 'move'} {at(src)} {src_side} {at(dst)} {dst_side} {most} {mode}"
        if kind:
            text += f" {KINDS[kind]}"
        line = self.bc(text)
        answer = moved_of(line)
        if answer:
            # The most calls into the host one move made: a callback has about a hundred
            # milliseconds for all of them together (docs/architecture.md 3.13).
            self.most = max(self.most, answer["crossings"])
        return line


class Checks:
    def __init__(self, game):
        self.game, self.results = game, []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:400]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def by_slot(entries):
    return {slot: snbt for slot, _, snbt in entries}


def held_in(entries):
    return sum(count_of(snbt) for _, _, snbt in entries if snbt)


def moved_of(line):
    found = re.search(r"moved=(\d+) route=(\w+) fell_back=(true|false) committed=(true|false)(?: crossings=(\d+))?", line)
    if not found:
        return None
    return {"moved": int(found.group(1)), "route": found.group(2),
            "fell_back": found.group(3) == "true", "committed": found.group(4) == "true",
            "crossings": int(found.group(5) or 0)}


def rules(game, checks):
    """What each side of the test block reaches."""
    game.new_world("rules")
    chest = (10, TOP, 0)
    game.place(chest, "minecraft:chest")
    own = (0, TOP, 0)
    game.place(own, BLOCK)
    game.wait(20)
    line = game.dump(own)
    handlers = [entry[1] for entry in parse_dump(line)]
    checks.that("rules: the block shows twelve slots in six handlers",
                "own slots=12 present=12" in line
                and handlers == ["in"] * 3 + ["out"] * 3 + ["fuel", "ghost", "filtered", "filtered", "filter", "filter"],
                line)

    # The insert-only side: three slots of 16, and nothing comes out of it.
    side = (2, TOP, 0)
    game.place(side, BLOCK)
    game.wait(5)
    line = game.fill(side, "down", KINDS["apple"], 60)
    checks.that("rules: the insert side takes 48 of 60 apples (three slots of 16) and no more", "went=48 left=12" in line, line)
    line = game.move(side, "down", chest, "center", 64)
    checks.that("rules: nothing comes out of the insert-only side", "moved=0" in line, line)
    checks.that("rules: and it still holds its 48 apples", held_in(game.entries(side)) == 48, game.dump(side))

    # The extract-only side: it gives, and takes nothing.
    giver = (4, TOP, 0)
    game.place(giver, BLOCK)
    game.wait(5)
    game.put(giver, 3, KINDS["apple"], 5)
    line = game.fill(giver, "down", KINDS["apple"], 60)
    checks.that("rules: the extract-only slots take nothing: the 60 apples fill the three insert slots instead",
                "went=48 left=12" in line, line)
    slots = by_slot(game.entries(giver))
    checks.that("rules: the five apples put into an extract-only slot are still there",
                slots[3] is not None and count_of(slots[3]) == 5, slots)
    line = game.move(giver, "down", chest, "center", 64)
    checks.that("rules: the side gives the 5 apples of the extract-only slot, and none of the 48", "moved=5" in line, line)
    slots = by_slot(game.entries(giver))
    checks.that("rules: the extract-only slot is empty now, the insert ones still hold 48",
                slots[3] is None and held_in(game.entries(giver)) == 48, slots)

    # The centre: the fuel slot, and the phantom slots it cannot take from.
    centre = (6, TOP, 0)
    game.place(centre, BLOCK)
    game.wait(5)
    # The fuel slot of this block takes anything: it has no fuel filter of its own.
    line = game.fill(centre, "center", KINDS["apple"], 5)
    slots = by_slot(game.entries(centre))
    checks.that("rules: the centre reaches the fuel slot alone: the five apples go into it and nowhere else",
                "went=5 left=0" in line and slots[6] is not None and count_of(slots[6]) == 5
                and all(slots[slot] is None for slot in range(12) if slot != 6), (line, slots))
    game.bc(f"bc inv empty {at(centre)}")
    game.put(centre, 6, "minecraft:coal", 3)
    line = game.fill(centre, "center", "minecraft:coal", 5)
    checks.that("rules: coal goes into the fuel slot, on top of the three there (5 of 5)", "went=5" in line, line)
    game.put(centre, 7, "minecraft:diamond", 1)
    game.put(centre, 0, KINDS["apple"], 9)
    line = game.move(centre, "center", chest, "center", 64)
    checks.that("rules: the centre gives the 8 coal and nothing else", "moved=8" in line, line)
    slots = by_slot(game.entries(centre))
    checks.that("rules: the phantom slot still holds its diamond and the insert slot its nine apples",
                slots[7] is not None and slots[0] is not None and count_of(slots[0]) == 9, slots)
    line = game.bc(f"bc inv empty {at(centre)}")
    checks.that("rules: emptying takes every slot, the phantom ones included",
                "emptied slots=12" in line and not multiset(game.entries(centre)), line)

    # The filtered slots: only what the filter slots hold.
    filtered = (8, TOP, 0)
    game.place(filtered, BLOCK)
    game.wait(5)
    game.fill(filtered, "down", KINDS["apple"], 48)
    line = game.fill(filtered, "down", KINDS["apple"], 10)
    checks.that("rules: with the insert slots full and no filter set, the filtered slots take nothing", "went=0" in line, line)
    game.put(filtered, 10, KINDS["apple"], 1)
    game.put(filtered, 11, KINDS["sword"], 1)
    line = game.fill(filtered, "down", KINDS["apple"], 10)
    checks.that("rules: an apple in a filter slot lets ten apples in", "went=10" in line, line)
    line = game.fill(filtered, "down", KINDS["sword"], 1)
    checks.that("rules: a sword in the other filter slot lets one sword in", "went=1" in line, line)
    line = game.fill(filtered, "down", KINDS["stick"], 5)
    checks.that("rules: a stick, which no filter slot holds, does not go in", "went=0" in line, line)
    slots = by_slot(game.entries(filtered))
    checks.that("rules: the two filtered slots hold the apple and the sword, the filter slots what they were given",
                all(slots[slot] is not None for slot in (8, 9, 10, 11)), slots)
    line = game.move(filtered, "down", chest, "center", 64)
    slots = by_slot(game.entries(filtered))
    checks.that("rules: the side gives all it can reach: the ten filtered apples and the sword (11), "
                "and none of the 48 in the insert-only slots",
                "moved=11" in line and slots[8] is None and slots[9] is None
                and sum(count_of(slots[slot]) for slot in (0, 1, 2)) == 48
                and all(slots[slot] is not None for slot in (10, 11)), (line, slots))


def tx(game, checks):
    """A move that is undone leaves both ends as they were, and no move loses or copies an item."""
    game.new_world("tx")
    a, b, chest, hopper = (0, TOP, 0), (3, TOP, 0), (6, TOP, 0), (9, TOP, 0)
    game.place(a, BLOCK)
    game.place(b, BLOCK)
    game.place(chest, "minecraft:chest")
    game.place(hopper, "minecraft:hopper")
    game.wait(20)
    places = {"a": a, "b": b, "chest": chest, "hopper": hopper}

    def state():
        return {name: game.entries(pos) for name, pos in places.items()}

    def whole(of):
        return sum(held_in(entries) for entries in of.values())

    # What each kind is, as the dump tells it: for the per-kind checks of the sequence below.
    keys = {}
    # One of each: a sword stacks to one, and the game refuses to write two of it into a slot.
    for slot, kind in enumerate(KINDS):
        game.put(b, slot, KINDS[kind], 1)
    for slot, kind in enumerate(KINDS):
        keys[kind] = kind_of(by_slot(game.entries(b))[slot])
    game.bc(f"bc inv empty {at(b)}")
    game.fill(chest, "center", KINDS["apple"], 40)

    # 1. The destination takes only part.
    line = game.fill(a, "down", KINDS["apple"], 40)
    checks.that("tx: the block's insert side holds 40 apples with room for 8 more", "went=40 left=0" in line, line)
    # The undone move comes first: the committed one fills the destination, and a second move
    # into a full destination has nothing to take.
    before = state()
    line = game.move(chest, "center", a, "down", 40, undo=True)
    after = state()
    answer = moved_of(line)
    checks.that("tx: the destination takes only part, and the move undone: of 40 apples asked for, 8 are taken and nothing is committed",
                answer is not None and answer["moved"] == 8 and not answer["committed"], line)
    checks.that("tx: and every slot of both ends is exactly as it was", after == before, (before, after))
    before = state()
    line = game.move(chest, "center", a, "down", 40)
    after = state()
    answer = moved_of(line)
    checks.that("tx: the same move committed: 8 move and the move commits",
                answer is not None and answer["moved"] == 8 and answer["committed"], line)
    checks.that("tx: and the two ends hold what they should: 32 in the chest, 48 in the block",
                held_in(after["chest"]) == 32 and held_in(after["a"]) == 48 and whole(after) == whole(before),
                (after, whole(before), whole(after)))

    # 2. The destination is full.
    line = game.fill(a, "down", KINDS["apple"], 20)
    checks.that("tx: the destination is full: 20 more apples do not go in", "went=0 left=20" in line, line)
    before = state()
    line = game.move(chest, "center", a, "down", 40)
    undone = game.move(chest, "center", a, "down", 40, undo=True)
    after = state()
    checks.that("tx: a move into a full destination moves nothing, committed or undone, and nothing changes",
                "moved=0" in line and "moved=0" in undone and after == before, (line, undone, before, after))

    # 3. The source runs dry.
    game.put(b, 3, KINDS["planks"], 5)
    before = state()
    line = game.move(b, "down", chest, "center", 40)
    after = state()
    answer = moved_of(line)
    checks.that("tx: the source runs dry before the 40 asked for: it gives its 5 planks",
                answer is not None and answer["moved"] == 5 and answer["committed"], line)
    checks.that("tx: and nothing is lost or copied: the chest holds 5 more planks, the block none",
                held_in(after["chest"]) == held_in(before["chest"]) + 5 and not multiset(after["b"])
                and whole(after) == whole(before), (before, after))
    game.put(b, 3, KINDS["planks"], 5)
    before = state()
    line = game.move(b, "down", chest, "center", 40, undo=True)
    after = state()
    answer = moved_of(line)
    checks.that("tx: the same move undone reports the 5 and leaves the block and the chest as they were",
                answer is not None and answer["moved"] == 5 and not answer["committed"] and after == before,
                (line, before, after))
    for slot, kind, count in ((3, "sword", 1), (4, "stick", 1), (5, "planks", 3)):
        game.put(b, slot, KINDS[kind], count)
    before = state()
    line = game.move(b, "down", chest, "center", 40, undo=True)
    after = state()
    answer = moved_of(line)
    checks.that("tx: a source of three kinds that runs dry as the kinds run out: undone, all five stay",
                answer is not None and answer["moved"] == 5 and after == before, (line, before, after))
    line = game.move(b, "down", chest, "center", 40)
    after = state()
    checks.that("tx: and committed, the chest has all five and the block nothing",
                moved_of(line)["moved"] == 5 and held_in(after["chest"]) == held_in(before["chest"]) + 5
                and not multiset(after["b"]) and whole(after) == whole(before), (line, before, after))

    # 4. Sixty moves and undone moves between the four containers, in every mode.
    rng = random.Random(20260202)
    ends = [("a", a, ["down", "up", "center"]), ("b", b, ["down", "up", "center"]),
            ("chest", chest, ["center"]), ("hopper", hopper, ["center"])]
    problems, committed, undone, moved_total, routes = [], 0, 0, 0, Counter()
    for step in range(60):
        (src_name, src, src_sides), (dst_name, dst, dst_sides) = rng.sample(ends, 2)
        src_side, dst_side = rng.choice(src_sides), rng.choice(dst_sides)
        most = rng.choice([1, 3, 7, 16, 64])
        mode = rng.choice(["auto", "items", "storage"])
        kind = rng.choice([None, *KINDS])
        undo = rng.random() < 0.5
        # The two ends are read every step; all four every tenth step, for the whole.
        watched = places if step % 10 == 9 else {src_name: src, dst_name: dst}
        before = {name: game.entries(pos) for name, pos in watched.items()}
        line = game.move(src, src_side, dst, dst_side, most, mode, kind, undo)
        after = {name: game.entries(pos) for name, pos in watched.items()}
        answer = moved_of(line)
        what = (f"step {step}: {'abort' if undo else 'move'} {src_name}.{src_side} -> {dst_name}.{dst_side} "
                f"max {most} {mode} {kind}: {line}")
        if answer is None:
            problems.append(what + " (the answer has no moved=)")
            continue
        routes[answer["route"]] += 1
        if undo:
            undone += 1
            if after != before:
                problems.append(what + " (an undone move changed a slot)")
            continue
        committed += 1
        moved_total += answer["moved"]
        if whole(after) != whole(before):
            problems.append(what + " (the total changed)")
            continue
        src_before, src_after = totals(before[src_name]), totals(after[src_name])
        dst_before, dst_after = totals(before[dst_name]), totals(after[dst_name])
        taken = sum(src_before.values()) - sum(src_after.values())
        given = sum(dst_after.values()) - sum(dst_before.values())
        if taken != answer["moved"] or given != answer["moved"]:
            problems.append(what + f" (the source gave {taken} and the destination got {given})")
        elif kind:
            other = lambda held: sum(count for key, count in held.items() if key != keys[kind])
            if other(src_before) != other(src_after) or other(dst_before) != other(dst_after):
                problems.append(what + " (something other than the kind asked for moved)")
    checks.that(f"tx: 60 moves and undone moves between the block, the chest and the hopper lost and copied nothing "
                f"({committed} committed and {undone} undone, {moved_total} items moved, routes {dict(routes)})",
                not problems and committed + undone == 60, problems[:4])
    checks.that(f"tx: no move of the sequence made more than 300 calls into the host (the most was {game.most})",
                game.most <= 300, game.most)

COMPONENTS = {
    "worn sword": "minecraft:diamond_sword[minecraft:damage=5]",
    "named stick": 'minecraft:stick[minecraft:custom_name="a stick"]',
    "enchanted worn sword": 'minecraft:diamond_sword[minecraft:enchantments={"minecraft:sharpness":3},minecraft:damage=5]',
}


def components(game, checks):
    """Items carrying components come back from a round trip exactly as they went in."""
    game.new_world("components")
    a, chest, other = (0, TOP, 0), (3, TOP, 0), (6, TOP, 0)
    game.place(a, BLOCK)
    game.place(chest, "minecraft:chest")
    game.place(other, BLOCK)
    game.wait(20)

    def load():
        game.bc(f"bc inv empty {at(a)}")
        game.bc(f"bc inv empty {at(chest)}")
        # The extract-only slots, so that the block can give them; they come back into the
        # insert-only ones.
        for slot, item in enumerate(COMPONENTS.values(), start=3):
            game.put(a, slot, item, 1)
        return multiset(game.entries(a))

    start = load()
    checks.that("components: the block holds a worn sword, a renamed stick and an enchanted worn sword, as the dump tells them",
                len(start) == 3 and any("minecraft:damage" in snbt for snbt in start)
                and any("custom_name" in snbt for snbt in start) and any("enchantments" in snbt for snbt in start), start)
    line = game.bc(f"bc inv filters {at(a)}")
    checks.that("components: the game says the two swords have taken 5 damage and the stick none",
                line.count("damage=Some(5)") == 2 and "damage=None" in line, line)

    for mode in ("auto", "items", "storage"):
        load()
        line = game.move(a, "down", chest, "center", 10, mode)
        answer = moved_of(line)
        checks.that(f"components: all three go to the chest through {mode}",
                    answer is not None and answer["moved"] == 3 and answer["committed"], line)
        checks.that(f"components: and the chest holds them exactly as they were ({mode})",
                    multiset(game.entries(chest)) == start, (game.dump(chest), start))
        line = game.move(chest, "center", a, "down", 10, mode)
        answer = moved_of(line)
        checks.that(f"components: all three come back to the block through {mode}",
                    answer is not None and answer["moved"] == 3 and answer["committed"], line)
        checks.that(f"components: with every component as it was: damage, name and enchantment ({mode})",
                    multiset(game.entries(a)) == start, (game.dump(a), start))

        load()
        before = (game.entries(a), game.entries(chest))
        line = game.move(a, "down", chest, "center", 10, mode, undo=True)
        answer = moved_of(line)
        after = (game.entries(a), game.entries(chest))
        checks.that(f"components: the same move undone through {mode} changes nothing",
                    answer is not None and answer["moved"] == 3 and not answer["committed"] and after == before,
                    (line, before, after))

    # A renamed stack is not the plain one: the filter slots and the moves tell them apart.
    named = [snbt for snbt in start if "custom_name" in snbt]
    game.fill(other, "down", "minecraft:stick", 48)
    game.put(other, 10, "minecraft:stick", 1)
    line = game.fill(other, "down", KINDS["stick"], 1)
    checks.that("components: a renamed stick is not the plain stick the filter slot holds", "went=0" in line, line)
    game.put(other, 11, KINDS["stick"], 1)
    line = game.fill(other, "down", KINDS["stick"], 1)
    checks.that("components: and goes in once a filter slot holds a renamed stick", "went=1" in line, line)
    line = game.move(other, "down", chest, "center", 1, "auto", "stick")
    answer = moved_of(line)
    checks.that("components: a move that asks for the renamed stick takes exactly that one",
                answer is not None and answer["moved"] == 1 and multiset(game.entries(chest)) == Counter(named),
                (line, game.dump(chest)))


def persist(game, checks):
    """The client quits and comes back: every container holds what it held."""
    name = game.new_world("persist")
    a, b, chest, hopper = (0, TOP, 0), (3, TOP, 0), (6, TOP, 0), (9, TOP, 0)
    game.place(a, BLOCK)
    game.place(b, BLOCK)
    game.place(chest, "minecraft:chest")
    game.place(hopper, "minecraft:hopper")
    game.wait(20)
    game.put(a, 0, KINDS["apple"], 20)
    game.put(a, 1, KINDS["sword"], 1)
    game.put(a, 2, KINDS["stick"], 1)
    game.put(a, 3, KINDS["planks"], 64)
    game.put(a, 4, COMPONENTS["enchanted worn sword"], 1)
    game.put(a, 6, "minecraft:coal", 7)
    game.put(a, 7, "minecraft:diamond", 1)
    game.put(a, 8, KINDS["apple"], 5)
    game.put(a, 10, KINDS["apple"], 1)
    game.put(a, 11, KINDS["sword"], 1)
    game.fill(b, "down", KINDS["apple"], 30)
    game.fill(chest, "center", KINDS["planks"], 40)
    game.fill(chest, "center", KINDS["sword"], 2)
    game.fill(hopper, "center", KINDS["apple"], 5)
    game.wait(20)
    places = {"block a": a, "block b": b, "chest": chest, "hopper": hopper}
    before = {label: game.entries(pos) for label, pos in places.items()}
    game.quit()
    game.start()
    game.open_world(name)
    game.wait(40)
    after = {label: game.entries(pos) for label, pos in places.items()}
    for label in places:
        checks.that(f"persist: the {label} holds exactly what it held before the client quit",
                    after[label] == before[label], (before[label], after[label]))
    held_before = sum(sum(totals(entries).values()) for entries in before.values())
    held_after = sum(sum(totals(entries).values()) for entries in after.values())
    checks.that(f"persist: nothing is lost or copied across the restart ({held_before} items before, {held_after} after)",
                held_before == held_after and held_before > 100, (before, after))
    # Only what this run's clients wrote: the log is appended to from run to run.
    with open(EVIDENCE / "client.log", "rb") as log:
        log.seek(LOG_FROM)
        text = log.read().decode(errors="replace")
    bad = [line[:220] for line in text.splitlines()
           if re.search(r"Failed to save chunk|NBT at byte|stopped its group|stopped with an error", line)]
    checks.that("persist: neither session failed to save the world or lost the mod's group (this run's log only)",
                not bad, bad)


def storage(game, checks):
    """The fallback routes, each on its own."""
    game.new_world("storage")
    a, chest = (0, TOP, 0), (3, TOP, 0)
    game.place(a, BLOCK)
    game.place(chest, "minecraft:chest")
    game.wait(20)

    def load():
        game.bc(f"bc inv empty {at(a)}")
        game.bc(f"bc inv empty {at(chest)}")
        game.fill(chest, "center", KINDS["apple"], 20)
        game.put(a, 0, KINDS["apple"], 5)
        game.put(a, 3, KINDS["apple"], 5)
        game.put(a, 4, KINDS["sword"], 1)

    def step(name, src, src_side, dst, dst_side, mode, route, fell_back, refused=False, kind=None):
        """One move and what must hold after it."""
        before = (game.entries(a), game.entries(chest))
        line = game.move(src, src_side, dst, dst_side, 64, mode, kind)
        after = (game.entries(a), game.entries(chest))
        answer = moved_of(line)
        if refused:
            checks.that(name, answer is None and after == before, (line, before, after))
            return
        taken = held_in(before[0 if src == a else 1]) - held_in(after[0 if src == a else 1])
        checks.that(name, answer is not None and answer["route"] == route and answer["fell_back"] == fell_back
                    and answer["moved"] == taken and held_in(after[0]) + held_in(after[1]) == held_in(before[0]) + held_in(before[1]),
                    (line, before, after))

    load()
    line = game.bc(f"bc inv storage {at(chest)} down {KINDS['apple']}")
    # The game's adapter lists a page of eight entries and names the next cursor, even for a
    # chest that holds one kind (docs/architecture.md 3.15: the listing is read to a cursor of None).
    checks.that("storage: a chest's storage handler is the game's own, holds 20 apples and lists a page of eight with the next cursor",
                "storage=some owner=the game" in line and "amount=Ok(20)" in line
                and "page=8 entries=1 next=Some(8)" in line, line)
    step("storage: with the game's adapter both ways go by storage, and nothing is lost",
         a, "down", chest, "center", "auto", "Storage", False)
    step("storage: and back from the chest to the block by storage",
         chest, "center", a, "down", "auto", "Storage", False)

    load()
    game.bc(f"bc inv flaky {at(chest)} unavailable")
    line = game.bc(f"bc inv storage {at(chest)} down {KINDS['apple']}")
    checks.that("storage: a handler of a mod's own that cannot answer is not listed",
                "owner=buildcraft" in line and "page=not-listable" in line, line)
    step("storage: such a handler: the automatic route falls back to the item slots and still moves what it can",
         chest, "center", a, "down", "auto", "Items", True)
    step("storage: asking for storage outright is refused, and nothing changes",
         chest, "center", a, "down", "storage", None, None, refused=True)
    step("storage: and into that chest the automatic route falls back to the item slots too",
         a, "down", chest, "center", "auto", "Items", True)
    # The block's extract-only slots were emptied by the move before: with nothing to give, the
    # chest is never asked whether it can answer.
    load()
    step("storage: asking for storage outright is refused there as well",
         a, "down", chest, "center", "storage", None, None, refused=True)

    load()
    game.bc(f"bc inv flaky {at(chest)} bulk")
    line = game.bc(f"bc inv storage {at(chest)} down {KINDS['apple']}")
    checks.that("storage: a handler that answers by kind but cannot be listed says so, and its amount is there",
                "owner=buildcraft" in line and "page=not-listable" in line and "amount=Ok(20)" in line, line)
    step("storage: into such a handler the automatic route goes by storage, for it answers by kind",
         a, "down", chest, "center", "auto", "Storage", False)
    step("storage: out of it the route falls back to the item slots, for it cannot be listed",
         chest, "center", a, "down", "auto", "Items", True)
    step("storage: and asking for storage outright out of it is refused, with nothing changed",
         chest, "center", a, "down", "storage", None, None, refused=True)
    step("storage: a move with a filter, by the item slots, takes what it asks for",
         chest, "center", a, "down", "auto", "Items", True, kind="apple")

    load()
    game.bc(f"bc inv flaky {at(a)} unavailable")
    line = game.bc(f"bc inv storage {at(a)} down {KINDS['apple']}")
    checks.that("storage: the block's own handler marked unavailable is not listed either",
                "owner=buildcraft" in line and "page=not-listable" in line, line)
    step("storage: into the block, then, the route falls back to the item slots",
         chest, "center", a, "down", "auto", "Items", True)
    step("storage: and asking for storage outright is refused",
         chest, "center", a, "down", "storage", None, None, refused=True)
    game.bc(f"bc inv flaky {at(a)} bulk")
    step("storage: the block's own handler marked bulk takes by storage, by kind",
         a, "down", chest, "center", "auto", "Storage", False)
    step("storage: and gives by the item slots, for it cannot be listed",
         chest, "center", a, "down", "auto", "Items", True)

    load()
    game.bc(f"bc inv flaky {at(chest)} off")
    game.bc(f"bc inv flaky {at(a)} off")
    line = game.bc(f"bc inv storage {at(chest)} down {KINDS['apple']}")
    checks.that("storage: with the marks taken off, the chest answers with the game's adapter again",
                "storage=some owner=the game" in line and "amount=Ok(20)" in line
                and "page=8 entries=1 next=Some(8)" in line, line)
    step("storage: and the automatic route goes by storage again",
         chest, "center", a, "down", "auto", "Storage", False)
    checks.that(f"storage: no move of this part made more than 300 calls into the host (the most was {game.most})",
                game.most <= 300, game.most)


GRIDS = [
    ("1 1 minecraft:oak_log", "recipe=minecraft:oak_planks"),
    ("1 2 minecraft:coal,minecraft:stick", "recipe=minecraft:torch"),
    ("3 3 -,-,-,-,minecraft:oak_log,-,-,-,-", "recipe=minecraft:oak_planks"),
    ("2 1 minecraft:shulker_box,minecraft:red_dye", "recipe=minecraft:red_shulker_box"),
    ("2 1 minecraft:stick,minecraft:coal", "craft none"),
    ("1 1 minecraft:water_bucket", "craft none"),
    ("1 1 -", "craft none"),
    ("2 2 minecraft:stick", "4 cells are wanted"),
    ("1 1 nope:thing", "unknown item"),
]
CAKE = ("minecraft:milk_bucket,minecraft:milk_bucket,minecraft:milk_bucket,"
        "minecraft:sugar,minecraft:egg,minecraft:sugar,minecraft:wheat,minecraft:wheat,minecraft:wheat")


def craft(game, checks):
    """What the engine makes of a crafting grid, with its remainders."""
    game.new_world("craft")
    for grid, wanted in GRIDS:
        line = game.bc(f"bc inv craft {grid}")
        checks.that(f"craft: {grid} answers {wanted}", wanted in line, line)
    line = game.bc(f"bc inv craft 1 1 minecraft:oak_log")
    found = re.search(r"out=(\{.*\}) remainders=\[(.*)\]$", line)
    checks.that("craft: one oak log makes four oak planks and leaves nothing",
                found is not None and json.loads(found.group(1)) == {"count": 4, "id": "minecraft:oak_planks"}
                and found.group(2) == "-", line)
    line = game.bc(f"bc inv craft 3 3 {CAKE}")
    found = re.search(r"recipe=(\S+) out=(\{.*\}) remainders=\[(.*)\]$", line)
    cells = found.group(3).split(" ") if found else []
    checks.that("craft: the cake's three milk buckets leave an empty bucket each, in the cells they were in",
                found is not None and found.group(1) == "minecraft:cake"
                and json.loads(found.group(2))["id"] == "minecraft:cake" and len(cells) == 9
                and all(cell != "-" and json.loads(cell) == {"count": 1, "id": "minecraft:bucket"} for cell in cells[:3])
                and cells[3:] == ["-"] * 6, line)
    line = game.bc("bc inv craft 3 3 -,-,-,-,minecraft:oak_log,-,-,-,-")
    found = re.search(r"remainders=\[(.*)\]$", line)
    checks.that("craft: the remainders come back in the order of the cells that were sent in, nine for a 3 by 3 grid",
                found is not None and found.group(1).split(" ") == ["-"] * 9, line)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp02"))
    parser.add_argument("--only", default=",".join(PARTS), help="the parts to run")
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error(f"unknown part(s) {', '.join(unknown)}; known: {', '.join(PARTS)}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    whole = len(parts) == len(PARTS)
    # The client's log is appended to; a whole run starts it anew, a part is read from where it
    # starts (persist looks for a lost group in this run's part alone).
    global LOG_FROM
    if whole:
        (EVIDENCE / "client.log").write_text("")
    LOG_FROM = (EVIDENCE / "client.log").stat().st_size if (EVIDENCE / "client.log").exists() else 0
    trace = "run.log" if whole else f"run-{','.join(parts)}.log"
    summary_file = EVIDENCE / "summary.json"
    previous = json.loads(summary_file.read_text()) if summary_file.exists() and not whole else {}
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    started = time.monotonic()
    game.say(f"## wp02 {time.strftime('%Y-%m-%d %H:%M')} load {os.getloadavg()[0]:.1f} parts {','.join(parts)}")
    try:
        game.start()
        for part in PARTS:
            if part in parts:
                try:
                    globals()[part](game, checks)
                except Exception:
                    # The part is recorded as failed, and the others still run; the whole
                    # traceback goes to a file of its own, for the check's detail is cut short.
                    text = traceback.format_exc()
                    (EVIDENCE / f"traceback-{part}.txt").write_text(text)
                    checks.that(f"{part}: the part ran to its end", False, text)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
    failed = checks.failed()
    # Parts run alone take the place of their own checks in the record; the others stay.
    record = previous.get("checks", [])
    record = [check for check in record if check["check"].split(":")[0] not in parts] + checks.results
    record.sort(key=lambda check: parts.index(check["check"].split(":")[0]) if check["check"].split(":")[0] in parts else -1)
    summary = {"checks": record, "failed": sum(not check["ok"] for check in record), "parts": parts,
               "load_at_start": os.getloadavg()[0], "seconds": round(time.monotonic() - started),
               "at": time.strftime("%Y-%m-%d %H:%M")}
    summary_file.write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {summary['seconds']} s; "
             f"the record holds {len(record)} checks, {summary['failed']} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
