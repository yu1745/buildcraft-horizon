#!/usr/bin/env python3
"""工作包 25 实机验收。"""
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

EVIDENCE = ROOT / "evidence" / "wp25"
TOP = 200
SOCKET_ERRORS = (ControlError, OSError, ValueError)


class Game:
    def __init__(self, task, log):
        self.task, self.log = task, log
        self.dir = game_dir(task)
        self.hdb = Hdb(control_socket(task), trace=self.trace)
        self.process = None
        self.worlds = []
        self.output = None

    def trace(self, command, reply):
        self.log.write(f"{time.strftime('%H:%M:%S')} {command}\n    {json.dumps(reply, ensure_ascii=False)[:900]}\n")
        self.log.flush()

    def say(self, text):
        print(text, flush=True)
        self.log.write(f"## {text}\n")

    def raw(self, *words, timeout=90):
        return self.hdb.request(" ".join(str(word) for word in words), timeout)

    def command(self, text):
        lines = self.raw("command", text)["chat"]
        if not lines:
            raise SystemExit(f"no answer to {text!r}")
        return lines

    def start(self):
        try:
            self.hdb.ready(2)
        except (TimeoutError, *SOCKET_ERRORS):
            pass
        else:
            raise SystemExit(f"a client of task {self.task} is already running")
        options = self.dir / "options.txt"
        lines = options.read_text().splitlines() if options.exists() else []
        lines = [line for line in lines if not line.startswith("guiScale:")] + ["guiScale:2"]
        options.write_text("\n".join(lines) + "\n")
        self.output = open(EVIDENCE / "client.log", "a")
        self.process = subprocess.Popen(
            [str(ROOT / "scripts" / "run.sh"), self.task], stdout=self.output, stderr=subprocess.STDOUT,
            env=dict(os.environ, BC_WIDTH="1280", BC_HEIGHT="720"),
            start_new_session=True)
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

    def wait_gone(self, seconds):
        try:
            self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(10)

    def stop(self):
        if self.running():
            os.kill(self.process.pid, signal.SIGTERM)
            self.wait_gone(20)
        if self.output:
            self.output.close()
            self.output = None

    def quit(self):
        if not self.running():
            return
        try:
            self.raw("quit", timeout=30)
        except SOCKET_ERRORS:
            pass
        self.wait_gone(40)
        if self.output:
            self.output.close()
            self.output = None

    def open_world(self, name):
        if self.in_world():
            self.title()
        self.raw("open", name, 0, "creative", timeout=90)
        self.hdb.loaded(300)
        self.wait(20)
        self.raw("tp", 0.5, TOP, 2.5, timeout=30)
        self.wait(5)

    def title(self):
        if not self.in_world():
            return
        try:
            self.raw("close", timeout=20)
            self.raw("pause", timeout=20)
            self.raw("click-button", "Save and Quit to Title", timeout=180)
        except SOCKET_ERRORS:
            pass
        for _ in range(90):
            if not self.in_world():
                return
            time.sleep(1)

    def status(self):
        return self.raw("status", timeout=30)

    def in_world(self):
        return bool((self.status().get("server") or {}).get("loaded", False))

    def new_world(self, tag):
        if self.in_world():
            self.title()
        name = f"Wp25-{tag}-{os.getpid() % 100000}"
        self.raw("open", name, 0, "creative", timeout=90)
        deadline = time.monotonic() + 300
        while time.monotonic() < deadline:
            try:
                if self.in_world():
                    break
            except SOCKET_ERRORS:
                pass
            time.sleep(0.2)
        else:
            raise SystemExit("the world did not load")
        self.worlds.append(name)
        self.command("gamerule minecraft:spawn_mobs false")
        self.raw("fill", -8, TOP - 1, -8, 8, TOP - 1, 8, "minecraft:stone", timeout=60)
        self.raw("fill", -8, TOP, -8, 8, TOP + 8, 8, "minecraft:air", timeout=60)
        self.command("time set 6000")
        self.raw("tp", 0.5, TOP, 0.5, timeout=30)
        self.wait(5)
        return name

    def wait(self, ticks):
        return self.raw("wait", ticks, timeout=ticks / 20 + 60).get("ticks", ticks)

    def block(self, pos):
        return self.raw("getblock", *pos, timeout=30)["block"]

    def set(self, pos, state):
        self.raw("setblock", *pos, state, timeout=30)
        for _ in range(60):
            if self.block(pos).startswith(state.split("[")[0]):
                return
            self.wait(1)
        raise SystemExit(f"{pos} did not become {state}: {self.block(pos)}")

    def stand(self, x, y, z):
        self.raw("tp", x + 0.5, y, z + 0.5, timeout=30)
        self.wait(2)

    def open_menu(self, pos):
        self.stand(pos[0], pos[1], pos[2] + 1)
        self.raw("look", 180, 20, timeout=30)
        for _ in range(4):
            self.raw("interact", *pos, "up", "--hold", 0.3, timeout=30)
            self.wait(3)
            if self.screen() not in (None, "none", "playing"):
                self.wait(3)
                return True
        return False

    def screen(self):
        return self.status()["screen"]

    def player(self):
        return self.raw("state", timeout=30)["player"]

    def look_at(self, point):
        eye = self.player()["eye"]
        dx, dy, dz = (point[axis] - eye[axis] for axis in range(3))
        yaw = math.degrees(math.atan2(-dx, dz))
        pitch = -math.degrees(math.atan2(dy, math.hypot(dx, dz)))
        self.raw("look", f"{yaw:.4f}", f"{pitch:.4f}", timeout=30)

    def ui(self):
        return {widget["id"]: widget for widget in self.raw("ui", timeout=30)["widgets"]}

    def origin(self, first_slot):
        bounds = self.ui()["slot-300"]["bounds"]
        return [bounds[0] - first_slot[0], bounds[1] - first_slot[1]]

    def at(self, offset, dx=0.5, dy=0.5):
        x, y, w, h = offset if len(offset) == 4 else (offset[0], offset[1], 0, 0)
        return [round(self._origin[0] + x + w * dx), round(self._origin[1] + y + h * dy)]

    def click(self, offset, right=False, shift=False, dx=0.5, dy=0.5):
        at = self.at(offset, dx, dy)
        if shift:
            self.raw("key", "shift", "down", timeout=20)
        self.raw("click-at", *at, *(["right"] if right else []), timeout=30)
        if shift:
            self.raw("key", "shift", "up", timeout=20)
        self.wait(2)
        return at

    def world_click(self):
        self.wait(2)
        reply = self.raw("mouse", "right", "click", timeout=30)
        self.wait(2)
        return reply

    def mine_until(self, done, rounds=8, ticks=6):
        self.wait(2)
        self.raw("mouse", "left", "down", timeout=30)
        try:
            for _ in range(rounds):
                self.wait(ticks)
                if done():
                    return True
            return False
        finally:
            self.raw("mouse", "left", "up", timeout=30)
            self.wait(4)

    def point(self, x, y):
        self.raw("scroll-at", x, y, 0, timeout=20)

    def away(self):
        self.point(*self.at((3, 3)))
        self.wait(2)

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

    def delete_worlds(self):
        self.title()
        try:
            worlds = self.raw("worlds", timeout=30)["worlds"]
        except SOCKET_ERRORS:
            return
        for world in worlds:
            if world["folder"] in self.worlds or world["folder"].startswith("Wp25-"):
                try:
                    self.raw("world-delete", world["folder"], "--confirm", timeout=120)
                except SOCKET_ERRORS:
                    pass


class Checks:
    def __init__(self, game):
        self.game, self.results, self.notes = game, [], []

    def that(self, name, ok, detail=""):
        self.results.append({"check": name, "ok": bool(ok), "detail": str(detail)[:600]})
        self.game.say(f"{'PASS' if ok else 'FAIL'} {name}" + ("" if ok else f": {str(detail)[:300]}"))

    def failed(self):
        return [result for result in self.results if not result["ok"]]


def mj_line(game, pos):
    line = game.command(f"bc mj {pos[0]} {pos[1]} {pos[2]}")[0]
    found = {key: (int(a), int(b)) for key, a, b in re.findall(r"(mj)=(\d+)/(\d+)", line)}
    return found.get("mj", (None, None))


def push(game, pos, side, amount):
    line = game.command(f"bc mj push {pos[0]} {pos[1]} {pos[2]} {side} {amount}")[0]
    return {key: int(value) for key, value in re.findall(r"(\w+)=(-?\d+)", line)}


def stack_ids(slots):
    return [(slot.get("item") or slot.get("id"), slot.get("count")) for slot in slots if slot]


def mj_number(text):
    return int(text)


def parse_laser(game, pos):
    line = game.command(f"bc silicon laser {pos[0]} {pos[1]} {pos[2]}")[0]
    battery = int(re.search(r"battery=(-?\d+)", line).group(1))
    target = None
    found = re.search(r"target=Some\(\[(-?\d+), (-?\d+), (-?\d+)\]\)", line)
    if found:
        target = tuple(int(value) for value in found.groups())
    average = int(re.search(r"average=(-?\d+)", line).group(1))
    render = int(re.search(r"render=(-?\d+)", line).group(1))
    return {"battery": battery, "target": target, "average": average, "render": render, "line": line}



CELL = 'buildcraftcompat:mj_converter[buildcraftcompat:test_cell=0,minecraft:max_stack_size=1]'
T = (0, TOP, 0)
L = (-2, TOP, 0)


def dump(g,p=T):
    return g.command('bc inv dump %d %d %d' % p)[0]


def put(g,p,n,stack):
    return g.command(('item replace block %d %d %d '%p)+f'container.{n} with {stack}')


def charge(g,c):
    g.new_world("charge")
    g.set(T,"buildcraftsilicon:charging_table")
    g.set(L,"buildcraftsilicon:laser[facing=east]")
    put(g,T,0,CELL)
    g.wait(3)
    before=dump(g)
    c.that("充电台请求 32 MJ",mj_line(g,T)==(0,32000000),before)
    accepted=push(g,L,'up',1024000000)
    g.wait(15)
    result=dump(g)
    c.that("充满 32 FE",re.search(r'test_cell"?:\s*32\b',result),result)
    c.that("激光付出与充电实收相等",accepted.get("accepted")==1024000000 and mj_line(g,L)[0]==992000000 and mj_line(g,T)==(0,0),mj_line(g,L))


PARTS={"charge":charge}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--task", default=os.environ.get("BC_TASK", "wp25"))
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    parts = args.only.split(",")
    unknown = [part for part in parts if part not in PARTS]
    if unknown:
        parser.error(f"unknown part(s) {', '.join(unknown)}; known: {', '.join(PARTS)}")
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    if len(parts) == len(PARTS):
        (EVIDENCE / "client.log").write_text("")
    trace = "run.log" if len(parts) == len(PARTS) else f"run-{','.join(parts)}.log"
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        for part in parts:
            PARTS[part](game,checks)
    finally:
        try:
            game.delete_worlds()
        except (*SOCKET_ERRORS, KeyError, SystemExit) as error:
            game.say(f"the test worlds were not all deleted: {error}")
        game.stop()
    log = (EVIDENCE / "client.log").read_text(errors="replace") if (EVIDENCE / "client.log").exists() else ""
    checks.that("日志无 ERROR", "ERROR" not in log, "")
    checks.that("模组未停组", "stopped its group" not in log, "")
    failed = checks.failed()
    summary = {
        "checks": checks.results,
        "failed": len(failed),
        "parts": parts,
        "seconds": round(time.monotonic() - started),
        "at": time.strftime("%Y-%m-%d %H:%M"),
    }
    (EVIDENCE / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2) + "\n")
    game.say(f"{len(checks.results) - len(failed)} passed, {len(failed)} failed in {summary['seconds']} s")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
