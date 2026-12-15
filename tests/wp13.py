#!/usr/bin/env python3
"""WP13 管道插件。只在 bc103 的隔离槽位运行。"""
import argparse
import ast
import json
import traceback
from pathlib import Path
import wp08 as pipes
from wp08 import TOP, face_point
import wp12

E = pipes.EVIDENCE = wp12.E = Path(__file__).resolve().parents[1] / "evidence/wp13"
P = (1, TOP, 4)
WOOD = pipes.PIPE + "[kind=wood_item]"
PULSAR = "buildcraftsilicon:plug/pulsar"
GATE = "buildcraftsilicon:gate"


def count(g, pos, item):
    return sum(s["count"] for s in g.raw("container", *pos)["slots"] if s and s["item"] == item)


def pulse(g, c):
    g.new_world("wp13-pulse")
    source, sink = (0, TOP, 4), (3, TOP, 4)
    signal = (1, TOP, 3)
    item = "minecraft:cobblestone"
    for pos, block in [(source, "minecraft:chest"), (sink, "minecraft:chest"),
                       (P, WOOD), ((2, TOP, 4), pipes.STONE_PIPE)]:
        g.raw("setblock", *pos, block)
    g.raw("container", *source, item, 6)
    g.stand(1.5, TOP, 6.5)
    g.raw("give", PULSAR, 2)
    g.mode("survival")
    g.raw("select", PULSAR)
    g.look_at(face_point(P, "south"))
    g.click()
    parts = g.parts(P)
    c.that("木管南面真实装入一个脉冲器", parts["plugs"] == {"south": "buildcraftsilicon:pulsar"}
           and g.inventory().get(PULSAR) == 1, parts)
    g.bc("plug", *P, "up", GATE)
    g.bc("gate", *P, "up", "0/buildcraft:redstone.input.active=buildcraft:pulsar.constant@south")
    g.wait(25)
    g.look_at(face_point(P, "south", .375))
    g.wait(2)
    aim = g.bc("aim", *P)
    c.that("门无信号时停机", "lit=0" in g.bc("gate", *P, "up")
           and count(g, source, item) == 6 and "Plug(3)" in aim, aim)
    c.that("插件重连后仍朝西侧箱子", "dir=4 " in g.bc("pipe", *P))
    g.bc("pulse_trace", *P)
    g.raw("setblock", *signal, "minecraft:redstone_block")
    g.wait(44)
    gate = g.bc("gate", *P, "up")
    left = count(g, source, item)
    c.that("门持续动作使木管实际抽取两件", "lit=1" in gate and left == 4, (gate, left))
    g.raw("setblock", *signal, "minecraft:air")
    g.bc("stats")
    g.bc("pipe", *P)
    g.command(f"data get block {P[0]} {P[1]} {P[2]}")
    g.shot("pulse.png")
    g.wait(24)
    rows = ast.literal_eval(g.bc("pulse_trace", *P))
    start = next(i for i, row in enumerate(rows) if row[2])
    end = next(i for i in range(start, len(rows)) if rows[i][2] == 8)
    c.that("逐刻相位、连续动作刷新与撤信号后的十刻倒计时",
           end-start >= 40 and len(rows) > end+10 and
           all(t == rows[0][0]+i and singles == 0 and
               stage == ((i-start+1) % 20 if start <= i <= end+8 else 0) and
               ticks == (0 if i < start else min(9, max(0, 8+end-i)))
               for i, (t, stage, ticks, singles) in enumerate(rows)), {"逐刻": rows})
    g.wait(76)
    actual = [count(g, p, item) for p in (source, sink)]
    c.that("撤销门信号后停止抽取且货物到达", actual == [4, 2]
           and "lit=0" in g.bc("gate", *P, "up"), actual)


def sensors(g, c):
    g.new_world("wp13-sensors")
    g.raw("setblock", *P, WOOD)
    g.raw("setblock", 0, TOP, 4, "minecraft:chest")
    g.raw("container", 0, TOP, 4, "minecraft:stone", 5)
    g.wait(5)
    for face, kind in [("up", "daylight_sensor"), ("north", "timer"), ("south", "pulsar"), ("down", "gate")]:
        g.bc("plug", *P, face, "buildcraftsilicon:" + kind)
    g.bc("gate", *P, "down", "0/buildcraft:light_bright@up=buildcraft:redstone.output")
    g.wait(5)
    c.that("正午光感读取上方天空光", g.parts(P)["signal"] == [15]*6)
    g.raw("setblock", 1, TOP+1, 4, "minecraft:stone")
    g.wait(5)
    c.that("遮光后关闭输出", g.parts(P)["signal"] == [0]*6)
    g.bc("gate", *P, "down", "0/buildcraft:light_dark@up=buildcraft:redstone.output")
    g.wait(4)
    c.that("遮光后暗触发器成立", g.parts(P)["signal"] == [15]*6)
    g.raw("setblock", 1, TOP+1, 4, "minecraft:glowstone")
    g.wait(5)
    c.that("方块光使暗触发器失效", g.parts(P)["signal"] == [0]*6)
    g.bc("gate", *P, "down", "0/buildcraft:timer_short=buildcraft:pulsar.single@south")
    g.bc("pulse_trace", *P)
    g.wait(121)
    rows = ast.literal_eval(g.bc("pulse_trace", *P))
    g.wait(20)
    remaining = count(g, (0, TOP, 4), "minecraft:stone")
    c.that("计时器经门单发抽取，每百刻一次", len(rows) >= 121 and
           all((single == 1) == (t % 100 < 19) for t, _, _, single in rows[20:]) and
           remaining == 5 - ((rows[-1][0]+2)//100 - (rows[0][0]-2)//100), (remaining, rows))



def stripes(g,c):
    g.new_world("wp13-stripes")
    q=(2,TOP,4)
    chest=(0,TOP,4)
    g.raw("setblock", *chest, "minecraft:chest")
    g.raw("setblock", *P, pipes.PIPE+"[kind=stripes_item]")
    g.wait(4)
    c.that("条纹管自动朝东", "dir=5 " in g.bc("pipe", *P))
    def feed(item):
        g.bc("inject", *P, "west", 1, item, 500)
        g.wait(4)
        return g.block(*q)
    def target(block):
        g.raw("setblock", *q, "minecraft:"+block)
    def return_trip(label,n):
        import re
        # 两段分别 ceil(0.5/0.02)=25 与 ceil(0.5/0.028)=18 刻。
        first=g.bc("probe",*P)
        def legs(line,face,speed,duration):
            times=re.findall(r"side="+face+r" colour=-1 speed="+speed+r" t=(\d+)\.\.(\d+)",line)
            return len(times)==n and all(int(b)-int(a)==duration for a,b in times)
        c.that(label+" 进入工作面",legs(first,"east to-centre","0[.]020",25),first)
        g.wait(24)
        second=g.bc("probe",*P)
        c.that(label+" 从中心返回西侧",legs(second,"west to-side","0[.]028",18),second)
        g.wait(18)
        c.that(label+" 离开管网", "items=0 " in g.bc("probe",*P))
    g.stand(2.5,TOP,7.5)
    g.look_at(face_point(P,"south"))
    b=feed("minecraft:cobblestone")
    c.that("管内方块物品在工作面放置", b=="minecraft:cobblestone",b)
    g.shot("stripes.png")
    target("stone")
    paid=g.bc("pipe","power",*P,80000000)
    g.wait(10)
    c.that("石头消耗80 MJ后破除",paid=="power 80000000 left 0" and g.block(*q)=="minecraft:air",paid)
    return_trip("石头掉落",1)
    c.that("钻石镐掉落物返回箱子",count(g,chest,"minecraft:cobblestone")==1)
    target("air")
    b=feed("minecraft:water_bucket")
    c.that("水桶放水",b.startswith("minecraft:water"),b)
    b=feed("minecraft:bucket")
    c.that("桶取源水",b=="minecraft:air",b)
    return_trip("两个桶",2)
    c.that("返回空桶和装水的桶",all(count(g,chest,"minecraft:"+i)==1 for i in ("bucket","water_bucket")))
    target("dirt")
    b=feed("minecraft:iron_hoe")
    c.that("锄土",b.startswith("minecraft:farmland"),b)
    return_trip("锄头",1)
    c.that("锄头回箱",count(g,chest,"minecraft:iron_hoe")==1)
    target("air")
    g.raw("setblock",2,TOP-1,4,"minecraft:farmland")
    b=feed("minecraft:wheat_seeds")
    c.that("播种",b.startswith("minecraft:wheat["),b)
    b=feed("minecraft:bone_meal")
    c.that("发射骨粉催熟作物","wheat[age=" in b and "age=0" not in b,b)
    target("oak_leaves")
    b=feed("minecraft:shears")
    c.that("剪叶",b=="minecraft:air",b)
    return_trip("剪刀和树叶",2)
    c.that("剪刀锄头和树叶回箱",all(count(g,chest,"minecraft:"+i)==1 for i in ("shears","iron_hoe","oak_leaves")))
    target("air")
    g.command(f"summon minecraft:minecart 2.5 {TOP} 4.5")
    g.wait(3)
    return_trip("矿车",1)
    c.that("未供能也会回收矿车",count(g,chest,"minecraft:minecart")==1)
    g.command(f"summon minecraft:sheep 2.5 {TOP} 4.5 {{NoAI:1b,Color:0b}}")
    feed("minecraft:shears")
    data=g.command("data get entity @e[type=minecraft:sheep,limit=1,sort=nearest] Sheared")
    c.that("实体交互剪羊毛","1b" in " ".join(data) and g.on_ground().get("minecraft:white_wool",0)>0,data)
    return_trip("剪羊后剪刀",1)
    c.that("两把剪刀均返回",count(g,chest,"minecraft:shears")==2)
    g.bc("plug", *P, "north", "buildcraftsilicon:timer")
    b=feed("buildcrafttransport:stone_item")
    c.that("延伸一格，插件随头移动", "kind=stripes_item" in b and "plug=true" in b and "kind=stone_item" in g.block(*P) and "plug=false" in g.block(*P)
           and not g.parts(P)["plugs"] and g.parts(q)["plugs"]=={"north":"buildcraftsilicon:timer"},b)
    g.shot("extension.png")
    g.raw("setblock",*chest,pipes.STONE_PIPE)
    g.wait(5)
    g.bc("inject",*q,"west",1,"buildcrafttransport:void_item",500)
    g.wait(4)
    c.that("回缩一格并保留插件","kind=stripes_item" in g.block(*P)
           and g.block(*q)=="minecraft:air" and g.parts(P)["plugs"]=={"north":"buildcraftsilicon:timer"})
    g.bc("plug",*P,"up",GATE)
    g.bc("gate",*P,"up","0/buildcraftcore:trigger.true=buildcraft:pipe.dir.south")
    g.wait(5)
    c.that("门将条纹工作面改向南方","dir=3 " in g.bc("pipe",*P))


def facade(mat,hollow=False):
    return '{facade:{states:[{state:{Name:"minecraft:'+mat+'"}}],isHollow:'+str(int(hollow))+'b}}'


DEVICES = [
    ("timer", "timer", None), ("light_sensor", "daylight_sensor", None),
    ("pulsar", "pulsar", None), ("lens", "lens", "{Damage:14}"),
    ("facade", "facade", facade("oak_planks")), ("power_adaptor", "power_adaptor", None),
    ("blocker", "blocker", None),
]


def mount(g,p,label,data=None,face="south"):
    item=("buildcrafttransport:plug_" if label in ("blocker","power_adaptor") else "buildcraftsilicon:plug/")+label
    g.command("clear @s")
    g.command("give @s "+item+("[custom_data="+data+"]" if data else ""))
    g.wait(3)
    g.raw("select",item)
    g.look_at(face_point(p,face))
    g.wait(2)
    held=g.raw("inventory")["held"]
    if not held or held["item"]!=item or held["count"]!=1:
        raise RuntimeError(held)
    g.click()
    g.wait(3)
    return held


def lifecycle(g,c):
    world=g.new_world("wp13-life")
    positions=[(2*i+1,TOP,4+(i%3)) for i in range(len(DEVICES))]
    wanted={}
    g.mode("survival")
    for p,(label,key,data) in zip(positions,DEVICES):
        g.raw("setblock",*p,WOOD)
        g.stand(p[0]+.5,TOP,p[2]+2.5)
        held=mount(g,p,label,data)
        item=held["item"]
        wanted[p]={"south":item.split(":")[0]+":"+key}
        parts=g.parts(p)
        c.that(label+" 生存单次放置",parts["plugs"]==wanted[p] and item not in g.inventory(),parts)
        g.look_at(face_point(p,"south",.375))
        g.wait(3)
        g.shot(label+".png")
        aim=g.bc("aim",*p)
        c.that(label+" 准星选中已装插件","Plug(3)" in aim,aim)
        if "Plug(3)" not in aim:
            continue
        broke=g.mine(lambda:not g.parts(p)["plugs"])
        c.that(label+" 只拆插件，精确掉落一件",broke and g.holdings().get(item)==1 and "kind=wood_item" in g.block(*p))
        # 实体带有初速度。使用实体选择器把这一件掉落送到玩家脚下，保留真实拾取和物品组件。
        if item not in g.inventory():
            g.command('tp @e[type=minecraft:item,distance=..5,sort=nearest,limit=1] @s')
        g.wait(14)
        if item not in g.inventory():
            c.that(label+" 实物拾取",False,g.raw("entities",12))
            continue
        g.raw("select",item)
        after=g.raw("inventory")["held"]
        c.that(label+" 取回相同物品组件",after==held,(held,after))
        g.stand(p[0]+.5,TOP,p[2]+2.5)
        g.look_at(face_point(p,"south"))
        g.click()
        g.wait(3)
    def verify(title):
        for i,p in enumerate(positions):
            parts=g.parts(p)
            dump=" ".join(g.command("data get block %d %d %d"%p))
            c.that(title+DEVICES[i][0],parts["plugs"]==wanted[p] and
                   (i!=3 or "Damage:14" in dump.replace(" ","")) and
                   (i!=4 or "minecraft:oak_planks" in dump),dump)
    verify("保存前")
    g.mode("creative")
    g.raw("tp",2000.5,TOP,2000.5)
    g.wait(30)
    gone=[g.bc("plug",*p) for p in positions]
    c.that("插件索引真实卸载",all("no pipe there" in msg for msg in gone),gone)
    g.stand(6.5,TOP,9.5)
    g.wait(20)
    verify("卸载返回")
    g.title()
    pid=g.process.pid
    g.quit()
    g.stop()
    g.start()
    g.open_world(world)
    c.that("同一存档新进程",pid!=g.process.pid,(pid,g.process.pid))
    verify("重进")


def adaptor(g,c):
    import re
    g.new_world("wp13-adaptor")
    motor=(1,TOP,3)
    source,sink=(0,TOP,4),(3,TOP,4)
    for pos,b in [(source,"minecraft:chest"),(sink,"minecraft:chest"),(P,WOOD),((2,TOP,4),pipes.STONE_PIPE)]:
        g.raw("setblock",*pos,b)
    g.bc("plug",*P,"north","buildcrafttransport:power_adaptor")
    g.raw("setblock",*motor,"buildcraftcore:engine[type=stone]")
    g.raw("setblock",2,TOP,3,"minecraft:redstone_block")
    g.wait(10)
    item="minecraft:stone"
    g.raw("container",*source,item,6)
    g.raw("container",*motor,"minecraft:coal",8)
    for _ in range(60):
        g.wait(10)
        if count(g,sink,item)==6:
            break
    g.bc("engine",*motor)
    g.shot("adaptor.png")
    paid=" ".join(g.command("data get block %d %d %d Pushed"%motor))
    c.that("适配器面真实引擎为六件货物支付六MJ",g.parts(P)["plugs"]=={"north":"buildcrafttransport:power_adaptor"}
           and count(g,source,item)==0 and count(g,sink,item)==6 and bool(re.search(r"\b6000000L",paid)),paid)


def panels(g,c):
    g.new_world("wp13-panels")
    g.mode("survival")
    for i,material in enumerate(["glass","blue_stained_glass","oak_log","stone"]):
        p=(3*i,TOP,3)
        g.raw("setblock",*p,pipes.STONE_PIPE)
        g.stand(p[0]+.5,TOP,5.5)
        mount(g,p,"facade",facade(material,i==3))
        parts=g.parts(p)
        c.that(material+" 伪装面存在",parts["plugs"]=={"south":"buildcraftsilicon:facade"},parts)
        g.shot(material+".png")
        g.raw("tp",p[0]+.5,TOP+2.5,p[2]+.5)
        g.wait(40)
        y=g.player()["position"][1]
        c.that(material+" 伪装碰撞顶面",abs(y-TOP-1)<.001,y)
        g.stand(p[0]+2.5,TOP,5.5)
        q=(p[0],TOP,4)
        g.raw("setblock",*q,pipes.STONE_PIPE)
        g.wait(4)
        c.that(material+" 实心封闭、空心允许连接",("south=true" in g.block(*p))==(i==3)
               and ("north=true" in g.block(*q))==(i==3),[g.block(*p),g.block(*q)])


def sections(g):
    """单独的诊断窗口。按客户端输出的到达时间估计各段，异步日志有排队误差。"""
    import time
    from collections import Counter
    rows=[]
    with (E/"client.log").open("rb",buffering=0) as stream:
        stream.seek(0,2)
        assert "pipe_trace 40" in g.bc("pipe_trace")
        deadline=time.monotonic()+3
        buf=b""
        while time.monotonic()<deadline:
            data=stream.read(8192)
            if not data:
                continue
            stamp=time.perf_counter_ns()
            *lines,buf=(buf+data).split(b"\n")
            for line in lines:
                if b"pipe_trace " in line:
                    rows.append((stamp,line.split(b"pipe_trace ")[-1].decode().strip()))
    elapsed=Counter()
    for (a,prev),(b,label) in zip(rows,rows[1:]):
        if label=="start":
            continue
        key={"pull":"pulses","pulled":"extract"}.get(label,label)
        elapsed[key]+=b-a
    labels=Counter(label for _,label in rows)
    ticks=labels["end"]
    if any(labels[name]!=40 for name in ("start","pulses","prepare","transport","schedule","save","pack","end")) or labels["pull"]!=labels["pulled"] or not labels["pull"]:
        raise RuntimeError(f"分段标记不完整 {labels}")
    data=dict(ticks=ticks,ms_per_tick={k:v/1e6/max(ticks,1) for k,v in elapsed.items()},rows=rows)
    (E/"sections.json").write_text(json.dumps(data,indent=2)+"\n")
    g.say(str(data["ms_per_tick"]))
    return ticks


def census(g):
    from collections import Counter
    raw=g.raw("entities",96)
    entities=raw["entities"]
    return {"stats":g.bc("stats"), "tracked":raw.get("tracked"),
            "types":dict(Counter(e["type"] for e in entities)),
            "drops":[e for e in entities if e.get("item")]}


def perf(g,c,diagnose=False):
    import re
    import statistics
    g.new_world("wp13-perf")
    g.raw("options-set","inactivityFpsLimit","minimized")
    g.raw("camera","pose",25,TOP+41,19,180,90)
    def sample():
        g.wait(80)
        g.bc("perf",160)
        frames=g.bench(5)
        g.wait(65)
        report=g.bc("perf")
        hit=re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)",report)
        if not hit or "ticks=160 running=false" not in report:
            raise RuntimeError(report)
        return {"report":report,"ms_per_tick":float(hit[2])/160,"frames":frames}
    def clear():
        g.raw("fill",0,TOP,0,49,TOP+2,39,"minecraft:air")
    runs=[]
    ids=["buildcraftsilicon:"+v for v in ("facade/stone","lens","daylight_sensor","timer","pulsar")]
    ids+=["buildcrafttransport:blocker","buildcrafttransport:power_adaptor"]
    for i in range(1 if diagnose else 3):
        clear()
        base=sample()
        entities={"baseline":census(g)}
        for row in range(20):
            g.raw("fill",0,TOP+2,row*2,49,TOP+2,row*2,WOOD)
        g.wait(80)
        installed=0
        for n in range(1000):
            pos=(n%50,TOP+2,2*(n//50))
            key=ids[n%len(ids)]
            line=g.bc("plug",*pos,"up",key)
            installed+=int("up="+key.split("/")[0]+":" in line)
        c.that("1000 根混合插件均已装入",installed==1000,installed)
        idle=sample()
        entities["idle"]=census(g)
        g.shot(f"perf-{i}.png")
        clear()
        g.wait(50)
        active=[(10+3*x,TOP+2,9+3*z) for x in range(8) for z in range(8)]
        for x,y,z in active:
            g.raw("setblock",x,y,z,WOOD)
            g.raw("setblock",x-1,y,z,"minecraft:chest")
            g.raw("setblock",x+1,y,z,"minecraft:chest")
            g.raw("container",x-1,y,z,"minecraft:stone",64)
        g.wait(24)
        for pos in active:
            g.bc("plug",*pos,"up","buildcraftsilicon:pulsar/manual")
        start=[count(g,(x-1,y,z),"minecraft:stone") for x,y,z in active]
        entities["start"]=census(g)
        full=sample()
        entities["end"]=census(g)
        draw=g.bc("pipe_draw")
        entities["render"]=draw
        g.shot(f"active-{i}.png")
        visible=re.search(r"moving=64 visible=(\d+) rejected=0",draw)
        c.that("64 个活动活塞与在途货物均提交，无拒绝",bool(visible and int(visible[1])>64),draw)
        end=[count(g,(x-1,y,z),"minecraft:stone") for x,y,z in active]
        c.that("64 个脉冲器各自抽取物品",all(a-b>=8 and b>0 for a,b in zip(start,end)),[start,end])
        sinks=[count(g,(x+1,y,z),"minecraft:stone") for x,y,z in active]
        c.that("64 个收箱均实际收到石头", min(sinks)>0,sinks)
        c.that("没有管道溢出或地面石头",all("dropped=0 " in e["stats"] and
               not any(d["item"]["item"]=="minecraft:stone" for d in e["drops"])
               for e in (entities["start"],entities["end"])),entities)
        if diagnose:
            g.say(str(entities))
            c.that("四十刻分段边界完整",sections(g)==40)
            # 仅诊断绘制争用。保持同一位置与工作负载，向天空看，结果不用于验收。
            g.raw("camera","pose",25,TOP+41,19,180,-90)
            sky=sample()
            g.raw("camera","pose",25,TOP+41,19,180,90)
            (E/"diagnose.json").write_text(json.dumps(dict(baseline=base,idle=idle,full=full,
                sky=sky,entities=entities,start=start,end=end,sinks=sinks),indent=2)+"\n")
            return
        # 计时已结束。先停下每组，再取两端库存，不能直接清除仍有在途物品的管道。
        for pos in active:
            g.bc("plug",*pos,"up","none")
        left=[count(g,(x-1,y,z),"minecraft:stone") for x,y,z in active]
        right=[count(g,(x+1,y,z),"minecraft:stone") for x,y,z in active]
        drained=census(g)
        entities["drained"]=drained
        c.that("停机后逐组守恒且在途归零",all(a+b==64 and b>=8 for a,b in zip(left,right))
               and " items=0 " in drained["stats"] and " dropped=0 " in drained["stats"],
               [left,right,drained])
        c.that("拆下插件后活动批次清空","moving=0 visible=0 rejected=0"==g.bc("pipe_draw"))
        runs.append({"entities":entities,"sinks":sinks,"baseline":base,"idle":idle,"full":full,"delta":idle["ms_per_tick"]-base["ms_per_tick"]})
        (E/"perf.json").write_text(json.dumps(runs,indent=2)+"\n")
    for title,values,limit in [
        ("千根空闲每刻增量",[r["delta"] for r in runs],.1),
        ("64 活动每刻总量",[r["full"]["ms_per_tick"] for r in runs],1),
        ("千根同屏帧时间 p95",[r["idle"]["frames"]["frame_p95_ms"] for r in runs],5)]:
        c.that(title,statistics.median(values)<=limit,values)


def lenses(g,c):
    g.new_world("wp13-lens")
    g.raw("setblock",*P,pipes.STONE_PIPE)
    g.mode("survival")
    # 南面染红，东面红滤镜，北面蓝滤镜。另设无滤镜的西侧出口以验证优先级。
    for face,where,damage in [("south",(1.5,TOP,6.5),14),("east",(3.5,TOP,4.5),30),("north",(1.5,TOP,1.5),27)]:
        g.stand(*where)
        mount(g,P,"lens","{Damage:%d}"%damage,face)
    dump=" ".join(g.command("data get block %d %d %d"%P)).replace(" ","")
    c.that("三个透镜分别保留颜色和模式",all("plugdata_"+face+":{Damage:"+str(d)+"}" in dump for face,d in
          [("south",14),("north",27),("east",30)]),dump)
    g.stand(3.2,TOP,6.7)
    g.look_at(face_point(P,"south"))
    g.shot("route.png")
    exits=[(2,TOP,4),(1,TOP,3),(0,TOP,4)]
    for p in exits:
        g.raw("setblock",*p,"minecraft:chest")
    g.wait(5)
    item="minecraft:iron_ingot"
    for _ in range(8):
        g.bc("inject",*P,"south",2,item,500)
    g.wait(12)
    got=[count(g,p,item) for p in exits]
    c.that("红色物品优先送至同色滤镜",got==[16,0,0],got)
    g.raw("setblock",*exits[0],"minecraft:air")
    g.wait(5)
    for _ in range(8):
        g.bc("inject",*P,"south",2,item,500)
    g.wait(12)
    got=[count(g,p,item) for p in exits[1:]]
    c.that("异色拒绝，余下的普通出口收齐",got==[0,16],got)


def craft(g,c):
    g.new_world("wp13-craft")
    item="buildcraftsilicon:plug/facade"
    g.raw("setblock",*P,"minecraft:crafting_table")
    g.stand(1.5,TOP,6.5)
    g.mode("survival")
    g.command("give @s "+item+"[custom_data="+facade("oak_planks")+"]")
    g.wait(4)
    for hollow in [1,0]:
        g.look_at((1.5,TOP+.5,4.5))
        g.click()
        g.wait(5)
        inv=g.raw("inventory")
        pos=next(i["slot"] for i in inv["hotbar"]+inv["main"] if i.get("item")==item)
        g.raw("click-slot",pos)
        g.raw("click-slot",104)
        g.wait(4)
        slots=g.raw("screen")["slots"]
        result=next((v for v in slots if v["slot"]==200),{})
        c.that("单格互换结果为一件伪装",result.get("item")==item and result.get("count",1)==1,result)
        g.raw("click-slot",200,"shift")
        g.wait(4)
        g.raw("close")
        g.wait(3)
        g.raw("select",item)
        held=g.raw("inventory")["held"]
        nbt=str(held.get("components")).replace(" ","")
        c.that("互换保留材料，只改变空心位",("isHollow:%db"%hollow) in nbt and "oak_planks" in nbt and held["count"]==1,held)


PARTS = {"lenses":lenses,"craft":craft, "perf":perf, "lifecycle":lifecycle, "panels":panels, "adaptor":adaptor, "pulse": pulse, "sensors": sensors, "stripes": stripes}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp13")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    E.mkdir(parents=True, exist_ok=True)
    name = args.only
    log = E / "client.log"
    log.unlink(missing_ok=True)
    with (E / f"run-{name}.log").open("w") as stream:
        g = wp12.Game(args.task, stream)
        c = pipes.Checks(g)
        try:
            g.start()
            for part in name.split(","):
                try:
                    if part=="diagnose":
                        perf(g,c,True)
                    else:
                        PARTS[part](g, c)
                except (Exception, SystemExit):
                    c.that(part + " 执行", False, {"异常": traceback.format_exc()})
                    if "stopped its group" in log.read_text(errors="replace"):
                        break
                    g.shot(part + "-error.png")
        finally:
            g.stop()
            (E / "client.pid").unlink(missing_ok=True)
            if log.exists():
                c.that("模组未停组", "stopped its group" not in log.read_text(errors="replace"))
                log.replace(E / f"client-{name}.log")
            (E / f"summary-{name}.json").write_text(json.dumps(c.results, ensure_ascii=False, indent=2)+"\n")
        return int(bool(c.failed()))


if __name__ == "__main__":
    raise SystemExit(main())
