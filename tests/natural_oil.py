"""Fresh survival world. Only the work platform, crafting table, redstone
signals, vanilla ingredients, water, storage, travel, the heat exchanger and its hot-side oil are supplied by the harness.
Oil must already be present before any setup. Use a dedicated task directory.
"""
import argparse
import os

import wp07
import wp14
import wp15
import wp17
import wp21
import wp22
import wp32 as player
from wp32 import check, craft, place, coal, use_face, count, STIRLING

OIL = "buildcraftenergy:oil"
SPOUT = "buildcraftenergy:spout_oil[level=0]"
GAS = "buildcraftenergy:fuel_gaseous"
BUCKET = "minecraft:bucket"


def photo(g, name, eye, target):
    g.raw("key f1 tap")
    wp21.camera_pose(g, eye, target)
    g.wait(10)
    g.shot(name + ".png")
    g.raw("camera off")
    g.raw("key f1 tap")
    g.wait(3)


def run(g):
    g.raw("open", f"NaturalOil-{os.getpid()}", 25890, "survival", timeout=120)
    g.hdb.loaded(300)
    g.raw("select", 9)
    g.raw("select", 1)
    g.command("time set noon")
    g.command("weather clear")
    g.command("gamerule minecraft:spawn_mobs false")
    g.command("gamemode spectator")
    g.command("tp @s 386 108 314 146 26")
    g.hdb.loaded(120)
    g.wait(30)
    x, z = 368, 287
    column = g.raw("simulation blocks", x, -64, z, x, 180, z)["blocks"]
    sources = [y for _, y, _, state in column if state == SPOUT]
    check("天然油柱贯穿球心", -41 in sources and max(sources) > 90, sources)
    top = max(sources)
    g.shot("natural.png")
    photo(g, "well", (x+28, top+8, z+36), (x,top-16,z))
    photo(g, "near", (x-13, top-12, z+14), (x,top-18,z))
    y = player.Y = top + 2
    player.TABLE = (x - 5, y, z)
    g.raw("fill", x-8, y-1, z-6, x+14, y-1, z+7, "minecraft:stone")
    g.set(*player.TABLE, "minecraft:crafting_table")
    g.stand(x + .5, y, z + 2.5)
    g.command("gamemode survival")
    g.command("tick rate 60")
    pump, tank, dist = (x,y,z), (x+1,y,z), (x+5,y,z)
    for pos, name in [(tank,"tank"), (pump,"pump"), (dist,"distiller")]:
        item = "buildcraftfactory:" + name
        craft(g, item)
        place(g, pos, item, item)
    g.set(x, y-1, z, "minecraft:air")
    for a in (x, x+5):
        motor = (a,y,z-1)
        craft(g, STIRLING)
        place(g, motor, STIRLING, "facing=south", -1)
        coal(g, motor)
    g.set(x, y, z-2, "minecraft:redstone_block")
    for _ in range(250):
        amount = wp14.info(g,tank).get("amount",0)
        if amount >= 3000:
            break
        g.wait(5)
    g.set(x, y, z-2, "minecraft:air")
    stats = wp15.miner(g,pump)
    check("连续抽取天然喷柱入罐", amount >= 3000 and stats["operations"] >= 3
          and wp14.info(g,tank)["fluid"] == OIL, [amount, stats])
    photo(g, "pumped", (x+4, y+3, z+4), (x,y,z))
    craft(g, BUCKET)
    use_face(g,tank,BUCKET,"south")
    check("储罐取原油桶", count(g,OIL+"_bucket") == 1, g.raw("inventory")["counts"])
    use_face(g,dist,OIL+"_bucket","south")
    check("蒸馏器收到原油", wp17.contents(g,dist)[0]["in"][1] == 1000, wp17.contents(g,dist))
    g.set(x+5,y,z-2,"minecraft:redstone_block")
    ray, engine = (x+10,y,z), (x+10,y,z-1)
    for pos,item in [(ray,"buildcraftsilicon:laser"), (engine,"buildcraftenergy:engine_iron")]:
        craft(g,item)
        place(g,pos,item,"facing=south", -1 if pos == engine else 1)
    table, box = (x+10,y,z+3), (x+11,y,z+3)
    assembly = "buildcraftsilicon:assembly_table"
    craft(g, assembly)
    place(g, table, assembly, assembly)
    g.set(*box,"minecraft:chest")
    for _ in range(700):
        tanks = wp17.contents(g,dist)[0]
        if tanks["gasOut"][1] == 2000:
            break
        g.wait(10)
    check("蒸馏物料平衡", tanks["in"][1] == 0 and tanks["gasOut"][:2] == (GAS,2000)
          and tanks["liquidOut"][:2] == ("buildcraftenergy:oil_heavy",375), tanks)
    craft(g,BUCKET)
    use_face(g,dist,BUCKET,"south")
    use_face(g,engine,GAS+"_bucket","north")
    craft(g,"minecraft:water_bucket")
    use_face(g,engine,"minecraft:water_bucket","north")
    ice = wp07.engine(g,engine)
    check("燃料和水各一桶", ice["fuel_amount"] == ice["coolant_amount"] == 1000, ice)
    craft(g, 'minecraft:redstone')
    use_face(g, table, 'minecraft:redstone', 'south')
    slot, _ = wp21.slot_with_item(g, 'minecraft:redstone')
    wp21.click_widget(g, slot, 'slot-300')
    left, top_px, _, _ = g.ui()['slot-300']['bounds']
    g.raw('click-at', left + 116, top_px + 8)
    g.wait(5)
    state = g.bc('silicon', 'state', *table)
    check('组装台选择红石芯片', 'assembly/redstone_chipset:3' in state and 'target=10000000000' in state, state)
    g.shot('assembly.png')
    wp21.close_menu(g)
    finish(g, x, y, z)


def finish(g, x, y, z):
    engine, box = (x+10,y,z-1), (x+11,y,z+3)
    g.set(x+10, y, z-2, 'minecraft:redstone_block')
    photo(g, "output", (x+14,y+3,z+2), (x+10,y,z+1))
    for _ in range(480):
        result = wp22.counts(g, box)
        if result:
            break
        g.wait(10)
    ice = wp07.engine(g, engine)
    check('燃料消耗并向激光器输出至少一万 MJ', ice['fuel_amount'] < 1000 and
          ice['gen'] >= ice['pushed'] >= 10_000_000_000, ice)
    check('激光组装入箱一个芯片', result == {'buildcraftsilicon:redstone_chipset/red': 1}, result)

    # A separate branch uses another bucket from the same natural well.
    # Supply the exchanger frame and a hot reference fluid, never cold oil.
    tank = (x+1,y,z)
    craft(g,BUCKET)
    use_face(g,tank,BUCKET,"south")
    start = (x+5,y,z+4)
    sections = wp17.chain_positions(start, "north", 4)
    for pos in sections:
        g.set(*pos, wp17.HEAT + "[facing=north]")
    end = sections[-1]
    use_face(g,start,OIL+"_bucket","south")
    check("换热器收到天然原油", wp17.heat_info(g,start)["input"] == (OIL,1000), wp17.heat_info(g,start))
    g.give("buildcraftenergy:oil_heat_2_bucket", 1, select=False)
    use_face(g,end,"buildcraftenergy:oil_heat_2_bucket","south")
    for _ in range(160):
        heated = wp17.heat_info(g,end)
        if heated["output"] == (OIL+"_heat_1",1000):
            break
        g.wait(5)
    check("天然油升温一档", heated["output"] == (OIL+"_heat_1",1000), heated)
    photo(g, "exchanger", (x+8,y+3,z+8), (x+4,y,z+3))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--task", required=True)
    opt = parser.parse_args()
    out = wp21.EVIDENCE = wp21.ROOT / "evidence" / f"natural-{os.getpid()}"
    out.mkdir(parents=True)
    with (out / "commands.log").open("w") as log:
        game = player.SurvivalGame(opt.task,log)
        try:
            game.start()
            run(game)
        except BaseException:
            if game.running():
                game.shot("failure.png")
            raise
        finally:
            game.quit()
            game.stop()
    assert not game.stopped_groups()
