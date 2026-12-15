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
    g.aim(p)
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
            for name in args.only.split(','):
                g.new_world('wp16-'+name)
                globals()[name](g)
                g.say(name+' 通过')
        finally:
            g.quit()
            assert 'stopped its group' not in (E/'client.log').read_text()
if __name__=='__main__':main()
