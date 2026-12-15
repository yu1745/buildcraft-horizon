#!/usr/bin/env python3
"""WP31 实机验收。只在 bc103 槽位内运行。"""
import argparse
import json
from pathlib import Path
import wp09 as w

ROOT = w.ROOT
OUT = w.EVIDENCE = ROOT / "evidence/wp31"
P = (0, 200, 8)
KIND = "forestry_propolis"
PIPE = "buildcraftcompat:pipe_item_propolis"

def check(label, actual, expected):
    print(label, actual, flush=True)
    assert actual == expected, (label, actual, expected)

def craft(g):
    g.command("clear")
    g.setblock((3,200,0), "minecraft:crafting_table")
    ingredients = ["buildcraftcompat:propolis","minecraft:cyan_stained_glass","minecraft:diamond"]
    for item in ingredients:
        g.raw("give",item,1)
    g.stand(3.5,200,2.5)
    g.look_at((3.5,200.5,.5))
    g.click()
    check("工作台",g.raw("screen").get("craft_size"),3)
    for i,item in enumerate(ingredients):
        inv=g.raw("inventory")
        slot=next(s["slot"] for s in inv["hotbar"]+inv["main"] if s.get("item")==item)
        g.raw("click-slot",slot)
        g.wait(2)
        g.raw("click-slot",100+i)
        g.wait(2)
    result=next(s for s in g.raw("screen")["slots"] if s["slot"]==200)
    check("合成",(result["item"],result["count"]),(PIPE,8))
    g.raw("click-slot",200)
    g.wait(2)
    g.raw("click-slot",0)
    g.wait(2)
    g.raw("close")
    g.wait(3)
    check("取出",g.raw("inventory")["counts"].get(PIPE),8)

def open_pipe(g):
    g.stand(.5,200,5.5)
    g.look_at((.5,200.5,8.5))
    g.click()
    g.wait(3)
    check("打开管道菜单",g.status()["screen"] in ("inventory","container"),True)

def route(g):
    craft(g)
    g.stand(.5,200,5.5)
    g.raw("key","1","tap")
    g.look_at((.5,200.,8.5))
    g.click()
    check("放置", "kind="+KIND in g.block(*P),True)
    g.command("clear")
    east=(2,200,8)
    south=(0,200,9)
    g.setblock((1,200,8),w.pipe("stone_item"))
    for pos in (east,south):
        g.setblock(pos,"minecraft:chest")
    open_pipe(g)
    g.raw("scroll-at",410,79,0)
    g.wait(2)
    shot=g.shot("pipe.png")
    rect=w.ui_compare("pipe_propolis",w.BASELINE/"pipe_propolis/empty-window.png",shot,
                      (214,69,212,222),ROOT/"assets/buildcraftcompat/textures/gui/filter.png",[(0,0,212,222)])[0]
    print(rect,flush=True)
    for face in (3,5,5):
        g.raw("click-at",214+52,69+26+18*face)
        g.wait(3)
    g.shot("rules.png")
    g.raw("close")
    g.wait(3)
    print(g.command("data get block 0 200 8"),flush=True)
    g.bc("inject",*P,"west",7,"minecraft:gold_ingot",500)
    g.wait(40)
    check("优先出口",(g.chest(east,"minecraft:gold_ingot"),g.chest(south,"minecraft:gold_ingot")),(7,0))
    assert rect["pixel_match"]>=.97,rect

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--task",default="wp31")
    parser.add_argument("--only",default="route")
    args=parser.parse_args()
    OUT.mkdir(exist_ok=True,parents=True)
    for name in ("client.log","commands.log"):
        (OUT/name).unlink(missing_ok=True)
    g=w.Game(args.task)
    try:
        g.start()
        g.new_world("wp31")
        for part in args.only.split(","):
            {"route":route}[part](g)
        g.quit()
    except BaseException:
        if g.running():
            g.shot("failure.png")
        raise
    finally:
        g.stop()
        assert "stopped its group" not in (OUT/"client.log").read_text(errors="replace")
if __name__=="__main__":
    main()
