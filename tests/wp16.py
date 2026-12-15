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
    for slot in range(9):
        g.command(f'item replace block 3 64 2 container.{slot} with minecraft:stone 64')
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
    generation=info(g,P)['generation']
    assert any('reload' in line.lower() for line in g.command('reload'))
    g.wait(15)
    assert info(g,P)['generation']>generation
    g.raw('container',*WEST,PLANK,2)
    g.wait(210)
    assert stacks(g,EAST)==[(STICK,4)] and stacks(g,WEST)==[]
    open_menu(g,P)
    g.shot('reopened.png')
    g.raw('close')
    other=(6,64,3)
    g.set(other,C+'[facing=up]')
    g.set((6,63,3),'minecraft:barrel')
    open_menu(g,other)
    set_filter(g)
    g.raw('close')
    g.raw('container',*other,PLANK,5)
    assert stacks(g,other)==[(PLANK,5)]
    g.raw('save')
    world=g.worlds[-1]
    g.quit()
    g.start()
    g.open_world(world)
    open_menu(g,P)
    assert info(g,P)['recipe']=='minecraft:stick'
    g.shot('reloaded.png')
    g.raw('close')
    g.raw('container',*WEST,PLANK,2)
    g.wait(210)
    assert stacks(g,EAST)==[(STICK,8)] and stacks(g,WEST)==[]
    open_menu(g,other)
    g.shot('filter-reloaded.png')
    g.raw('close')
    assert stacks(g,other)==[(PLANK,5)] and stacks(g,(6,63,3))==[]
    g.raw('container',*other,STICK,3)
    g.wait(5)
    assert stacks(g,(6,63,3))==[(STICK,3)] and stacks(g,other)==[(PLANK,5)]

C='buildcraftfactory:chute'
LOCK=(2,64,1)
BELOW=(2,63,2)

def set_filter(g):
    g.give(STICK,1,False)
    slot=base.slot_of(g,STICK)
    g.raw('click-slot',slot)
    g.wait(2)
    g.raw('click-at',365,136)
    g.wait(3)
    g.raw('click-slot',slot)
    g.wait(2)

def chute(g):
    g.set(LOCK,'minecraft:redstone_block')
    g.set(P,C+'[facing=up]')
    g.set(BELOW,'minecraft:chest')
    g.set(EAST,'minecraft:barrel')
    open_menu(g,P)
    set_filter(g)
    g.shot('filter.png')
    g.raw('close')
    for item,n in [(PLANK,2),(STICK,7),('minecraft:coal',3)]:
        g.raw('container',*P,item,n)
    g.wait(12)
    assert stacks(g,P)==[(PLANK,2),(STICK,7),('minecraft:coal',3)]
    assert not stacks(g,EAST) and not stacks(g,BELOW)
    g.command('tick freeze')
    try:
        g.raw('setblock',*LOCK,'minecraft:air')
        start=info(g,P)['time']
        assert not stacks(g,EAST) and not stacks(g,BELOW)
        for i in range(1,4):
            g.command('tick step 1')
            g.wait(3)
            assert info(g,P)['time']==start+i
            assert stacks(g,EAST)==[(STICK,i)]
            assert stacks(g,BELOW)==[(STICK,i)]
            assert stacks(g,P)==[(PLANK,2),(STICK,7-i*2),('minecraft:coal',3)]
    finally:
        g.command('tick unfreeze')
    g.wait(6)
    assert stacks(g,P)==[(PLANK,2),('minecraft:coal',3)]
    assert sum(n for p in (EAST,BELOW) for k,n in stacks(g,p) if k==STICK)==7
    g.command('summon minecraft:item 2.5 65.1 2.5 {Item:{id:"minecraft:stick",count:3},PickupDelay:32767s}')
    g.wait(105)
    assert sum(n for p in (EAST,BELOW) for k,n in stacks(g,p) if k==STICK)==10

def gui(g):
    for block,tag,height,y in [(B,'auto_workbench',197,81),(C,'chute',153,103)]:
        g.set(P,block)
        open_menu(g,P)
        widgets=base.ui_widgets(g)
        assert len([k for k in widgets if k.startswith('slot-3') and int(k[5:])>=300])==(10 if block==B else 4)
        g.raw('scroll-at',85,60,0)
        g.wait(10)
        image=g.shot(tag+'.png')
        ref=base.ROOT.parent/'ui-baseline/bcce'/tag
        metrics=E/(tag+'.json')
        base.subprocess.run([base.sys.executable,str(base.ROOT/'tools/ui-compare'),str(ref/'empty-window.png'),str(image),
                str(E/(tag+'-compare.png')),'--baseline-screen',str(ref),'--current-body','232',str(y),'176',str(height),
                '--extents','24','5','24','0','--rect','0','0','176',str(height),'--metrics',str(metrics),
                '--diff',str(E/(tag+'-diff.png'))],check=True)
        match=base.json.loads(metrics.read_text())['rects'][0]['pixel_match']
        g.say(f'{tag} 像素匹配 {match:.6f}')
        assert match>=0.97
        g.give(PLANK,5,False)
        slot=base.slot_of(g,PLANK)
        g.raw('key','shift','down')
        try:
            g.raw('click-slot',slot)
        finally:
            g.raw('key','shift','up')
        g.wait(3)
        assert stacks(g,P)==[(PLANK,5)]
        g.give(STICK,6,False)
        g.raw('click-slot',base.slot_of(g,STICK))
        g.wait(2)
        assert base.carried_item(g)==(STICK,6)
        points=[]
        for i in ([2,3] if block==B else [1,2]):
            x0,y0,*_=widgets[f'slot-{300+i}']['bounds']
            points.extend([round(x0+8),round(y0+8)])
        g.raw('drag-at',*points)
        g.wait(3)
        assert not base.carried_item(g)
        assert stacks(g,P)==[(PLANK,5),(STICK,3),(STICK,3)]
        g.shot(tag+'-loaded.png')
        g.raw('close')
        open_menu(g,P)
        assert stacks(g,P)==[(PLANK,5),(STICK,3),(STICK,3)]
        g.raw('close')
        g.command('clear')

def breaks(g):
    for block in (B,C):
        g.command('clear')
        g.give(block)
        g.place(P,block)
        assert g.block(P).split('[')[0]==block
        nbt=g.command('data get block 2 64 2')[-1]
        assert 'Owner' in nbt and base.player_name(g) in nbt
        assert g.raw('container',*P)['slots']==[None]*(10 if block==B else 4)
        g.raw('container',*P,PLANK,5)
        assert stacks(g,P)==[(PLANK,5)]
        g.stand(2,64,5)
        g.command('kill @e[type=minecraft:item]')
        g.give('minecraft:diamond_pickaxe')
        g.command('gamemode survival')
        assert g.aim(P).get('pos')==list(P)
        g.raw('mouse','left','down')
        try:
            for _ in range(10):
                g.wait(4)
                if g.block(P)=='minecraft:air':
                    break
        finally:
            g.raw('mouse','left','up')
        g.wait(4)
        assert g.block(P)=='minecraft:air'
        # 原版树叶更新也会在远处产生掉落。以被拆方块为中心精确核对范围内所有物品。
        lines=g.command("execute positioned 2.5 64.5 2.5 as @e[type=minecraft:item,distance=..2.5] run data get entity @s Item")
        drops=[]
        for line in lines:
            item=base.re.search(r'id:\s*"([^"]+)"',line)
            count=base.re.search(r'count:\s*(\d+)',line)
            assert item and count,line
            drops.append((item[1],int(count[1])))
        assert sorted(drops)==sorted([(PLANK,5),(block,1)]),drops
        g.command('gamemode creative')

def info(g,p,mode='read',dim=None):
    cmd='bc crafting '+' '.join(map(str,p))+' '+mode
    if dim:
        cmd='execute in '+dim+' run '+cmd
    line=g.command(cmd)[-1]
    return {k:int(v) if v.isdigit() else v for k,v in base.re.findall(r'(\w+)=([^ ]*)',line)}

def unload(g):
    setup(g,{PLANK:[1,4]})
    open_menu(g,P)
    g.raw('click-at',246,123)
    g.wait(3)
    g.raw('close')
    assert info(g,P,'abort')['power']==0
    assert info(g,P,'feed')['power']==12345678
    assert info(g,P)['recipe']=='minecraft:stick'
    g.command('tp @s 20000 100 20000')
    g.wait(120)
    assert info(g,P)['unloaded']>0
    g.stand(0,64,0)
    g.wait(20)
    current=info(g,P)
    assert current['power']==12345678 and current['recipe']=='minecraft:stick'
    g.raw('container',*WEST,PLANK,2)
    g.set((2,63,2),'minecraft:redstone_block')
    g.wait(150)
    assert stacks(g,EAST)==[(STICK,4)] and not stacks(g,WEST)

def dimensions(g):
    dims=['minecraft:overworld','minecraft:the_nether']
    for dim in dims:
        g.command(f'execute in {dim} run forceload add 0 0 15 15')
        g.wait(10)
        g.command(f'execute in {dim} run setblock 2 64 1 minecraft:redstone_block')
        g.command(f'execute in {dim} run setblock 2 64 2 {C}[facing=up]')
    g.wait(24)
    assert info(g,P,'feed',dims[0])['power']==1000000
    assert info(g,P,'read',dims[1])['power']==0
    g.wait(20-info(g,P)['time']%20)
    for dim in dims:
        g.command(f'execute in {dim} run setblock 2 64 1 minecraft:air')
    g.wait(4)
    for dim in dims:
        g.command(f'execute in {dim} run setblock 2 64 1 minecraft:redstone_block')
    before=[info(g,P,'read',dim) for dim in dims]
    assert 0<before[0]['power']<1000000 and before[0]['progress']==0
    assert before[1]['power']==0 and 0<before[1]['progress']<100000
    assert [s['dimension'] for s in before]==dims
    assert before[1]['saved_progress']==0 and before[0]['saved_power']==1000000
    world=g.worlds[-1]
    g.title()
    g.stop()
    g.start()
    g.open_world(world)
    g.command('execute in minecraft:the_nether run forceload add 0 0 15 15')
    g.wait(10)
    assert g.command('execute in minecraft:the_nether run data get block 2 64 2 BcFactoryStop')[-1].endswith(' 0b')
    after=[info(g,P,'read',dim) for dim in dims]
    assert [(s['power'],s['progress']) for s in before]==[(s['power'],s['progress']) for s in after]

def measure(g,kind):
    import statistics
    import wp21,wp24
    wp21.EVIDENCE=E
    # 固定环境，避免随机刻、世界生成时留下的生物和高帧率绘制挤满分析器。
    g.raw("options-set","maxFps","60")
    g.command('gamerule minecraft:random_tick_speed 0')
    g.command('kill @e[type=!minecraft:player]')
    g.wait(25)
    g.command('kill @e[type=minecraft:item]')
    moving=kind=='flow'
    positions=[(x,66,z) for x in range(-3,12,2) for z in range(-3,12,2 if moving else 4)]
    ticks=80 if moving else 210
    def layer(y,block):
        g.raw('fill',-3,y,-3,11,y,11,'minecraft:'+block)
    def window():
        v=wp24.profile_cost(base.profile(g,ticks)['line'])
        assert v['hooks']['level_tick_post']['calls']>=ticks
        return v
    if moving:
        layer(65,'barrel')
    runs=[]
    for i in range(3):
        layer(67,'redstone_block' if moving else 'air')
        g.wait(20)
        assert all(g.block(p)=='minecraft:air' for p in positions)
        empty=window()
        for p in positions:
            g.raw('setblock',*p,C+'[facing=up]' if moving else B)
            xyz=' '.join(map(str,p))
            if moving:
                for slot in range(4):
                    g.command(f'item replace block {xyz} container.{slot} with minecraft:stone 64')
            elif kind=='busy':
                g.command('data merge block '+xyz+' {blueprint:{1:{count:1,id:"minecraft:oak_planks"},4:{count:1,id:"minecraft:oak_planks"}}}')
                g.command(f'item replace block {xyz} container.1 with {PLANK} 64')
        if kind=='busy':
            g.command('reload')
        g.wait(20)
        assert all(g.block(p).split('[')[0]==(C if moving else B) for p in positions)
        if moving:
            assert all(stacks(g,p)==[('minecraft:stone',64)]*4 for p in positions)
            layer(67,'air')
        current=window()
        g.say(f"{kind} 空场与负载分项 {empty} {current}")
        # 每线程只能容纳 4096 次调用，连续小窗口覆盖至少一整个生产周期。
        if i==0:
            samples=[]
            for j in range(3 if moving else 11):
                previous=wp21.profile_start(g)
                g.wait(20)
                peak=wp21.profile_stop(g,f'{kind}-peak-{j:02}.json',previous)
                hook,row=wp21.slowest_hook(peak)
                g.say(f'{kind} 第 {j+1} 段最高 {hook} {row["peak_ms"]} ms 丢样 {peak["dropped"]}')
                samples.append(peak)
            assert all(p['dropped']==0 and wp21.slowest_hook(p)[1]['peak_ms']<50 for p in samples)
        if moving:
            layer(67,'redstone_block')
        for x,y,z in positions:
            slots=stacks(g,(x,y,z))
            if moving:
                n=sum(c for k,c in stacks(g,(x,y-1,z)) if k=='minecraft:stone')
                assert ticks<=n<256 and n+sum(c for k,c in slots)==256,(x,z,n,slots)
            elif kind=='busy':
                n=slots[0][1]
                assert n>=4 and n%4==0 and slots==[(STICK,n),(PLANK,64-n//2)],slots
            else:
                assert not slots
        delta=current['ms_per_tick']-empty['ms_per_tick']
        runs.append(dict(empty=empty,current=current,delta=delta))
        (E/(kind+'.json')).write_text(base.json.dumps(runs,indent=2))
        g.say(f"{kind} {i+1} 空场 {empty['ms_per_tick']} 实测 {current['ms_per_tick']} 增量 {delta}")
        layer(66,'air')
        if moving:
            layer(65,'air')
            layer(65,'barrel')
        g.command('kill @e[type=minecraft:item]')
    value=statistics.median(r['delta'] if kind=='idle' else r['current']['ms_per_tick'] for r in runs)
    g.say(f'{kind} 中位数 {value} ms/t')
    assert value<=(0.1 if kind=='idle' else 1)

PARTS={fn.__name__:fn for fn in (sticks,cake,pause,chute,gui,unload,persist,breaks,dimensions)}
PARTS.update({kind:lambda g,k=kind:measure(g,k) for kind in ('idle','busy','flow')})

def main():
    a=argparse.ArgumentParser()
    a.add_argument('--task',default='wp16')
    a.add_argument('--only',default=','.join(PARTS))
    args=a.parse_args()
    E.mkdir(parents=True,exist_ok=True)
    (E/'client.log').unlink(missing_ok=True)
    label='full' if args.only==','.join(PARTS) else args.only
    with (E/('run-'+label+'.log')).open('w') as log:
        g=base.Game(args.task,log)
        small=('idle','busy','flow','breaks','dimensions')
        g.window=(960,540) if args.only.split(',')[0] in small else (1280,720)
        g.scale=2
        try:
            g.start()
            failed=[]
            for name in args.only.split(','):
                size=(960,540) if name in small else (1280,720)
                if size!=g.window:
                    g.quit()
                    g.window=size
                    g.start()
                g.new_world('wp16-'+name)
                try:
                    PARTS[name](g)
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
