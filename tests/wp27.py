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


def builder(g,c):
    import wp21
    g.new_world('builder')
    # 复用 WP21 的扫描、GUI 和朝向布置，共用当前客户端及追踪日志。
    game=wp21.Game.__new__(wp21.Game)
    game.hdb=g.hdb
    old=wp21.TOP
    wp21.TOP=base.TOP
    machine=(0,base.TOP,2)
    try:
        scanned=wp21.simple_stone_blueprint(game,(10,base.TOP,0),(1,1,1))
        c.that('建筑师桌扫描单格石头蓝图',bool(scanned),scanned)
        face=wp21.place_builder(game,machine,'south')
        wp21.put_blueprint_in_builder(game,machine,face)
    finally:
        wp21.TOP=old
    # WP21 有电才生成任务。不给建造者材料，完成后应仍未消耗建造者的电。
    game.bc('builder','charge',*machine,25)
    game.wait(5)
    state=wp21.builder_state(game,machine)
    p,hi=wp21.blueprint_box(state)
    c.that('建造者有单格待建目标、需材料且无库存',p==hi and g.block(p)=='minecraft:air'
           and state.get('need_material')=='true' and state.get('to_place')=='1' and not wp21.resource_counts(game,machine),state)
    home=(-5,200,5)
    chest=(-6,200,5)
    base.setup_station(g,home)
    g.set(chest,'minecraft:barrel')
    rid=base.spawn(g,(-5,201,5),'builder')
    g.bc('robot','area',rid,*p,*p)
    g.bc('robot','dock',rid,*home,'up')
    g.raw('container',*chest,'minecraft:stone',2)
    flight=near=None
    for _ in range(110):
        g.wait(2)
        r=base.robot_by_id(g,rid)
        if r['dock']=='none' and r['pos'][0]>-4 and count(g,chest,'minecraft:stone')==1:
            flight=r
        if math.dist(r['pos'],[v+.5 for v in p])<1.6:
            near=r
        if flight and r['dock']!='none':
            break
    state=wp21.builder_state(game,machine)
    c.that('建造板从站箱取一件并飞抵蓝图位置',flight and near and flight['energy']<100000,(flight,near))
    c.that('机器人放置目标，建造者未耗电且完成蓝图',g.block(p)=='minecraft:stone'
           and state.get('done')=='true' and state.get('spent')=='0',state)
    c.that('建造板返航且净消耗一件石头',r['dock']=='-5:200:5:1' and near
           and r['energy']<near['energy'] and count(g,chest,'minecraft:stone')==1,r)
    g.bc('mj','push',*home,'up',20_000_000)
    c.that('建造板回站后补电',base.robot_by_id(g,rid)['energy']==100000)


def agriculture(g,c):
    g.new_world('agriculture')
    # 每种板只圈定目标这一格，避免相邻试验干扰。
    g.command('gamerule minecraft:random_tick_speed 0')
    for x,board,tool,source,result,product in [
            (-10,'farmer','iron_hoe','dirt','farmland',None),
            (0,'planter','wheat_seeds','farmland[moisture=7]','wheat',None),
            (10,'harvester',None,'wheat[age=7]','air','wheat'),
            (-20,'stripes','cobblestone','air','cobblestone',None),
            (20,'miner','iron_pickaxe','diamond_ore','air','diamond')]:
        home=(x,200,4)
        chest=(x-1,200,4)
        p=(x+5,201,7)
        above=(p[0],202,7)
        g.set((p[0],200,7),'minecraft:farmland[moisture=7]' if board=='harvester' else 'minecraft:stone')
        g.set(p,'minecraft:'+source)
        base.setup_station(g,home)
        g.set(chest,'minecraft:barrel')
        rid=base.spawn(g,(x,201,4),board)
        g.bc('robot','area',rid,*p,*p)
        g.bc('robot','dock',rid,*home,'up')
        if tool:
            g.raw('container',*chest,'minecraft:'+tool,1)
        flight=near=cargo=None
        for _ in range(110):
            g.wait(2)
            r=base.robot_by_id(g,rid)
            if r['dock']=='none' and r['pos'][0]>x+1:
                flight=r
            if math.dist(r['pos'],[v+.5 for v in p])<1.6:
                near=r
            if product and near and r['dock']=='none' and int(base.cargo_of(g,rid).get(product,0))>0:
                cargo=r
            if flight and r['dock']!='none':
                break
        c.that(board+' 起飞扣电、到达指定位置',flight and near and flight['energy']<100000,(flight,near))
        changed=g.block(above if board=='planter' else p)
        c.that(board+' 作业改变方块且消耗对应物资',changed.startswith('minecraft:'+result)
               and (not tool or count(g,chest,'minecraft:'+tool)==0),(changed,g.raw('container',*chest)))
        if product:
            c.that(board+' 装入货舱并卸回箱子',cargo and count(g,chest,'minecraft:'+product)>0
                   and product not in base.cargo_of(g,rid),cargo)
        c.that(board+' 返回同一主站',r['dock']==f'{x}:200:4:1' and near and r['energy']<near['energy'],r)
        g.bc('mj','push',*home,'up',20_000_000)
        c.that(board+' 回站后补电',base.robot_by_id(g,rid)['energy']==100000)


def gather(g,c):
    g.new_world('gather')
    for x,board,item,amount in [(-8,'beekeeper','honeycomb',3),(5,'picker','gold_ingot',4)]:
        home=(x,200,4)
        chest=(x-1,200,4)
        p=(x+5,201,7)
        base.setup_station(g,home)
        g.set(chest,'minecraft:barrel')
        if board=='beekeeper':
            g.set((x+5,200,7),'minecraft:campfire[lit=true]')
            g.set(p,'minecraft:beehive[honey_level=5]')
            g.raw('container',*chest,'minecraft:shears',1)
        else:
            g.set((x+5,200,7),'minecraft:stone')
            g.command(f'summon minecraft:item {x+5.5} 201.25 7.5 '
                      '{Item:{id:"minecraft:gold_ingot",count:4},Motion:[0.0d,0.0d,0.0d]}')
            target=f'@e[type=minecraft:item,x={x+5},y=201,z=7,distance=..3,limit=1]'
            before=g.command('data get entity '+target+' Item')
            c.that('拾取前掉落实体持有金锭且总数为四件','minecraft:gold_ingot' in str(before)
                   and g.on_ground().get('minecraft:gold_ingot')==4,before)
        rid=base.spawn(g,(x,201,4),board)
        g.bc('robot','area',rid,*p,*p)
        g.bc('robot','dock',rid,*home,'up')
        loaded=None
        for _ in range(90):
            g.wait(2)
            r=base.robot_by_id(g,rid)
            if not loaded and r['dock']=='none' and base.cargo_of(g,rid).get(item)==str(amount):
                loaded=r
            if loaded and r['dock']!='none':
                break
        c.that(board+' 飞抵目标并装货扣电',loaded and loaded['energy']<100000
               and math.dist(loaded['pos'],[v+.5 for v in p])<1.6,loaded)
        if board=='beekeeper':
            c.that('剪蜜后保留空蜂箱',g.block(p).startswith('minecraft:beehive')
                   and 'honey_level=0' in g.block(p),g.block(p))
        else:
            left=g.command('data get entity '+target+' Item')
            c.that('金锭掉落实体已移除',left==['No entity was found'] and 'minecraft:gold_ingot' not in g.on_ground(),left)
        c.that(board+' 回站卸入准确数量并清舱',loaded and r['dock']==f'{x}:200:4:1'
               and r['energy']<loaded['energy'] and count(g,chest,'minecraft:'+item)==amount
               and item not in base.cargo_of(g,rid),r)
        g.bc('mj','push',*home,'up',20_000_000)
        c.that(board+' 回站补电',base.robot_by_id(g,rid)['energy']==100000)


def fluid_carrier(g,c):
    g.new_world('fluid-carrier')
    home=(3,200,4)
    source=(8,200,7)
    origin=(9,200,7)
    dest=(2,200,4)
    for station,op in [(home,'accept_fluids'),(source,'provide_fluids')]:
        base.setup_station(g,station)
        g.bc('plug',*station,'south','buildcraftsilicon:gate/iron_and_quartz')
        assert '已设置' in g.bc('gate',*station,'south',f'0/buildcraftcore:trigger.true=buildcraft:station.{op}')
    for p,n in [(origin,1500),(dest,0)]:
        g.set(p,'buildcraftlib:fluid_totalcap')
        g.bc('fluid','set',*p,'water',n)
    rid=base.spawn(g,(3,201,4),'fluid_carrier')
    g.bc('robot','dock',rid,*home,'up')
    loaded=None
    for _ in range(90):
        g.wait(3)
        r=base.robot_by_id(g,rid)
        fluid=base.fields(g.bc('robot','cap','fluid',rid))
        if not loaded and r['dock']=='none' and fluid.get('amount')=='1500' and fluid.get('held')=='minecraft:water':
            loaded=r
        if loaded and r['dock']!='none' and fluid.get('amount')=='0':
            break
    c.that('流体运输板飞到供货站取水并扣电',loaded and loaded['energy']<100000 and loaded['pos'][0]>6,loaded)
    src=g.bc('fluid','contents',*origin)
    dst=g.bc('fluid','contents',*dest)
    c.that('流体运输板回主站，源罐与机器人清空、目的罐收到 1500 mB',loaded and r['dock']=='3:200:4:1'
           and r['energy']<loaded['energy'] and fluid.get('amount')=='0' and ':0/' in src
           and 'water:1500/' in dst,(r,src,dst,fluid))
    g.bc('mj','push',*home,'up',20_000_000)
    c.that('流体运输板回站补电',base.robot_by_id(g,rid)['energy']==100000)


def pump(g,c):
    g.new_world('pump')
    home=(3,200,4)
    tank=(2,200,4)
    p=(8,201,7)
    base.setup_station(g,home)
    g.set(tank,'buildcraftlib:fluid_totalcap')
    g.bc('fluid','set',*tank,'water',0)
    g.raw('fill',7,200,6,9,201,8,'minecraft:stone')
    g.set(p,'minecraft:water')
    rid=base.spawn(g,(3,201,4),'pump')
    g.bc('robot','area',rid,*p,*p)
    g.bc('robot','dock',rid,*home,'up')
    flight=loaded=None
    for _ in range(100):
        g.wait(2)
        r=base.robot_by_id(g,rid)
        if r['dock']=='none' and r['pos'][0]>4:
            flight=r
        fluid=base.fields(g.bc('robot','cap','fluid',rid))
        if fluid.get('amount')=='1000' and r['dock']=='none' and fluid.get('held')=='minecraft:water':
            loaded=r
        if flight and r['dock']!='none' and fluid.get('amount')=='0':
            break
    c.that('泵板起飞扣电后抽走一个水源',flight and loaded and loaded['energy']<100000
           and g.block(p)=='minecraft:air',(flight,loaded,g.block(p)))
    line=g.bc('fluid','contents',*tank)
    c.that('泵板回站向相邻储罐卸入 1000 mB',loaded and r['dock']=='3:200:4:1'
           and 'water:1000/' in line and fluid.get('amount')=='0',(r,line,fluid))
    g.bc('mj','push',*home,'up',20_000_000)
    c.that('泵板回站补电',base.robot_by_id(g,rid)['energy']==100000)


def fisher(g,c):
    g.new_world('fisher')
    home=(3,200,4)
    p=(9,201,7)
    g.raw('fill',8,200,6,11,201,8,'minecraft:stone')
    g.raw('fill',9,201,7,10,201,7,'minecraft:water')
    def catch():
        return ' '.join(g.command('execute as @e[type=minecraft:item,x=9,y=201,z=7,distance=..3] run data get entity @s Item'))
    c.that('鱼池内初始没有掉落物','minecraft:' not in catch())
    rid,chest=launch(g,home,'fisher','fishing_rod')
    g.bc('robot','area',rid,*p,*p)
    flight=cast=returned=None
    for _ in range(220):
        g.wait(1 if cast and ai(g,rid)['returning']=='true' else 5)
        r=base.robot_by_id(g,rid)
        if r['dock']=='none' and r['pos'][0]>4:
            flight=r
        if not cast and r['itemActive']=='1' and int(ai(g,rid)['progress'])>12:
            cast=r
            g.shot('fishing.png')
        if cast and r['dock']=='3:200:4:1':
            returned=r
            break
    c.that('钓鱼板取竿并飞到水面抛竿',flight and cast and cast['energy']<100000
           and math.dist(cast['pos'],[9.5,201.5,7.5])<=1.5
           and count(g,chest,'minecraft:fishing_rod')==0,(flight,cast))
    loot=catch()
    c.that('收竿产生世界掉落且不占用货舱','minecraft:' in loot and base.cargo_of(g,rid)=={'id':str(rid)}
           and g.block(p).startswith('minecraft:water'),loot)
    c.that('收竿后结束动作并扣电返站',returned and returned['itemActive']=='0'
           and returned['energy']<cast['energy'],returned)
    g.bc('mj','push',*home,'up',20_000_000)
    c.that('钓鱼板回站后补电',returned and base.robot_by_id(g,rid)['energy']==100000)


def animals(g,c):
    g.new_world('animals')
    g.command('difficulty normal')
    g.raw('time',18000)
    for x,board,mob in [(0,'butcher','pig'),(14,'knight','zombie')]:
        home=(x,200,4)
        g.raw('fill',x+4,200,6,x+6,200,8,'minecraft:stone')
        g.raw('fill',x+4,204,6,x+6,204,8,'minecraft:stone')
        target=f'@e[type=minecraft:{mob},x={x+5},y=201,z=7,distance=..3,limit=1]'
        g.command(f'summon minecraft:{mob} {x+5.5} 201 7.5 {{NoAI:1b,Health:2.0f}}')
        def alive():
            return any('2.0f' in line for line in g.command('data get entity '+target+' Health'))
        c.that(board+' 目标在范围内且存活',alive())
        rid,chest=launch(g,home,board,'iron_sword')
        flight=near=None
        for _ in range(90):
            g.wait(2)
            r=base.robot_by_id(g,rid)
            if r['dock']=='none' and r['pos'][0]>x+1:
                flight=r
            if math.dist(r['pos'],[x+5.5,201,7.5])<=2:
                near=r
            if flight and r['dock']!='none':
                break
        c.that(board+' 取工具、飞行扣电并进入目标范围',flight and near and flight['energy']<100000
               and count(g,chest,'minecraft:iron_sword')==0,(flight,near))
        remaining=g.command('data get entity '+target+' Health')
        c.that(board+' 目标死亡，机器人回到主站',remaining==['No entity was found']
               and r['dock']==f'{x}:200:4:1' and near and r['energy']<near['energy'],(r,remaining))
        g.bc('mj','push',*home,'up',20_000_000)
        c.that(board+' 回站后补电',base.robot_by_id(g,rid)['energy']==100000)


def shepherd(g,c):
    g.new_world('shepherd')
    home=(3,200,4)
    g.raw('fill',7,200,6,9,200,8,'minecraft:stone')
    g.command('summon minecraft:sheep 8.5 201 7.5 {NoAI:1b,Color:0b}')
    sheep='data get entity @e[type=minecraft:sheep,x=8,y=201,z=7,distance=..2,limit=1] Sheared'
    c.that('羊初始未剪毛','0b' in ' '.join(g.command(sheep)))
    rid,chest=launch(g,home,'shepherd','shears')
    flight=near=None
    for _ in range(90):
        g.wait(2)
        r=base.robot_by_id(g,rid)
        if r['dock']=='none' and r['pos'][0]>4:
            flight=r
        if math.dist(r['pos'],[8.5,201,7.5])<=1.5 and r['itemActive']=='1':
            near=r
        if flight and r['dock']!='none':
            break
    c.that('牧羊板取剪刀、飞行扣电并靠近羊',flight and near and flight['energy']<100000
           and count(g,chest,'minecraft:shears')==0,(flight,near))
    wool=g.command('execute as @e[type=minecraft:item] run data get entity @s Item')
    c.that('羊已剪毛，白羊毛留在地面','1b' in ' '.join(g.command(sheep)) and
           'minecraft:white_wool' in ' '.join(wool) and 'white_wool' not in base.cargo_of(g,rid),wool)
    c.that('牧羊板返回主站',r['dock']=='3:200:4:1' and near and r['energy']<near['energy'],r)
    g.bc('mj','push',*home,'up',20_000_000)
    c.that('牧羊板返站补电',base.robot_by_id(g,rid)['energy']==100000)


def charging(g,c):
    g.new_world('charging')
    home=(3,200,4)
    other=(8,200,7)
    base.setup_station(g,home)
    g.set(other,base.PIPE+'[kind=gold_power]')
    g.bc('plug',*other,'up',base.STATION)
    rid=base.spawn(g,(3,201,4),'carrier',19000)
    g.bc('robot','dock',rid,*home,'up')
    c.that('低电主站绑定',base.station_info(g,home)['robot']==str(rid),base.station_info(g,home))
    flight=None
    for _ in range(60):
        g.wait(2)
        r=base.robot_by_id(g,rid)
        if r['dock']=='none' and r['pos'][0]>4:
            flight=r
        if r['dock']=='8:200:7:1':
            break
    c.that('飞往异地充电站且扣电',flight and flight['energy']<19000,flight)
    station=base.station_info(g,other)
    c.that('临时停靠不换主站',r['dock']=='8:200:7:1' and station['main']=='0'
           and station['robot']==str(rid) and base.station_info(g,home)['main']=='1',(r,station))
    pushed=g.bc('mj','push',*other,'up',20_000_000)
    first=base.robot_by_id(g,rid)
    c.that('异地站真实充入 20 MJ','accepted=20000000' in pushed and first['energy']==r['energy']+2000,(pushed,first))
    for _ in range(41):
        g.bc('mj','push',*other,'up',20_000_000)
    for _ in range(60):
        g.wait(2)
        r=base.robot_by_id(g,rid)
        if r['dock']=='3:200:4:1':
            break
    c.that('充满返主站且临时站已释放',r['dock']=='3:200:4:1' and 99000<r['energy']<100000
           and base.station_info(g,other)['state']=='available',(r,base.station_info(g,other)))


def gate(g,c):
    g.new_world('gate')
    station=(3,200,4)
    base.setup_station(g,station)
    rid=base.spawn(g,(3,201,4),'empty')
    g.bc('robot','dock',rid,*station,'up')
    g.bc('robot','sleep',rid,1)
    asleep=base.robot_by_id(g,rid)
    c.that('门装上前机器人确实在站休眠',asleep['dock']!='none' and asleep['asleep']=='1',asleep)
    g.bc('plug',*station,'south','buildcraftsilicon:gate/iron_and_no_modifier')
    status=g.bc('gate',*station,'south','1/buildcraft:robot.sleep=buildcraft:robot.wakeup;buildcraftcore:trigger.true=-')
    g.wait(5)
    after=base.robot_by_id(g,rid)
    c.that('睡眠触发器经门唤醒机器人',after['asleep']=='0' and after['dock']==asleep['dock'],(status,after))


def delivery(g,c):
    g.new_world('delivery')
    home=(3,200,4)
    source=(8,200,7)
    origin=(9,200,7)
    dest=(2,200,4)
    for station,op in [(home,'request_items'),(source,'provide_items')]:
        base.setup_station(g,station)
        g.bc('plug',*station,'south','buildcraftsilicon:gate/iron_and_quartz')
        assert '已设置' in g.bc('gate',*station,'south',f'0/buildcraftcore:trigger.true=buildcraft:station.{op}')
    for p in (dest,origin):
        g.set(p,'minecraft:barrel')
    item='minecraft:cobblestone'
    g.command('clear')
    g.command('give @p minecraft:cobblestone 3')
    g.raw('hotbar',1)
    g.stand(3.5,200,6.5)
    g.look_at((3.5,200.5,4.875))
    g.wait(3)
    c.that('准星指向请求站',g.aimed_block().get('pos')==list(home),g.aimed_block())
    g.click()
    g.raw('menu')
    slots=g.raw('ui')['widgets']
    stack=next(s for s in slots if (s.get('stack') or {}).get('item')==item)
    slot=int(stack['id'].split('-')[1])
    g.raw('click-slot',slot)
    g.wait(2)
    g.shot('delivery-carried.png')
    # 无方块菜单的 menu 返回 inventory。读门控件实际使用的客户端预测值，
    # 两次查询带独立序号，另核对原始库存与服务端门内物品和数量。
    before=g.raw('menu')
    carried=g.command('bc robot cursor 1')
    c.that('门参数编辑前光标持有三件圆石','robot_cursor 1 minecraft:cobblestone 3' in carried,carried)
    g.raw('click-at',356,137)
    g.wait(3)
    after=g.command('bc robot cursor 2')
    c.that('请求样本不消耗光标物品','robot_cursor 2 minecraft:cobblestone 3' in after
           and g.raw('menu')==before,after)
    g.raw('click-slot',slot)
    g.wait(2)
    g.raw('scroll-at',8,8,0)
    g.shot('delivery-request.png')
    g.raw('close')
    saved=g.bc('gate',*home,'south')
    c.that('门界面写入圆石请求',item in saved and 'StackExact' in saved and '"count": Int(3)' in saved,saved)
    c.that('关门后玩家仍有三件圆石',g.inventory().get(item)==3,g.inventory())
    g.raw('container',*origin,item,7)
    rid=base.spawn(g,(3,201,4),'delivery',20300)
    g.bc('robot','dock',rid,*home,'up')
    loaded=None
    for _ in range(90):
        g.wait(3)
        if not loaded and count(g,origin,item)==4 and base.cargo_of(g,rid).get('cobblestone')=='3':
            loaded=base.robot_by_id(g,rid)
        if count(g,dest,item)==3:
            break
    r=base.robot_by_id(g,rid)
    c.that('请求派送按三件取货并在飞行中扣电',loaded and loaded['dock']=='none'
           and loaded['energy']<20300 and loaded['pos'][0]>6,loaded)
    c.that('回请求站卸下三件，货源剩四件',r['dock']=='3:200:4:1' and count(g,origin,item)==4
           and count(g,dest,item)==3 and 'cobblestone' not in base.cargo_of(g,rid),r)
    g.bc('mj','push',*home,'up',20_000_000)
    after=base.robot_by_id(g,rid)
    c.that('派送完成可充电',after['energy']==r['energy']+2000,after)


def logistics(g,c):
    g.new_world('logistics')
    home=(3,200,4)
    source=(8,200,7)
    origin=(9,200,7)
    dest=(2,200,4)
    for station,op in [(home,'accept_items'),(source,'provide_items')]:
        base.setup_station(g,station)
        g.bc('plug',*station,'south','buildcraftsilicon:gate/iron_and_quartz')
        assert '已设置' in g.bc('gate',*station,'south',f'0/buildcraftcore:trigger.true=buildcraft:station.{op}')
    for p in (dest,origin):
        g.set(p,'minecraft:barrel')
    item='minecraft:cobblestone'
    g.raw('container',*origin,item,9)
    rid=base.spawn(g,(3,201,4),'carrier')
    g.bc('robot','dock',rid,*home,'up')
    loaded=None
    for _ in range(90):
        g.wait(3)
        if not loaded and count(g,origin,item)==0 and base.cargo_of(g,rid).get('cobblestone')=='9':
            loaded=base.robot_by_id(g,rid)
        if count(g,dest,item)==9:
            break
    c.that('供货站取完九件后携货飞行',loaded and loaded['dock']=='none',loaded)
    c.that('收货门卸货，无复制或残留',count(g,origin,item)==0 and count(g,dest,item)==9 and
           'cobblestone' not in base.cargo_of(g,rid), (g.raw('container',*dest),base.robot_list(g)))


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
                    OUT/'processor-compare.png','--baseline-screen',ref,'--current-body',str(round(x-229)),str(round(y-22)),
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
    power=g.bc('mj','push',*p,'up',50_000_000)
    g.wait(3)
    c.that('硬盘通电后面板进入工作状态','active=true' in g.block(p),(power,g.block(p)))
    g.quit()
    g.start()
    g.open_world(world)
    loaded=open_panel()
    c.that('新进程仍可见单个硬盘',installed() and count(g,p,disk)==1,loaded)
    c.that('面板电量和工作状态重进后保留','active=true' in g.block(p),g.block(p))
    g.raw('close')


def ai(g,rid):
    return base.fields(g.bc('robot','ai',rid))


def route(g,c):
    g.new_world('route')
    station=(1,200,2)
    trapped=(3,201,1)
    good=(7,201,5)
    outside=(2,201,-2)
    log='minecraft:oak_log'
    for pos in (trapped,good,outside):
        g.set(pos,log)
    for axis in range(3):
        for d in (-1,1):
            p=list(trapped)
            p[axis]+=d
            g.set(p,'minecraft:stone')
    rid,chest=launch(g,station,'lumberjack','iron_axe')
    reply=g.bc('robot','area',rid,1,200,0,8,203,5)
    c.that('设置非对称区域',reply=='area=true',reply)
    for _ in range(64):
        g.wait(5)
        if count(g,chest,log)==1:
            break
    state=ai(g,rid)
    c.that('A* 封闭集达到 512 后放弃且只失败一次',
           state.get('failures')=='1' and state.get('visited')=='512' and g.block(trapped).startswith(log),state)
    c.that('换到区域内目标并卸货且忽略更近的区域外原木',
           g.block(good)=='minecraft:air' and g.block(outside).startswith(log) and count(g,chest,log)==1,state)


def unload(g,c):
    g.new_world('unload')
    station=(3,200,2)
    target=(11,201,9)
    g.set(target,'minecraft:oak_log')
    rid,chest=launch(g,station,'lumberjack','iron_axe')
    g.bc('robot','area',rid,2,200,1,11,205,10)
    for _ in range(45):
        g.wait(2)
        r=base.robot_by_id(g,rid)
        if r['dock']=='none' and r['target']:
            break
    before=ai(g,rid)
    c.that('卸载前正在飞往指定原木',r['dock']=='none' and before.get('work')=='11,201,9',(r,before))
    g.raw('tp',4000.5,200,4000.5)
    for _ in range(40):
        g.wait(10)
        state=g.bc('robot','loaded',*station)
        if state=='loaded=false':
            break
    c.that('服务端确认站点区块已卸载',state=='loaded=false',state)
    g.raw('tp',.5,200,8.5)
    g.hdb.loaded(300)
    for _ in range(40):
        g.wait(2)
        if base.robot_by_id(g,rid):
            break
    after=ai(g,rid)
    c.that('重载恢复作业目标与区域',after.get('work')=='11,201,9' and after.get('area')=='2,200,1:11,205,10',after)
    for _ in range(60):
        g.wait(4)
        if count(g,chest,'minecraft:oak_log')==1:
            break
    r=base.robot_by_id(g,rid)
    c.that('原机器人继续完成同一任务且只卸一份',r and r['dock']!='none' and
           g.block(target)=='minecraft:air' and count(g,chest,'minecraft:oak_log')==1,r)


def compete(g,c):
    g.new_world('compete')
    p=(8,201,7)
    a,one=launch(g,(1,200,1),'lumberjack','iron_axe')
    b,two=launch(g,(12,200,3),'lumberjack','iron_axe')
    g.set(p,'minecraft:oak_log')
    for rid in (a,b):
        g.bc('robot','area',rid,7,200,6,9,202,9)
    for _ in range(30):
        g.wait(2)
        jobs=[ai(g,rid)['work'] for rid in (a,b)]
        if jobs.count('8,201,7'):
            break
    c.that('只有一台机器人取得目标',sorted(jobs)==['8,201,7','none'],jobs)
    if jobs.count('8,201,7')!=1:
        return
    owner=jobs.index('8,201,7')
    g.wait(6)
    r=base.robot_by_id(g,(a,b)[owner])
    c.that('占用者飞行时另一台仍未抢占',r['dock']=='none' and ai(g,(b,a)[owner])['work']=='none',r)
    x,y,z=r['pos']
    g.command(f'kill @e[type={base.ROBOT_KIND},x={x},y={y},z={z},distance=..2,limit=1]')
    g.wait(3)
    c.that('占用者确已拆除且原木还在',base.robot_by_id(g,(a,b)[owner]) is None and
           g.block(p).startswith('minecraft:oak_log'),base.robot_list(g))
    for _ in range(68):
        g.wait(4)
        if count(g,(two,one)[owner],'minecraft:oak_log')==1:
            break
    c.that('另一台取得释放的目标并卸货一次',count(g,(two,one)[owner],'minecraft:oak_log')==1 and
           count(g,(one,two)[owner],'minecraft:oak_log')==0 and g.block(p)=='minecraft:air',base.robot_list(g))


def sections(g,tag,robots=None):
    """单独测 12 tick，使用 103 日志到达时间。与正式计时完全分开。"""
    import time
    from collections import Counter
    rows=[]
    with (OUT/'client.log').open('rb',buffering=0) as stream:
        stream.seek(0,2)
        g.command('bc robot renders start')
        assert 'robot_trace 12' in g.bc('robot','perf')
        deadline=time.monotonic()+3
        buf=b''
        while time.monotonic()<deadline:
            data=stream.read(65536)
            if not data:
                continue
            stamp=time.perf_counter_ns()
            *lines,buf=(buf+data).split(b'\n')
            for line in lines:
                if b'robot_trace ' in line:
                    rows.append((stamp,line.split(b'robot_trace ')[-1].decode().strip()))
            if rows and rows[-1][1]=='level_end' and sum(k=='level_end' for _,k in rows)==12:
                break
    labels=Counter(k for _,k in rows)
    costs=Counter()
    for (a,prev),(b,label) in zip(rows,rows[1:]):
        if label not in ('begin','level_begin'):
            costs[label]+=b-a
    renders=g.command('bc robot renders stop')
    g.say(str(renders))
    data=dict(renders=renders,counts=labels,ms_per_tick={k:v/12e6 for k,v in costs.items()},rows=rows)
    (OUT/f'sections-{tag}.json').write_text(json.dumps(data,indent=2))
    g.say(str((tag,labels,data['ms_per_tick'])))
    assert labels['level_end']==12 and labels['begin']==labels['end'],labels
    if robots is False or tag=='idle':
        assert labels['begin']==0 and renders[0]=='robot_submits Some(0)',data
    else:
        assert labels['begin']>0 and renders[0].startswith('robot_submits Some(') and renders[0]!='robot_submits Some(0)',data


def perf(g,c,diagnose=False):
    import re
    import statistics
    import wp21
    wp21.EVIDENCE=OUT
    g.new_world('perf')
    g.command('kill @e[type=!minecraft:player]')
    g.raw('options-set','inactivityFpsLimit','minimized')
    g.stand(1.5,200,17.5)
    g.raw('camera','pose',1.5,209,22,180,30)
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
        return dict(total=sum(costs.values()),hooks=costs,line=line)
    def clear_scene():
        g.command(f'kill @e[type={base.ROBOT_KIND}]')
        g.raw('fill',-9,200,1,10,202,20,'minecraft:air')
        g.wait(5)
        g.command('kill @e[type=minecraft:item]')
        g.wait(40)
        c.that('空场不残留机器人',not base.robot_list(g),base.robot_list(g))
    for window in range(1 if diagnose else 3):
        empty=profile()
        ids=[]
        for i in range(20):
            x=i-9
            p=(x,201,1)
            g.raw('setblock',x,200,1,'minecraft:barrel')
            g.raw('setblock',*p,base.PIPE)
            g.bc('plug',*p,'up',base.STATION)
            rid=base.spawn(g,(x,202,1),'lumberjack',100000)
            ids.append(rid)
            g.bc('robot','dock',rid,*p,'up')
            g.bc('robot','area',rid,x,202,1,x,202,20)
        g.wait(20)
        robots=base.robot_list(g)
        c.that('20 台空闲停站',len(robots)==20 and all(r['dock']!='none' for r in robots),len(robots))
        idle=profile()
        if window==0:
            g.shot('parked.png')
        if diagnose:
            sections(g,'idle')
            # 同一地点、同一批实体，单独诊断客户端视野对回调计时的影响。
            g.raw('camera','pose',1.5,209,22,0,-60)
            offscreen=profile()
            g.raw('camera','pose',1.5,209,22,180,30)
            g.say(str(dict(empty=empty['hooks'],idle=idle['hooks'],offscreen=offscreen['hooks'])))
        g.raw('fill',-9,202,19,10,202,20,'minecraft:oak_log')
        for x in range(-9,11):
            g.raw('container',x,200,1,'minecraft:iron_axe',1)
        for _ in range(30):
            g.wait(3)
            active=base.robot_list(g)
            if len(active)==20 and all(r['dock']=='none' for r in active):
                break
        c.that('20 台同时作业',len(active)==20 and all(r['dock']=='none' and r['energy']<100000 for r in active),
               [(r['dock'],r['energy']) for r in active])
        if diagnose:
            sections(g,'busy')
        busy=profile()
        g.say("作业完整钩子 " + busy["line"])
        if window==0:
            g.shot('flying.png')
        if diagnose:
            g.say(str(dict(busy=busy['hooks'])))
            (OUT/'diagnosis.json').write_text(json.dumps(dict(empty=empty,idle=idle,offscreen=offscreen,busy=busy),indent=2))
            g.raw('camera','off')
            # diagnose 与 perf 在同一进程使用同一存档，诊断也必须清掉场景。
            clear_scene()
            return
        # 原生 profiler 每线程只有 4096 个记录。拆成总计 60 tick 的短段，全取最大值。
        peaks=[]
        dropped=0
        for segment in range(20):
            before=wp21.profile_start(g)
            g.wait(3)
            snapshot=wp21.profile_stop(g,f'peak-{window}-{segment}.json',before)
            peaks.append(wp21.slowest_hook(snapshot))
            dropped+=snapshot['dropped']
        hook,peak=max(peaks,key=lambda pair:pair[1]['peak_ms'])
        bench=g.bench(3)
        c.that('峰值低于 50 ms 且无丢样',peak['peak_ms']<50 and dropped==0,(hook,peak,dropped))
        samples.append(dict(empty=empty,idle=idle,busy=busy,bench=bench,peak=peak,hook=hook,dropped=dropped))
        (OUT/'windows.json').write_text(json.dumps(samples,indent=2))
        g.say(f"窗口 {window+1} 空场 {empty['total']:.5f} 空闲 {idle['total']:.5f} 作业 {busy['total']:.5f} ms/tick 帧 p95 {bench['frame_p95_ms']} ms")
        clear_scene()
    costs=[s['busy']['total'] for s in samples]
    delta=[s['idle']['total']-s['empty']['total'] for s in samples]
    frames=[s['bench']['frame_p95_ms'] for s in samples]
    c.that('作业服务端总量中位数不超过 2 ms/tick',statistics.median(costs)<=2,costs)
    c.that('停站增量中位数不超过 0.1 ms/tick',statistics.median(delta)<=.1,delta)
    c.that('帧时间 p95 中位数不超过 5 ms',statistics.median(frames)<=5,frames)
    g.raw('camera','off')


def dimension(g,c):
    world=g.new_world('dimension')
    station=(3,70,2)
    chest=(2,70,2)
    target=(9,71,7)

    def travel(name):
        g.command(f'execute in minecraft:{name} run tp @p 1.5 70 8.5')
        for _ in range(25):
            g.wait(4)
            if g.status().get('dimension')=='minecraft:'+name:
                g.hdb.loaded(300)
                g.command(f'execute in minecraft:{name} run forceload add 0 0')
                for _ in range(60):
                    if g.bc('robot','loaded',*target)=='loaded=true':
                        return
                    g.wait(2)
                raise AssertionError('目标区块未载入 '+name)
        raise AssertionError(g.status())

    def prepare(board,tool,block):
        dim=g.status()['dimension']
        g.command(f'execute in {dim} run fill 0 69 0 12 69 11 minecraft:stone')
        g.command(f'execute in {dim} run fill 0 70 0 12 76 11 minecraft:air')
        g.stand(1.5,70,8.5)
        g.command(f'execute in {dim} run setblock 9 71 7 {block}')
        rid,_=launch(g,station,board,tool)
        c.that(board+' 目标与主站确实位于当前维度',g.block(target).startswith(block)
               and base.station_info(g,station).get('state')=='linked',
               (dim,g.block(target),g.raw('container',*chest),base.station_info(g,station),base.robot_list(g)))
        g.bc('robot','area',rid,2,70,1,11,73,9)
        for _ in range(50):
            g.wait(2)
            if ai(g,rid).get('work')=='9,71,7':
                break
        c.that(board+' 同坐标作业开始',ai(g,rid).get('work')=='9,71,7',(ai(g,rid),g.block(target),base.robot_list(g),g.raw('container',*chest)))
        return rid

    g.command('forceload add 0 0')
    first=prepare('lumberjack','iron_axe','minecraft:oak_log')
    travel('the_nether')
    second=prepare('shovelman','iron_shovel','minecraft:dirt')
    for _ in range(55):
        g.wait(4)
        if count(g,chest,'minecraft:dirt')==1:
            break
    c.that('下界箱子只有泥土',count(g,chest,'minecraft:dirt')==1 and count(g,chest,'minecraft:oak_log')==0,
           g.raw('container',*chest))
    g.quit()
    g.start()
    g.open_world(world)
    if g.status().get('dimension')!='minecraft:the_nether':
        travel('the_nether')
    c.that('下界停服重启后货物和绑定仍在',count(g,chest,'minecraft:dirt')==1 and
           base.station_info(g,station).get('state')=='linked',base.station_info(g,station))
    travel('overworld')
    c.that('停服时后台主世界也已完成并保存，未混入下界产物',
           count(g,chest,'minecraft:oak_log')==1 and count(g,chest,'minecraft:dirt')==0 and
           g.block(target)=='minecraft:air' and base.station_info(g,station).get('state')=='linked',
           (first,second,g.raw('container',*chest),base.station_info(g,station)))
    g.command('forceload remove 0 0')
    g.command('execute in minecraft:the_nether run forceload remove 0 0')


PARTS={'gather':gather,'fluid_carrier':fluid_carrier,'builder':builder,'fisher':fisher,'animals':animals,'delivery':delivery,'agriculture':agriculture,'pump':pump,'shepherd':shepherd,'charging':charging,'logistics':logistics,'dimension':dimension,'perf':perf,'route':route,'compete':compete,'unload':unload,'chain':chain,'gate':gate,'processor':processor}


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
                if part=='diagnose':
                    perf(game,checks,True)
                else:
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
