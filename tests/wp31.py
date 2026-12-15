#!/usr/bin/env python3
"""WP31 实机验收。只在 bc103 槽位内运行。"""
import argparse
import re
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
    select(g,3,1)
    select(g,5,2)
    g.shot("rules.png")
    g.raw("close")
    g.wait(3)
    print(g.command("data get block 0 200 8"),flush=True)
    g.bc("inject",*P,"west",7,"minecraft:gold_ingot",500)
    g.wait(40)
    check("优先出口",(g.chest(east,"minecraft:gold_ingot"),g.chest(south,"minecraft:gold_ingot")),(7,0))
    g.raw("give minecraft:apple 1")
    g.wait(3)
    open_pipe(g)
    select(g,5,3)
    g.raw("click-slot 0")
    g.wait(3)
    g.raw("click-at",214+88,69+26+18*5)
    g.wait(4)
    g.raw("click-slot 0")
    g.wait(3)
    g.shot("sample.png")
    g.raw("close")
    g.wait(3)
    check("样本不消耗",g.raw("inventory")["counts"]["minecraft:apple"],1)
    totals={}
    for item,n in [("apple",3),("clay_ball",1),("iron_ingot",6),("apple",2),("clay_ball",4)]:
        item="minecraft:"+item
        totals[item]=totals.get(item,0)+n
        g.bc("inject",*P,"west",n,item,500)
        g.wait(18)
        expected=(totals[item],0) if item=="minecraft:apple" else (0,totals[item])
        check("样本分流 "+item,(g.chest(east,item),g.chest(south,item)),expected)
    assert rect["pixel_match"]>=.97,rect

def select(g,face,rule):
    g.raw("click-at",214+52,69+26+18*face)
    g.wait(2)
    if face==3:
        g.shot("selector.png")
    index = [4,2,6,17][rule]
    g.raw("click-at",214+20+16*(index%11),69+158+16*(index//11))
    g.wait(3)

def aim(g,pos,here):
    g.stand(*here)
    g.look_at(tuple(v+.5 for v in pos))
    g.wait(3)
    target=g.raw("state")["looking_at"]["block"]
    check("准星",target["pos"],list(pos))

def report(g,pos,here,name,*expected):
    aim(g,pos,here)
    g.wait(6)
    line=g.bc("sight")
    g.shot(name+".png")
    check(name+" 提示",all(t in line for t in (str(list(pos)),*expected)),True)
    from PIL import Image
    image=Image.open(OUT/(name+".png")).convert("RGB")
    # HUD 顶框与白色标题在同一截屏中出现。
    check(name+" 面板",image.getpixel((640,10)),(172,131,220))
    assert (255,255,255) in set(image.crop((160,20,1120,39)).getdata())
    return line

def hud(g):
    g.command("clear")
    g.setblock(P,w.pipe(KIND))
    g.setblock((1,200,8),w.pipe("stone_item"))
    g.setblock((0,200,9),"minecraft:chest")
    g.wait(5)
    g.bc("inject",*P,"west",13,"minecraft:apple",1)
    report(g,P,(.5,200,5.5),"pipe-hud","Pipe: buildcraftcompat:forestry_propolis","Connections: 2","Items in transit: 13","Mass: 0.20 kpg")
    engine=(4,200,7)
    g.setblock(engine,"buildcraftcore:engine[type=stone]")
    report(g,engine,(4.5,200,4.5),"engine","Engine: Stirling","Stage: Blue","Heat: ","Redstone: No","MJ","Mass: 1.50 kpg")
    tank=(-3,200,6)
    g.setblock(tank,"buildcraftfactory:tank")
    report(g,tank,(-2.5,200,3.5),"tank","0 / 16000 mB","Mass: 0.50 kpg")
    g.raw("look",0,-80)
    g.wait(4)
    check("移开准星",g.bc("sight"),"none")

def guide(g):
    g.command("clear")
    g.raw("give","buildcraftlib:guide",1)
    g.raw("key 1 tap")
    g.raw("look 0 -60")
    g.click()
    g.wait(3)
    for action in ("click-at 167 66","type propolis","key f4 tap"):
        g.raw(action)
        g.wait(3)
    g.shot("search.png")
    assert "Apiarist's Pipe" in str(g.raw("chat-log 1"))
    g.raw("click-at 206 118")
    g.wait(3)
    g.raw("key f4 tap")
    g.wait(3)
    g.shot("guide.png")
    line=str(g.raw("chat-log 1"))
    assert "buildcraftcompat:pipe/forestry_propolis" in line and "buildcraftcompat:pipe_item_propolis" in line,line
    g.raw("key escape tap")
    g.wait(3)

def persist(g):
    g.command("clear")
    g.setblock(P,w.pipe(KIND))
    # forget 会保留有货的记录，空管才会在卸载时移除。
    g.setblock((6,200,11),w.pipe("stone_item"))
    east=(1,200,8)
    g.setblock(east,"minecraft:chest")
    open_pipe(g)
    select(g,5,2)
    g.raw("close")
    g.wait(3)
    g.bc("inject",*P,"west",11,"minecraft:emerald",1)
    g.wait(24)
    def saved():
        line=" ".join(g.command("data get block 0 200 8 rules"))
        assert re.search(r"0[Bb]?,\s*2[Bb]?\]",line),line
        check("同区块空管已加载",g.stats()["pipes"],2)
        check("管内物品",g.stats()["items"],11)
        assert "Items in transit: 11" in g.bc("sight")
    aim(g,P,(.5,200,5.5))
    g.wait(6)
    saved()
    g.raw("tp 1000 220 1000")
    for _ in range(40):
        g.wait(10)
        if g.stats()["pipes"]==1:
            break
    check("确已卸载",g.stats()["pipes"],1)
    check("卸载保留货物",g.stats()["items"],11)
    g.raw("tp 0.5 200 5.5")
    g.wait(20)
    aim(g,P,(.5,200,5.5))
    g.wait(6)
    saved()
    g.quit()
    g.start()
    g.open_world(g.worlds[-1])
    aim(g,P,(.5,200,5.5))
    g.wait(6)
    saved()
    for _ in range(55):
        if g.chest(east,"minecraft:emerald")==11:
            break
        g.wait(10)
    check("重进后抵达",g.chest(east,"minecraft:emerald"),11)
    check("送达后管内清空",g.stats()["items"],0)
    assert "Items in transit" not in g.bc("sight")
    g.command("gamemode survival")
    g.raw("give","minecraft:diamond_pickaxe",1)
    g.wait(4)
    aim(g,P,(.5,200,5.5))
    g.raw("mouse left down")
    try:
        for _ in range(15):
            g.wait(2)
            if g.block(*P)=="minecraft:air":
                break
    finally:
        g.raw("mouse left up")
    check("拆除",g.block(*P),"minecraft:air")
    g.stand(.5,200,8.5)
    g.wait(14)
    check("拾取",g.raw("inventory")["counts"].get(PIPE),1)
    g.command("gamemode creative")

def perf(g):
    import statistics
    import wp17
    g.command("clear")
    g.stand(.5,200,4.5)
    g.raw("look 0 -60")
    points=[(x*3+dx,200,z*3+dz) for x in range(-2,2) for z in range(3,7) for dx,dz in ((0,0),(1,0),(1,1),(0,1))]
    def setup(kind,full):
        g.raw("fill -6 200 9 4 200 19 minecraft:air")
        g.wait(5)
        g.raw("command kill @e[type=item]")
        check("清场",g.stats()["pipes"],0)
        if not kind:
            return
        for p in points:
            g.setblock(p,w.pipe(kind))
        g.wait(10)
        check("管数",g.stats()["pipes"],64)
        if full:
            for p in points:
                if kind==KIND:
                    assert g.bc("pipe","unfiltered",*p)=="open"
                assert "injected 64" in g.bc("inject",*p,"up",64,"minecraft:gold_ingot",100)
        g.wait(25)
    def window(kind,full):
        setup(kind,full)
        n=4096 if full else 0
        check("窗口前",g.stats()["items"],n)
        assert g.bc("perf",120)=="profiling 120 ticks"
        g.wait(125)
        r=wp17.profile_report(g,120)
        assert "level_tick_post" in r["hooks"]
        check("窗口后",g.stats()["items"],n)
        r["ms"]=sum(h["total_ms"] for h in r["hooks"].values())/r["ticks"]
        return r
    rows=[]
    for i in range(3):
        data={}
        for label,kind,full in [("empty",None,False),("idle",KIND,False),("stone","stone_item",True),("full",KIND,True)]:
            data[label]=window(kind,full)
        data["idle_delta"]=data["idle"]["ms"]-data["empty"]["ms"]
        data["full_delta"]=data["full"]["ms"]-data["stone"]["ms"]
        rows.append(data)
        (OUT/"perf.json").write_text(json.dumps(rows,indent=2))
    assert g.bc("perf",60)=="profiling 60 ticks"
    assert g.bc("guidetrace")=="trace started"
    trace=[]
    for i in range(5):
        g.wait(5)
        trace.append(g.bc("guidepeak" if i==4 else "guidedrain"))
    (OUT/"trace.json").write_text(json.dumps(trace,indent=2))
    assert all(0<int(re.search(r"samples=(\d+)",s)[1])<4096 for s in trace)
    assert "level_tick_post" in " ".join(trace)
    assert max(map(int,re.findall(r'": (\d+)'," ".join(trace))))<50000000
    assert statistics.median(d["idle_delta"] for d in rows)<=.05
    assert statistics.median(d["full_delta"] for d in rows)<=.2

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--task",default="wp31")
    parser.add_argument("--only",default="route,hud,guide,persist,perf")
    args=parser.parse_args()
    OUT.mkdir(exist_ok=True,parents=True)
    for name in ("client.log","commands.log"):
        (OUT/name).unlink(missing_ok=True)
    g=w.Game(args.task)
    try:
        g.start()
        failures=[]
        for part in args.only.split(","):
            g.new_world("wp31-"+part)
            try:
                {"route":route,"hud":hud,"guide":guide,"persist":persist,"perf":perf}[part](g)
            except Exception:
                import traceback
                traceback.print_exc()
                g.shot("failure-"+part+".png")
                failures.append(part)
                assert "stopped its group" not in (OUT/"client.log").read_text(errors="replace")
        g.quit()
        assert not failures,failures
    except BaseException:
        if g.running():
            g.shot("failure.png")
        raise
    finally:
        g.stop()
        assert "stopped its group" not in (OUT/"client.log").read_text(errors="replace")
if __name__=="__main__":
    main()
