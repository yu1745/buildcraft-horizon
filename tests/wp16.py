#!/usr/bin/env python3
"""在 103 实机驱动玩家设置计划，检查原料、产出和存档。"""
import argparse
from pathlib import Path
import wp17 as base

E = base.EVIDENCE = Path(__file__).resolve().parents[1]/'evidence/wp16'
B='buildcraftfactory:autoworkbench_item'
P=(2,64,2)
WEST=(1,64,2)
EAST=(3,64,2)
PLANK='minecraft:oak_planks'
STICK='minecraft:stick'

def stacks(g,p):
    return [(s['item'],s['count']) for s in g.raw('container',*p)['slots'] if s]

def open_menu(g,p):
    g.raw('close')
    g.stand(p[0],p[1],p[2]+2)
    assert g.aim(p).get('pos')==list(p)
    g.raw('interact',*p,'south')
    g.wait(5)
    assert base.screen(g)=='container'

def plan(g,items):
    for item,cells in items.items():
        g.give(item,1,False)
        slot=base.slot_of(g,item)
        g.raw('click-slot',slot)
        g.wait(2)
        for i in cells:
            g.raw('click-at',270+i%3*18,106+i//3*18)
            g.wait(2)
        g.raw('click-slot',slot)
        g.wait(2)

def sticks(g):
    g.set(P,B)
    g.set(WEST,'minecraft:chest')
    g.set(EAST,'minecraft:chest')
    open_menu(g,P)
    plan(g,{PLANK:[1,4]})
    g.shot('plan.png')
    g.raw('close')
    g.command('data get block 2 64 2')
    g.raw('container',*WEST,PLANK,3)
    g.wait(210)
    assert stacks(g,WEST)==[(PLANK,1)]
    assert stacks(g,EAST)==[(STICK,4)]

def setup(g,items):
    g.set(P,B)
    g.set(WEST,'minecraft:chest')
    g.set(EAST,'minecraft:chest')
    open_menu(g,P)
    plan(g,items)
    g.raw('close')
    g.command('data get block 2 64 2')

def cake(g):
    milk,sugar,egg,wheat=['minecraft:'+x for x in ('milk_bucket','sugar','egg','wheat')]
    setup(g,{milk:[0,1,2],sugar:[3,5],egg:[4],wheat:[6,7,8]})
    for item,n in [(sugar,2),(milk,1),(egg,1),(milk,1),(milk,1),(wheat,3)]:
        g.raw('container',*WEST,item,n)
    g.wait(210)
    assert stacks(g,EAST)==[('minecraft:cake',1)]
    assert stacks(g,WEST)==[]
    assert stacks(g,P)==[('minecraft:bucket',3)]

def pause(g):
    coal='minecraft:coal'
    setup(g,{coal:[2],STICK:[5]})
    open_menu(g,P)
    g.raw('click-at',246,123)
    g.wait(3)
    g.raw('close')
    g.raw('container',*WEST,coal,2)
    g.raw('container',*WEST,STICK,1)
    g.wait(210)
    assert stacks(g,EAST)==[] and stacks(g,WEST)==[(coal,2),(STICK,1)]
    g.set((2,63,2),'minecraft:redstone_block')
    g.wait(210)
    assert stacks(g,EAST)==[('minecraft:torch',4)] and stacks(g,WEST)==[(coal,1)]
    g.wait(210)
    assert stacks(g,EAST)==[('minecraft:torch',4)] and stacks(g,WEST)==[(coal,1)]
    g.set(EAST,'minecraft:dropper')
    g.raw('container',*EAST,'minecraft:stone',576)
    assert stacks(g,EAST)==[('minecraft:stone',64)]*9
    g.raw('container',*WEST,STICK,1)
    g.wait(210)
    assert stacks(g,WEST)==[(coal,1),(STICK,1)]
    g.command('item replace block 3 64 2 container.0 with minecraft:air')
    g.wait(210)
    assert stacks(g,EAST)==[('minecraft:torch',4)]+[('minecraft:stone',64)]*8
    assert stacks(g,WEST)==[]

def persist(g):
    setup(g,{PLANK:[1,4]})
    g.command('reload')
    g.wait(15)
    g.raw('container',*WEST,PLANK,2)
    g.wait(210)
    assert stacks(g,EAST)==[(STICK,4)] and stacks(g,WEST)==[]
    open_menu(g,P)
    g.shot('reopened.png')
    g.raw('close')
    g.raw('save')
    world=g.worlds[-1]
    g.quit()
    g.start()
    g.open_world(world)
    open_menu(g,P)
    g.shot('reloaded.png')
    g.raw('close')
    g.raw('container',*WEST,PLANK,2)
    g.wait(210)
    assert stacks(g,EAST)==[(STICK,8)] and stacks(g,WEST)==[]

def main():
    a=argparse.ArgumentParser()
    a.add_argument('--task',default='wp16')
    a.add_argument('--only',default='sticks')
    args=a.parse_args()
    E.mkdir(parents=True,exist_ok=True)
    (E/'client.log').unlink(missing_ok=True)
    with (E/('run-'+args.only+'.log')).open('w') as log:
        g=base.Game(args.task,log)
        g.window=(1280,720)
        g.scale=2
        try:
            g.start()
            failed=[]
            for name in args.only.split(','):
                g.new_world('wp16-'+name)
                try:
                    globals()[name](g)
                    g.say(name+' 通过')
                except Exception:
                    import traceback
                    traceback.print_exc()
                    failed.append(name)
                    if 'stopped its group' in (E/'client.log').read_text():raise
                    g.shot(name+'-failure.png')
            assert not failed, failed
        finally:
            g.quit()
            assert 'stopped its group' not in (E/'client.log').read_text()
if __name__=='__main__':main()
