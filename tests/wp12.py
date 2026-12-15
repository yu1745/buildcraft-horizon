#!/usr/bin/env python3
"""WP12 门的实机验收。只通过 bc103 运行。"""
import argparse
import json
import os
import subprocess
import sys
from pathlib import Path
import wp08 as pipes
from wp08 import TOP, STONE_PIPE, face_point, plug_face_point, gained
from PIL import Image, ImageChops

E = pipes.EVIDENCE = Path(__file__).resolve().parents[1] / "evidence/wp12"
ITEM = "buildcraftsilicon:plug/gate"
ID = "buildcraftsilicon:gate"
P = (0, TOP, 0)
LEVER = (-1, TOP, 0)
LAMP = (1, TOP, 0)


class Game(pipes.Game):
    def raw(self,*words,timeout=90):
        with open(E/"client.log","rb") as stream:
            stream.seek(getattr(self,"offset",0))
            chunk=stream.read()
            self.offset=stream.tell()
        if b"stopped its group" in chunk:
            raise RuntimeError("stopped its group")
        return super().raw(*words,timeout=timeout)

    def start(self):
        opts = self.dir / "options.txt"
        lines = opts.read_text().splitlines() if opts.exists() else []
        opts.write_text("\n".join([s for s in lines if not s.startswith("guiScale:")] + ["guiScale:2"])+"\n")
        os.environ.update(BC_WIDTH="1280", BC_HEIGHT="720")
        super().start()

    def drag(self, x, y, a, b):
        self.raw("drag-at", x, y, a, b)
        self.wait(4)

    def toggle(self):
        self.raw("interact", *LEVER, "south")
        self.wait(8)

    def view(self, name):
        self.look_at(plug_face_point(P, "south"))
        self.wait(4)
        return self.shot(name+".png")


def compare(c, tag):
    base = pipes.ROOT.parent / "ui-baseline/bcce/gate"
    metrics = E / f"{tag}.json"
    subprocess.run([sys.executable,pipes.ROOT / "tools/ui-compare",base / f"{tag}-window.png",
                    E / f"{tag}.png", E / f"{tag}-compare.png", "--baseline-screen",base,
                    "--current-body","232","112","176","135","--metrics",metrics,
                    "--rect","0","0","176","135","--rect","61","16","54","18"],
                   check=True)
    for rect in json.loads(metrics.read_text())["rects"]:
        c.that(f"门界面 {tag} 与基线一致",rect["within_8"] >= 0.97,rect)


def basic(g, c):
    g.new_world("gate")
    g.raw("setblock", *P, STONE_PIPE)
    g.raw("setblock", *LAMP, "minecraft:redstone_lamp")
    g.raw("setblock", *LEVER, "minecraft:lever[face=floor,facing=north,powered=false]")
    g.raw("give", ITEM, 3)
    g.stand(0.5, TOP, 2.5)
    g.mode("survival")
    c.that("服务端发放的门已同步到背包",g.inventory().get(ITEM)==3)
    g.raw("select", ITEM)
    before = g.holdings()
    g.look_at(face_point(P, "south"))
    g.click()
    g.wait(4)
    state = g.parts(P)
    c.that("生存右键放门并仅消耗一件", state["plugs"] == {"south": ID}
           and before.get(ITEM,0)-g.holdings().get(ITEM,0)==1, state)
    g.command("clear @s")
    g.look_at(plug_face_point(P, "south"))
    g.click()
    g.wait(4)
    g.shot("empty.png")
    g.raw("menu")
    g.drag(187,155,302,137)
    g.drag(435,155,338,137)
    g.raw("scroll-at", 120,80,0)
    g.shot("active.png")
    g.raw("close")
    compare(c,"empty")
    compare(c,"active")
    g.wait(4)
    g.command("data get block 0 %d 0"%TOP)
    dark=g.view("dark")
    c.that("初始熄灭", "lit=false" in g.block(*LAMP) and g.parts(P)["signal"]==[0]*6)
    g.toggle()
    lit=g.view("lit")
    def red(path):
        # 灯芯左上，避开准星、砖框和旁边的红石灯。
        pixels=Image.open(path).convert("RGB").crop((610,328,630,345))
        return sum(r>140 and r>4*max(b,g) for r,g,b in pixels.getdata())
    c.that("LED 灯芯由暗红变亮红",red(dark)==0 and red(lit)>=320,{"暗":red(dark),"亮":red(lit)})
    state=g.parts(P)
    c.that("拉杆开启门向六面输出并点亮灯", "powered=true" in g.block(*LEVER)
           and "lit=true" in g.block(*LAMP) and state["signal"]==[15]*6,state)
    g.toggle()
    g.bc("gate",*P,"south")
    for side in pipes.WAYS:
        g.bc("input",*P,side)
    after=g.view("reset")
    c.that("LED 复位熄灭",red(after)==0,red(after))
    c.that("复位后灯灭且无输出", "powered=false" in g.block(*LEVER)
           and "lit=false" in g.block(*LAMP) and g.parts(P)["signal"]==[0]*6)
    g.look_at(plug_face_point(P,"south"))
    before=g.holdings()
    broke=g.mine(lambda: not g.parts(P)["plugs"])
    c.that("只拆门，掉一件门",broke and "plug=false" in g.block(*P)
           and gained(before,g.holdings())=={ITEM:1},g.holdings())


def variants():
    yield "",1,0,0
    for material,n in (("iron",2),("nether_brick",4),("gold",8)):
        for logic in ("and","or"):
            for modifier,div,t,a in (("no_modifier",1,0,0),("lapis",1,1,0),("quartz",2,1,1),("diamond",2,3,3)):
                yield f"/{material}_{logic}_{modifier}",n//div,t,a


def layout(index,n,t,a):
    rows=min(n,4)
    cols=n//rows
    width=18*(3+t+a)
    x=(176-cols*width-(cols-1)*18)//2+(index//rows)*(width+18)
    return 232+x,(360-117-rows*18)//2+16+index%rows*18


def panels(g,c):
    g.new_world("variants")
    g.raw("setblock",*P,STONE_PIPE)
    g.stand(0.5,TOP,2.5)
    sheet=Image.open(pipes.ROOT/"assets/buildcraftlib/textures/gui/misc_slots.png").convert("RGBA")
    blocked=Image.alpha_composite(sheet.crop((0,0,18,18)),sheet.crop((18,0,36,18))).convert("RGB").resize((36,36),Image.Resampling.NEAREST)
    empty=sheet.crop((0,0,18,18)).convert("RGB").resize((36,36),Image.Resampling.NEAREST)
    def match(im,x,y,expected=empty):
        crop=im.crop((2*x,2*y,2*x+36,2*y+36))
        return sum(max(v)<=8 for v in ImageChops.difference(expected,crop).getdata())/(36*36)
    for suffix,n,t,a in variants():
        g.bc("plug",*P,"south",ID+suffix)
        g.look_at(plug_face_point(P,"south"))
        g.click()
        g.raw("scroll-at",100,80,0)
        shot=g.shot("panel-"+(suffix[1:] or "basic")+".png")
        im=Image.open(shot).convert("RGB")
        scores=[]
        for i in range(n):
            x,y=layout(i,n,t,a)
            for cell in [0,t+2]:
                scores.append(match(im,x+18*cell,y))
            # 空语句的参数槽有禁用蒙层，按整格对照。
            for cell in [*range(1,t+1),*range(t+3,t+3+a)]:
                scores.append(match(im,x+18*cell,y,blocked))
        c.that("变体槽位 "+(suffix or "基础门"),min(scores)>=0.97,{"行":n,"触发参数":t,"动作参数":a,"各格":scores})
        g.raw("close")
        g.bc("plug",*P,"south","none")


def circuit(g,c):
    g.new_world("gate-wires")
    g.stand(0.5,TOP,2.5)
    b=(1,TOP,1)
    lamp=(2,TOP,1)
    path=[P,(1,TOP,0),b]
    for pos in path:
        g.raw("setblock",*pos,STONE_PIPE)
    g.raw("setblock",*lamp,"minecraft:redstone_lamp")
    g.raw("setblock",*LEVER,"minecraft:lever[face=floor,facing=north,powered=false]")
    g.wait(8)
    g.bc("plug",*P,"south",ID)
    g.bc("plug",*b,"up",ID+"/iron_and_no_modifier")
    # 折线先向东再向南，转角在中间管的西南角。
    for pos,corner in zip(path,[7,3,2]):
        g.bc("wire",*pos,corner,"red")
    g.bc("gate",*P,"south","0/buildcraft:redstone.input.active=buildcraft:pipe.wire.output.red")
    g.bc("gate",*b,"up","0/buildcraft:pipe.wire.input.red.active=buildcraft:redstone.output")
    g.wait(8)
    for on in (True,False):
        g.toggle()
        states=[g.parts(pos) for pos in path]
        c.that("转角管线传递拉杆状态 "+str(on),
               ("powered="+str(on).lower()) in g.block(*LEVER)
               and all(bool(s["powered"])==on for s in states)
               and states[-1]["signal"]==[15*on]*6
               and ("lit="+str(on).lower()) in g.block(*lamp),states)
        g.shot(f"circuit-{on}.png")
    for logic in ("and","or"):
        g.bc("plug",*b,"up","none")
        g.bc("plug",*b,"up",ID+"/iron_"+logic+"_no_modifier")
        g.bc("gate",*b,"up","1/buildcraft:pipe.wire.input.red.active=buildcraft:redstone.output;buildcraftcore:trigger.true=-")
        g.wait(8)
        detail=g.bc("gate",*b,"up")
        c.that(logic+" 两条件只满足第二个", "links=1" in detail and "triggers=2 " in detail
               and ("lit=true" if logic=="or" else "lit=false") in g.block(*lamp),detail)
        g.toggle()
        c.that(logic+" 两条件都满足","lit=true" in g.block(*lamp)
               and "triggers=3 " in g.bc("gate",*b,"up"),g.parts(b))
        g.toggle()

    for colour in ["blue","yellow","green"]:
        for pos,corner in zip(path,[7,3,2]):
            g.bc("wire",*pos,corner,colour)
        g.bc("gate",*P,"south",f"0/buildcraft:redstone.input.active=buildcraft:pipe.wire.output.{colour}")
        g.bc("gate",*b,"up",f"0/buildcraft:pipe.wire.input.{colour}.active=buildcraft:redstone.output")
        for on in (True,False):
            g.toggle()
            states=[g.parts(pos) for pos in path]
            c.that("转角管线 "+colour+" "+str(on),
                   all(s["wires"][corner]==colour and s["powered"]==(1<<corner if on else 0)
                       for s,corner in zip(states,[7,3,2]))
                   and states[0]["outputs"]==(["south:"+colour] if on else [])
                   and states[-1]["signal"]==[15*on]*6
                   and ("lit="+str(on).lower()) in g.block(*lamp),{"管道":states})


def targets(g,c):
    import wp11
    g.new_world("gate-targets")
    target=(1,TOP,0)
    def setblock(pos,state):
        g.raw("setblock",*pos,state)
        g.wait(4)
    def gate(pos,trigger,shift=None):
        # 在实际可选列表中按原图标找槽，随后拖入并核对服务端的语句和面。
        icons={
            "buildcraft:engine.stage.blue@east":"engineheat_blue",
            "buildcraft:fluid.empty@east":"liquidcontainer_empty",
            "buildcraft:energyStoredhigh@east":"energy_storage_high",
            "buildcraft:pipe_contains_items":"pipecontents_containsitems",
            "buildcraft:pipe_contains_fluids":"pipecontents_containsfluids",
            "buildcraftcore:trigger.true":"true",
        }
        g.stand(pos[0]+0.5,TOP,pos[2]+2.5)
        g.look_at(face_point(pos,"south",0.375))
        g.click()
        g.raw("scroll-at",100,80,0)
        shot=g.shot("choices-"+icons[trigger]+("-"+str(shift) if shift is not None else "")+".png")
        screen=Image.open(shot).convert("RGB")
        def drag_icon(icon,left):
            ns="buildcrafttransport" if "pipecontents" in icon or "limiter" in icon else "buildcraftcore"
            image=Image.open(pipes.ROOT/f"assets/{ns}/textures/gui/triggers/{icon}.png").convert("RGBA")
            sheet=Image.open(pipes.ROOT/"assets/buildcraftlib/textures/gui/misc_slots.png").convert("RGBA")
            # 空罐与分档图标的外框相同，透明区域也要和对应面的槽底一起比较。
            row=108 if left and "@east" in trigger else 0
            slot=sheet.crop((0,row,18,row+18))
            slot.alpha_composite(image,(1,1))
            expected=slot.convert("RGB").resize((36,36),Image.Resampling.NEAREST)
            def score(x,y):
                crop=screen.crop((2*x-18,2*y-18,2*x+18,2*y+18))
                return sum(max(px)<=8 for px in ImageChops.difference(expected,crop).getdata())/1296
            xs=[223,205,187,169] if left else [417,435,453,471]
            ratio,x,y=max((score(x,y),x,y) for x in xs for y in range(155,340,18))
            c.that("可选图标 "+icon,ratio>=0.97,{"匹配":ratio,"位置":[x,y]})
            g.drag(x,y,302 if left else 338,137)
        drag_icon("trigger_"+icons[trigger],True)
        drag_icon("action_redstoneoutput" if shift is None else "trigger_limiter_m"+str(0 if shift==6 else 256),False)
        g.raw("close")
        line=g.bc("gate",*pos,"south")
        action="buildcraft:redstone.output" if shift is None else f"buildcraft:pipe.power_limit.iron_s{shift}"
        c.that("界面拖入 "+trigger+" 和 "+action, "t0="+trigger.replace("@east","@5") in line and "a0="+action+"@6" in line,line)
    def verify(pos,on,label):
        line=g.bc("gate",*pos,"south")
        c.that(label, f"lit={int(on)} triggers={int(on)} actions={int(on)}" in line
               and g.parts(pos)["signal"]==[int(on)*15]*6,line)
    setblock(P,STONE_PIPE)
    g.bc("plug",*P,"south",ID)
    setblock(target,"buildcraftcore:engine[type=wood]")
    gate(P,"buildcraft:engine.stage.blue@east")
    verify(P,True,"引擎蓝色阶段")
    g.command(f"data merge block 1 {TOP} 0 {{Heat:150.0d}}")
    g.wait(4)
    verify(P,False,"引擎升温后不再为蓝色")
    setblock(target,"buildcraftfactory:tank")
    gate(P,"buildcraft:fluid.empty@east")
    verify(P,True,"储罐空")
    g.bc("fluid","put",*target,"water",1000)
    g.wait(4)
    verify(P,False,"注水后储罐非空")
    setblock(target,"buildcraftenergy:mj_dynamo")
    gate(P,"buildcraft:energyStoredhigh@east")
    verify(P,False,"发电机低储能")
    g.bc("mj","set",*target,1000000000)
    g.wait(4)
    g.bc("mj",*target)
    verify(P,True,"发电机高储能")
    setblock(target,"minecraft:air")
    gate(P,"buildcraft:pipe_contains_items")
    verify(P,False,"物品管空")
    g.bc("inject",*P,"west",8,"minecraft:gold_ingot",20)
    g.wait(2)
    g.bc("pipe",*P)
    verify(P,True,"检测在途物品")
    fp=(3,TOP,3)
    setblock(fp,pipes.PIPE+"[kind=stone_fluid]")
    g.bc("plug",*fp,"south",ID)
    gate(fp,"buildcraft:pipe_contains_fluids")
    verify(fp,False,"流体管空")
    g.bc("fpipe","seed",*fp,"water",1000)
    g.wait(3)
    verify(fp,True,"检测流体管中的水")
    engine=(0,TOP,6)
    wood=(1,TOP,6)
    iron=(2,TOP,6)
    sink=(3,TOP,6)
    setblock(engine,"buildcraftcore:engine[type=creative,facing=east]")
    setblock((0,TOP-1,6),"minecraft:redstone_block")
    setblock(wood,wp11.pipe("wood_power"))
    setblock(iron,wp11.pipe("iron_power"))
    g.bc("plug",*iron,"south",ID)
    setblock(sink,wp11.CONVERTER)
    wp11.set_converter(g,sink,0)
    for shift in [6,0]:
        gate(iron,"buildcraftcore:trigger.true",shift)
        g.wait(10)
        before=wp11.engine_line(g,engine)
        g.wait(100)
        after=wp11.engine_line(g,engine)
        value=wp11.probe(g,iron)
        diff=after["pushed"]-before["pushed"]
        c.that(f"动力管门动作档位 {shift} 与引擎实际付出",value.get("shift")==shift and before["pushed"]>=0
               and (diff==0 if shift else diff>0),{"前":before,"后":after,"管":value})


def perf(g,c):
    import re
    import statistics
    g.new_world("gate-perf")
    g.raw("options-set","inactivityFpsLimit","minimized")
    g.raw("camera","pose",8,TOP+19,8,180,90)
    positions=[(2*x,TOP,2*z) for z in range(8) for x in range(8)]
    def sample():
        ticks=160
        g.bc("perf",ticks)
        frames=g.bench(5)
        g.wait(65)
        report=g.bc("perf")
        hit=re.search(r"level_tick_post calls=(\d+) total_ms=([\d.]+)",report)
        if not hit or f"ticks={ticks} running=false" not in report:
            raise RuntimeError(report)
        return {"report":report,"ms_per_tick":float(hit[2])/ticks,"frames":frames}
    runs=[]
    for i in range(3):
        g.raw("fill",0,TOP,0,15,TOP,15,"minecraft:air")
        g.wait(40)
        base=sample()
        for x,y,z in positions:
            g.raw("setblock",x,y,z,STONE_PIPE)
            g.raw("setblock",x+1,y,z,"minecraft:redstone_block")
        g.wait(10)
        for pos in positions:
            line=g.bc("plug",*pos,"up",ID+"/nether_brick_and_no_modifier")
            if ID+"/nether_brick_and_no_modifier" not in line:
                raise RuntimeError(line)
        g.wait(40)
        idle=sample()
        # 每个位置都由真实红石方块供电，求值前没有任何输出。
        rule="buildcraft:redstone.input.active=buildcraft:redstone.output"
        for pos in positions:
            g.bc("gate",*pos,"up","7/"+";".join([rule]*4))
        g.wait(40)
        lines=[g.bc("gate",*p,"up") for p in positions]
        c.that("64 扇门各有四条已触发的规则",all("links=7 lit=1 triggers=15 actions=8" in x for x in lines),lines[0])
        full=sample()
        g.shot(f"perf-{i}.png")
        runs.append({"baseline":base,"idle":idle,"full":full,"delta":idle["ms_per_tick"]-base["ms_per_tick"]})
        (E/"perf.json").write_text(json.dumps(runs,indent=2)+"\n")
    for title,values,limit in [
        ("空门每 tick 增量",[r["delta"] for r in runs],0.1),
        ("满载每 tick 总量",[r["full"]["ms_per_tick"] for r in runs],2),
        ("同屏 64 扇门帧 p95",[r["full"]["frames"]["frame_p95_ms"] for r in runs],5)]:
        c.that(title,statistics.median(values)<=limit,{"窗口":values,"中位数":statistics.median(values),"门槛":limit})


def copier(g,c):
    g.new_world("gate-copy")
    tool="buildcraftsilicon:gate_copier"
    g.raw("give",tool,1)
    positions=[P,(3,TOP,1),(-2,TOP,3),(1,TOP,5)]
    kinds=["/iron_and_no_modifier","/iron_and_no_modifier","/gold_or_diamond",""]
    for pos,suffix in zip(positions,kinds):
        g.raw("setblock",*pos,STONE_PIPE)
        g.bc("plug",*pos,"south",ID+suffix)
    g.bc("gate",*P,"south","1/buildcraftcore:trigger.true=-;buildcraftcore:trigger.true=buildcraft:redstone.output")
    g.bc("gate",*positions[-1],"south","0/buildcraft:redstone.input.active=-")
    g.mode("survival")
    g.raw("select",tool)
    def use(pos):
        g.stand(pos[0]+0.5,TOP,pos[2]+2.5)
        g.look_at(face_point(pos,"south",0.375))
        g.wait(2)
        hit=g.raw("state")["looking_at"]["block"]
        c.that("复制器准星命中门 "+str(pos),hit["pos"]==list(pos) and hit["face"]=="south",hit)
        g.click()
        g.wait(4)
        return g.bc("gate",*pos,"south")
    source=use(P)
    for pos in positions[1:3]:
        result=use(pos)
        c.that("同类复制" if pos==positions[1] else "容量足够跨材料复制",
               "links=1 lit=1" in result and "t0=buildcraftcore:trigger.true" in result
               and "a1=buildcraft:redstone.output" in result
               and (source==result if pos==positions[1] else "gold_or_diamond" in result),result)
    before=g.bc("gate",*positions[-1],"south")
    after=use(positions[-1])
    c.that("容量不足整份拒绝",before==after and "t0=buildcraft:redstone.input.active" in after,after)
    g.shot("copier.png")


def persist(g,c):
    world=g.new_world("gate-persist")
    g.raw("setblock",*P,STONE_PIPE)
    g.raw("setblock",*LAMP,"minecraft:redstone_lamp")
    g.bc("plug",*P,"south",ID+"/iron_and_no_modifier")
    g.bc("gate",*P,"south","1/buildcraftcore:trigger.true=-;buildcraftcore:trigger.true=buildcraft:redstone.output")
    g.wait(12)
    before=g.bc("gate",*P,"south")
    def check(label):
        detail=g.bc("gate",*P,"south")
        c.that(label,detail==before and "links=1 lit=1" in detail and "a1=buildcraft:redstone.output" in detail
               and g.parts(P)["signal"]==[15]*6 and "lit=true" in g.block(*LAMP),detail)
    check("存盘前分组、输出、灯")
    g.raw("tp",2000.5,TOP,2000.5)
    g.wait(30)
    gone=g.bc("gate",*P,"south")
    c.that("走远后插件索引确实卸载","没有管道" in gone,gone)
    g.stand(0.5,TOP,4.5)
    g.wait(20)
    check("真卸载回来")
    g.title()
    pid=g.process.pid
    g.quit()
    g.stop()
    g.start()
    g.open_world(world)
    c.that("新进程加载相同存档",pid!=g.process.pid,{"旧":pid,"新":g.process.pid})
    check("重进存档")
    nether="execute in minecraft:the_nether run "
    g.command(nether+"forceload add 0 0 15 15")
    g.wait(30)
    g.command(nether+f"setblock 0 {TOP} 0 {STONE_PIPE}")
    g.wait(12)
    g.command(nether+f"bc plug 0 {TOP} 0 south {ID}")
    g.command(nether+f"bc gate 0 {TOP} 0 south 0/buildcraft:redstone.input.active=buildcraft:redstone.output")
    g.wait(8)
    line=g.command(nether+f"bc gate 0 {TOP} 0 south")[-1]
    c.that("下界同坐标不同配置无输出","clay_brick_and_no_modifier links=0 lit=0" in line
           and "t0=buildcraft:redstone.input.active" in line,line)
    check("主世界同坐标保持输出")


def faces(g,c):
    g.new_world("six-gates")
    pos=(0,TOP+2,0)
    g.raw("setblock",*pos,STONE_PIPE)
    g.raw("give",ITEM,6)
    g.mode("survival")
    g.raw("select",ITEM)
    expected={}
    for i,(side,x,y,z) in enumerate([("down",0.5,0,0.5),("north",0.5,1,-2.5),
             ("east",3.5,1,0.5),("south",0.5,1,3.5),("west",-2.5,1,0.5),("up",0.5,3,2.5)]):
        if y:
            g.raw("setblock",int(x//1),TOP+y-1,int(z//1),"minecraft:stone")
        # 控制端 tp 从管下斜向上移动时会被上方碰撞箱挡回。用服务端瞬移并核对落点。
        g.command(f"tp @s {x} {TOP+y} {z}")
        g.wait(4)
        actual=g.player()["position"]
        c.that("站位 "+side,all(abs(a-b)<0.05 for a,b in zip(actual,[x,TOP+y,z])),actual)
        g.look_at(face_point(pos,side))
        g.click()
        g.wait(4)
        expected[side]=ID
        actual=g.parts(pos)["plugs"]
        c.that("六面共存 "+side,actual==expected,actual)
        t=["buildcraftcore:trigger.true","buildcraft:redstone.input.active"][i%2]
        g.bc("gate",*pos,side,"0/"+t+"=buildcraft:redstone.output")
    g.wait(6)
    for i,side in enumerate(expected):
        line=g.bc("gate",*pos,side)
        c.that("逐面独立 "+side,"lit="+str(1-i%2) in line and "a0=buildcraft:redstone.output" in line,line)
    g.shot("six-gates.png")


def render(g,c):
    """每个面一张 8×5，先 25 种物品，再 15 种仅烘焙的状态。镜头固定，从外侧正视。"""
    import wp11
    g.new_world("gate-render")
    center=(10,TOP+12,10)
    keys=[key for key,*_ in variants()]
    extra=[f"{m}_{l}_{r}" for m in ("clay_brick","iron","nether_brick","gold") for l in ("and","or")
           for r in ("no_modifier","lapis","quartz","diamond","prismarine")
           if r=="prismarine" or (m=="clay_brick" and (l!="and" or r!="no_modifier"))]
    assert len(keys)+len(extra)==40
    g.stand(0.5,TOP,12.5)
    pipes.hud(g)
    for face,(axis,sign) in pipes.WAYS.items():
        g.raw("fill",1,TOP+3,1,19,TOP+21,19,"minecraft:air")
        entries=[]
        for i,suffix in enumerate(keys+[""]*len(extra)):
            pos=list(center)
            # 从面外看向中心，水平坐标按镜头的右方向取值。
            right=sign if axis==2 else -sign if axis==0 else 1
            pos[0 if axis!=0 else 2]+=right*(i%8-3)*2
            pos[1 if axis!=1 else 2]+=(2-i//8)*2
            g.raw("setblock",*pos,STONE_PIPE)
            entries.append((pos,suffix))
        g.wait(5)
        for pos,suffix in entries:
            g.bc("plug",*pos,face,ID+suffix)
        for (pos,_),name in zip(entries[len(keys):],extra):
            result=g.bc("gate",*pos,face,"model/"+name)
            c.that("仅外观 "+face+" "+name,result=="buildcraftsilicon:block/gate/"+name+"_west",result)
        g.wait(12)
        at=[x+0.5 for x in center]
        at[axis]+=sign*9
        wp11.camera(g,at,[x+0.5 for x in center])
        g.shot("render-"+face+".png")
        got=[g.parts(pos)["plugs"] for pos,suffix in entries]
        c.that("实机各变体朝向 "+face,got==[{face:ID+suffix} for _,suffix in entries],{"实际":got})
    g.raw("camera","off")
    pipes.hud(g)


def edit(g,c):
    world=g.new_world("gate-edit")
    g.raw("setblock",*P,STONE_PIPE)
    g.stand(0.5,TOP,2.5)
    g.bc("plug",*P,"south",ID+"/iron_and_quartz")
    def show():
        g.look_at(face_point(P,"south",0.375))
        g.click()
        g.raw("menu")
    def read():
        g.raw("close")
        return g.bc("gate",*P,"south")
    show()
    g.drag(187,155,284,137)
    g.drag(435,155,338,137)
    g.drag(302,137,302,137)
    g.drag(356,137,356,137)
    g.shot("params.png")
    saved=read()
    c.that("编辑输入输出参数",saved.count("GateSideOnly(true)")==2 and "t0=buildcraft:redstone.input.active" in saved
           and "a0=buildcraft:redstone.output" in saved,saved)
    show()
    g.raw("scroll-at",100,80,0)
    g.shot("reopened.png")
    g.drag(223,155,284,137)
    g.drag(417,155,338,137)
    cleared=read()
    c.that("拖入空语句清除两侧","t0=" not in cleared and "a0=" not in cleared
           and "iron_and_quartz" in cleared and "t0=" in saved and "a0=" in saved,cleared)
    show()
    g.drag(187,155,284,137)
    g.drag(435,155,338,137)
    g.drag(302,137,302,137)
    g.drag(356,137,356,137)
    restored=read()
    g.title()
    g.quit()
    g.stop()
    g.start()
    g.open_world(world)
    g.stand(0.5,TOP,2.5)
    show()
    g.raw("scroll-at",100,80,0)
    shot=g.shot("restarted.png")
    result=read()
    box=(550,256,730,292)
    a=Image.open(E/"reopened.png").convert("RGB").crop(box)
    b=Image.open(shot).convert("RGB").crop(box)
    c.that("真实界面配置进新进程仍原样",saved==restored==result and saved.count("GateSideOnly(true)")==2
           and ImageChops.difference(a,b).getbbox() is None,result)


def assembly(g,c):
    """用组装台产物完成一次放置、两行门编辑与拆下回收。"""
    import wp24
    g.new_world("gate-assembly")
    table=(0,TOP,0)
    chest=(1,TOP,0)
    pos=(0,TOP,3)
    g.mode("survival")
    g.raw("setblock",*table,"buildcraftsilicon:assembly_table")
    g.raw("setblock",*chest,"minecraft:chest")
    g.raw("setblock",*pos,STONE_PIPE)
    g.wait(4)
    for ingredient in ("minecraft:redstone","minecraft:iron_ingot"):
        g.bc("inv","fill",*table,"center",ingredient,1)
    g.wait(8)
    wp24.save_and_power(g,table,"buildcraftsilicon:assembly/iron_chipset",20_000_000_000)
    chipset=wp24.wait_chest(g,chest,"buildcraftsilicon:redstone_chipset/iron")
    c.that("铁芯片组装完成","buildcraftsilicon:redstone_chipset/iron" in chipset,chipset)
    wp24.copy_slot(g,chest,0,table,0)
    g.bc("inv","empty",*chest)
    g.wait(10)
    wp24.save_and_power(g,table,"buildcraftsilicon:assembly/gate/and_iron_no_modifier",20_000_000_000)
    dump=wp24.wait_chest(g,chest,ITEM)
    before=wp24.give_produced(g,chest,ITEM)
    c.that("组装台产物带门变体","gate:{logic:0b,material:1b,modifier:0b}" in wp24.flat_snbt(dump)
           and "gate" in str(before.get("components")),before)
    g.raw("setblock",3,TOP,3,"minecraft:crafting_table")
    g.stand(3.5,TOP,5.5)
    for logic in [1,0]:
        g.look_at((3.5,TOP+0.5,3.5))
        g.click()
        g.wait(4)
        screen=g.raw("screen")
        c.that("工作台打开 "+str(logic),screen.get("craft_size")==3,screen.get("screen"))
        inv=g.raw("inventory")
        slot=next(s["slot"] for s in inv["hotbar"]+inv["main"] if s.get("item")==ITEM)
        for cell in [slot,104,200,slot]:
            g.raw("click-slot",cell)
            g.wait(3)
        g.raw("close")
        g.wait(3)
        output=g.raw("inventory").get("held") or {}
        components=wp24.flat_snbt(output.get("components") or "")
        c.that("工作台翻转组装台门到 "+str(logic),output.get("item")==ITEM
               and f"logic:{logic}b" in components and "material:1b" in components and "modifier:0b" in components,output)
    g.stand(0.5,TOP,5.5)
    g.look_at(face_point(pos,"south"))
    g.click()
    g.wait(4)
    actual=g.bc("gate",*pos,"south")
    c.that("组装台物品真实放置后识别为铁门",g.parts(pos)["plugs"]=={"south":ID}
           and "iron_and_no_modifier" in actual and not g.inventory().get(ITEM),actual)
    g.look_at(face_point(pos,"south",0.375))
    g.click()
    g.drag(187,146,302,146)
    g.drag(435,146,338,146)
    g.shot("assembly.png")
    g.raw("close")
    actual=g.bc("gate",*pos,"south")
    c.that("铁门第二行可编辑且保留材料","iron_and_no_modifier" in actual
           and "t1=buildcraft:redstone.input.active" in actual and "a1=buildcraft:redstone.output" in actual,actual)
    g.look_at(face_point(pos,"south",0.375))
    broke=g.mine(lambda:not g.parts(pos)["plugs"])
    # The dropped gate keeps moving (and has a pickup delay), so a single teleport to where it was
    # sometimes left the player out of reach: follow it until it is picked up, up to 3 seconds.
    drops=[]
    for _ in range(15):
        if any(s.get("item")==ITEM for s in (lambda inv: inv.get("hotbar",[])+inv.get("main",[]))(g.raw("inventory"))):
            break
        drops=[e for e in g.raw("entities",12).get("entities",[]) if (e.get("item") or {}).get("item")==ITEM]
        if drops:
            g.command("tp @s "+" ".join(map(str,drops[0]["pos"])))
        g.wait(4)
    left = [e["item"] for e in g.raw("entities",12).get("entities",[])
            if (e.get("item") or {}).get("item")==ITEM]
    picked = g.inventory().get(ITEM,0)
    c.that("拆下的组装台门恰好掉落一件",len(drops)<=1 and
           picked + sum(stack["count"] for stack in left) == 1, (picked,left,drops))
    c.that("拆下的铁门全部拾取且地面无残留", picked == 1 and not left, (picked,left))
    g.raw("select",ITEM)
    g.wait(2)
    after=g.raw("inventory").get("held") or {}
    c.that("拆下的组装台门保留原物品组件且不复制门程序",broke and after.get("item")==ITEM
           and after.get("components")==before.get("components"),after)


PARTS={"basic":basic,"assembly":assembly,"edit":edit,"render":render,"copier":copier,"persist":persist,"faces":faces,"panels":panels,"circuit":circuit,"targets":targets,"perf":perf}

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--task",default="wp12")
    parser.add_argument("--only",default=",".join(PARTS))
    args=parser.parse_args()
    E.mkdir(parents=True,exist_ok=True)
    log=E/"client.log"
    log.unlink(missing_ok=True)
    g=Game(args.task,open(E/("run-"+args.only+".log"),"w"))
    c=pipes.Checks(g)
    try:
        g.start()
        for part in args.only.split(","):
            try:
                PARTS[part](g,c)
            except (Exception,SystemExit) as exc:
                import traceback
                c.that(part+" 脚本执行",False,{"错误":str(exc),"栈":traceback.format_exc()})
                if "stopped its group" in log.read_text(errors="replace"):
                    raise
                g.shot(part+"-error.png")
                if g.raw("state").get("menu"):
                    g.raw("close")
    finally:
        g.stop()
        (E/"client.pid").unlink(missing_ok=True)
        if log.exists():
            c.that("模组未停组","stopped its group" not in log.read_text(errors="replace"))
        # 分段运行也保留每段的完整结果及客户端日志，防止后段覆盖前段。
        import shutil
        name=args.only
        (E/f"summary-{name}.json").write_text(json.dumps(c.results,ensure_ascii=False,indent=2)+"\n")
        if log.exists():
            shutil.copyfile(log,E/f"client-{name}.log")
        (E/"summary.json").write_text(json.dumps(c.results,ensure_ascii=False,indent=2)+"\n")
    return int(bool(c.failed()))

if __name__=="__main__":
    raise SystemExit(main())
