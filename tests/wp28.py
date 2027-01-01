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


def zones(g,revision=None,pos=P):
    row=g.bc('zone',*pos)
    if revision is not None:
        for _ in range(20):
            current=int(row.split('revision=')[1].split()[0])
            if current>=revision:
                break
            row=g.bc('zone',*pos)
        assert current==revision,(current,revision,row)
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
    g.raw('drag-at',*(v+o for pair in (start,end) for v,o in zip(pair,(303,121))))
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
    actual=zones(g,1)
    c.that('矩形逐格',actual=={0:wanted},str(actual))
    # Erase an interior column without changing the rectangle's bounds.
    tap(g,192+8+7,201)  # Toggle erase, retaining the rectangular selection.
    tap(g,192+26+7,201)
    drag(g,(7,5),(7,5))
    wanted.remove((7,5))
    painted=zones(g,2)
    c.that('内洞逐格',painted=={0:wanted},str(painted))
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
    other=(9,200,5)
    g.set(other,PLAN)
    g.raw('hotbar',3)
    new_ui=open_block(g,c,other)
    click(g,find(g,MAP))
    click(g,new_ui['slot-302'])
    imported=zones(g,1,other)
    c.that('导入槽复制区域',imported=={0:wanted},str(imported))
    g.shot('chain-import.png')
    g.raw('key','shift','down')
    click(g,new_ui['slot-302'])
    g.raw('key','shift','up')
    g.raw('close')
    g.select(MAP)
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
    hole=(7,201,5)
    item='minecraft:oak_log'
    for pos in (outside,inside,hole):
        g.set(pos,item)
    for _ in range(80):
        g.wait(4)
        if count(g,chest,item)==1:
            break
    c.that('仅砍上色格，洞中原木与范围外原木保留',g.block(inside)=='minecraft:air' and
           g.block(hole).startswith(item) and g.block(outside).startswith(item)
           and count(g,chest,item)==1,ai(g,rid))
    g.shot('chain-delivered.png')


REQ='buildcraftrobotics:requester'
LIST='buildcraftcore:list'
DISPLAY='buildcraftcore:list_display'


def compare(g,c,name):
    import subprocess
    g.raw('scroll-at',8,8,0)
    shot=g.shot(name+'.png')
    ref=base.ROOT.parent/'ui-baseline/bcce'/name
    metrics=OUT/(name+'-metrics.json')
    rect=[]
    if name.startswith('zone_planner'):
        # 动态地形取自不同世界，另列整窗，不把地图像素算入固定控件。
        y=9 if name.endswith('legacy') else 8
        rect=['--rect',0,0,256,228,'--rect',0,y+100,256,128-y,'--rect',221,0,35,100+y,
              '--rect',0,0,221,y,'--rect',0,y,8,100]
    subprocess.run([base.sys.executable,base.ROOT/'tools/ui-compare',ref/'empty-window.png',shot,
                    OUT/(name+'-compare.png'),'--baseline-screen',ref,'--metrics',metrics,
                    '--diff',OUT/(name+'-diff.png'),*map(str,rect)],check=True)
    data=json.loads(metrics.read_text())['rects']
    fixed=data[1:] if rect else data
    pixels=[(r['rect'][2]*r['rect'][3],r['pixel_match']) for r in fixed]
    score=sum(n*v for n,v in pixels)/sum(n for n,v in pixels)
    c.that(name+' 控件像素至少 97%',score>=.97,dict(controls=score,whole=data[0]['pixel_match']))


def tap(g,x,y):
    g.raw('click-at',x,y)
    g.wait(3)


def open_list(g,c):
    from hdb import wait_until
    g.raw('look',0,-65)
    c.that('打开列表前手持列表',g.raw('state')['held']['item']==LIST)
    g.click()
    # 空中右击发起异步开窗。只点一次，等服务器创建单槽菜单后才能读控件。
    def opened():
        ui=g.raw('ui')
        return ui['screen']=='container' and any(v['id']=='slot-300' for v in ui['widgets'])
    wait_until(opened,3,'列表菜单槽位就绪')
    c.that('列表窗口已收到',[k for k in widgets(g) if k.startswith('slot-3') and len(k)>7]==['slot-300'])


def interface(g,c):
    g.new_world('wp28-ui')
    g.command('clear')
    g.set(P,PLAN)
    open_block(g,c)
    compare(g,c,'zone_planner')
    tap(g,418,58)
    compare(g,c,'zone_planner_legacy')
    tap(g,261,200)
    g.raw('type','legacy')
    g.raw('key','enter','tap')
    drag(g,(2,4),(7,6))
    legacy=zones(g)
    c.that('旧版地图偏移一格且可绘制',legacy=={0:{(x,z) for x in range(2,8) for z in range(3,6)}},str(legacy))
    c.that('旧版保存区域名称','name="legacy"' in g.bc('zone',*P))
    tap(g,246,184)
    g.shot('fullscreen.png')
    g.raw('key','m','tap')
    tap(g,436,58)
    tap(g,332,200)
    g.raw('type','_2')
    g.raw('key','enter','tap')
    g.shot('zone-name.png')
    c.that('新版继续编辑同一名称','name="legacy_2"' in g.bc('zone',*P))
    g.raw('close')
    g.set(P,REQ)
    open_block(g,c)
    compare(g,c,'requester')
    g.raw('close')
    g.give(LIST,select=True)
    open_list(g,c)
    compare(g,c,'list')
    g.raw('close')


def request(g,c):
    g.new_world('wp28-request')
    g.command('clear')
    home=(3,200,4)
    source=(8,200,7)
    origin=(9,200,7)
    dest=(2,200,4)
    for station,op in [(home,'provide_machine_request'),(source,'provide_items')]:
        base.setup_station(g,station)
        g.bc('plug',*station,'south','buildcraftsilicon:gate/iron_and_quartz')
        assert '已设置' in g.bc('gate',*station,'south',f'0/buildcraftcore:trigger.true=buildcraft:station.{op}')
    g.set(origin,'minecraft:barrel')
    g.set(dest,REQ)
    item='minecraft:cobblestone'
    g.command('give @p minecraft:cobblestone 3')
    g.raw('hotbar',2)
    open_block(g,c,dest)
    slot=find(g,item)
    g.raw('click-slot',slot['id'][5:])
    tap(g,257,140)
    g.raw('click-slot',slot['id'][5:])
    c.that('点模板后样本总数仍为三件',g.inventory().get(item)==3,g.raw('inventory'))
    g.shot('request-set.png')
    g.raw('close')
    g.command('data get entity @p Inventory')
    g.command('data get block 2 200 4')
    g.raw('container',*origin,item,7)
    rid=base.spawn(g,(3,201,4),'delivery',100000)
    g.bc('robot','dock',rid,*home,'up')
    for _ in range(90):
        g.wait(3)
        if count(g,dest,item)==3:
            break
    g.shot('request-delivery.png')
    c.that('样本三件不消耗',g.inventory().get(item)==3 and g.holdings().get(item)==3,g.holdings())
    stocks=g.raw('container',*dest)['slots']
    c.that('对应第八槽三件，其余空',len(stocks)>7 and
           [i for i,v in enumerate(stocks) if v]==[7] and stocks[7]['item']==item and stocks[7]['count']==3,stocks)
    c.that('货源余四且机器人空舱',count(g,origin,item)==4 and 'cobblestone' not in base.cargo_of(g,rid),ai(g,rid))
    g.wait(45)
    c.that('满足后停止派送',count(g,origin,item)==4 and count(g,dest,item)==3,g.raw('container',*origin))


def editor(g,c):
    world=g.new_world('wp28-edit')
    g.command('clear')
    g.set(P,PLAN)
    open_block(g,c)
    revision=0
    def check(title,expected,advance=1):
        nonlocal revision
        revision+=advance
        actual=zones(g,revision)
        c.that(title,actual==expected,str(actual))
    def tool(x):
        tap(g,192+x+7,201)
    a={(x,z) for x in range(-2,8) for z in range(4,10)}
    drag(g,(-2,4),(7,9))
    check('跨零矩形',{0:a})
    tool(44)
    drag(g,(3,6),(15,13))
    b=a|{(x,z) for x in range(3,16) for z in range(6,14) if ((x-9)/6)**2+((z-9.5)/3.5)**2<=1.000001}
    check('椭圆并集',{0:b})
    tool(62)
    drag(g,(14,2),(18,6))
    d=b|{(x+i,x-12+j) for x in range(14,19) for i in [-1,0,1] for j in [-1,0,1]}
    check('三格画笔跨块',{0:d})
    tool(8)
    tool(26)
    drag(g,(1,5),(5,8))
    e=d-{(x,z) for x in range(1,6) for z in range(5,9)}
    check('矩形橡皮',{0:e})
    for i,expected in enumerate([d,b,a,set()]):
        tap(g,208,184)
        check('撤销'+str(i+1),{0:expected} if expected else {})
    for i,expected in enumerate([a,b,d,e]):
        tap(g,226,184)
        check('重做'+str(i+1),{0:expected})
    tap(g,244,238)
    tool(8)
    drag(g,(4,4),(6,10))
    f={(x,z) for x in range(4,7) for z in range(4,11)}
    expected={0:e,9:f}
    check('层九重叠独立',expected,2)
    tap(g,262,184)
    check('单层清空',{0:e})
    tap(g,208,184)
    check('撤销清空',expected)
    g.shot('editor.png')
    g.raw('close')
    open_block(g,c)
    check('关窗重开',expected,0)
    g.raw('close')
    g.raw('tp',580,220,678)
    for _ in range(65):
        g.wait(5)
        if 'loaded=false' in g.bc('robot','loaded',*P):
            break
    c.that('走远确实卸载','loaded=false' in g.bc('robot','loaded',*P))
    open_block(g,c)
    check('卸载恢复',expected,0)
    g.raw('close')
    g.quit()
    g.start()
    g.open_world(world)
    open_block(g,c)
    check('新进程还原全部字',expected,0)
    g.raw('close')


def lists(g,c):
    g.new_world('wp28-lists')
    g.command('clear')
    g.set(P,REQ)
    g.give(LIST,select=True)
    iron='minecraft:iron_ingot'
    gold='minecraft:gold_ingot'
    nugget='minecraft:iron_nugget'
    g.give(iron)
    for i,(mode,good,bad,buttons) in enumerate([
        ('普通',iron,gold,[]),('类型',gold,nugget,[1]),('材料',nugget,gold,[1,2]),('同标签',iron,nugget,[1])]):
        g.select(LIST)
        open_list(g,c)
        if i==0:
            tap(g,283,100)
            g.raw('type','ferrous')
            src=find(g,iron)
            click(g,src)
            tap(g,248,124)
            click(g,src)
        for j in buttons:
            tap(g,374+11*j,139)
        g.shot(f'list-{i}.png')
        g.raw('close')
        g.wait(2)
        g.raw('hotbar',3)
        open_block(g,c)
        item=find(g,LIST)
        click(g,item)
        tap(g,239,104)
        click(g,item)
        g.shot(f'list-request-{i}.png')
        g.raw('close')
        g.wait(3)
        c.that(mode+' 列表与参考物品仍各一件',g.inventory().get(LIST)==1 and g.inventory().get(iron)==1,g.inventory())
        nbt=g.command('data get block 4 200 3')
        c.that(mode+' 列表标签保留','ferrous' in str(nbt),nbt)
        c.that(mode+' 拒绝前准星在请求器',g.aimed_block().get('pos')==list(P),g.aimed_block())
        rejected=g.bc('inv','fill',*P,'up',bad,4)
        c.that(mode+' 拒绝不符物品','went=0 left=4' in rejected and not any(g.raw('container',*P)['slots']),rejected)
        accepted=g.bc('inv','fill',*P,'up',good,4)
        c.that(mode+' 接受匹配物且只收缺额','went=1 left=3' in accepted and count(g,P,good)==1,accepted)
        g.bc('inv','empty',*P)
        c.that(mode+' 清点完库存为空',not any(g.raw('container',*P)['slots']))


    # 清除显式首槽模板，移入显示器后只有末槽受相邻列表驱动。
    open_block(g,c)
    tap(g,239,104)
    g.raw('close')
    top=(4,201,3)
    g.set(top,DISPLAY)
    g.set((4,200,5),'minecraft:stone')
    ui=open_block(g,c,top)
    click(g,find(g,LIST))
    click(g,ui['slot-300'])
    g.raw('scroll-at',8,8,0)
    g.shot('display-linked.png')
    c.that('显示器保存实体列表',count(g,top,LIST)==1,g.raw('container',*top))
    g.raw('close')
    g.look_at((4.5,200.5,4))
    g.wait(2)
    c.that('联机输入瞄准请求器',g.aimed_block().get('pos')==list(P),g.aimed_block())
    reply=g.bc('inv','fill',*P,'up',iron,4)
    stocks=g.raw('container',*P)['slots']
    c.that('显示器连接并独占末槽','went=1 left=3' in reply and [i for i,v in enumerate(stocks) if v]==[19],stocks)
    g.bc('inv','empty',*P)
    ui=open_block(g,c,top)
    click(g,ui['slot-300'])
    click(g,ui['slot-0'])
    g.raw('close')
    g.look_at((4.5,200.5,4))
    g.wait(2)
    c.that('断开后瞄准请求器',g.aimed_block().get('pos')==list(P),g.aimed_block())
    reply=g.bc('inv','fill',*P,'up',iron,4)
    c.that('取出列表后立即断开','went=0 left=4' in reply and count(g,P,iron)==0,reply)


def placement(g,c):
    g.new_world('wp28-place')
    for item in (PLAN,REQ,DISPLAY):
        g.command('clear')
        g.command('gamemode survival')
        g.give(item,select=True)
        g.stand(4.5,200,5.5)
        g.look_at((4.5,200,3.5))
        g.wait(2)
        c.that('准星指向地面',g.aimed_block().get('pos')==[4,199,3],g.aimed_block())
        c.that('生存手持机器',g.raw('state')['held']['item']==item)
        g.click()
        g.command('data get block 4 200 3')
        g.raw('state')
        c.that('真实放置 '+item,g.block(P).startswith(item),g.block(P))
        g.shot('place-'+item.split(':')[1]+'.png')
        g.command('clear')
        g.give('minecraft:diamond_pickaxe',select=True)
        g.command('gamemode survival')
        g.look_at((4.5,200.5,4))
        g.wait(2)
        c.that('挖掘前准星在机器',g.aimed_block().get('pos')==list(P),g.aimed_block())
        gone=g.mine(lambda:g.block(P)=='minecraft:air')
        c.that('拆除掉落一件 '+item,gone and g.holdings().get(item)==1,g.holdings())
        g.command('gamemode creative')
def perf(g,c):
    import re
    import statistics
    import wp21
    from concurrent.futures import ThreadPoolExecutor
    wp21.EVIDENCE=OUT
    g.new_world('wp28-perf')
    g.command('gamerule minecraft:random_tick_speed 0')
    g.command('weather clear')
    g.command('gamerule minecraft:mob_drops false')
    g.command('kill @e[type=!minecraft:player]')
    g.raw('options-set','inactivityFpsLimit','minimized')
    g.stand(4.5,200,5.5)
    g.look_at((4.5,200.5,4))
    g.wait(45)
    samples=[]
    def profile():
        ticks=60
        g.bc('perf',ticks)
        g.wait(ticks+5)
        line=g.bc('perf')
        assert f'ticks={ticks} running=false' in line,line
        client={'render_level_stage','submit_custom_geometry','client_tick_post','gui_render_post','block_entity_submit'}
        costs={name:float(ms)/ticks for name,ms in re.findall(r'([\w:]+) calls=\d+ total_ms=([\d.]+)',line) if name not in client}
        assert 'level_tick_post' in costs,line
        # block_highlight 在词汇表明确是客户端钩子，同时保留原始混合口径。
        return dict(total=sum(costs.values()),server=sum(v for k,v in costs.items() if k!='block_highlight'),hooks=costs,line=line)
    for i in range(3):
        # 同 WP23，空场与空闲固定帧率，画笔帧测恢复原上限。
        g.raw('options-set','maxFps','60')
        empty=profile()
        g.set(P,PLAN)
        g.set((6,200,2),REQ)
        g.set((6,201,2),DISPLAY)
        idle=profile()
        g.raw('options-set','maxFps','260')
        open_block(g,c)
        tap(g,261,201)
        start=wp21.profile_start(g)
        g.raw('drag-at',289,107,320,125,325,128)
        peak=wp21.profile_stop(g,f'peak-{i}.json',start)
        hook,row=wp21.slowest_hook(peak)
        c.that(f'窗口{i} 无丢样且回调小于 50 ms',peak['dropped']==0 and row['peak_ms']<50,[hook,row,peak['dropped']])
        n=0
        with ThreadPoolExecutor(max_workers=1) as pool:
            other=base.Hdb(base.control_socket(g.task))
            future=pool.submit(other.request,'bench 3 raw',60)
            while not future.done():
                z=96+n%52
                g.raw('drag-at',282,z,299,z+1,331,z+9)
                n+=1
                g.wait(1)
            bench=future.result()
        (OUT/f'bench-{i}.json').write_text(json.dumps(bench))
        c.that(f'窗口{i} 连续拖动画笔',n>=20 and len(zones(g).get(0,set()))>100,n)
        g.shot(f'perf-{i}.png')
        g.raw('close')
        g.set(P,'minecraft:air')
        g.set((6,201,2),'minecraft:air')
        g.set((6,200,2),'minecraft:air')
        samples.append(dict(empty=empty,idle=idle,server_delta=idle['server']-empty['server'],delta=idle['total']-empty['total'],p95=bench['p95_ms'],peak=peak,drags=n))
        (OUT/'perf-data.json').write_text(json.dumps(samples,indent=2))
    for key,limit in [('delta',.05),('server_delta',.05),('p95',5)]:
        values=[sample[key] for sample in samples]
        c.that(key+' 三窗中位数达标',statistics.median(values)<=limit,values)

def dimension(g,c):
    g.new_world('wp28-dim')
    pos=(4,70,3)
    def travel(name):
        g.command(f'execute in minecraft:{name} run tp @p 4.5 70 5.5')
        for _ in range(25):
            g.wait(4)
            if g.status().get('dimension')=='minecraft:'+name:
                g.hdb.loaded(300)
                return
        raise AssertionError(g.status())
    for i,name in enumerate(['overworld','the_nether','overworld','the_nether']):
        travel(name)
        if i<2:
            cmd=f'execute in minecraft:{name} run '
            g.command(cmd+'fill 1 69 1 10 69 9 minecraft:stone')
            g.command(cmd+'fill 1 70 1 10 75 9 minecraft:air')
            g.command(cmd+'setblock 4 70 3 '+PLAN)
        open_block(g,c,pos)
        x=2 if name=='overworld' else 6
        if i<2:
            drag(g,(x,3),(x+2,7))
        expected={(a,b) for a in range(x,x+3) for b in range(3,8)}
        actual=zones(g,1,pos)
        c.that(name+' 同坐标独立区域',actual=={0:expected},str(actual))
        g.raw('close')
    travel('overworld')


def terrain(g,c):
    g.new_world('wp28-terrain')
    g.command('gamerule minecraft:random_tick_speed 0')
    g.command('weather clear')
    g.command('gamerule minecraft:mob_drops false')
    g.command('kill @e[type=!minecraft:player]')
    g.set(P,PLAN)
    open_block(g,c)
    def stats():
        return {k:int(v) for k,v in (f.split('=') for f in g.bc('zonestats').split())}
    g.raw('scroll-at',307,124,-1)
    for _ in range(110):
        g.wait(4)
        a=stats()
        if a['requests']>=16 and a['pending']==0:
            break
    c.that('已加载块着色，未加载块不采样',a['views']==1 and a['pending']==0 and a['coloured']>0 and a['unavailable']>0 and a['packets']==a['coloured']+a['unavailable'],a)
    g.shot('terrain.png')
    g.wait(220)
    b=stats()
    c.that('静止超过原缓存寿命，零补发',a==b,[a,b])
    g.set((7,202,5),'minecraft:gold_block')
    d=stats()
    c.that('地表发生变化只更新所在块',d['packets']==b['packets']+1 and d['coloured']==b['coloured']+1,[b,d])
    g.raw('close')
    g.raw('tp',580,220,678)
    for _ in range(65):
        g.wait(5)
        if 'loaded=false' in g.bc('robot','loaded',*P):
            break
    c.that('走远后原区块已卸载','loaded=false' in g.bc('robot','loaded',*P))
    a=stats()
    g.wait(45)
    b=stats()
    c.that('卸载后停止采样并清理订阅',a==b and a['views']==a['pending']==0,[a,b])

PARTS={'terrain':terrain,'dimension':dimension,'perf':perf,'chain':chain,'editor':editor,'request':request,'ui':interface,'lists':lists,'place':placement}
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
