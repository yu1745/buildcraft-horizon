#!/usr/bin/env python3
"""WP27 实机测试。复用 WP26 的进程管理、游戏控制与机器人读数。"""
import argparse
import json
import math
import wp26 as base

OUT = base.ROOT / 'evidence/wp27'
base.EVIDENCE = OUT


def count(g, chest, item):
    return sum(s['count'] for s in g.raw('container', *chest)['slots'] if s and s['item'] == item)


def launch(g, station, board, tool, energy=100000):
    base.setup_station(g, station)
    chest = (station[0]-1, station[1], station[2])
    g.set(chest, 'minecraft:chest')
    g.raw('container', *chest, 'minecraft:'+tool, 1)
    rid = base.spawn(g, (station[0], station[1]+1, station[2]), board, energy)
    g.bc('robot', 'dock', rid, *station, 'up')
    return rid, chest


def chain(g, c):
    g.new_world('chain')
    for i, (board, tool, block) in enumerate([
            ('lumberjack', 'iron_axe', 'oak_log'),
            ('leave_cutter', 'shears', 'oak_leaves'),
            ('shovelman', 'iron_shovel', 'dirt')]):
        x = i * 12
        station = (x, 200, 3)
        dest = (x+5, 201, 6)
        item = 'minecraft:'+block
        g.set(dest, item+('[persistent=true]' if board=='leave_cutter' else ''))
        rid, chest = launch(g, station, board, tool, 20300 if board=='lumberjack' else 20200)
        before = base.robot_by_id(g, rid)
        c.that(board+' 起始在站且箱中无产物', before['dock']!='none' and count(g,chest,item)==0, before)
        flight = cargo = home = None
        for _ in range(110):
            g.wait(2)
            r = base.robot_by_id(g, rid)
            if r['dock']=='none':
                if r['pos'][0] > x+1 and not flight:
                    flight = r
                if math.dist(r['pos'], [v+.5 for v in dest]) <= 1.4 and not cargo:
                    if base.cargo_of(g,rid).get(block)=='1':
                        cargo = r
            elif flight and count(g,chest,item)==1:
                home = r
                break
        c.that(board+' 飞行扣电', flight and flight['energy']<before['energy'],flight)
        c.that(board+' 到达目标拾取一件并清除方块',cargo and g.block(dest)=='minecraft:air',cargo)
        c.that(board+' 低电返航并卸货',home and home['energy']<20000 and
               home['pos']==before['pos'] and block not in base.cargo_of(g,rid),home)
        if home:
            g.bc('mj','push',*station,'up',20_000_000)
            after=base.robot_by_id(g,rid)
            c.that(board+' 停靠站充入 20 MJ',after['energy']==home['energy']+2000,after)
        else:
            g.shot(board+'-failure')


PARTS={'chain':chain}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp27')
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
