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
    for k in range(1,5 if large else 11):
        menu(g)
        click(g,28,48)
        a,b={7:(1,0),8:(2,0),9:(1,3),10:(1,1)}.get(k,(0,0))
        for _ in range(a):
            click(g,62,48)
        for _ in range(b):
            click(g,80,48)
        base.close_menu(g)
        c.that(f'图案 {k} 与参数',tuple(number(g,key) for key in ['Pattern','ParamA','ParamB'])==(k,a,b))
        done(g,c)
        want=mask(size,k,a,b)
        grid(g,c,size,want)
        placed=sum(want(p)!='minecraft:air' for p in itertools.product(*map(range,size)))
        stock=sum(s['count'] for s in g.slots(AT) if s and s['item']=='minecraft:oak_planks')
        c.that(f'图案 {k} 材料守恒，拆除回收',placed+stock==total,(placed,stock))
        if k==1:
            cells=itertools.product(*(range(v,v+n) for v,n in zip(LOW,size)))
            c.that('逐格距离能耗',number(g,'EnergySpent')==base.expected_place_spend(AT,cells),read(g,'EnergySpent'))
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
    base.supply(g,AT,'minecraft:oak_planks',53)
    done(g,c)
    grid(g,c,size,mask(size,1))


PARTS={'probe':probe,'pause':pause,'persist':persist,'dimensions':dimensions,'dismantle':dismantle,'replacer':replacer,'patterns':series,'large':lambda g,c:series(g,c,True),'planner':planner}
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
