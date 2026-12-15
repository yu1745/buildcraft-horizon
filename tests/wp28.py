#!/usr/bin/env python3
"""WP28 实机验收，复用 WP26 启停和 WP27 库存读数。"""
import argparse
import ast
import json
import wp26 as base
from wp27 import ai, launch, count

OUT = base.EVIDENCE = base.ROOT/'evidence/wp28'
P = (4,200,3)
PLAN = 'buildcraftrobotics:zone_planner'
MAP = 'buildcraftcore:map_location'


def widgets(g):
    return {w['id']:w for w in g.raw('ui')['widgets']}


def click(g, slot):
    x,y,w,h = slot['bounds']
    g.raw('click-at',round(x+w/2),round(y+h/2))
    g.wait(2)


def find(g,item):
    return next(v for k,v in widgets(g).items() if k.startswith('slot-') and int(k[5:])<300
                and (v.get('stack') or {}).get('item')==item)


def open_block(g,c,p=P):
    x,y,z=p
    g.stand(x+.5,y,z+2.5)
    g.look_at((x+.5,y+.5,z+1))
    g.wait(2)
    c.that('准星指向目标',g.aimed_block().get('pos')==list(p),g.aimed_block())
    g.raw('interact',*p,'south')
    g.wait(4)
    return widgets(g)


def zones(g):
    row=g.bc('zone',*P)
    result={}
    for layer,words in ast.literal_eval(row.split('zones=')[1]):
        assert len(words)%10==0
        points=set()
        for start in range(0,len(words),10):
            x,z,*bits=words[start:start+10]
            for i in range(256):
                if bits[i//32]>>(i%32)&1:
                    points.add((16*x+i%16,16*z+i//16))
        result[layer]=points
    return result


def drag(g,start,end):
    g.raw('drag-at',*(v+o for pair in (start,end) for v,o in zip(pair,(302,121))))
    g.wait(4)


def chain(g,c):
    g.new_world('wp28-chain')
    g.command('clear')
    g.set(P,PLAN)
    g.give(MAP)
    ui=open_block(g,c)
    g.shot('chain-open.png')
    drag(g,(5,4),(9,6))
    g.shot('chain-rect.png')
    wanted={(x,z) for x in range(5,10) for z in range(4,7)}
    actual=zones(g)
    c.that('矩形逐格',actual=={0:wanted},str(actual))
    click(g,find(g,MAP))
    click(g,ui['slot-300'])
    c.that('制图输入槽收到一张地图',count(g,P,MAP)==1,widgets(g)['slot-300'])
    g.wait(122)
    g.shot('chain-map.png')
    out=widgets(g)['slot-301']
    c.that('输出槽制图完成',(out.get('stack') or {}).get('item')==MAP,out)
    g.raw('key','shift','down')
    click(g,out)
    g.raw('key','shift','up')
    g.raw('close')
    g.wait(3)
    g.select(MAP)
    line=g.bc('map')
    c.that('地图位置物品为区域','zone' in line,line)
    station=(1,200,2)
    rid,chest=launch(g,station,'lumberjack','iron_axe')
    g.stand(1.5,200,4.5)
    g.look_at((1.5,200.5,2.5))
    g.wait(2)
    c.that('手持地图瞄准站点',g.aimed_block().get('pos')==list(station),g.aimed_block())
    g.click()
    job=ai(g,rid)
    c.that('地图写入机器人工作范围',job.get('area')=='5,193,4:9,209,6',job)
    outside=(3,201,3)
    inside=(8,201,5)
    item='minecraft:oak_log'
    for pos in (outside,inside):
        g.set(pos,item)
    for _ in range(80):
        g.wait(4)
        if count(g,chest,item)==1:
            break
    c.that('仅砍区域内原木，交货一件',g.block(inside)=='minecraft:air' and
           g.block(outside).startswith(item) and count(g,chest,item)==1,ai(g,rid))
    g.shot('chain-delivered.png')


PARTS={'chain':chain}
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp28')
    parser.add_argument('--only',default=','.join(PARTS))
    args=parser.parse_args()
    OUT.mkdir(parents=True,exist_ok=True)
    tag=args.only.replace(',','-')
    (OUT/'client.log').write_text('')
    with (OUT/f'{tag}.log').open('w') as log:
        game=base.Game(args.task,log)
        checks=base.Checks(game)
        try:
            game.start()
            for part in args.only.split(','):
                PARTS[part](game,checks)
            game.quit()
        finally:
            game.stop()
            (OUT/'client.pid').unlink(missing_ok=True)
            data=(OUT/'client.log').read_text(errors='replace')
            checks.that('模组未停组','stopped its group' not in data)
            (OUT/f'{tag}.json').write_text(json.dumps(checks.results,ensure_ascii=False,indent=2))
    return int(bool(checks.failed()))


if __name__=='__main__':
    raise SystemExit(main())
