#!/usr/bin/env python3
"""WP22 采石场实机验收。只通过 bc103 执行。"""
import argparse,json,re
from pathlib import Path
import wp21 as base
E=base.EVIDENCE=base.ROOT/'evidence/wp22'
Y=base.TOP
Q='buildcraftbuilders:quarry'
F='buildcraftbuilders:frame'
AT=(0,Y,-1)
BOX=(-1,Y,-1)
ENGINE=(1,Y,-1)

def world(g,tag):
    name=g.new_world('wp22-'+tag)
    g.command('time set noon')
    g.command('gamerule minecraft:advance_time false')
    return name

def mark(g,c,width=8,depth=8):
    a,b,d=(0,Y,0),(width-1,Y,0),(width-1,Y,depth-1)
    for p in (a,b,d):
        g.set(*p,base.VOLUME)
    g.empty_hand()
    for p in (a,d):
        g.stand(p[0]+.5,Y,p[2]+2.5)
        g.look_at([x+.5 for x in p])
        g.wait(2)
        hit=(g.status().get('looking_at') or {}).get('block') or {}
        c.that(f'标记准星 {p}',hit.get('pos')==list(p),hit)
        g.click()
        g.wait(5)
    line=g.bc('marker',*b)
    c.that('体积标记连接',str(list(d)).replace(' ','') in line.replace(' ','') and '0,'+str(Y)+',0' in line.replace(' ',''),line)

def machine(g,c):
    g.stand(.5,Y,-3.5)
    g.give(Q)
    hit=g.aim((0,Y-1,-1),'up')
    c.that('看准机器地基',hit.get('pos')==[0,Y-1,-1],hit)
    g.click()
    g.wait(5)
    block=g.block(*AT)
    c.that('放置采石场朝北',block.startswith(Q) and 'facing=north' in block,block)
    g.empty_hand()

def power(g,index=8):
    g.set(*ENGINE,'buildcraftcore:engine[type=creative,facing=west]')
    g.command(f'data merge block 1 {Y} -1 {{CurrentOutputIndex:{index}}}')
    g.set(1,Y,-2,'minecraft:redstone_block')

def data(g):
    return ' '.join(g.command(f'data get block 0 {Y} -1'))

def probe(g,c):
    world(g,'probe')
    mark(g,c)
    g.set(3,Y-1,4,'minecraft:diamond_ore')
    machine(g,c)
    n=data(g)
    c.that('采石场接管 8×8，标记已收回',f'0,{Y},0,7,{Y+4},7,' in n.replace(' ','') and g.block(0,Y,0)=='minecraft:air',n)
    g.set(*BOX,'minecraft:chest')
    power(g)
    for _ in range(50):
        g.wait(10)
        slots=g.slots(BOX)
        if 'minecraft:diamond' in str(slots):break
    g.shot('probe.png')
    n=data(g)
    c.that('完成远角框架',g.block(7,Y+4,7).startswith(F),n)
    c.that('钻头挖掉第一层钻石矿',g.block(3,Y-1,4)=='minecraft:air',n)
    c.that('相邻箱子收到钻石','minecraft:diamond' in str(slots),slots)

PARTS={'probe':probe}
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp22')
    parser.add_argument('--only',default=','.join(PARTS))
    args=parser.parse_args()
    E.mkdir(exist_ok=True,parents=True)
    (E/'client.log').unlink(missing_ok=True)
    with (E/'run.log').open('w') as log:
        game=base.Game(args.task,log)
        checks=base.Checks(game)
        try:
            game.start()
            for part in args.only.split(','):
                PARTS[part](game,checks)
                if game.stopped_groups(): raise RuntimeError('模组停组')
        finally:
            game.quit()
            game.stop()
            (E/'client.pid').unlink(missing_ok=True)
            checks.that('无停组',game.stopped_groups()==0)
            (E/'summary.json').write_text(json.dumps(checks.results,ensure_ascii=False,indent=2)+'\n')
        if checks.failed(): raise SystemExit(1)
if __name__=='__main__':main()
