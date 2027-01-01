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
    # simulation blocks 读服务端现场，普通 blocks 读下一刻才广播的客户端副本。验收区完全位于 (0,0) 区块，先确认已加载。
    high=tuple(a+b-1 for a,b in zip(LOW,size))
    reply=g.raw('simulation','blocks',*LOW,*high,timeout=60)
    with (OUT/'grids.jsonl').open('a') as f:
        f.write(json.dumps(reply)+'\n')
    seen={tuple(row[:3]):row[3].split('[')[0] for row in reply['blocks']}
    valid=(tuple(reply['from'])==LOW and tuple(reply['to'])==high
           and len(seen)==len(reply['blocks'])==sum(reply['counts'].values())
           and not base.chunk_unloaded(g,AT) and g.block(*AT).startswith('buildcraftbuilders:'))
    bad=[]
    for p in itertools.product(*map(range,size)):
        at=tuple(a+b for a,b in zip(LOW,p))
        got=seen.pop(at,'minecraft:air')
        if got!=want(p):
            bad.append((at,got,want(p)))
    c.that(f'{size} 逐格核对',valid and not bad and not seen,(valid,bad[:10],list(seen)[:3]))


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


def mixed(g,c):
    size=(5,3,4)
    g.new_world('wp23-mixed')
    box(g,c,size)
    place(g,c)
    select(g,1)
    expected={'minecraft:stone':7,'minecraft:oak_planks':22,'minecraft:bricks':31}
    for item,n in expected.items():
        base.supply(g,AT,item,n)
    engine(g)
    done(g,c)
    high=tuple(a+b-1 for a,b in zip(LOW,size))
    reply=g.raw('simulation','blocks',*LOW,*high,timeout=60)
    with (OUT/'grids.jsonl').open('a') as f:
        f.write(json.dumps(reply)+'\n')
    c.that('同批次按库存切换三种材料，逐类守恒',
           reply['counts']==expected and not any(g.slots(AT)) and number(g,'Placed')==60,
           (reply['counts'],g.slots(AT)))


def compare(g,c,name):
    import subprocess
    ref=base.BASELINE/name
    h=81 if name=='filler_planner' else 241
    top=(360-h)//2
    shot=g.shot(name+'.png')
    metrics=OUT/(name+'.json')
    subprocess.run([base.sys.executable,base.ROOT/'tools/ui-compare',ref/'empty-window.png',shot,
                    OUT/(name+'-compare.png'),'--baseline-screen',ref,'--current-body','232',str(top),'176',str(h),
                    '--metrics',metrics,'--diff',OUT/(name+'-diff.png'),'--rect','0','0','176',str(h)],check=True)
    stats=json.loads(metrics.read_text())['rects'][0]
    c.that(name+' 面板匹配率 ≥97%',stats['within_8']>=.97,stats)


def mask(size,k,a=0,b=0):
    for line in (base.ROOT/'tests/wp23-masks.txt').read_text().splitlines():
        *dims,bits=line.split()
        if list(map(int,dims))==[k,a,b,*size]:
            return lambda p:'minecraft:oak_planks' if bits!='-' and bits[(p[1]*size[2]+p[2])*size[0]+p[0]]=='1' else 'minecraft:air'
    raise ValueError((size,k,a,b))


def series(g,c,large=False):
    size=(8,8,8) if large else (5,3,4)
    g.new_world('wp23-large' if large else 'wp23-patterns')
    box(g,c,size)
    place(g,c)
    menu(g)
    compare(g,c,'filler')
    base.close_menu(g)
    total=512 if large else 128
    base.supply(g,AT,'minecraft:oak_planks',total)
    engine(g)
    g.wait(20)
    grid(g,c,size,mask(size,0))
    c.that('未选图案时库存不变',sum(s['count'] for s in g.slots(AT) if s)==total)
    previous=set()
    spent=0
    # 带电时每个按钮立即生效，包括过渡图案。每一步都验收，不能只计算首尾之差。
    steps=[]
    for k in range(1,5 if large else 11):
        a,b={7:(1,0),8:(2,0),9:(1,3),10:(1,1)}.get(k,(0,0))
        steps.append((k,0,0,28))
        steps.extend((k,i,0,62) for i in range(1,a+1))
        steps.extend((k,a,i,80) for i in range(1,b+1))
    for k,a,b,x in steps:
        menu(g)
        click(g,x,48)
        base.close_menu(g)
        c.that(f'图案 {k}({a},{b}) 与参数',tuple(number(g,key) for key in ['Pattern','ParamA','ParamB'])==(k,a,b))
        done(g,c)
        want=mask(size,k,a,b)
        grid(g,c,size,want)
        if not large and (k, a, b) in {(1, 0, 0), (4, 0, 0), (10, 1, 1)}:
            base.camera_pose(g, (16, Y+6, 16), (10, Y+1, 10))
            g.wait(6)
            g.shot(f"pattern-{k}-{a}-{b}.png")
            g.raw("camera", "off")
        placed=sum(want(p)!='minecraft:air' for p in itertools.product(*map(range,size)))
        stock=sum(s['count'] for s in g.slots(AT) if s and s['item']=='minecraft:oak_planks')
        c.that(f'图案 {k}({a},{b}) 材料守恒，拆除回收',placed+stock==total,(placed,stock))
        occupied={tuple(a+b for a,b in zip(LOW,p)) for p in itertools.product(*map(range,size))
                  if want(p)!='minecraft:air'}
        # 木板硬度 2，拆除目标 32×(2+1) MJ，进度倍率 2。
        spent+=base.expected_place_spend(AT,occupied-previous)+48_000_000*len(previous-occupied)
        actual=number(g,'EnergySpent')
        c.that(f'图案 {k}({a},{b}) 逐格距离与拆除硬度能耗',actual==spent,(actual,spent))
        previous=occupied
    g.set(*SIGNAL,'minecraft:air')
    g.wait(20)
    amount=number(g,'EnergyReceived')
    c.that('创造引擎输出等于机器收下',amount and amount==base.engine_pushed(g,ENGINE),amount)
    c.that('电池与工作支出平账',amount==number(g,'EnergySpent')+number(g,'battery.stored'),amount)
    menu(g)
    click(g,138,28)
    deadline=number(g,'RefreshReadyAt')
    click(g,138,28)
    c.that('刷新冷却阻止第二次刷新',deadline and deadline==number(g,'RefreshReadyAt'),deadline)
    base.close_menu(g)


def planner(g,c):
    size=(5,3,4)
    g.new_world('wp23-planner')
    box(g,c,size)
    item='buildcraftbuilders:filler_planner'
    g.give(item)
    g.look_at([8,Y,8])
    g.click()
    c.that('角落安装规划器',item in g.bc('volume'),g.bc('volume'))
    g.give(base.CONNECTOR)
    g.look_at([8,Y,8])
    g.click()
    compare(g,c,'filler_planner')
    for _ in range(4):
        click(g,28,48,139)
    g.shot('planned.png')
    base.close_menu(g)
    g.empty_hand()
    place(g,c)
    c.that('填充器接收规划器框架',number(g,'Pattern')==4,read(g,''))
    base.supply(g,AT,'minecraft:oak_planks',64)
    engine(g)
    done(g,c)
    grid(g,c,size,mask(size,4))


def replacer(g,c):
    from PIL import Image
    g.new_world('wp23-replacer')
    size=(5,3,4)
    box(g,c,size)
    place(g,c,'buildcraftbuilders:replacer')
    menu(g)
    compare(g,c,'replacer')
    base.close_menu(g)
    hit=[(0,0,0),(1,0,3),(4,1,1),(3,2,2)]
    other=[(3,0,2),(4,0,3)]
    for p in hit+other:
        g.set(*(a+b for a,b in zip(LOW,p)),'minecraft:stone' if p in hit else 'minecraft:dirt')
    g.give('minecraft:stone')
    g.give('minecraft:oak_planks',7)
    menu(g)
    base.click_widget(g,'slot-0','slot-301')
    base.click_widget(g,'slot-1','slot-302')
    g.wait(3)
    before=g.shot('map.png')
    slots=g.slots(AT)
    c.that('过滤样本和耗材进入正确的槽',slots[1] and slots[1]['item']=='minecraft:stone' and slots[2] and slots[2]['count']==7,slots)
    image=Image.open(before).convert('RGB')
    for z in range(size[2]):
        for x in range(size[0]):
            left,top=2*(232+8+x*16),2*(59+9+z*16)
            pixels=list(image.crop((left,top,left+32,top+32)).getdata())
            marked=any(rgb==(85,136,68) for rgb in pixels)
            c.that(f'俯视图高亮 {x},{z}',marked==any(a==x and b==z for a,_,b in hit),marked)
    click(g,110,145)
    g.shot('replaced.png')
    base.close_menu(g)
    grid(g,c,size,lambda p:'minecraft:oak_planks' if p in hit else 'minecraft:dirt' if p in other else 'minecraft:air')
    slots=g.slots(AT)
    c.that('保留过滤样本并恰好扣四块木板',slots[1] and slots[1]['count']==1 and slots[2] and slots[2]['count']==3,slots)


def select(g,k,a=0,b=0):
    menu(g)
    for x,n in [(28,k),(62,a),(80,b)]:
        for _ in range(n):
            click(g,x,48)
    base.close_menu(g)


def stock(g,item='minecraft:oak_planks'):
    return sum(s['count'] for s in g.slots(AT) if s and s['item']==item)


def pause(g,c):
    size=(8,8,8)
    g.new_world('wp23-power')
    box(g,c,size)
    place(g,c)
    select(g,1)
    base.supply(g,AT,'minecraft:oak_planks',512)
    engine(g,6)
    c.that('断电前已有放置',base.wait_for(g,lambda:(number(g,'Placed') or 0)>0))
    g.set(*SIGNAL,'minecraft:air')
    c.that('撤销信号后内部余电耗尽',base.wait_for(g,lambda:(number(g,'battery.stored') or 0)<1000000))
    def state():
        return number(g,'Placed'),stock(g),number(g,'battery.stored'),number(g,'EnergySpent')
    before=state()
    g.wait(40)
    c.that('断电期间进度、库存与电量不变',0<before[0]<512 and sum(before[:2])==512 and before==state(),before)
    g.set(*SIGNAL,'minecraft:redstone_block')
    done(g,c)
    grid(g,c,size,mask(size,1))
    c.that('恢复后恰放 512 格且库存清空',number(g,'Placed')==512 and stock(g)==0)
    c.that('恢复后逐格能耗不重扣',number(g,'EnergySpent')==base.expected_place_spend(AT,base.box_cells(LOW,(15,Y+7,15))))


def persist(g,c):
    size=(5,3,4)
    name=g.new_world('wp23-persist')
    box(g,c,size)
    place(g,c)
    select(g,9,1,3)
    def config():
        return tuple(number(g,k) for k in ('Pattern','ParamA','ParamB'))
    menu(g)
    g.shot('pyramid.png')
    base.close_menu(g)
    c.that('重开菜单参数仍为下向东北金字塔',config()==(9,1,3),config())
    base.supply(g,AT,'minecraft:oak_planks',7)
    engine(g)
    c.that('材料不足时在第七格停工',base.wait_for(g,lambda:number(g,'Placed')==7) and number(g,'Done')==0)
    def progress():
        return (config(),number(g,'Placed'),number(g,'EnergySpent'),stock(g),
                [g.block(*(a+b for a,b in zip(LOW,p))) for p in itertools.product(*map(range,size))])
    before=progress()
    g.command('gamemode spectator')
    g.raw('tp',4000,Y+30,4000,timeout=30)
    unloaded=base.wait_for(g,lambda:base.chunk_unloaded(g,AT),limit=60,step=5)
    c.that('远离后原区块真正卸载',unloaded,read(g,''))
    g.command('gamemode creative')
    g.stand(7.5,Y,10.5)
    c.that('返回区块进度逐格原样',base.wait_for(g,lambda:not base.chunk_unloaded(g,AT)) and progress()==before)
    base.supply(g,AT,'minecraft:oak_planks',5)
    c.that('卸载回来继续施工',base.wait_for(g,lambda:number(g,'Placed')==12))
    before=progress()
    old=g.process.pid
    g.quit()
    g.stop()
    g.start()
    g.open_world(name)
    g.stand(7.5,Y,10.5)
    menu(g)
    g.shot('pyramid-reopened.png')
    base.close_menu(g)
    c.that('新进程图案、参数、库存、逐格进度和耗能原样',g.process.pid!=old and progress()==before and config()==(9,1,3),before)
    base.supply(g,AT,'minecraft:oak_planks',48)
    done(g,c)
    grid(g,c,size,mask(size,9,1,3))
    c.that('续建材料守恒',number(g,'Placed')+stock(g)==60)


def dismantle(g,c):
    g.new_world('wp23-break')
    box(g,c,(5,3,4))
    place(g,c)
    g.give('minecraft:oak_planks',13)
    hit=g.aim(AT)
    g.click()
    c.that('持物右键由机器认领，未放下木板',hit.get('pos')==list(AT) and 'slot-300' in g.ui() and g.block(7,Y,9)=='minecraft:air',hit)
    base.click_widget(g,'slot-0','slot-300')
    base.close_menu(g)
    c.that('真实放入库存',stock(g)==13)
    menu(g)
    base.click_widget(g,'slot-300','slot-0')
    base.close_menu(g)
    c.that('重开可取回全部材料',stock(g)==0 and g.raw('inventory')['counts'].get('minecraft:oak_planks')==13)
    menu(g)
    base.click_widget(g,'slot-0','slot-300')
    base.close_menu(g)
    g.command('gamemode survival')
    g.empty_hand()
    g.give('minecraft:iron_pickaxe')
    hit=g.aim(AT)
    broken=g.raw('break',*AT,timeout=120)
    g.wait(30)
    expected={FILLER:1,'minecraft:oak_planks':13}
    c.that('生存拆机和库存掉落',hit.get('pos')==list(AT) and broken.get('ok') and broken.get('drops')==expected and g.block(*AT)=='minecraft:air',broken)
    inv=g.raw('inventory')['counts']
    drops=base.drop_counts(g,radius=32)
    c.that('实际拾取加地面物品守恒',all(inv.get(k,0)+drops.get(k,0)==v for k,v in expected.items()),[inv,drops])
    c.that('拆机释放区域锁',FILLER+'#' not in g.bc('volume'),g.bc('volume'))


def dimensions(g,c):
    g.new_world('wp23-dimensions')
    size=(5,3,4)
    box(g,c,size)
    place(g,c)
    select(g,1)
    base.supply(g,AT,'minecraft:oak_planks',7)
    engine(g)
    c.that('主世界填充七格',base.wait_for(g,lambda:number(g,'Placed')==7))
    g.command(f'execute in minecraft:the_nether run tp @p 7.5 {Y} 10.5')
    c.that('实际进入下界',base.wait_for(g,lambda:g.status().get('dimension')=='minecraft:the_nether'))
    g.command(f'fill 3 {Y-1} 3 19 {Y-1} 19 minecraft:stone')
    g.command(f'fill 3 {Y} 3 19 {Y+8} 19 minecraft:air')
    box(g,c,size)
    place(g,c)
    select(g,4)
    base.supply(g,AT,'minecraft:oak_planks',60)
    engine(g)
    done(g,c)
    grid(g,c,size,mask(size,4))
    g.command(f'execute in minecraft:overworld run tp @p 7.5 {Y} 10.5')
    c.that('返回主世界',base.wait_for(g,lambda:g.status().get('dimension')=='minecraft:overworld'))
    c.that('同坐标主世界仍是填满且仅七格',number(g,'Pattern')==1 and number(g,'Placed')==7 and stock(g)==0,read(g,''))
    c.that('切回后库存恢复完整 27 格',len(g.slots(AT))==27,len(g.slots(AT)))
    g.empty_hand()
    g.give('minecraft:oak_planks',53)
    menu(g)
    base.click_widget(g,'slot-0','slot-300')
    base.close_menu(g)
    done(g,c)
    grid(g,c,size,mask(size,1))


def blueprint(g,c):
    g.new_world('wp23-blueprint')
    old=base.simple_stone_blueprint(g)
    c.that('建筑师台生成两格石头蓝图',bool(old),old)
    g.set(*AT,'buildcraftbuilders:replacer')
    g.stand(7.5,Y,10.5)
    menu(g)
    base.click_widget(g,'slot-0','slot-300')
    base.close_menu(g)
    for slot,item in [(301,'minecraft:stone'),(302,'minecraft:oak_planks')]:
        g.empty_hand()
        g.set(9,Y,8,item)
        g.give(base.SCHEMATIC)
        hit=g.aim((9,Y,8))
        g.click()
        c.that('真实点击录制'+item,hit.get('pos')==[9,Y,8],hit)
        # 已录制的单格图会优先响应右键并尝试放置，切换到非单格图的手持物。
        g.give('minecraft:stick')
        menu(g)
        base.click_widget(g,'slot-0','slot-'+str(slot))
        base.close_menu(g)
    menu(g)
    g.shot('blueprint-map.png')
    click(g,110,145)
    base.close_menu(g)
    slots=g.slots(AT)
    c.that('替换保留两张单格图',all(s and s['item']==base.SCHEMATIC for s in slots[1:]),slots)
    changes=[s[:64] for text in g.command('bc snapshot') for s in text.splitlines() if re.match(r'[0-9a-f]{64} ',s) and s[:64]!=old]
    c.that('替换生成独立蓝图且原图不变',len(changes)==1 and all(
        'minecraft:stone' in g.bc('snapshot','block',old,x,0,0) and
        'minecraft:oak_planks' in g.bc('snapshot','block',changes[0],x,0,0) for x in range(2)),changes)


def perf(g,c,diagnose=False):
    from statistics import median
    from PIL import Image,ImageChops
    g.new_world('wp23-perf')
    g.command('gamerule minecraft:mob_drops false')
    g.command('kill @e[type=!minecraft:player]')
    if diagnose:
        import wp27
        wp27.OUT = OUT
    g.raw('options-set','maxFps','60')
    g.raw('options-set','enableVsync','false')
    box(g,c,(8,8,8))
    windows=[]
    def measure(ticks):
        report=base.perf_session(g,ticks)
        v=base.server_tick_cost(report)
        c.that('性能窗口完整',not v['running'] and v['ticks']>=ticks-2 and bool(v['hooks']),report)
        return {'raw':report,'ms':v['ms_per_tick']}
    def view():
        g.stand(7.5,Y,10.5)
        base.camera_pose(g,[22,Y+11,23],[12,Y+4,12])
    for i in range(3):
        view()
        row={'baseline':measure(100)}
        if diagnose:
            wp27.sections(g, f'empty-{i+1}', robots=False)
        g.raw('options-set','maxFps','240')
        row['empty_frames']=g.bench(4)
        g.raw('options-set','maxFps','60')
        g.set(*AT,FILLER)
        c.that('实测机器接管 8³ 工作区',FILLER+'#' in g.bc('volume'),g.bc('volume'))
        row['idle']=measure(100)
        if diagnose:
            wp27.sections(g, f'idle-{i+1}', robots=False)
        row['idle_delta']=row['idle']['ms']-row['baseline']['ms']
        select(g,1)
        view()
        off=g.shot(f'preview-off-{i}.png')
        menu(g)
        before=base.profile_start(g)
        click(g,160,28)
        base.close_menu(g)
        view()
        on=g.shot(f'preview-on-{i}.png')
        def crop(path):
            return Image.open(path).convert('RGB').crop((260,100,980,520))
        diff=ImageChops.difference(crop(on),crop(off)).convert('L')
        changed=sum(diff.histogram()[20:])
        c.that('启用预览后画面出现大范围变化',number(g,'Preview')==1 and changed>5000,changed)
        row['render_profile']=base.profile_stop(g,f'render-profile-{i}.json',before)
        g.raw('options-set','maxFps','240')
        row['preview']=g.bench(5)
        g.raw('options-set','maxFps','60')
        base.supply(g,AT,'minecraft:oak_planks',512)
        # 仅预充电，放置和扣料经过正常的任务调度。
        g.command('data merge block %d %d %d {battery:{stored:16000000000L},EnergyReceived:16000000000L}'%AT)
        row['from']=number(g,'Placed') or 0
        row['full']=measure(20)
        row['to']=number(g,'Placed')
        row['stored']=number(g,'battery.stored')
        c.that('满速窗口一直施工且未提前完工',row['from']<row['to']<512 and number(g,'Done')==0,row)
        before=base.profile_start(g)
        engine(g)
        done(g,c)
        row['profile']=base.profile_stop(g,f'profile-{i}.json',before)
        profiles=[row['render_profile'],row['profile']]
        hook,peak=max(map(base.slowest_hook,profiles),key=lambda p:p[1]['peak_ms'])
        c.that('回调峰值 <50 ms 且无样本丢失',peak['peak_ms']<50 and all(v['dropped']==0 for v in profiles),(hook,peak))
        windows.append(row)
        (OUT/'perf.json').write_text(json.dumps(windows,indent=2))
        g.say(f"窗口 {i+1} 空场 {row['baseline']['ms']} 空闲 {row['idle']['ms']} 满载 {row['full']['ms']} 帧 p95 {row['preview']['frame_p95_ms']} 峰值 {hook} {peak['peak_ms']}")
        c.that('性能窗口施工完成且耗完 512 块',number(g,'Placed')==512 and stock(g)==0)
        g.set(*SIGNAL,'minecraft:air')
        g.set(*ENGINE,'minecraft:air')
        g.set(*AT,'minecraft:air')
        g.command(f'fill 8 {Y} 8 15 {Y+7} 15 minecraft:air')
    for key,vals,limit in [
        ('空闲差值',[w['idle_delta'] for w in windows],.1),
        ('满速总量',[w['full']['ms'] for w in windows],2),
        ('预览 p95',[w['preview']['frame_p95_ms'] for w in windows],5)]:
        c.that(f'{key} 中位数 ≤ {limit} ms',median(vals)<=limit,vals)


def controls(g,c):
    size=(5,3,4)
    g.new_world('wp23-controls')
    box(g,c,size)
    place(g,c)
    select(g,1)
    g.mode('survival')
    g.give(base.MODULE)
    hit=g.aim(AT)
    g.click()
    c.that('安装控制模块并扣一件',hit.get('pos')==list(AT) and 'redstone_module=true' in g.block(*AT) and base.inventory_count(g,base.MODULE)==0,hit)
    base.supply(g,AT,'minecraft:oak_planks',60)
    engine(g)
    g.wait(30)
    c.that('缺信号时有电但不施工',number(g,'battery.stored')>0 and stock(g)==60 and g.aim(AT).get('pos')==list(AT),read(g,''))
    grid(g,c,size,mask(size,0))
    g.give('buildcraftcore:wrench')
    hit=g.aim(AT)
    g.click()
    c.that('扳手取回模块',hit.get('pos')==list(AT) and 'redstone_module=false' in g.block(*AT) and base.inventory_count(g,base.MODULE)==1,hit)
    done(g,c)
    grid(g,c,size,mask(size,1))


def loop(g,c):
    size=(5,3,4)
    g.new_world('wp23-loop')
    box(g,c,size)
    place(g,c)
    menu(g)
    click(g,28,48)
    click(g,40,22)
    base.close_menu(g)
    base.supply(g,AT,'minecraft:oak_planks',62)
    engine(g)
    g.wait(20)
    hit=g.aim(AT)
    c.that('关闭模式有电仍保持原样',hit.get('pos')==list(AT) and number(g,'Mode')==1 and number(g,'battery.stored')>0 and stock(g)==62,hit)
    grid(g,c,size,mask(size,0))
    menu(g)
    click(g,40,22)
    base.close_menu(g)
    done(g,c)
    grid(g,c,size,mask(size,1))
    c.that('循环首轮实际完成',number(g,'Mode')==2 and number(g,'Placed')==60 and stock(g)==2)
    for pos in [(11,Y+2,9),(8,Y+1,11)]:
        g.set(*pos,'minecraft:air')
    c.that('循环发现两个外部缺口并只补两格',base.wait_for(g,lambda:number(g,'Placed')==62) and stock(g)==0)
    grid(g,c,size,mask(size,1))


def portable(g,c):
    item='buildcraftbuilders:filler_planner'
    size=(5,3,4)
    g.new_world('wp23-portable')
    box(g,c,size)
    g.mode('survival')
    def target():
        g.look_at(LOW)
        g.wait(2)
        probe=g.bc('volume','probe')
        c.that('确实瞄准最小角', 'slot=Some((7,' in probe,probe)
    g.give(item)
    target()
    g.click()
    c.that('生存安装消耗规划器',item in g.bc('volume') and base.inventory_count(g,item)==0,g.bc('volume'))
    g.give(base.CONNECTOR)
    target()
    g.click()
    for _ in range(7):
        click(g,28,48,139)
    click(g,62,48,139)
    base.close_menu(g)
    g.raw('key','shift','down')
    g.wait(4)
    target()
    g.click()
    g.raw('key','shift','up')
    g.wait(3)
    c.that('潜行取回带参数的规划器',item not in g.bc('volume') and base.inventory_count(g,item)==1,g.command('data get entity @p Inventory'))
    g.raw('select',item)
    target()
    g.click()
    c.that('重新安装原物品',item in g.bc('volume') and base.inventory_count(g,item)==0,g.bc('volume'))
    g.mode('creative')
    place(g,c)
    c.that('规划器物品保存圆柱和外填参数',number(g,'Pattern')==7 and number(g,'ParamA')==1,read(g,''))
    base.supply(g,AT,'minecraft:oak_planks',60)
    engine(g)
    done(g,c)
    grid(g,c,size,mask(size,7,1))


PARTS={'probe':probe,'mixed':mixed,'controls':controls,'loop':loop,'portable':portable,'perf':perf,'blueprint':blueprint,'pause':pause,'persist':persist,'dimensions':dimensions,'dismantle':dismantle,'replacer':replacer,'patterns':series,'large':lambda g,c:series(g,c,True),'planner':planner}
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp23')
    parser.add_argument('--only',default=','.join(PARTS))
    args=parser.parse_args()
    base.EVIDENCE=OUT
    OUT.mkdir(exist_ok=True,parents=True)
    (OUT/'client.log').unlink(missing_ok=True)
    (OUT/'grids.jsonl').unlink(missing_ok=True)
    with (OUT/'commands.log').open('w') as log:
        game=base.Game(args.task,log)
        checks=base.Checks(game)
        try:
            game.start()
            for name in args.only.split(','):
                try:
                    PARTS[name](game,checks)
                except Exception:
                    import traceback
                    trace=traceback.format_exc()
                    game.say(trace)
                    checks.that(name+' 执行异常',False,trace)
                    if not game.running() or game.stopped_groups():
                        raise
                    game.shot(name+'-exception.png')
                    base.close_menu(game)
        finally:
            game.quit()
            game.stop()
            checks.that('没有停组',game.stopped_groups()==0)
            errors = [line for line in (OUT/'client.log').read_text(errors='replace').splitlines()
                      if re.search(r'\bERROR\b', line)]
            checks.that('客户端全程无 ERROR', not errors, errors[:5])
            log.write(json.dumps(checks.results,ensure_ascii=False,indent=2))
            (OUT/'client.pid').unlink(missing_ok=True)
    print(len(checks.results),'项，失败',len(checks.failed()))
    raise SystemExit(bool(checks.failed()))
