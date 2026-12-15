#!/usr/bin/env python3
"""WP23 实机验收，共用 WP21 的客户端控制和能耗计算。"""
import argparse
import itertools
import json
import re
from pathlib import Path
import wp21 as base

OUT = base.ROOT/'evidence/wp23'
Y = base.TOP
AT = (7,Y,8)
LOW = (8,Y,8)
ENGINE = (6,Y,8)
SIGNAL = (6,Y,9)
FILLER = 'buildcraftbuilders:filler'


def read(g, key, at=AT):
    return ' '.join(g.command('data get block %d %d %d '%at+key))


def number(g, key, at=AT):
    m = re.search(r'(-?\d+)[bLs]?$',read(g,key,at).strip())
    return int(m[1]) if m else None


def box(g,c,size):
    hi = tuple(a+b-1 for a,b in zip(LOW,size))
    g.give('buildcraftcore:volume_box')
    g.stand(8.5,Y,10.5)
    g.look_at([8.5,Y,8.5])
    g.click()
    g.give(base.CONNECTOR)
    g.look_at([8.5,Y+.5,8.5])
    g.click()
    line=g.bc('volume')
    c.that('体积框进入编辑','editing=true' in line,line)
    x,y,z=hi
    if y>Y:
        g.set(x,y-1,z+2,'minecraft:stone')
    g.stand(x+.5,y,z+2.5)
    g.look_at([x+.5,y+.5,z+.5])
    g.click()
    line=g.bc('volume')
    c.that('确认体积框两角',f'min=[8,{Y},8] max=[{x},{y},{z}] editing=false' in line,line)
    g.empty_hand()
    g.stand(7.5,Y,10.5)


def place(g,c,item=FILLER):
    g.give(item)
    hit=g.aim((7,Y-1,8),'up')
    g.click()
    c.that('点击地面放置机器',g.block(*AT).startswith(item),hit)
    g.empty_hand()
    c.that('接管邻接体积框',item+'#' in g.bc('volume'),g.bc('volume'))


def menu(g):
    base.close_menu(g)
    g.raw('interact',*AT,'south')
    g.wait(4)
    return g.ui()


def click(g,x,y,top=59):
    g.raw('click-at',232+x,top+y)
    g.wait(3)


def engine(g,index=8):
    g.set(*ENGINE,'buildcraftcore:engine[type=creative,facing=east]')
    g.command('data merge block %d %d %d {CurrentOutputIndex:%d}'%(*ENGINE,index))
    g.set(*SIGNAL,'minecraft:redstone_block')


def done(g,c):
    ok=base.wait_ticks(g,lambda:number(g,'Done')==1,limit=100,step=5)
    if not ok:
        g.shot('unfinished.png')
        g.say(read(g,''))
        g.say(g.bc('engine',*ENGINE))
    c.that('工作完成',ok)


def grid(g,c,size,want):
    bad=[]
    for p in itertools.product(*map(range,size)):
        at=tuple(a+b for a,b in zip(LOW,p))
        got=g.block(*at).split('[')[0]
        if got!=want(p):
            bad.append((at,got,want(p)))
    c.that(f'{size} 逐格核对',not bad,bad[:10])


def probe(g,c):
    g.new_world('wp23-probe')
    size=(8,8,8)
    box(g,c,size)
    place(g,c)
    menu(g)
    g.shot('filler.png')
    click(g,28,48)
    base.close_menu(g)
    c.that('菜单选填满',number(g,'Pattern')==1,read(g,'Pattern'))
    base.supply(g,AT,'minecraft:stone',512)
    engine(g)
    done(g,c)
    grid(g,c,size,lambda p:'minecraft:stone')
    c.that('耗材 512，剩余 0',not any(g.slots(AT)) and number(g,'Placed')==512,g.slots(AT))


PARTS={'probe':probe}
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp23')
    parser.add_argument('--only',default=','.join(PARTS))
    args=parser.parse_args()
    base.EVIDENCE=OUT
    OUT.mkdir(exist_ok=True,parents=True)
    (OUT/'client.log').unlink(missing_ok=True)
    with (OUT/'commands.log').open('w') as log:
        game=base.Game(args.task,log)
        checks=base.Checks(game)
        try:
            game.start()
            for name in args.only.split(','):
                PARTS[name](game,checks)
        finally:
            game.quit()
            game.stop()
            checks.that('没有停组',game.stopped_groups()==0)
            log.write(json.dumps(checks.results,ensure_ascii=False,indent=2))
            (OUT/'client.pid').unlink(missing_ok=True)
    print(len(checks.results),'项，失败',len(checks.failed()))
    raise SystemExit(bool(checks.failed()))
