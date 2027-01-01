"""WP15 实机验收，仅由 bc103 调度。"""
import argparse
import json
from contextlib import suppress
import wp17 as api
from wp14 import info

E = api.EVIDENCE = api.ROOT / 'evidence/wp15'
PUMP = 'buildcraftfactory:pump'
TUBE = 'buildcraftfactory:tube'
TANK = 'buildcraftfactory:tank'
WATER = 'minecraft:water'
AIR = 'minecraft:air'


def power(g, p, index=1):
    x,y,z = p
    engine = x,y,z+1
    g.set(engine, api.ENGINE+'[type=creative,facing=north]')
    g.command(f'data merge block {x} {y} {z+1} {{CurrentOutputIndex:{index}}}')
    g.set((x,y-1,z+1),'minecraft:redstone_block')
    return engine


def smoke(g,c):
    g.new_world('wp15')
    p=(4,68,4)
    t=(5,68,4)
    q=(4,64,4)
    g.raw('fill',3,64,3,5,64,5,'minecraft:stone')
    g.set(q,WATER)
    g.set(t,TANK)
    g.set(p,PUMP)
    g.wait(5)
    c.that('断电伸管且保留水源',g.block((4,65,4))==TUBE and g.block(q).startswith(WATER))
    e=power(g,p)
    g.wait(100)
    g.shot('smoke.png')
    tank=info(g,t)
    eng=api.engine(g,e)
    mj=api.mj(g,p)
    c.that('相邻储罐收到一桶水',tank.get('fluid')==WATER and tank.get('amount')==1000,tank)
    c.that('抽完独立源为空气',g.block(q)==AIR)
    c.that('引擎付出等于余电加一桶做功',mj and eng['pushed']==mj[0]+10_000_000,(eng,mj))


def miner(g,p):
    import re
    fields=dict(re.findall(r'(\w+)=([^ ]*)',g.bc('miner',*p)))
    trace=fields.pop('trace','')
    target=tuple(map(int,fields.pop('target').split(',')))
    rows=[tuple(map(int,row.replace(':',',').split(','))) for row in trace.split('/') if row]
    return dict({k:int(v) for k,v in fields.items()},target=target,trace=rows)


def scene(g,name,at,point):
    g.camera(at,point)
    g.shot(name+'.png')
    g.camera_off()


def pump(g,c):
    import wp10
    g.new_world('wp15-pump')
    oil='buildcraftenergy:oil'
    p=(4,70,4)
    t=(5,70,4)
    g.raw('fill',2,64,1,7,65,6,'minecraft:stone')
    # 北支短、东支长，北支端点再向上。西侧水比井心高，不能抢走原油的优先级。
    oil_cells=[(4,64,4),(4,64,3),(5,64,4),(4,64,2),(6,64,4),(4,65,2)]
    for q in oil_cells:
        g.set(q,oil)
    g.set((4,65,4),AIR)
    g.set((3,65,4),WATER)
    g.set(t,TANK)
    g.set(p,PUMP)
    g.wait(36)
    scene(g,'pump-long',(9,68,0),(4.5,67.5,4.5))
    before=miner(g,p)
    c.that('油优先且管长六格',before['len']==6 and before['target']==oil_cells[-1],before)
    e=power(g,p,8)
    g.wait(70)
    g.set((4,69,5),AIR)
    g.wait(20)
    after=miner(g,p)
    got=[row[1:] for row in after['trace']]
    for i,q in enumerate(reversed(oil_cells)):
        c.that(f'第{i+1}桶原油来自{q}',got[i:i+1]==[q],got)
    times=[row[0] for row in after['trace']]
    c.that('首个满电周期连续五刻每刻一桶',len(times)>=5 and times[:5]==list(range(times[0],times[0]+5)),times)
    tank=info(g,t)
    c.that('油入相邻罐',tank.get('fluid')==oil and tank.get('amount')==6000,tank)
    c.that('高处水最后抽取',got[6:]==[(3,65,4)],got)
    c.that('水未混入油罐',api.contents(g,p)[0]['tank']==(WATER,1000,16000))
    c.that('真实引擎供能全部入账',api.engine(g,e)['pushed']==after['received']==after['energy']+after['progress']+after['paid'] and after['paid']==70_000_000,after)
    c.that('六格油和一格水都替换为空气',after['cleared']==127,after)
    c.that('结束后收管',after['len']==0 and g.block((4,68,4))==AIR)
    # 独立熔岩经金流体管送往储罐
    p=(9,66,8)
    q=(9,64,8)
    pipe=(10,66,8)
    t=(11,66,8)
    g.raw('fill',8,64,7,10,64,9,'minecraft:stone')
    g.set(q,'minecraft:lava')
    g.set(t,TANK)
    g.set(pipe,wp10.pipe('gold_fluid'))
    g.set(p,PUMP)
    g.wait(32)
    scene(g,'pump-short',(6,67,5),(9.5,65.5,8.5))
    connected=wp10.probe(g,pipe)
    c.that('先铺管后放泵双向连通',connected.get('conn')=='0b110000',connected)
    power(g,p,8)
    g.wait(65)
    amount=info(g,t)
    left=wp10.probe(g,pipe)
    c.that('熔岩抽取后泵内为空',miner(g,p)['operations']==1 and api.contents(g,p)[0]['tank'][1]==0,(miner(g,p),api.contents(g,p)))
    c.that('熔岩经流体管送达且无残留',amount.get('fluid')=='minecraft:lava' and amount.get('amount')==1000 and left.get('total')==0 and api.contents(g,p)[0]['tank'][1]==0 and g.block(q)==AIR,(amount,left))
    # 四源方池的井口本身满足再生条件
    g.raw('fill',-3,64,6,0,64,9,'minecraft:stone')
    g.raw('fill',-2,64,7,-1,64,8,WATER)
    r=(-2,67,7)
    g.set(r,PUMP)
    power(g,r,8)
    g.wait(60)
    c.that('可再生池九次抽取均未清空井口',miner(g,r)['cleared']==0 and len(miner(g,r)['trace'])==9)
    c.that('超过半罐才停，水源保留',api.contents(g,r)[0]['tank']==(WATER,9000,16000) and g.block((-2,64,7)).startswith(WATER) and miner(g,r)['operations']==9,miner(g,r))
    g.set(r,AIR)
    c.that('拆机收连续管',all(g.block((-2,y,7))==AIR for y in (65,66)))


WELL='buildcraftfactory:mining_well'


def well(g,c):
    g.new_world('wp15-well')
    p=(4,72,4)
    t=(5,72,4)
    g.raw('fill',3,65,3,5,65,5,'minecraft:stone')
    for y,material in [(63,'bedrock'),(64,'diamond_ore'),(65,'water'),(66,'stone'),(68,'dirt')]:
        g.set((4,y,4),'minecraft:'+material)
    g.set(t,'minecraft:chest')
    g.set(p,WELL)
    g.wait(38)
    scene(g,'well',(8,70,0),(4.5,70,4.5))
    c.that('采矿井断电定位且无进度',miner(g,p)['target']==(4,68,4) and miner(g,p)['progress']==0 and g.block((4,69,4))==TUBE)
    e=power(g,p,1)
    g.wait(10)
    g.set((4,71,5),AIR)
    g.wait(4)
    paused=miner(g,p)
    g.wait(18)
    resume=miner(g,p)
    c.that('断电保存部分开挖进度',0<paused['progress']<48_000_000 and paused['progress']==resume['progress'] and resume['operations']==0,(paused,resume))
    g.set((4,71,5),'minecraft:redstone_block')
    g.wait(150)
    g.set((4,71,5),AIR)
    g.wait(8)
    s=miner(g,p)
    c.that('逐层下挖跳过独立水', [r[1:] for r in s['trace']]==[(4,68,4),(4,66,4),(4,64,4)],s)
    c.that('到达基岩收管停止',s['len']==0 and g.block((4,63,4))=='minecraft:bedrock' and all(g.block((4,y,4))==AIR for y in range(64,72)),s)
    slots=[(slot['item'],slot['count']) for slot in g.raw('container',*t)['slots'] if slot]
    c.that('各层掉落按顺序入箱',slots==[('minecraft:dirt',1),('minecraft:cobblestone',1),('minecraft:diamond',1)],slots)
    c.that('逐格耗能48、80、128 MJ，收支相等',s['paid']==256_000_000 and s['progress']==0 and s['energy']+s['paid']==s['received']==api.engine(g,e)['pushed'],s)
    g.raw('fill',7,64,5,9,65,7,'minecraft:stone')
    g.set((8,65,6),'minecraft:lava')
    g.set((8,68,6),WELL)
    power(g,(8,68,6),8)
    g.wait(24)
    st=miner(g,(8,68,6))
    c.that('稠液及其下方不挖',st['operations']==0 and st['paid']==0 and g.block((8,65,6)).startswith('minecraft:lava') and g.block((8,64,6))=='minecraft:stone',st)


GATE='buildcraftfactory:flood_gate'


def gate(g,c):
    g.new_world('wp15-gate')
    p=(4,65,4)
    power_pos=(5,65,4)
    g.raw('fill',2,64,1,6,65,5,'minecraft:stone')
    # 下、北两出口，北面下方和向北第二格均可继续填充
    cells=[(4,64,4),(4,65,3),(4,64,3),(4,65,2)]
    for q in cells:
        g.set(q,AIR)
    g.set(p,GATE)
    g.set(power_pos,'minecraft:redstone_block')
    g.set((4,65,5),AIR)
    g.stand(4,64,7)
    g.give('buildcraftcore:wrench')
    c.aimed('扳手瞄准南面',p)
    g.raw('mouse','right','click')
    g.wait(4)
    closed=miner(g,p)
    c.that('南面单独关闭',closed['open']==53,closed)
    scene(g,'gate',(6,67,8),(4.5,65.5,4.5))
    for i in range(2):
        g.give('minecraft:water_bucket')
        c.aimed('对准关闭面送入一桶水',p)
        g.raw('mouse','right','click')
        g.wait(4)
        c.that(f'第{i+1}桶进入闸门',api.contents(g,p)[0]['tank']==(WATER,1000*(i+1),2000))
    g.wait(40)
    c.that('红石暂停世界填充',miner(g,p)['operations']==0 and all(g.block(q)==AIR for q in cells))
    g.set(power_pos,'minecraft:stone')
    g.wait(52)
    trace=miner(g,p)['trace']
    c.that('近端按下北顺序放置', [t[1:] for t in trace]==cells[:2],trace)
    c.that('每十六有效刻一桶',len(trace)==2 and trace[1][0]-trace[0][0]==16,trace)
    for i in range(2):
        g.give('minecraft:water_bucket')
        c.aimed('补给时瞄准闸门',p)
        g.raw('mouse','right','click')
        g.wait(4)
    g.wait(38)
    trace=miner(g,p)['trace']
    c.that('经同类流体向外填充', [t[1:] for t in trace]==cells and all(g.block(q).startswith(WATER) for q in cells),trace)
    c.that('闸门无余量',api.contents(g,p)[0]['tank'][1]==0)
    g.give('buildcraftcore:wrench')
    c.aimed('再次瞄准南面',p)
    g.raw('mouse','right','click')
    g.wait(4)
    c.that('扳手重新打开南面',miner(g,p)['open']==61)

    # 独立水源经泵、金管送入闸门，再由闸门从底面放回世界。
    import wp10
    source=(8,64,9)
    pump=(8,67,9)
    pipe=(9,67,9)
    gate=(10,67,9)
    outlet=(10,66,9)
    g.raw('fill',7,64,8,11,64,10,'minecraft:stone')
    g.set(source,WATER)
    g.set((11,67,9),'minecraft:redstone_block')
    g.set(pipe,wp10.pipe('gold_fluid'))
    g.set(gate,GATE)
    g.set(pump,PUMP)
    power(g,pump,8)
    g.wait(65)
    left=wp10.probe(g,pipe)
    c.that('泵经流体管注入红石暂停的闸门',g.block(source)==AIR and miner(g,pump)['paid']==10_000_000
           and api.contents(g,pump)[0]['tank'][1]==0 and left.get('total')==0 and left.get('conn')=='0b110000'
           and api.contents(g,gate)[0]['tank']==(WATER,1000,2000) and g.block(outlet)==AIR,left)
    g.set((11,67,9),AIR)
    g.wait(38)
    d=miner(g,gate)
    c.that('解除红石后原桶水从底面落下', [r[1:] for r in d['trace']]==[outlet]
           and g.block(outlet) in (WATER,WATER+'[level=0]') and api.contents(g,gate)[0]['tank'][1]==0,d)


class Game(api.Game):
    def raw(self,*words,timeout=90):
        path=E/'client.log'
        if words[0]!='quit' and path.exists() and 'stopped its group' in path.read_text(errors='replace'):
            raise RuntimeError('模组已停组')
        return super().raw(*words,timeout=timeout)


class Checks(api.Checks):
    def that(self,name,ok,detail=""):
        super().that(name,ok,detail)
        if not ok and self.game.running():
            with suppress(Exception,SystemExit):
                self.game.shot(f'failure-{len(self.results)}.png')


def clicks(g,c):
    g.new_world('wp15-clicks')
    for x,block in [(1,PUMP),(5,WELL),(9,GATE)]:
        p=(x,64,4)
        g.stand(x,64,7)
        g.command('clear')
        g.give(block)
        # 对准顶面。瞄准石头中心会先与相邻石头的顶面相交。
        g.look_at((x+0.5,64,4.5))
        g.wait(2)
        hit=(g.state().get('looking_at') or {}).get('block') or {}
        c.that('放置前对准支撑面 '+block,hit.get('pos')==[x,63,4] and hit.get('face')=='up',hit)
        g.raw('mouse','right','click')
        g.wait(6)
        c.that('真实放置 '+block,g.block(p).split('[')[0]==block)
        if block!=GATE:
            g.give('buildcraftcore:redstone_control_module')
            c.aimed('安装红石模块 '+block,p)
            g.raw('mouse','right','click')
            g.wait(4)
            c.that('控制模块已安装','redstone_module=true' in g.block(p),g.block(p))
            g.give('buildcraftcore:wrench')
            c.aimed('扳手移除模块 '+block,p)
            g.raw('mouse','right','click')
            g.wait(4)
            c.that('控制模块已移除','redstone_module=false' in g.block(p),g.block(p))
        g.command('kill @e[type=minecraft:item]')
        g.command('gamemode survival')
        g.give('minecraft:diamond_pickaxe')
        c.aimed('拆机前对准 '+block,p)
        g.raw('mouse','left','down')
        try:
            for _ in range(25):
                g.wait(2)
                if g.block(p)==AIR:
                    break
        finally:
            g.raw('mouse','left','up')
        g.wait(3)
        drops=api.item_drops(g)
        c.that('生存拆机恰好掉落一个 '+block,g.block(p)==AIR and drops.count((block,1))==1,drops)
        g.command('gamemode creative')


def persist(g,c):
    world=g.new_world('wp15-persist')
    p=(4,69,4)
    q=(4,64,4)
    g.raw('fill',3,64,3,6,64,5,'minecraft:stone')
    g.set(q,WATER)
    g.set((5,64,4),WATER)
    g.set(p,PUMP)
    w=(8,69,4)
    gate=(11,65,4)
    g.set((8,64,4),'minecraft:stone')
    g.set(w,WELL)
    g.bc('mj','push',*w,'up',31_111_111)
    g.set(gate,GATE)
    g.set((10,65,4),'minecraft:redstone_block')
    g.stand(11,64,7)
    for item in ('buildcraftcore:wrench','minecraft:water_bucket'):
        # 换世界后，客户端选中的快捷栏格和服务端主手可能不同。
        # 直接装备服务端主手，再按物品选中同一格，不依赖 select 恰好产生切槽包。
        g.command('item replace entity @s weapon.mainhand with '+item)
        hit=g.aim(gate)
        g.raw('select',item)
        held=api.held_item(g)
        server=g.command('data get entity @s SelectedItem')[-1]
        c.that('点击前两端主手一致 '+item,held==item and item in server,(held,server))
        c.that('存盘前瞄准闸门南面 '+item,hit.get('pos')==list(gate) and hit.get('face')=='south',hit)
        g.raw('mouse','right','click')
        g.wait(4)
        v=miner(g,gate)
        c.that(item+' 操作后南面已关闭',v['open']==53 and v['operations']==0,v)
        if item=='minecraft:water_bucket':
            tank=api.contents(g,gate)[0]['tank']
            outside=g.block((11,65,5))
            c.that('水桶仅向闸门注入一桶水',tank==(WATER,1000,2000) and outside==AIR,(tank,outside))
    def auxiliary(label):
        d=miner(g,w)
        c.that(label+'井保留目标和余功',d['received']==d['progress']==31_111_111 and d['target']==(8,64,4) and d['len']==5 and d['operations']==0 and g.block((8,65,4))==TUBE,d)
        v=miner(g,gate)
        tank=api.contents(g,gate)[0]['tank']
        c.that(label+'闸门保留闭面',v['open']==53 and v['operations']==0,v)
        c.that(label+'闸门保留罐量',tank==(WATER,1000,2000),tank)
    auxiliary('离开前')
    g.bc('mj','txn',*p,'up',17_000_000)
    c.that('回滚不留下能量和计数',miner(g,p)['received']==0 and miner(g,p)['energy']==0)
    g.bc('mj','push',*p,'up',13_456_789)
    g.wait(23)
    def state():
        d=miner(g,p)
        return [d[k] for k in ('energy','progress','received','paid','operations','len','target')]+[api.contents(g,p)[0]['tank']]
    expected=[0,3_456_789,13_456_789,10_000_000,1,5,q,(WATER,1000,16000)]
    c.that('一桶加部分进度',state()==expected,state())
    g.command('tp @s 20000 100 20000')
    g.wait(120)
    g.stand(0,64,0)
    g.wait(20)
    c.that('区块卸载钩子实际执行',miner(g,p)['unloads']>=1,miner(g,p))
    c.that('区块回来后精确保留',state()==expected,state())
    auxiliary('卸载再回来')
    g.title()
    g.stop()
    g.start()
    g.open_world(world)
    auxiliary('新进程')
    c.that('新进程还原余功、目标、管长和流体',state()==expected,state())
    g.bc('mj','push',*p,'up',6_543_211)
    g.wait(3)
    c.that('补足余款完成第二桶',miner(g,p)['paid']==20_000_000 and api.contents(g,p)[0]['tank'][1]==2000 and g.block(q)==AIR,miner(g,p))


def dimensions(g,c):
    import re
    world=g.new_world('wp15-dim')
    pos='5 68 7'
    doses={'minecraft:overworld':12_123_456,'minecraft:the_nether':15_654_321}
    def run(dim,cmd):
        return g.command(f'execute in {dim} run {cmd}')[-1]
    def view(dim):
        row=run(dim,'bc miner '+pos)
        return {k:int(v) for k,v in re.findall(r'(\w+)=(\d+)',row)}
    for dim in doses:
        run(dim,'forceload add 0 0 15 15')
        g.wait(10)
        run(dim,'fill 4 63 6 7 68 8 minecraft:stone')
        run(dim,'fill 5 65 7 5 68 7 minecraft:air')
        run(dim,'fill 5 64 7 6 64 7 buildcraftenergy:oil')
        run(dim,'setblock '+pos+' '+PUMP)
    g.wait(24)
    g.wait(20-view('minecraft:overworld')['time']%20)
    for dim,n in doses.items():
        run(dim,f'bc mj push {pos} up {n}')
    g.wait(3)
    before={dim:view(dim) for dim in doses}
    g.title()
    g.stop()
    for dim,n in doses.items():
        d=before[dim]
        c.that(dim+' 停服前尚未周期写回',d['received']==n and d['progress']==n-10_000_000 and d['saved']==0 and d['paid']==10_000_000,d)
    g.start()
    g.open_world(world)
    run('minecraft:the_nether','forceload add 0 0 15 15')
    g.wait(10)
    for dim,n in doses.items():
        d=view(dim)
        tank=run(dim,'bc fluid contents '+pos)
        c.that(dim+' 同坐标进度与罐量独立恢复',d['saved']==d['progress']==n-10_000_000 and d['received']==n and d['paid']==10_000_000 and 'buildcraftenergy:oil:1000/16000' in tank,(d,tank))
    marker=run('minecraft:the_nether','data get block '+pos+' BcMinerStop')
    c.that('下界写回标记已消费',marker.endswith(' 0b'),marker)


def perf(g,c):
    """16 台泵预充满电，红石同步启动。满电可连续抽五刻，测量其中三刻。"""
    import wp21
    wp21.EVIDENCE=E
    g.new_world('wp15-perf')
    g.raw('fill',2,64,2,7,64,7,WATER)
    g.camera((9,70,-3),(5,66,5))
    g.wait(50)
    at=[(x,68,z) for x in range(3,7) for z in range(3,7)]
    def layer(y,block):
        g.raw('fill',3,y,3,6,y,6,block)
    def sample(ticks):
        report=api.profile(g,ticks)
        return {'ticks':ticks,'hooks':{k:v['total_ms'] for k,v in report['hooks'].items()},
                'ms':api.tick_ms(report)[0]}
    raw=[]
    for i in range(3):
        # 同期空场只移除机器，水面、红石层和视角均与空闲测量一致。
        layer(69,'minecraft:redstone_block')
        layer(68,AIR)
        g.wait(40)
        empty=sample(60)
        empty_frame=api.bench(g)
        layer(68,PUMP+'[redstone_module=true]')
        g.wait(48)
        idle=sample(60)
        frame=api.bench(g)
        if i==0:
            g.shot('pumps16.png')
        layer(69,AIR)
        g.wait(3)
        for p in at:
            if 'accepted=50000000' not in g.bc('mj','push',*p,'up',50_000_000):
                raise RuntimeError(f'预充失败 {p}')
        g.wait(5)
        layer(69,'minecraft:redstone_block')
        full=sample(3)
        rows=[miner(g,p) for p in at]
        ticks=[[r[0] for r in d['trace']] for d in rows]
        c.that(f'窗口{i+1}十六台同步满速五刻',len(ticks[0])==5 and all(t==list(range(ticks[0][0],ticks[0][0]+5)) for t in ticks)
               and all(d['paid']==50_000_000 and d['energy']==0 and d['operations']==5 for d in rows),ticks)
        raw.append(dict(empty=empty,empty_frame=empty_frame,frame=frame,full=full,idle=idle,delta=idle['ms']-empty['ms'],ticks=ticks))
    layer(69,AIR)
    layer(68,AIR)
    g.wait(8)
    layer(68,PUMP+'[redstone_module=true]')
    for p in at:
        g.bc('mj','push',*p,'up',50_000_000)
    # 逐线程缓存仅 4096 次调用，独立记录从同步启动到满电耗尽的完整五刻。
    # 三组帧时间已测完。仅峰值采样限制绘制频率，防止客户端先填满事件缓冲。
    g.raw('options-set','maxFps','90')
    before=wp21.profile_start(g)
    layer(69,'minecraft:redstone_block')
    g.wait(5)
    profile=wp21.profile_stop(g,'peaks.json',before)
    g.raw('options-set','maxFps','260')
    hook,cost=wp21.slowest_hook(profile)
    (E/'perf.json').write_text(json.dumps(dict(samples=raw,profile=profile),indent=2))
    c.that('峰值低于50毫秒且无丢样',cost['peak_ms']<50 and profile['dropped']==0,(hook,cost))
    for label,values,limit in [('空闲增量',[r['delta'] for r in raw],0.1),('满速总量',[r['full']['ms'] for r in raw],1),('帧时间p95',[r['frame']['frame_p95_ms'] for r in raw],5)]:
        c.that(label,api.median(values)<=limit,{'windows':values,'median':api.median(values),'limit':limit})
    g.camera_off()


def water(g,c):
    """浅水分成两支，均经流水进入深水井口。混入井侧单格油源。"""
    g.new_world('wp15-water')
    p=(4,70,4)
    t=(5,70,4)
    oil='buildcraftenergy:oil'
    g.raw('fill',2,64,0,9,65,6,'minecraft:stone')
    # 深处为独立水源，水在井心东侧落下。北支长三步，东支长两步。
    root=(4,64,4)
    high=(7,65,4)
    north=(5,65,1)
    g.raw('fill',5,65,1,5,65,4,AIR)
    g.raw('fill',5,65,4,7,65,4,AIR)
    g.set((4,65,4),AIR)
    g.set((5,64,4),AIR)
    for q in (root,high,north):
        g.set(q,WATER)
    g.set((3,65,4),oil)
    g.set(t,TANK)
    g.set(p,PUMP)
    g.wait(24)
    scene(g,'water-pool',(6,72,1),(5,64,4))
    c.that('井心和两支仍为源',all(g.block(q) in (WATER,WATER+'[level=0]') for q in (root,high,north)))
    power(g,p,8)
    g.wait(75)
    d=miner(g,p)
    rows=[row[1:] for row in d['trace']]
    for i,q in enumerate([(3,65,4),north,high,root]):
        c.that(f'混合深浅水池第{i+1}个源来自{q}',rows[i:i+1]==[q],rows)
    c.that('两种流体分别留在储罐与泵内',info(g,t)['amount']==1000 and info(g,t)['fluid']==oil and api.contents(g,p)[0]['tank']==(WATER,3000,16000),d)
    c.that('每次取液当刻四个目标都实际读回空气',d['cleared']==0b1111 and d['operations']==4 and len(rows)==4,d)
    cells=[(3,65,4),north,high,root]
    current=[g.block(q) for q in cells]
    c.note('抽完后井底的流水更新 '+str(current))
    scene(g,'water-drained',(6,72,1),(5,64,4))
    c.that('抽取后四个源均已清空',all(g.block(q)==AIR for q in cells))
    c.that('流水回填期间没有多扣一桶',miner(g,p)['paid']==40_000_000 and api.contents(g,p)[0]['tank']==(WATER,3000,16000))


def spout(g,c):
    """喷柱油压在原油上，同一台泵须把两种源都抽完，罐内只记原油。"""
    g.new_world('wp15-spout')
    p=(4,68,4)
    t=(5,68,4)
    oil='buildcraftenergy:oil'
    cells=[(4,65,4),(4,64,4)]
    g.raw('fill',3,63,3,5,65,5,'minecraft:stone')
    g.set(cells[0],'buildcraftenergy:spout_oil')
    g.set(cells[1],oil)
    g.set(t,TANK)
    g.set(p,PUMP)
    power(g,p,8)
    g.wait(75)
    d=miner(g,p)
    c.that('喷柱油和井下原油依次抽空',d['operations']==2 and all('oil' not in g.block(q) for q in cells),d)
    c.that('两桶都按原油入罐',info(g,t).get('fluid')==oil and info(g,t).get('amount')==2000,info(g,t))


RUN={'smoke':smoke,'spout':spout,'water':water,'perf':perf,'clicks':clicks,'persist':persist,'dimensions':dimensions,'gate':gate,'well':well,'pump':pump}
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--task',default='wp15')
    parser.add_argument('--only',default=','.join(RUN))
    args=parser.parse_args()
    E.mkdir(parents=True,exist_ok=True)
    (E/'client.log').unlink(missing_ok=True)
    with (E/'run.log').open('w') as log:
        g=Game(args.task,log)
        c=Checks(g)
        try:
            g.start()
            for part in args.only.split(','):
                RUN[part](g,c)
        except (Exception,SystemExit):
            with suppress(Exception,SystemExit):
                g.shot('exception.png')
            raise
        finally:
            g.quit()
            (E/'client.pid').unlink(missing_ok=True)
            c.that('无停组','stopped its group' not in (E/'client.log').read_text(errors='replace'))
            (E/'results.json').write_text(json.dumps(c.results,ensure_ascii=False,indent=2)+'\n')
        raise SystemExit(bool(c.failed()))
