#!/usr/bin/env python3
"""WP18 实机验收，仅由 bc103 调用。"""
import argparse
import gzip, json, re, statistics, shutil, zipfile
from wp18_save import Save, census
import time
from pathlib import Path
import wp05

OUT = Path(__file__).resolve().parents[1] / "evidence/wp18"
wp05.EVIDENCE = OUT
OIL = "buildcraftenergy:oil"
SOURCE = OIL + "[level=0]"
SEED = 25890
X, Z = 368, 287


class Game(wp05.Game):
    def raw(self, *words, **kwargs):
        if (OUT/"client.log").exists() and "stopped its group" in (OUT/"client.log").read_text(errors="replace"):
            raise AssertionError("模组停组")
        return super().raw(*words, **kwargs)

    def world(self, name, seed=SEED):
        if self.in_world():
            self.title()
        self.raw("open", name, seed, "creative", timeout=120)
        self.hdb.loaded(300)
        self.command("gamerule minecraft:spawn_mobs false")
        self.command("time set noon")
        self.command("weather clear")
        self.command("gamerule minecraft:advance_time false")

    def visit(self, x, z):
        self.command(f"tp @s {x + .5} 180 {z + .5}")
        self.hdb.loaded(120)
        self.wait(10)

    def scan(self, x, y, z, a, b, c):
        result = {}
        step = 32768 // ((a-x+1)*(c-z+1))
        for low in range(y,b+1,step):
            box = (x,low,z,a,min(low+step-1,b),c)
            for i,j,k,state in self.raw("simulation blocks", *box)["blocks"]:
                result[i,j,k] = state
        return result

    def hold(self, item, count=1):
        self.command("clear")
        self.raw("give", item, count)
        self.wait(4)
        self.raw("select", item)
        self.wait(4)

    def held(self):
        return (self.raw("inventory").get("held") or {}).get("item")


def chain(g):
    g.world("Wp18Chain")
    g.visit(X,Z)
    column = g.scan(X,-64,Z,X,200,Z)
    g.say(str(column))
    assert column.get((X,-41,Z)) == SOURCE
    top = max(y for (_,y,_),state in column.items() if state == SOURCE)
    assert top >= 62+32
    g.put((X+1,top,Z), "minecraft:glass")
    g.stand(X+1,top+1,Z)
    g.command("gamemode survival")
    g.hold("minecraft:bucket")
    g.look(90,60)
    g.wait(3)
    g.shot("取油.png")
    assert g.held() == "minecraft:bucket"
    g.raw("use-item")
    g.wait(6)
    assert g.held() == OIL+"_bucket" and g.block_at((X,top,Z)) != SOURCE
    tank = X+1,top+1,Z-2
    g.put(tank,"buildcraftfactory:tank")
    g.raw("interact", *tank, "south")
    g.wait(8)
    info = g.command("bc tank info %d %d %d" % tank)[-1]
    assert "local=buildcraftenergy:oil:1000/" in info and g.held()=="minecraft:bucket", info
    g.shot("装罐.png")
    g.say("自然油井取桶装罐通过")


def dump(name, obj):
    (OUT/(name+".json")).write_text(json.dumps(obj,ensure_ascii=False,indent=2)+"\n")


def pregen(g, radius=528):
    g.raw("command", f"pregen start {radius} square 0 0")
    end = time.monotonic()+500
    while time.monotonic()<end:
        time.sleep(2)
        for line in g.raw("messages",8)["chat"]:
            match = re.search(r"Done.*?(\d+) of (\d+) chunks .*?([\d.]+) chunks/s",line)
            if match:
                assert int(match[1])==int(match[2])==(2*(radius//16)+1)**2
                return 1000/float(match[3])
    raise AssertionError("预生成未完成")


def survey(g):
    g.world("Wp18Survey")
    ms = pregen(g)
    g.title()
    report = census(Save(g,"Wp18Survey"))
    dump("普查",dict(report,每区块毫秒=ms))


def picture(g, name, x, z, y):
    g.raw("camera pose",x+22,y+17,z+31,145,27)
    g.wait(10)
    g.shot(name+".png")
    g.raw("camera off")


def snapshot(g, name):
    g.visit(X,Z)
    blocks = g.scan(X-12,-64,Z-11,X+11,159,Z+13)
    # 只比较生成的源和泉，流动等级取决于实际经过的流体刻。
    sources = {p for p,v in blocks.items() if v==SOURCE}
    springs = {p for p,v in blocks.items() if v.startswith("buildcraftcore:spring[type=oil")}
    assert len(springs)==1,springs
    sphere = {(X+i,-41+j,Z+k) for i in range(-9,10) for j in range(-9,10)
              for k in range(-9,10) if i*i+j*j+k*k<=81}
    assert sphere<=sources, sorted(sphere-sources)[:15]
    top = max(y for x,y,z in sources if (x,z)==(X,Z))
    assert all((X,y,Z) in sources for y in range(-41,top+1))
    # 覆盖最远地表枝条，用非对称边界检查各区块。
    surface = g.scan(X-45,40,Z-46,X+46,top+2,Z+45)
    sources.update(p for p,v in surface.items() if v==SOURCE)
    g.say(f"{name} 油源 {len(sources)}，泉 {springs}，柱顶 {top}")
    with gzip.GzipFile(OUT/(name+".json.gz"),"wb",mtime=0) as f:
        f.write(json.dumps(sorted(sources|springs)).encode())
    return sources,springs,top


def order(g):
    g.world("Wp18Spiral")
    for x,z in [(X-152,Z-110),(X-124,Z+97),(X+85,Z+88),(X+76,Z-48)]:
        g.visit(x,z)
    reference = snapshot(g,"螺旋")
    picture(g,"自然喷泉",X,Z,reference[2]-16)
    g.world("Wp18Other",SEED+1)
    g.visit(X,Z)
    assert g.block_at((X,-41,Z)) != SOURCE
    g.world("Wp18Jump")
    g.visit(X+192,Z+135)
    assert snapshot(g,"远跳")==reference
    g.world("Wp18Resume")
    g.visit(X-128,Z-10)
    g.raw("save")
    g.title()
    save = Save(g,"Wp18Resume")
    chunks = {(x>>4,z>>4) for x,y,z in reference[0]}
    before = {c for c in chunks if save.chunk(*c)}
    g.say(f"存盘前油田区块 {sorted(before)}，重进需补 {sorted(chunks-before)}")
    assert before and chunks-before
    g.quit()
    g.start()
    g.world("Wp18Resume")
    assert snapshot(g,"重进")==reference


def variant(g, mode):
    # 仅修改 103 容器中的副本。停客户端后切换结构定义，保留其余所有模组内容。
    g.quit()
    hmod = g.dir/"horizon-mods/buildcraft.hmod"
    original = g.dir/"wp18-original.hmod"
    if not original.exists():
        shutil.copyfile(hmod,original)
    if mode=="stock":
        shutil.copyfile(original,hmod)
    else:
        with zipfile.ZipFile(original) as src,zipfile.ZipFile(hmod,"w") as out:
            for info in src.infolist():
                path = info.filename
                if mode=="off" and path.startswith("data/buildcraftenergy/worldgen/structure_set/oil_v1_"):
                    continue
                data = src.read(info)
                if mode=="lake" and path.startswith("data/buildcraftenergy/worldgen/structure/oil_v1_") and not path.endswith("normal.json"):
                    obj = json.loads(data)
                    obj.update({"buildcraft:lakes":True,"buildcraft:biome_bonus":3})
                    data = json.dumps(obj).encode()
                out.writestr(info,data)
    shutil.rmtree(g.dir/".horizon-cache",ignore_errors=True)
    g.start()


def lake(g):
    variant(g,"lake")
    try:
        g.world("Wp18Lake")
        pregen(g)
        g.title()
        report = census(Save(g,"Wp18Lake"),True)
        dump("沉积配置",report)
        _,x,z,_ = next(row for row in report["起点"].values() if row[0]=="P")
        g.world("Wp18Lake")
        g.visit(x,z)
        blocks = g.scan(x-6,40,z-6,x+6,150,z+6)
        assert sum(v==SOURCE for v in blocks.values())>50
        picture(g,"沉积油湖",x,z,max(j for (_,j,_),v in blocks.items() if v==SOURCE))
    finally:
        variant(g,"stock")


def performance(g):
    data = {"stock":[],"off":[]}
    try:
        for i in range(3):
            for mode in (["stock","off"] if i%2==0 else ["off","stock"]):
                variant(g,mode)
                g.world("Wp18"+mode+str(i))
                data[mode].append(pregen(g))
                g.title()
                dump("生成耗时",data)
    finally:
        variant(g,"stock")
    assert statistics.median(data["stock"]) <= statistics.median(data["off"])*1.10,data


PARTS = {"chain":chain,"survey":survey,"order":order,"lake":lake,"perf":performance}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", default="wp18")
    parser.add_argument("--only", default=",".join(PARTS))
    args = parser.parse_args()
    OUT.mkdir(parents=True,exist_ok=True)
    (OUT/"client.log").write_text("")
    with (OUT/("run-"+args.only+".log")).open("w") as log:
        game = Game(args.task,log)
        try:
            game.start()
            for name in args.only.split(","):
                game.say(name)
                PARTS[name](game)
        except BaseException:
            if game.running():
                try:
                    game.shot("失败.png")
                except Exception:
                    pass
            raise
        finally:
            try:
                game.quit()
            finally:
                game.stop()
                assert "stopped its group" not in (OUT/"client.log").read_text(errors="replace")


if __name__ == "__main__":
    main()
