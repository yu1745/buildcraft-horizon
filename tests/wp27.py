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
            g.shot(board+'-failure.png')


def gate(g,c):
    g.new_world('gate')
    station=(3,200,4)
    base.setup_station(g,station)
    rid=base.spawn(g,(3,201,4),'empty')
    g.bc('robot','dock',rid,*station,'up')
    g.bc('robot','sleep',rid,1)
    asleep=base.robot_by_id(g,rid)
    c.that('门装上前机器人确实在站休眠',asleep['dock']!='none' and asleep['asleep']=='1',asleep)
    status=g.bc('gate',*station,'south','1/buildcraft:robot.sleep=buildcraft:robot.wakeup;buildcraftcore:trigger.true=-')
    g.wait(5)
    after=base.robot_by_id(g,rid)
    c.that('睡眠触发器经门唤醒机器人',after['asleep']=='0' and after['dock']==asleep['dock'],(status,after))


def processor(g,c):
    import subprocess
    world=g.new_world('processor')
    p=(4,200,3)
    disk='buildcraftrobotics:hard_disk'
    g.set(p,'buildcraftrobotics:robot_processor')
    g.command('clear')
    g.give(disk)
    def ui():
        return {v['id']:v for v in g.raw('ui')['widgets']}
    def open_panel():
        g.stand(4.5,200,5.5)
        g.look_at((4.5,200.5,4))
        g.wait(2)
        c.that('准星指向处理器',g.aimed_block().get('pos')==list(p),g.aimed_block())
        g.raw('interact',*p,'south')
        g.wait(4)
        return ui()['slot-300']
    def middle(slot):
        x,y,w,h=slot['bounds']
        return round(x+w/2),round(y+h/2)
    def disk_slot():
        return next(v for k,v in ui().items() if k.startswith('slot-') and k!='slot-300' and
                    (v.get('stack') or {}).get('item')==disk)
    def installed():
        s=ui()['slot-300'].get('stack') or {}
        return s.get('item')==disk and s.get('count')==1
    hdd=open_panel()
    g.raw('scroll-at',8,8,0)
    screenshot=g.shot('processor-empty.png')
    x,y,*_=hdd['bounds']
    ref=base.ROOT.parent/'ui-baseline/bcce/robot_processor'
    metrics=OUT/'processor-metrics.json'
    subprocess.run([base.sys.executable,base.ROOT/'tools/ui-compare',ref/'empty-window.png',screenshot,
                    OUT/'processor-compare.png','--baseline-screen',ref,'--current-body',str(x-229),str(y-22),
                    '331','272','--metrics',metrics,'--diff',OUT/'processor-diff.png'],check=True)
    pct=json.loads(metrics.read_text())['rects'][0]['pixel_match']
    c.that('处理器面板整窗像素一致率至少 97%',pct>=.97,pct)
    g.raw('click-at',*middle(disk_slot()))
    g.wait(2)
    g.raw('click-at',*middle(hdd))
    g.wait(3)
    c.that('鼠标拿起并放入硬盘',installed() and count(g,p,disk)==1,ui()['slot-300'])
    g.shot('processor-loaded.png')
    for take in [True,False]:
        slot=hdd if take else disk_slot()
        g.raw('key','shift','down')
        try:
            g.raw('click-at',*middle(slot))
        finally:
            g.raw('key','shift','up')
        g.wait(3)
        c.that('Shift 取出' if take else 'Shift 装入',installed()!=take and count(g,p,disk)==int(not take),ui()['slot-300'])
    g.raw('close')
    g.wait(3)
    loaded=open_panel()
    c.that('关掉重开保留硬盘',installed(),loaded)
    g.raw('close')
    g.quit()
    g.start()
    g.open_world(world)
    loaded=open_panel()
    c.that('新进程仍可见单个硬盘',installed() and count(g,p,disk)==1,loaded)
    g.raw('close')


PARTS={'chain':chain,'gate':gate,'processor':processor}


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
