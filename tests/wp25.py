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
import traceback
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
    samples=[tuple(map(int,row)) for row in re.findall(r"\((\d+), (\d+), (\d+), (\d+)\)",table_state(g,T))]
    c.that("逐刻实收四 FE、台内只扣对应费用",len(samples)==8 and all(t==samples[0][0]+i and stored==i*4 and got==4 and rest==min(6400000*(i+1),32000000)-4000000*(i+1) for i,(t,stored,got,rest) in enumerate(samples)),samples)
    refusal=g.command("bc mj pull 0 200 0 up 1000000")[0]
    c.that("充电台不反向供电", "moved=0" in refusal and dump(g)==result,refusal)
    c.that("充满 32 FE",re.search(r'test_cell"?:\s*32\b',result),result)
    c.that("激光付出与充电实收相等",accepted.get("accepted")==1024000000 and mj_line(g,L)[0]==992000000 and mj_line(g,T)==(0,0),mj_line(g,L))


BOARD="buildcraftrobotics:redstone_board"
ROBOT="buildcraftrobotics:robot"
NAMES=["charging_table","integration_table","advanced_crafting_table","programming_table"]
FIRST=[(80,18),(44,49),(15,85),(8,36)]
HEIGHT=[132,191,241,207]


def machine(g,p,k):
    g.set(p,"buildcraftsilicon:"+NAMES[k])
    g.wait(2)


def table_state(g,p):
    return g.command("bc silicon state %d %d %d"%p)[0]


def show(g,p,k):
    g.raw("close")
    if not g.open_menu(p):
        raise RuntimeError(f"未打开 {p} {NAMES[k]}")
    g._origin=g.origin(FIRST[k])


def slots(g,p):
    return stack_ids(g.raw("container",*p)["slots"])


def select(g,p,slot=0):
    show(g,p,3)
    g.click((43+slot%6*18,36+slot//6*18,16,16))
    g.away()
    g.shot("program-selected.png")
    g.raw("close")
    g.wait(2)


def supply(g,c,table,laser,price):
    before=mj_line(g,laser)[0]
    accepted=push(g,laser,"up",1024000000)["accepted"]
    for _ in range(50):
        g.wait(5)
        if mj_line(g,table)==(0,0):
            break
    paid=before+accepted-mj_line(g,laser)[0]
    c.that(f"{table} 激光付出与配方实耗相等",paid==price and mj_line(g,table)==(0,0),paid)


def program(g,c):
    g.new_world("program")
    machine(g,T,3)
    put(g,T,0,BOARD)
    g.wait(3)
    select(g,T)
    c.that("选择运输板，需求 800 MJ",mj_line(g,T)==(0,800000000),table_state(g,T))
    g.set(L,"buildcraftsilicon:laser[facing=east]")
    supply(g,c,T,L,800000000)
    card=dump(g)
    c.that("编程只耗一块板，输出带板标识和颜色",slots(g,T)==[(BOARD,1)] and " 0:- 1:{" in card and all(x in card for x in ["boardRobotCarrier","carrier","green","max_stack_size"]),card)
    g.set(L,"minecraft:air")
    p=(2,TOP,-2)
    machine(g,p,1)
    put(g,p,0,ROBOT)
    g.command("item replace block 2 200 -2 container.4 from block 0 200 0 container.1")
    g.wait(3)
    c.that("机器人装板请求 5000 MJ",mj_line(g,p)==(0,5000000000),dump(g,p))
    lasers=[((2,TOP,-5),"south"),((4,TOP,-2),"west"),((-1,TOP,-2),"east"),((2,TOP+2,-2),"down")]
    for q,face in lasers:
        g.set(q,f"buildcraftsilicon:laser[facing={face}]")
    total=0
    for _ in range(4):
        for q,_ in lasers:
            total+=push(g,q,"up",1024000000)["accepted"]
        g.wait(80)
        if mj_line(g,p)==(0,0):
            break
    paid=total-sum(mj_line(g,q)[0] for q,_ in lasers)
    result=dump(g,p)
    c.that("装板原料耗尽，WP26 读到运输板和初始电量",slots(g,p)==[(ROBOT,1)] and " 9:{" in result and "robot=carrier" in table_state(g,p) and '"energy":20000' in result,result)
    c.that("四激光实际合计付出 5000 MJ",paid==5000000000 and mj_line(g,p)==(0,0),paid)


def integration(g,c):
    g.new_world("integration")
    machine(g,T,1)
    put(g,T,0,"minecraft:white_stained_glass")
    put(g,T,6,"minecraft:iron_bars")
    g.wait(3)
    c.that("集成台识别过滤透镜",mj_line(g,T)==(0,500000000),table_state(g,T))
    g.set(L,"buildcraftsilicon:laser[facing=east]")
    supply(g,c,T,L,500000000)
    result=dump(g)
    c.that("中心和外围材料消耗并写入透镜 Damage",slots(g,T)==[("buildcraftsilicon:plug/lens",1)] and '"Damage":16' in result and " 9:{" in result,result)


    g.set(L,"minecraft:air")
    gate=(4,TOP,1)
    machine(g,gate,1)
    put(g,gate,0,'buildcraftsilicon:plug/gate[minecraft:custom_data={gate:{logic:0b,material:1b,modifier:0b}}]')
    put(g,gate,7,'minecraft:lapis_lazuli')
    g.wait(3)
    c.that("严格匹配铁门和青金石",mj_line(g,gate)==(0,40000000000),dump(g,gate))
    for _ in range(20):
        push(g,gate,"up",2000000000)
    g.wait(3)
    made=dump(g,gate)
    c.that("铁门写入青金石修饰组件",slots(g,gate)==[("buildcraftsilicon:plug/gate",1)] and " 9:{" in made and all(x in made for x in ['"modifier":1b','"material":1b','"logic":0b']),made)


def pattern(g,p,stack,indices):
    g.command("item replace entity @s hotbar.2 with "+stack)
    show(g,p,2)
    g.raw("click-slot",2)
    g.wait(2)
    for i in indices:
        g.click((33+18*(i%3),16+18*(i//3),16,16))
    g.raw("click-slot",2)
    g.away()
    g.shot(f"pattern-{p[0]}.png")
    g.raw("close")
    g.wait(3)


def craft(g,c):
    g.new_world("craft")
    second=(1,TOP,0)
    chest=(0,TOP,-1)
    g.set(chest,"minecraft:chest")
    put(g,chest,7,"minecraft:oak_log")
    machine(g,T,2)
    machine(g,second,2)
    pattern(g,second,"minecraft:oak_planks",[1,4])
    pattern(g,T,"minecraft:oak_log",[5])
    g.wait(12)
    c.that("首台从箱子取一块原木",not slots(g,chest) and slots(g,T)==[("minecraft:oak_log",1)] and mj_line(g,T)==(0,500000000),dump(g))
    g.set(L,"buildcraftsilicon:laser[facing=east]")
    supply(g,c,T,L,500000000)
    g.wait(20)
    c.that("次台从首台取得两块木板",slots(g,T)==[("minecraft:oak_planks",2)] and slots(g,second)==[("minecraft:oak_planks",2)] and mj_line(g,second)==(0,500000000),dump(g,second))
    q=(1,TOP+2,0)
    g.set(q,"buildcraftsilicon:laser[facing=down]")
    g.wait(2)
    initial=push(g,q,"up",1024000000)["accepted"]
    for _ in range(70):
        g.wait(5)
        if slots(g,second)==[("minecraft:stick",8)]:
            break
    paid=initial-mj_line(g,q)[0]
    c.that("次台连续两步木棍合成耗 1000 MJ，原木最终变八根木棍",paid==1000000000 and not slots(g,T) and slots(g,second)==[("minecraft:stick",8)],(paid,dump(g,second)))


def gui(g,c):
    g.new_world("gui")
    for k,name in enumerate(NAMES):
        p=(k*2,TOP,0)
        machine(g,p,k)
        if k:
            g.command("clear @s")
        show(g,p,k)
        g.away()
        image=g.shot(name+".png")
        base=ROOT.parent/"ui-baseline/bcce"/name
        metrics=EVIDENCE/(name+".json")
        subprocess.run([sys.executable,str(ROOT/"tools/ui-compare"),str(base/"empty-window.png"),str(image),str(EVIDENCE/(name+"-compare.png")),
                        "--baseline-screen",str(base),"--current-body",*map(lambda n:str(round(n)),g._origin),"176",str(HEIGHT[k]),"--metrics",str(metrics),"--diff",str(EVIDENCE/(name+"-diff.png")),
                        "--whole-window","--extents","28","0","28","0","--rect","0","0","176",str(HEIGHT[k])],check=True)
        rect=json.loads(metrics.read_text())["rects"][0]
        c.that(name+" 面板匹配率",rect["within_8"]>=.97,rect)
        g.raw("close")
        item=[CELL,"minecraft:clock","minecraft:oak_log",BOARD][k]
        g.command("item replace entity @s hotbar.2 with "+item)
        show(g,p,k)
        g.raw("click-slot",2)
        g.wait(2)
        g.click((*FIRST[k],16,16))
        g.away()
        g.shot(name+"-slot.png")
        c.that(name+" 放入物品",slots(g,p)==[(item.split("[")[0],1)],dump(g,p))
        show(g,p,k)
        g.click((*FIRST[k],16,16),shift=True)
        c.that(name+" 重开后 Shift 取出",not slots(g,p),dump(g,p))
        g.raw("close")

    # 光标持四件，按下后依次划过两个材料格，松开时两格各两件。
    p=(4,TOP,0)
    g.command("item replace entity @s hotbar.2 with minecraft:cobblestone 4")
    show(g,p,2)
    g.raw("click-slot",2)
    g.wait(2)
    g.raw("drag-at",*g.at((15,85,16,16)),*g.at((33,85,16,16)),*g.at((15,85,16,16)))
    g.wait(2)
    g.shot("drag.png")
    c.that("高级台实际拖放均分四件",slots(g,p)==[("minecraft:cobblestone",2)]*2,dump(g,p))
    g.raw("close")


GATE='buildcraftsilicon:plug/gate[minecraft:custom_data={gate:{logic:0b,material:3b,modifier:0b}}]'
def beam_pixels(path):
    """Count the laser sprites' bright colours in the upper part of a 1280x720 screenshot."""
    image = Image.open(path).convert("RGB")
    width, height = image.size
    counts = {"red": 0, "yellow": 0, "green": 0, "blue": 0}
    for y in range(40, height - 100, 2):
        for x in range(40, width - 40, 2):
            r, g, b = image.getpixel((x, y))
            if r >= 240 and g < 80 and b < 80:
                counts["red"] += 1
            elif r >= 220 and g >= 170 and b < 80:
                counts["yellow"] += 1
            elif g >= 170 and r < 140 and b < 80:
                counts["green"] += 1
            elif b >= 180 and r < 60 and g < 170:
                counts["blue"] += 1
    return counts


def profile_cost(profile):
    """Server-side mod callback milliseconds and the report's ticks: total_ms / ticks."""
    found = re.search(r"ticks=(\d+)", profile)
    ticks = int(found.group(1)) if found else 0
    server = {
        "level_tick_post", "block_entity_tick", "block_entity_update_tag", "contents_changed",
        "block_changed", "payload", "block_entity_on_load", "neighbor_changed", "level_save",
        "level_unload", "chunk_unload",
        "entity_tick_listened", "entity_tick_pre", "mob_despawn", "entity_join_level", "entity_leave_level",
    }
    hooks = {}
    for hook, calls, total in re.findall(r"([a-z_]+) calls=(\d+) total_ms=([\d.]+)", profile):
        if hook in server:
            hooks[hook] = {"calls": int(calls), "total_ms": float(total)}
    total = sum(entry["total_ms"] for entry in hooks.values())
    return {"ticks": ticks, "total_ms": total, "ms_per_tick": total / ticks if ticks else float("inf"),
            "hooks": hooks, "profile": profile}


def median(values):
    ordered = sorted(values)
    middle = len(ordered) // 2
    if len(ordered) % 2:
        return ordered[middle]
    return (ordered[middle - 1] + ordered[middle]) / 2


def perf(game, checks):
    world = game.new_world("perf")
    for rule in ("random_tick_speed 0", "advance_weather false", "fire_spread_radius_around_player 0"):
        answer = game.command(f"gamerule minecraft:{rule}")
        if "Incorrect argument" in " ".join(answer):
            raise SystemExit(f"invalid performance fixture rule {rule}: {answer}")
    game.command("weather clear 1000000")
    game.raw("options-set", "renderDistance", 8, timeout=20)
    game.raw("fill", -16, TOP - 1, -16, 40, TOP - 1, 40, "minecraft:stone", timeout=120)
    game.raw("fill", -16, TOP, -16, 40, TOP + 10, 40, "minecraft:air", timeout=120)
    game.wait(4)

    tables = [(x * 8, TOP, z * 8) for x in range(4) for z in range(4)]
    rigs = []
    facing_for = {"west": "east", "east": "west", "north": "south", "south": "north"}
    offsets = [((-2, 0), "east", "west"), ((2, 0), "west", "east"),
               ((0, -2), "south", "north"), ((0, 2), "north", "south")]
    for table in tables:
        game.set(table, "buildcraftsilicon:integration_table")
    game.wait(4)
    for table in tables:
        put(game,table,0,GATE)
        put(game,table,5,"minecraft:lapis_lazuli")
    game.wait(16)
    for table in tables:
        for (dx, dz), facing, _ in offsets:
            rigs.append(((table[0] + dx, TOP, table[2] + dz), facing, table))
    for laser_pos, facing, _ in rigs:
        game.set(laser_pos, f"buildcraftsilicon:laser[facing={facing}]")
    game.wait(15)
    targets_ok = True
    target_detail = []
    for laser_pos, _, table in rigs:
        state = parse_laser(game, laser_pos)
        if state["target"] != table:
            targets_ok = False
            target_detail.append((laser_pos, table, state["line"]))
    checks.that("perf: all 64 lasers target their sixteen tables", targets_ok, target_detail[:4])

    def top_up():
        for laser_pos, _, _ in rigs:
            reply = push(game, laser_pos, "up", 1_024_000_000)
            if reply.get("after") != 1_024_000_000 or reply.get("accepted", 0) <= 0:
                raise SystemExit(f"laser at {laser_pos} did not discharge and refill: {reply}")
        game.wait(4)

    def server_windows(label, count, ticks, wait_ticks):
        windows = []
        for index in range(count):
            if label == "full":
                top_up()
                before = [mj_line(game, table)[0] for table in tables]
            game.command(f"bc perf {ticks}")
            game.wait(wait_ticks)
            profile = game.command("bc perf")[0]
            cost = profile_cost(profile)
            if cost["ticks"] != ticks or "level_tick_post" not in cost["hooks"] or "running=false" not in profile:
                raise SystemExit(f"incomplete {label} profile: {profile}")
            cost["window"] = index + 1
            if label == "full":
                after = [mj_line(game, table)[0] for table in tables]
                increments = [end - start for start, end in zip(before, after)]
                states = [parse_laser(game, pos) for pos, _, _ in rigs]
                working = sum(state["target"] == table and 0 < state["battery"] < 1_024_000_000
                              and state["render"] > 0 for state, (_, _, table) in zip(states, rigs))
                cost.update(table_increments=increments, working_lasers=working)
                checks.that(f"perf: full window {index + 1} keeps 64 lasers firing and all 16 tables advancing",
                            working == 64 and min(increments) > 0 and max(after) < 100_000_000_000,
                            (working, increments))
            windows.append(cost)
        return windows

    top_up()
    game.wait(8)
    active_tables = [mj_line(game, table) for table in tables]
    checks.that("perf: sixteen tables are receiving energy under full load",
                all(power > 0 and cap == 100_000_000_000 for power, cap in active_tables), active_tables[:4])

    # 64 beams on screen at once, then frame time in three windows.
    game.raw("options-set","inactivityFpsLimit","minimized")
    game.command("gamemode spectator")
    game.wait(3)
    game.raw("key", "f1", "tap", timeout=30)
    game.raw("tp", 12.5, TOP + 12, 34.5, timeout=30)
    game.wait(6)
    game.look_at([12.5, TOP + 0.5, 12.5])
    game.wait(20)
    top_up()
    game.shot("perf-64-beams.png")
    beam_counts = beam_pixels(EVIDENCE / "perf-64-beams.png")
    checks.that("perf: the sixty-four lasers draw visible beams in the one view",
                sum(beam_counts.values()) > 50, beam_counts)
    frames = []
    for index in range(3):
        reply = game.raw("bench", 2, "raw", timeout=90)
        frames.append({
            "window": index + 1,
            "frame_p50_ms": reply.get("p50_ms"),
            "frame_p95_ms": reply.get("p95_ms"),
            "frame_p99_ms": reply.get("p99_ms"),
            "frame_max_ms": reply.get("max_ms"),
        })
        top_up()
        game.wait(6)

    game.raw("command", "gamemode creative", timeout=30)
    game.wait(3)
    full_windows = server_windows("full", 3, 70, 75)
    full_median = median([entry["ms_per_tick"] for entry in full_windows])
    checks.that("perf: 64 lasers and 16 tables full load cost at most 2 ms/tick (median of three total_ms/ticks windows)",
                all(entry["ticks"] > 0 for entry in full_windows) and full_median <= 2.0,
                [{"window": entry["window"], "ticks": entry["ticks"], "total_ms": entry["total_ms"],
                  "ms_per_tick": entry["ms_per_tick"]} for entry in full_windows])

    # Idle: clear the tables' inputs and replace the lasers, so all eighty machines have no
    # target and no stored energy.
    for table in tables:
        game.command(f"bc inv empty {table[0]} {table[1]} {table[2]}")
    game.wait(12)
    for laser_pos, facing, _ in rigs:
        game.set(laser_pos, "minecraft:air")
    game.wait(4)
    idle_windows = []
    positions = [pos for pos, _, _ in rigs] + tables
    for window in range(1, 4):
        if window > 1:
            for table in tables:
                game.set(table, "buildcraftsilicon:integration_table")
        for laser_pos, facing, _ in rigs:
            game.set(laser_pos, f"buildcraftsilicon:laser[facing={facing}]")
        game.wait(20)
        idle_tables = [table_state(game, table) for table in tables]
        idle_lasers = [parse_laser(game, rig[0]) for rig in rigs]
        checks.that(f"perf: idle window {window} has sixteen targetless tables and sixty-four empty lasers",
                    all("power=0 target=0" in state for state in idle_tables)
                    and all(entry["battery"] == 0 and entry["target"] is None for entry in idle_lasers),
                    (idle_tables[:2], idle_lasers[:2]))
        idle = server_windows("idle", 1, 100, 105)[0]
        for pos in positions:
            game.set(pos, "minecraft:air")
        game.wait(20)
        occupied = [pos for pos in positions if game.block(pos) != "minecraft:air"]
        checks.that(f"perf: baseline {window} has all eighty machines removed", not occupied, occupied)
        baseline = server_windows("baseline", 1, 100, 105)[0]
        baseline["window"] = window
        delta = idle["ms_per_tick"] - baseline["ms_per_tick"]
        idle.update(window=window, baseline=baseline, delta_ms_per_tick=delta)
        idle_windows.append(idle)
        game.say(f"    idle {window}: {idle['ms_per_tick']:.4f} - {baseline['ms_per_tick']:.4f} = {delta:.4f} ms/tick")
    idle_median = median([entry["delta_ms_per_tick"] for entry in idle_windows])
    checks.that("perf: median idle cost above paired empty baselines is at most 0.1 ms/tick",
                idle_median <= 0.1,
                [(entry["ms_per_tick"], entry["baseline"]["ms_per_tick"], entry["delta_ms_per_tick"])
                 for entry in idle_windows])
    frame_median = median([entry["frame_p95_ms"] for entry in frames])
    checks.that("perf: 64 beams on screen keep frame p95 at or under 5 ms (median of three windows)",
                all(entry["frame_p95_ms"] is not None for entry in frames) and frame_median <= 5.0,
                frames)
    evidence = {
        "full": full_windows,
        "full_median_ms_per_tick": full_median,
        "idle": idle_windows,
        "idle_median_ms_per_tick": median([entry["ms_per_tick"] for entry in idle_windows]),
        "idle_delta_median_ms_per_tick": idle_median,
        "frames": frames,
        "frame_median_p95_ms": frame_median,
        "beam_pixels": beam_counts,
        "load": game.load() if hasattr(game, "load") else None,
    }
    (EVIDENCE / "perf.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n")
    game.say(
        f"    perf full median {full_median:.4f} ms/tick, idle delta median {idle_median:.4f} ms/tick, "
        f"frame p95 median {frame_median:.2f} ms")
    return world


def item_entities(game, radius=12):
    found = {}
    for entity in game.raw("entities", radius, timeout=30).get("entities", []):
        if entity.get("kind") == "item":
            item = entity.get("item") or {}
            item_id = item.get("item")
            if item_id:
                found[item_id] = found.get(item_id, 0) + int(item.get("count", 0))
    return found


def persist(g,c):
    world=g.new_world("persist")
    positions=[(0,200,0),(2,200,1),(3,200,4),(6,200,2)]
    for i,p in enumerate(positions):
        machine(g,p,i)
    put(g,positions[0],0,CELL)
    put(g,positions[1],0,"minecraft:clock")
    pattern(g,positions[2],"minecraft:oak_log",[7])
    put(g,positions[2],4,"minecraft:oak_log")
    put(g,positions[3],0,BOARD)
    g.wait(3)
    select(g,positions[3],2)
    for i,p in enumerate(positions):
        push(g,p,"up",4321000 if i==0 else i*100000000)
    g.wait(12)
    def snapshot():
        return [(mj_line(g,p),dump(g,p)) for p in positions]
    original=snapshot()
    c.that("四台分别保存零头和未完工进度",[a for a,_ in original]==[(321000,28000000),(100000000,500000000),(200000000,500000000),(300000000,800000000)],original)
    g.raw("fill",494,199,494,506,199,506,"minecraft:stone")
    g.stand(500,200,500)
    for _ in range(40):
        g.wait(10)
        away=[table_state(g,p) for p in positions]
        if all("no assembly table there" in s for s in away):
            break
    c.that("远移导致四个方块实体实际卸载",all("no assembly table there" in s for s in away),away)
    g.stand(0,200,3)
    g.wait(20)
    returned=snapshot()
    c.that("返回后进度、电量、库存组件与数量不变",returned==original,returned)
    g.title()
    g.stop()
    g.start()
    g.open_world(world)
    reopened=snapshot()
    c.that("新进程四台库存与进度还原",reopened==original,reopened)
    for k,p in enumerate(positions):
        show(g,p,k)
        g.away()
        g.shot(NAMES[k]+"-reopen.png")
        c.that(NAMES[k]+" 新进程重新打开容器",len([key for key in g.ui() if re.fullmatch("slot-3[0-9][0-9]",key)])==[1,10,24,2][k],g.ui().keys())
        g.raw("close")
    c.that("重开后蓝图和编程选择有效","oak_planks" in table_state(g,positions[2]) and "selected=2" in table_state(g,positions[3]),table_state(g,positions[3]))


def dimensions(g,c):
    world=g.new_world("dimensions")
    doses={"minecraft:overworld":123400000,"minecraft:the_nether":234500000}
    def run(dim,cmd):
        return g.command(f"execute in {dim} run {cmd}")[-1]
    def state(dim):
        return (run(dim,"bc mj 5 64 7"),run(dim,"bc inv dump 5 64 7"))
    for dim in doses:
        run(dim,"forceload add 0 0 15 15")
        g.wait(10)
        run(dim,"setblock 5 64 7 buildcraftsilicon:integration_table")
        run(dim,"item replace block 5 64 7 container.0 with minecraft:clock")
    g.wait(5)
    for dim,n in doses.items():
        run(dim,f"bc mj push 5 64 7 up {n}")
        run(dim,"setblock 4 64 7 buildcraftsilicon:laser[facing=east]")
    g.wait(12)
    # 激光一次送完尾量，表内变化尚未到十刻写回周期。
    for dim in doses:
        run(dim,"bc mj push 4 64 7 up 50000")
    g.wait(1)
    before={dim:state(dim) for dim in doses}
    for dim,n in doses.items():
        saved=run(dim,"data get block 5 64 7 power")
        c.that(dim+" 停服前激光尾量只在内存",str(n) in saved and f"mj={n+50000}/500000000" in before[dim][0],(saved,before[dim]))
    g.title()
    g.stop()
    g.start()
    g.open_world(world)
    run("minecraft:the_nether","forceload add 0 0 15 15")
    g.wait(10)
    for dim,n in doses.items():
        after=state(dim)
        c.that(dim+" 同坐标独立写回",all(f"mj={n+50000}/500000000" in row[0] and "minecraft:clock" in row[1] for row in [before[dim],after]),(before[dim],after))


def placement(g,c):
    g.new_world("placement")
    for k,name in enumerate(NAMES):
        block="buildcraftsilicon:"+name
        p=(0,TOP,0)
        if k:
            g.command("gamemode creative")
        g.stand(0,TOP,3)
        g.command("item replace entity @s hotbar.0 with "+block)
        g.raw("select",1)
        g.look_at([.5,TOP,.5])
        g.wait(3)
        held=g.raw("inventory").get("held") or {}
        c.that(name+" 放置前手持对应方块",held.get("item")==block,held)
        g.world_click()
        c.that(name+" 真实放置",g.block(p)==block,g.block(p))
        if g.block(p)!=block:
            continue
        item=[CELL,"minecraft:clock","minecraft:oak_log",BOARD][k]
        put(g,p,0,item)
        g.command("item replace entity @s hotbar.0 with minecraft:diamond_pickaxe")
        g.raw("select",1)
        g.command("gamemode survival")
        g.look_at([.5,TOP+.25,.5])
        g.wait(3)
        hit=(g.raw("state").get("looking_at") or {}).get("block") or {}
        c.that(name+" 准星命中",list(p)==hit.get("pos"),hit)
        broken=g.mine_until(lambda:g.block(p)=="minecraft:air")
        found=item_entities(g)
        c.that(name+" 挖掘掉本体和一件库存",broken and found.get(block)==1 and found.get(item.split("[")[0])==1,found)
        g.command("kill @e[type=minecraft:item]")

PARTS={f.__name__:f for f in (charge,program,integration,craft,gui,persist,dimensions,placement,perf)}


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
    (EVIDENCE / "client.log").write_text("")
    trace = "run.log" if len(parts) == len(PARTS) else f"run-{','.join(parts)}.log"
    game = Game(args.task, open(EVIDENCE / trace, "w"))
    checks = Checks(game)
    started = time.monotonic()
    try:
        game.start()
        for part in parts:
            try:
                PARTS[part](game,checks)
            except (Exception, SystemExit) as exc:
                game.say(traceback.format_exc())
                checks.that(f"{part} 完整执行",False,str(exc))
                try:
                    game.shot(part+"-error.png")
                except (Exception,SystemExit):
                    pass
            if "stopped its group" in (EVIDENCE/"client.log").read_text(errors="replace"):
                checks.that("出现停组，终止后续场景",False,part)
                break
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
