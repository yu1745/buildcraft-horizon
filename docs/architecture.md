# BuildCraft Horizon 架构

本文是 R0 的地基说明，也是后续工作包的规则来源：模块放哪、每个子系统怎么定下的、写代码前必须核对的检查单。
行为、数值、资源和 GUI 以 BCCE（1.21.1-neoforge 目标）为准；设计依据是 `spikes/*/NOTES.md` 的实测，
本文只引用结论，数字出处在各 spike 的 NOTES 里。

## 1. 总览

- 一个 crate、一个模组：id `buildcraft`，`api = "0.2"`，`side = "both"`，纯 WASM。
  SDK 固定 Horizon 26.4.1 的 `a397cae`（`Cargo.toml` 的 `[package.metadata.horizon]`），与 AE2、IC2 移植一致。
  2026-12-31 前固定在 `1878df8`，下文和 `docs/wpNN.md` 中标注该提交的实测与接口结论是当时的记录，未在新 SDK 上逐条重测。
- 一个模组拥有 BCCE 的全部命名空间（`horizon-mod.toml` 的 `namespaces`，共 9 个：
  `buildcraftcore/transport/energy/factory/builders/silicon/robotics/lib/compat`）。
  注册名、贴图路径、语言键、配方都沿用 BCCE，所以资源能原样导入。**注册名只增不改**：
  存档按名字记方块、物品和方块状态，枚举属性的值表（引擎的 `type`、管道的 `kind`）已经一次定死。
- 服务端是唯一真相：所有推进在服务端；客户端只做插值、动画和绘制。

## 2. 工程布局

| 路径 | 内容 |
|---|---|
| `src/lib.rs` | 入口：`impl Hooks`，每个钩子只转给对应子系统 |
| `src/util.rs` | 位置、方向、NBT 读写、数字格式（`mj_number`、`heat_number`） |
| `src/mj.rs` | MJ 单位常量（`MICRO`、`MICRO_PER_FE`） |
| `src/energy/` | 引擎：`engine.rs` 模拟、`piston.rs` 活塞动画、`render.rs` 运动件绘制、`mod.rs` 方块实体与注册 |
| `src/transport/` | 物品管道：`sim.rs` 推进、`route.rs` 钻石管路由、`wire.rs` 载荷、`world.rs` 世界读写与存档、`client.rs` 客户端插值、`mod.rs` 管理器与方块 |
| `src/gui/` | GUI：`ledger.rs` 账本框架、`engine.rs` 斯特林菜单、`mod.rs` 公共绘制 |
| `src/models/` | BC8 变量模型工具（表达式解释器、求值、烘焙），**只进宿主工具，不进 hmod** |
| `src/commands.rs` | `bc ...` 调试命令 |
| `tests/` | 宿主测试（`engine.rs`、`transport.rs`、`models.rs`、`host.sh`）与验收脚本 `slice1.py` |
| `tools/` | `hdb`、`ui-compare`、`bake_bcmodels`、`import_resources.py`、`import-bcce`、`import-slice1` |
| `assets/`、`data/` | 模组的资源与声明：导入的（`tools/manifests/bc-import-manifest.json`）和生成的（`tools/manifests/bc-generated.json`） |
| `evidence/` | 验收截图、对比图、原始日志 |

### 新代码放哪

BCCE 的 `buildcraft.<模块>` 对应 `src/<模块>/`：`core`、`transport`、`energy`、`factory`、`builders`、`silicon`、
`robotics`、`compat` 各一个目录。BCCE 的 `lib` 是公共代码，按主题拆开放：

| BCCE `lib/…` | 放到 |
|---|---|
| `gui`、`client/gui` | `src/gui/`（账本、按钮、槽、语句控件、位置系统 `gui/pos`） |
| `client/model`、`expression` | `src/models/`（离线烘焙；运行时解释器若需要，另开 `src/models/runtime/`） |
| `internal/mj` | `src/mj.rs` 与 `src/energy/` 的能力部分 |
| `inventory`、`inventory/filter`、`tile/item`、`tile/craft` | `src/inventory/` |
| `fluid`、`client/render/fluid` | `src/fluid/` |
| `statement`、`internal/statement` | `src/statement/` |
| `misc`、`nbt`、`net`、`cache`、`delta`、`list`、`json`、`recipe`、`marker`、`chunkload` | 用到时按主题建文件，不整体搬运 |

规则：

1. **模拟与宿主分开**。规则、数值、状态机写成不引用任何 Horizon 类型的模块（如 `energy/engine.rs`、
   `transport/sim.rs`），宿主只经 `trait`（`Receiver`、`Supply`、`Sink`、`Observer`）接进来。
   这类模块用 `#[path]` 引成 crate 根做宿主测试，登记到 `tests/host.sh`。
2. 每个子系统一个 `pub fn register(r: &mut dyn Registrar) -> Result<(), String>`，由 `lib.rs::register` 依次调用；
   钩子实现放在各自模块的 `impl BlockPart` / `impl BlockEntityPart` / `impl ItemPart` 里。
3. 客户端与服务端的跨线程状态一律 `static … : LazyLock<Mutex<…>>`；**持锁期间不调宿主**。

## 3. 架构决策

每条写明决定、理由和依据。标「spike」的数字来自 spike 的实机测量，R0 没有重测。

### 3.1 管道方块与在途物品（spike-01、spikes-b/01）

**决定**

- 所有管型共用一个方块 `buildcrafttransport:pipe_holder`。方块状态 = `kind`（40 个值，BCCE 的全部管型）
  + 6 个连接方向布尔属性，共 2560 态。轮廓和碰撞表只按 6 个连接位给（64 条）。
- 管道本体是 **multipart 静态模型**：中心块 + 每个连接方向一个臂模型，按 `kind` 和连接位组合，`cutout` 渲染。
  几何照 `PipeBaseModelGenStandard`（中心半径 0.25、臂到 0.375、四条边带 UV 和 `uvsRot`），由
  `tools/slice1_assets.py` 用 BCCE 的四边形算法算出。普通管道因此**没有逐帧成本**。
- 推进：**每个维度一个管理器**，在 `level_tick_post` 里推进全维度管道。不注册方块实体 ticker
  （spike：每管一个 ticker 空转 11–23 µs/tick、干活 40–100 µs；500 段石管 MSPT 48 ms 对 12 ms）。
- 同步：**每 tick 给每个玩家发一包自定义载荷** `buildcrafttransport:items`，内容是这一 tick 开始的每个「半程」
  （位置、方向、速度、起止 tick、带 uid 的物品 NBT）；单包上限 1500 个半程、192 KiB。玩家被发送区块时另发一包该区块的快照。
- 客户端：按载荷**到达时刻**起算，滞后 3 tick（`DEFAULT_LAG`），帧间用 partial tick 插值；已离开管道但没画完的半程留到画完。
  有半程的管道每帧 `block_entity_submit` 画物品，40 tick 没有新半程就 `keep()`。
- 存档：在途物品存**维度附件**（每 200 根管一页），有变动的情况下每 20 tick 写一次（`FLUSH_EVERY`），
  `server_stopping` 再写一次。每件物品带唯一 uid，加载时同一 uid 只取开始 tick 最晚的一条（对账丢掉重复的半程）。
- 拆管：`block_changed` 只登记「这根管的方块没了」；`pre_remove_side_effects` 取走物品交给掉落；
  下一个维度 tick 仍登记在册的，由模组自己生成掉落（兜底）。
- 木管的抽取由 MJ 驱动：引擎在行程中点对木管推一次 MJ，木管每 1 MJ 抽 1 件（`MJ_PER_ITEM`），`EXTRACT_SPEED = 0.08`。
- 两个随世界大小增长的循环每 tick 有上限：命令（`/setblock`、`/fill`、结构）放下或改动的管道在下一 tick 重连，
  每 tick 最多 64 根（`RECONNECTS_A_TICK`），其余留到下一 tick；告诉客户端「这根管有物品了」的唤醒同步也是每 tick
  最多 64 根（`WAKES_A_TICK`），排不下的进 `wake_pending`。这样一次任意大小的 `/fill` 只占一次有界的回调。

**与 spike 的差异及理由**：spike-02 建议「空状态模型 + BE 画本体」。R0 把 `kind` 放进方块状态并改用 multipart 静态模型，
因为 (1) 战利品表可以用 `block_state_property` 按管型掉对应物品，不需要代码；(2) 静态模型进区块网格，没有 `keep()` 的失效问题；
 (3) 2560 态的形状表很小。**代价**：状态数会随属性相乘，见 3.2。

**金管速度下的同步（spike-01 的未决项）**：32 根金管组成的环里 200 件物品，每 tick 100 个半程、载荷约 8.3 KiB/tick，
服务端 mspt 约 4 ms，客户端帧 p95 约 4.5 ms，物品不丢不落地（`evidence/slice1/gold-travel-strip.png`、`summary.json`）。
每 tick 一包的载荷方案在金管速度下量得上、跟得上；客户端画面靠到达时刻起算的 3 tick 滞后插值，
`/bc lag <ticks>` 可以改滞后量做对照。

### 3.2 管道多部件：插件、伪装、管线（spike-02）

- **占用位放方块实体（08 实测定案）**。spike 用 6 连接位 + 6 占用位（`att_*`，4096 态）驱动轮廓和碰撞。
  R0 的方块已有 `kind`（40），再乘 64 个占用位是 163840 态。`tests/wp08_states.py` 把四种声明分别构建、
  各自启动客户端实测（任务名 `wp08states`，机器 load 22–27；证据 `evidence/wp08/occupancy-states.log`、
  `occupancy-states.json` 和同目录的 `states-client-*.log`）：

  | 声明 | 本方块状态 | 全游戏状态 | 形状表（轮廓 = 碰撞各一张） | 方块 JSON | 资源加载 冷 / 热 | 标题屏常驻 |
  |---|---|---|---|---|---|---|
  | R0：`kind` × 6 连接位 | 2560 | 38313 | 64 条，10.2 KiB | 66 KiB | 6.7 s / 2.3–2.6 s（4 次） | 483–484 MiB |
  | 再加 `plug` | 5120 | 40873 | 128 条，26.3 KiB | 174 KiB | 7.6 s / 2.3–2.6 s（4 次） | 486–489 MiB |
  | 再加 `plug` + `wire`（**采用**） | 10240 | 45993 | 256 条，55.3 KiB | 351 KiB | 10.2 s / 2.7 s（只测到 2 次启动） | 497–500 MiB |
  | 再加 6 个 `att_<面>` | 163840 | — | 4096 条，1.33 MiB | 8.35 MiB | 88 s / 9.8 s 后**被拒绝** | — |

  - 163840 态做不到：引擎给方块状态编号用的是 `u16`，一个方块最多 65536 态，超了在加载核心表时报
    `block buildcrafttransport:pipe_holder: TooManyStates` 并崩溃
    （`evidence/wp08/occupancy-att6-refused-client.log`、`occupancy-att6-crash-report.txt`）。
    被拒之前 `load core tables` 已经花了 88 s（冷）/ 9.8 s（热），R0 是 1.8 s。
  - 预算：2560 态最多再乘 16，也就是 **4 个布尔属性**。每多一个方块状态约多 2 KiB 常驻（7680 态多了 14–17 MiB）。
  - 所以每个面上是哪个插件、8 个角上是什么颜色的线，全部存方块实体。方块状态只追加两个粗粒度布尔：
    `plug`（某个面有插件）和 `wire`（管上有线），共 10240 态。`kind` 的值不改名、不重排；
    **6 个连接位留在方块状态里**（模板的连接属性和区块网格剔除靠它）。
  - 轮廓和碰撞是同一张 256 条的表，按 6 连接位 + 2 个布尔取，每态至多 7 个盒。没有线时与 R0 逐盒相同。
    有 `wire` 时芯和臂各胖 1 px（3..13）：罩住 8 个角的线立方、块内的线段，以及贴着臂角伸到方块面的跨块线段。
    有 `plug` 时在**没有臂的面**上各加一层**贴着面的** 2 px 面板（0.875..1，不是把整格挖掉 2 px）：罩住伪装，
    也让插件从斜侧能被点到；有臂的面不加。
    玩家碰撞靠这张表解决（08 实测，生存模式，管子在 y=200）：裸管能走进管格、贴到芯，站在管顶 y=200.75；
    `plug=true` 时面板贴着方格面，整格进不去，站在面板上 y=201.0；`wire=true` 时贴到胖芯，y=200.8125。
  - 命中分两步。宿主用上面的粗轮廓给出命中点，模组用 `geom::select` 沿这条射线在本格里找第一个真实部件
    （插件、线角、线段优先于芯和臂，同 BCCE 的 pick）。破坏事件只给坐标，服务端用 `LevelRef::clip`
    加玩家眼位和视线自己再算一遍，客户端与服务端算的是同一个 `geom::select`。
  - **点击与拆除的射线不同**（08 实测）。点击带客户端上报的命中点：沿「服务端的眼 → 这个点」算，而不是沿服务端的视线，
    因为转视角之后立刻点击时服务端的视角可能还是一 tick 前的（线会落到别的角）。上报的点要先校验：落在本管格内、离眼 6 格内。
    破坏事件只给坐标，没有命中点，只能用服务端自己的裁剪（BCCE 也一样）。芯和臂按**自己的盒**取进入面：从上方点芯顶，
    射线穿过的是南面的面板，命中的面却是芯的顶面。
  - 选中线框：`block_highlight` 回 `Cancel`，`submit_custom_geometry` 画命中部件自己的盒。宿主只在准星指着方块时才问
    `block_highlight`，所以每帧按 `crosshair_target` 重算；存成静态量会在准星移开后残留。
  - **同一次点击有两次 `use_item_on`**：客户端看不到方块在服务端的回答，主手之后还会发副手的（`click.stack` 常常是空的）。
    手里的东西会在管道上生效的模组都要防着：主手拿着扳手、插件或线时，随后的副手点击要忽略，否则副手也拿着线的玩家一次点击放两件。
  - 形状表由 `tools/slice1_assets.py` 生成，与 `tests/wp08_states.py` 的 `boxes()` 是同一组盒。
- 插件、伪装、管线全部存方块实体，`block_entity_submit` 里**必须 `keep()`**（spike：1000 根 9–10 ms/帧；不 keep 2–7 fps）。
- **`keep()` 之后仍然按顶点花钱**（08 实测）：宿主把保留的绘制存成 CPU 顶点数组，每帧逐顶点处理，帧时间随四边形数走。
  线立方贴着管芯的 3 个面、线段的两端和贴着芯臂的 4 个面本来看不见，去掉之后 1000 根各带 1 个管塞 + 5 根线（全在视野里）
  的帧 p95 从 19.3 ms（62 fps）降到 8.3–12.2 ms（116–155 fps，三次通过的记录，机器 load 11–17）；同一批管子不带部件是
  2.8–3.6 ms（`evidence/wp08/summary.json`）。本包的性能数字没有在空闲机器上量过。
  再往上要靠按距离隐藏小件和合并线的四边形（spike-02 的建议），08 没有做。
- **管线（wire）的重走按固定数量分片**：拓扑一变（铺或拆线、插件或连接变化、管道来去）整个维度的线系统重走一遍，
  每 tick 只看 1024 个线单元，做完为止；通电掩码写回方块实体并同步每 tick 至多 64 根（排满时每个 tick 的模组回调合计
  6–9 ms，平时 0.7 ms，`evidence/wp08/writes-cap.txt`）。BCCE 是在编辑的那次调用里一次算完。
  连通只跨已加载的区块；同色才连；跨面要已连接且两面都没有阻挡的插件。
- **08 踩到的宿主细节**：`draw.cube` 的 `from`/`to` 是 0..16 的纹素（与模型 element 相同），不是 0..1；方块实体绘制里
  `CubeFace::new` 的贴图名只认 GUI 图集里的名字（`buildcrafttransport:wires/<颜色>` 这种带命名空间的目录源有效，
  `wires/<颜色>`、`block/wires/…` 无效）；这个引擎版本的刷怪规则叫 `minecraft:spawn_mobs`（`doMobSpawning` 报参数错误）；
  内容方块要徒手也掉落，声明里要有 `"requires_tool": false`，模板要求工具时也一样（R0 的 `iron_block` 模板要求镐）。
- **一次装卸回调的成本在宿主**（08 实测）：编辑命令的回调均值 0.36–0.76 ms，只随机器负载变，不随管道数量变。
  `set_block_property` 写成原值宿主照样做一轮形状更新和邻居通知，所以只在值变化时写；一次编辑只调一次 `merge_data`
  （它把整个方块实体读写一遍并重设方块）。成千条命令铺部件的阶段停组五次（三条不同的回溯；客户端用 `taskset` 启动、
  并行任务换核之后仍有一次），单次回调均值不到 1 ms，根因没有查清；见 `docs/wp08.md`「停组的五次」。
  数据用少量 Int 或 `Tag::ByteArray`，不要 `entity.data()` 读大 NBT。
- **render 纪元**：`keep()` 只在自身方块状态、BE 数据、**自身格**光照变化时失效，邻块变化不算。
  邻块变化钩子里把纪元 +1 并写进更新标签再 `block_entity_sync`，否则伪装的光照/AO 停在放置那一刻。
- 伪装用 project 画法（`block_sprites` + `quad`），AO 按 `compute_ao` 规则做 4×4 近似；接受侧面比地形暗 7.5%（南北）/17%（东西）。
  `FaceSprite::quad_on` 的角序跟着贴图旋转走，子面沿用整面角序。
- 插件模型用 standalone model + `draw.terrain_model`（地形方向明暗）；`draw.model` 是实体 diffuse 表，侧面偏暗。
- 按部件拆卸：`on_destroyed_by_player` 返回 `Some(false)` 只拆一件；`block_entity_view_distance` 按需调大（默认 64 格）。

### 3.3 MJ 能量（spike-03）

- MJ 是 BuildCraft 自己的能量：**`i64` 的微 MJ**，放在自有能力后面：
  `pub const MJ: CapabilityKey<dyn MjHandler> = CapabilityKey::new("buildcraft:mj")`（`src/energy/mod.rs`）。
  `MjHandler { amount, capacity, insert(host, tx, micro), extract(...), pulsed(), can_insert() }`。
  不用宿主的 `EnergyHandler` 存 MJ：它是 `u32`，微 MJ 下上限 4294 MJ。
- 推送模型与 BCCE 一致：引擎在行程中点把电推给朝向的方块，没有电缆网络。
  接收方用 `level.capability(host, &MJ | &ENERGY, pos, Some(side))` 找：MJ 走自定义能力，FE 走宿主 `ENERGY`。
  换算只在边界：1 MJ = 10 FE = 10 EU（`mj::MICRO_PER_FE` = 100000）。**不足 0.1 MJ 的零头不推送，留在源里**（不丢失）。
- 与 IC2 互通要**转换方块**（两侧各实现一种能力）：引擎贴 BatBox/机器的输入面可用，贴线缆不行；IC2→BC 只能靠转换器。
- 引擎是源不是容器：`EnginePort::can_insert()` 为 false、`insert` 回 0。
- 事务里的写入要直接落到 BE NBT 或附件（能随事务回滚），不要用「收件箱等下一 tick 再写」：
  后者读数有 1 tick 在途差额，对在事务里推送的外部调用方不安全。

### 3.4 引擎（spike-03）

- 模拟：`TileEngineBase_BC8` 原样搬成 `energy/engine.rs`（`Engine`、`Kind`、`Stage`、`Supply`、`Receiver`），单测覆盖数值。
  R0 实装红石引擎与斯特林引擎；内燃、创造、FE 引擎的方块状态和物品已注册（id 不再移动），行为留给工作包。
- 方块 `buildcraftcore:engine`：属性 `type`（wood/stone/iron/creative/fe）+ `facing`（6 向），30 态。
  朝向在方块状态里（BCCE 存在 NBT）：**外壳是 6 向静态模型**（每种 `type` 一个模型，由 blockstate 旋转，
  经 `tools/bake_bcmodels` 从 `engine_base.json` 烘焙）；运动件（活塞头、露出的腔壁、灯带）由方块实体每帧画。
- 动画策略：**泵动时每帧重提交，静止时 `keep()`**；重启动画靠服务端 `block_entity_sync`
  （行程开始、泵动变化、热量阶段变化时各一次）。客户端不能主动取消 `keep()`。
  `block_entity_submit` 每台每帧固定开销 14–17 µs（spike），所以静止即 keep、`block_entity_view_distance` 按需限制。
- NBT 键与 BCCE 同名：`Heat`、`Power`、`Output`、`Burn`、`Total`、`Progress`、`Part`、`Pumping`、`Speed`、`Esum`、`Stage`、
  `Facing`（朝向的缓存）及统计 `Gen`/`Pushed`/`Strokes`/`Ticks`。
- 朝向（`onPlacedBy` → `MultiBlockItem.place`，tick 内 `rotateIfInvalid`）：从被点击面的反方向起按枚举序找第一个接收者
  （`MjHandler::can_insert()` 或 FE 的 `room > 0`；同类同向引擎链最多 2 台）；玩家放置优先被点击面的反方向，否则朝上。
- 服务端成本：朴素的每 tick 写 NBT 最小 60 µs、平均 115 µs（spike）。R0 仍然每 tick 读写 NBT；
  **量铺开前要优化**：只在行程开始和中点查接收方、降频 tick（红石引擎一个行程 50–200 tick）。

### 3.5 BC8 变量模型（spike-03）

- 1.21.1 实际只有 8 个变量模型 JSON、71 条表达式（门、门动态件、透镜、脉冲器、条纹、蒸馏器、引擎底座、两个 GUI）。
  用到的只有算术、比较、三目、逻辑、字符串拼接、枚举、`Facing`，函数只有 `abs`、`array_prefix`、`convertColourToArgb`。
- **离线烘焙为主**：`tools/bake_bcmodels OUT_DIR NAMESPACE [engine|gate|all]`（源码 `tools/bake_bcmodels.rs`，
  与宿主测试共用 `tests/models.rs` 的 `bake_engine` / `bake_gate`）把每个离散状态求值成原版 JSON 模型
  （门 4 材质 × 2 逻辑 × 5 修饰 × 6 面 = 240 个，960 KB）。运行时零成本、不依赖客户端求值。
  新的变量模型按同样方式加一个 `bake_*` 函数，由该包的导入步骤调用。
- **运行时解释器兜底**：连续动画（蒸馏器的 stateful 变量、脉冲器的 LED、引擎运动件）保留运行时求值，
  输入由 BE NBT 提供。解释器子集约 2000 行（`src/models/{expr,json,varmodel}.rs`），不必移植 ANTLR 生成的函数节点。
  两者共用同一个求值器，烘焙结果与运行时一致。
- 烘焙时的坑：子模型 `values` 覆盖父模型同名变量；`convertColourToArgb` 用 `ColourUtil.getLightHex`；
  `rotateTextureUp(1)` = 顶点 n 取原顶点 n+1 的 UV；face `rotation` 单位是度。
- 着色：方块的 `tintindex` 在 Horizon 无效 → 离线预染色，每种颜色一张贴图（LED 的 `{ns}:block/led_<colour>`）。

### 3.6 区块加载（spike-04）

- **区块加载票据（`TicketController`）在 WASM 必停组**，SDK 缺陷、无绕法。全工程禁止调用票据相关 API，评审时逐个包核对。
- 降级：`ChunkRef::set_forced(host, true/false)`（持久，随存档保存）。它**没有所有权**，所以做一个 `ChunkLoader` 服务
  （对应 BCCE 的 `ChunkLoaderManager` / `IChunkLoadingTile`）：机器只在 NBT 里写「我要哪些区块」，
  服务统一 `set_forced`，记录 `(cx, cz, held_before, owner)`；释放入队，由下一个可写回调执行；每 tick 固定数量（spike 16 个）。
- 加载期对账：`level_load` 后对 `level.forced_chunks(host)` 对账，没有活着的机器认领的释放掉；
  获取时用 `held_before` 避让管理员自己的 `/forceload`。
- `PlayerRef::set_chunk_areas` 只做可选增强：每次调用**替换本模组对该玩家的全部区域**，必须由一个全局注册表代发；
  不保存，玩家登录时补发。
- 未加载区块：读返回空、写被丢弃、不触发加载、无报错。游标遇到未加载格要记下并停下本片，不要把方块「挖丢」。

### 3.7 流体、储罐与泵（spike-05）

- 流体管道与物品管道同一个管理器（`level_tick_post`）；管内流体存 **BE 附件**（`AttachmentType<Stored>`，`sync: false`），
  每维度一张表只是运行时视图。
- **流体处理器必须可回滚**：`move_resources` 先抽后注，目标只收一部分就中止嵌套事务重试。
  对外的处理器只经附件读写，表在下一 tick 按净增量重读；直接改内存表会凭空造液或消失（spike 一次丢 18800 mB）。
- 储罐：一列罐由一个列处理器对外（液体自下而上装、自上而下取，气体相反；两种流体不共用一列），
  `balanceTankFluids` 自做；每次调用重读列成员，或一次事务只读一遍。
- **同步节流**：游戏储罐每变一次同步一次 BE 一次 0.3–0.5 ms，10 个罐每 tick 都变就是 2–5 ms。
  液面按列平滑、隔几 tick 才写进游戏储罐，或自己存内容只给自己发的同步用。
- 流体属性：`WorldFluid` 只有 `tick_delay`、`drop_off`、`slope_find_distance`、`source_conversion`，
  BCCE 的粘度/温度折算进去；`BCFluid.spread`（气体上浮、`spout_oil`）无法复现。
  `declare_world_fluid` 一步得到流体方块 + 桶 + 贴图；燃烧用 `fire_odds`，数值按实测再调。
- 半透明只有两条路真混合：带 alpha 的贴图走 `draw.quad`，或 `draw.fluid_box`（只有水/岩浆贴图）；`draw.model` 忽略 alpha。
- 桶：`Hooks::right_click_block` 里**两侧都拦**（只写在 `use_item_on` 里客户端照样预测）；原版空桶不用包。
- 剔除：模型不满一格的方块写 `properties.occludes = false`；泵管这类画到方块外的 BE 把 `block_entity_render_bounding_box` 放大或设无穷。
- 泵：服务端只发一次长度 `Len`，缓动全在客户端（`current += (wanted - current) / 7`）；客户端表项在 BE 移除/区块卸载时要清。
- 性能（spike）：200 根全在流 + 60 罐 `level_tick_post` 7–11 ms。连接查询要按管缓存（插入时、邻块变化时、每 64 tick 错峰重查）。
- **31 种流体（BCEnergyFluids 全部）的注册表开销（实测，工作包 05）**：同一棵树构建两次，对照组注释掉
  `declare_world_fluid` / 方块 / 桶的注册，交替各启动 3 次。

  | 项 | 有流体 | 无流体 | 差 |
  |---|---|---|---|
  | 方块状态总数 | 46495 | 45999 | **+496**（= 31 种 × 16 状态） |
  | 物品总数 | 1755 | 1725 | **+30**（31 种减掉 `spout_oil`，它共用原油的桶） |
  | 资源加载耗时 | 1.9 / 1.5 / 1.4 s | 1.9 / 2.5 / 1.4 s | 噪声内（负载 5.9，待空闲复测） |
  | 存活堆 `live_heap_mb` | 324.4 / 325.1 / 324.2 | 318.3 / 322.1 / 314.9 | 约 +5 MB（噪声内，待空闲复测） |

  结论：注册表这一层的代价可以忽略（状态数 +1.08%，物品 +1.74%）。真正的开销在区块网格：
  每格流体都要生成液面几何，不在注册表。证据 `evidence/wp05/boot-*/boot.json`。

### 3.8 快照、建造者、幽灵预览、填充器（spike-06）

- 快照存**维度附件**，128 KiB 分页，物品只存 SHA-256 内容键；服务端按机器缓存解码后的快照，别每 tick 读附件。
  扫描每 tick 固定格数（BCCE 300/tick 峰值 3.9 ms；4096/tick 峰值 13 ms），哈希按分片增量算。
- 扫描实体用 `level_all_entities` 过滤（`level_entities_in` 漏展示框和画）。
- 建造者：SDK 没有 `BlockState.rotate`，旋转自做（楼梯 `shape`、铁轨等原版特例查表）；BE 数据用 replace_data 写回；
  区域跨到未加载区块时暂停；断电暂停、重进续建。游标和待做位图放 BE NBT，同步只在签名变化时发。
- 发给客户端的不是整份快照，只发渲染需要的（调色板 + 下标，或可见面列表）。
  `block_entity_sync` 每次发整包，客户端每次整份重建（16384 格时 20–89 ms）。
- **幽灵预览分级**（数据到达时一次算好，别每帧算）：
  - ≤ 512–1024 格：`draw.model` + 带 `tintindex` 的独立模型 + `keep()`。零每帧成本，但宿主烘焙 O(n²)
    （4096 格 0.52 s，16384 格 24 s），再大就会卡死。
  - 更大：`pipeline_quads` 只画可见面，每视图 4096 quad，超出时离玩家近的优先；建造过程中增量更新面列表。
  - 不设上限的 `draw.block` / `quad` 实测停组。`block_entity_render_bounding_box` 报到整个幽灵，`block_entity_view_distance` 调大。
- GUI 3D 预览 `draw_scene`：每场景 ≤ 4096 块，约 2 µs/块/帧，超出按步长降采样。
- 填充器 11 种图案是纯逻辑，单测覆盖。`box` 图案是外壳，`frame` 只填 12 条棱。

### 3.9 机器人（spike-07）

- 机器人 = 内容声明的生物类型 + `entity_tick_pre` 里按 `kind` 过滤后取消原版 tick + `EntityRenderer` 自绘，宿主负责插值。
  `entity_tick_pre` 对**所有实体**触发，入口必须便宜。
- **状态三层**：**附件**（存盘的真相：电量、货舱、板、任务队列、阶段，带 codec）→ **表**（每 tick 的热状态：路径、搜索、计时，不存）→
  **同步视图**（给客户端的几个字节）。写回时机：换阶段、每 N tick、`level_save`、离开世界。
  每 tick 读写附件会把 20 台的开销从 4.82 ms 抬到 6.39 ms（峰值 7.15 → 14.39 ms）。
  以附件为准时，tick 之外的修改要立刻写回附件。
- 模组**读不到插值位置**：机器人身上的一切（眼睛、手持物、板、激光、液体显示）都画在渲染器内部的 pose 里，不要用世界绘制去补。
  `quad` 的 tint 没有 alpha、双面可见；需要 alpha 的覆盖层只能压暗颜色通道。
- AI：`AIRobot*` 写成纯 Rust 状态机 + `World` trait，单测；A* 每 tick 展开 32 格、上限 6000 格，不可达在有界时间内放弃。
  挖掘耗时按 BCCE 公式（`break_block_mj_per_tick`、镐速、硬度）。
- 停靠站：先做独立方块 + BE（电量），再做管道插件版（目标集合从 6 个邻格换成插件所在格）。
- 机器人在未加载区块不 tick；加票据会停组，Horizon 上没有等价办法，记为已知差异。
- 区域规划器：客户端报要的区块 → 服务端每 level tick 着色 2 个（高度图 + `map_color`）→ 客户端每 ≥2 tick 重建一张动态纹理；
  区域按「每区块 4 个 64 位字」存 BE；只给已加载区块着色。

### 3.10 油田与世界生成（spike-08）

- 1878df8 **没有代码级 Feature**（`ChunkGenerator` / `BiomeSource` / `DensityFunctionType` 在 WASM 上 panic），
  世界生成一律走 **`register_structure_type`**（`StructureType` 实机可用）。
- **`find_generation_point` 必须是（种子、区块、定义 JSON）的纯函数**：已存盘的模组结构 piece **不会被读回**
  （手册 `structure-types.md` 的说法与实现相反），引擎对已存档区块重新调用它，靠同种子重算续上。
  改生成算法时换结构 ID 或给定义加版本键，否则旧档接缝错位。评审时把这一条当硬约束。
- `OilGenerator` 移植成纯函数；群系分支搬进数据包（mod 读不到群系名，只有 `column_has_valid_biome`），
  每个群系类一个结构定义，共用同一个类型，参数写在各自的 JSON 里由 `config()` 读回。
  定义个数直接乘进回调次数，可以合并的尽量合并。
- `chunk_box()` 的 Y 是 `min_y+1 … max_y`；包围盒整个落在可写范围之外的 piece 不会被调 `post_process`。
- **WASM 静态量跨世界不重置**：按坐标记的状态（统计、缓存、「已预约」集合）在换世界时清掉，或用（种子、维度）做键，
  或写成没有静态状态的形式。
- 油泉用 **BE tick**：结构 piece 不能预约 tick，而在 BE `on_load` 预约方块 tick 会随区块存盘，
  每次加载都多出一条永久 tick 链。BE 每 tick 读一次 `game_time`，是世界时间周期的倍数才判定（回 `Unchanged` 不弄脏区块）；
  「上次判定的时间」存进 BE NBT 让各油泉各有相位。
- 性能：约 0.26 ms/区块（+4.7%）；`/modprofile` 不收 worker 线程上的世界生成回调，只能 A/B 或宿主 event_trace。

### 3.11 GUI 框架

- **所有菜单都写在 `src/gui/` 的框架上**。`frame.rs` 是核心：一个菜单是 `&'static dyn Menu`（面板尺寸、容器槽的位置、
  `background` 画面板、`controls` 每帧登记控件、`press` 与 `typed` 是服务端在按下和回车后做的事），`Ui` 是菜单
  每帧绘制用的句柄。其余一个文件一件事：`pos`（`Rect`，位置系统）、`widget`（控件编号、点击、BCCE 的按钮图集）、
  `ghost`（幽灵槽）、`items` / `data`（数据槽上的物品与文字）、`text`（文本框的提交）、`scroll`（滚动条的算术）、
  `help`、`ledger`、`menu`（服务端：打开、令牌、槽位规则）、`guide`（给 29 包的接口）。
  菜单在 `engine.rs`（斯特林，最小的完整菜单）和 `demo.rs`（每种控件各一个的调试菜单）。
  **怎么写一个新菜单、每个控件的接口、提交前的检查单都在 `docs/wp03.md` 第 2 节**，这里只写规则。
- 一个菜单由五样东西组成：`gui::menu::declare(BLOCK, MENU, Rules)` 与 `r.block_container(&block, rules.container(N, MENU))`、
  `data/<ns>/horizon/menu/<name>.json`（`slots` 必须等于容器的槽数和 `Menu::slots()` 的长度，写成别的数时宿主不开菜单、
  也不报错）、`impl gui::frame::Menu`、`BlockEntityPart` 里固定的几行转发、用 `gui::menu::open` 打开。
  `src/lib.rs` 已把屏幕钩子转给框架，新菜单不用改它。菜单自己画背景和标签（BCCE 的菜单没有标题），面板贴图用原图。
- **坐标**：菜单里的一切都是从面板左上角算起的 GUI 像素，BCCE 源码里 `rootElement` 相对的数字照抄。
  **`screen_click` / `screen_tooltip` 的 `event.at` 是面板相对坐标**（与钩子文档「屏幕左上角」不符）；
  `screen_draw` 是屏幕坐标，框架内部换算。GUI scale 2 与 3 下同一组面板坐标点中同一个控件（实机验证过，`evidence/wp03/scale-*`）。
- **控件每帧重新登记**：`frame` 记下这一帧画了什么，随后的按下和提示钩子据此找到控件，所以控件必须每帧都列。
  跨帧要记的（账本展开到哪、滚动条的偏移、文本框里的字）是每个打开的菜单一份的客户端状态，在 `client_tick_post`
  里步进（`gui::tick`）；钩子期间把它从静态量里取出来用，不持锁调宿主。菜单显示的数据经 data slot 到达，每次绘制重新取。
- **控件的状态是服务端的**：按下变成 `screen_click` 回给宿主的一个数，宿主当菜单按钮发给服务端，`menu_button` 解码后调
  `Menu::press`，拿到的是正在 tick 的方块实体（`nbt`、`data`、`items`、光标上的物品）。按钮的开关状态由服务端的数决定，
  下一帧经数据槽回来。只属于客户端的（滚动、哪个账本开着、打字中的字）不出客户端；文本框回车才发
  （自定义载荷，带这次打开的令牌，服务端逐条校验后放进收件箱，由机器 tick 里的 `gui::text::drain` 交给 `Menu::typed`）。
- **data slot 一槽 16 位**：long 拆成 3 个字（`util::words`）；物品是「注册表序号 + 数量」（`gui::items`，序号取
  `host.item_keys()` 的顺序，两侧一致），不带组件；一段文字一槽一个字符（`gui::data`，中文也行）。
- 账本（`ledger.rs`，对应 `Ledger_Neptune`）：闭合是 22×24 的标签 + 图标，展开是标题 + 若干行的面板，分 5 tick 滑出；
  一左一右两个栈，间距 4；九宫格贴图 `ledger_left/right`；染色要把颜色通道平方（BCCE `SpriteNineSliced` 染两遍）。
  显示什么（`Ledger`）每帧给，展开到哪（`Open`）跨帧记。**尺寸只在第一次被列出时量一次**，之后文字变了也不改
  （BCCE 的 `calculateMaxSize` 只在构造和 `calculateSizes` 时调用）：宽 = 文字起点 + 最宽的一行 + 2×4，
  高 = 末行的底（首行 y + 行距 × (行数 − 1) + 行高 9，不少于标题的底）+ 2×4；R0 曾漏掉末行自身的 9，裁掉了最后一行。
  所以**账本每帧都要列，数据没到时按 0 画**（BCCE 在屏幕构造时量，那时数据槽还是 0：动力账本按 "0 Minecraft Joules" 定宽，
  "35 Minecraft Joules" 被裁掉一个字符，基线可见）；框架保证一次打开的第一帧不给数据（`ui.data()` 为空）。
  内容会换的账本（所有者换了人）设 `remeasure`。右侧栈的锚点是面板的右缘（`getPosition(1,-1)`，x = 面板 x + 宽），不是最后一列。
  玩家对某个账本开/关的选择按 `key` 记住，下一次打开同类菜单时沿用（`gui::was_open` / `remember`）。
- **窗口边缘**：只有帮助账本迁就窗口（`LedgerHelp.fitToScreen`）：不比这一侧的剩余空间宽，正文在那里换行，
  碰到窗口底边上移。机器的账本（所有者、动力）保持原样，出了窗口就被裁（`Ledger_Neptune.fitToScreen` 默认 false）。
- **帮助账本**（`help.rs`，`LedgerHelp` / `ElementHelpInfo` / `GuiElementContainerHelp`）：开着时每个带帮助的控件被描一圈它的颜色，
  指针下最小的那个被解释，账本标题变成「Help: <标题>」；正文是独立的容器：首行在图标顶线下方 20，行距 14，黑色、无阴影；
  没有选中控件时显示提示（`gui.ledger.help.hint`）。换行按 `ElementHelpInfo.wrap`（`plainSubstrByWidth` 后在最后一个空格切，
  超宽的词在行尾硬切，没有空格的文字按字切）；缺翻译的键显示成词。换行要逐个前缀问字体宽度，结果按（内容、可用宽度）缓存。
  **`ui-baseline/bcce` 没有展开态的截图**，这套排版是照源码推的，没有和原版实机对照过（第 6 节）。
- **菜单背景**（`gui::background`，`Hooks::screen_transparent_background`）：宿主在调 `screen_draw` 之前已经给模组屏幕
  铺了一层填充，R0 自己又铺了几层，面板外的世界比基线暗一半以上（平均亮度 19.9，基线 45.4）。现在取消宿主的填充，
  只画 1.21.1 原版在容器后面画的那一层渐变（`0xC0101010` → `0xD0101010`）和模糊（BCCE 在原版上就是这一层）；亮度 37.3。
- 文字：语言键用 BCCE 的键，`data/<ns>/items/*.json` 里用 `components: {"minecraft:item_name": {"translate": …}}`
  给物品名；lang 只有 `assets/buildcraft/lang/{en_us,zh_cn}.json`（BCCE 的全部键都在这一个命名空间下）。
- GUI 图集（`HudAtlas`）只遍历各命名空间的 `textures/{gui,item,block,font,…}`。BCCE 把引擎贴图放在 `textures/blocks/`、
  管道放在 `textures/pipes/`，物品模型引用它们时要靠 `assets/minecraft/atlases/blocks.json`（R0 已生成，
  把 `blocks`、`pipes` 两个目录加进原版方块图集）。GUI 直接画的图标要放到 `textures/gui/` 下。
- 调试菜单 `buildcraftlib:gui_demo`（`demo.rs`）只在调试用：不在任何创造栏、没有配方，`/give` 或 `setblock` 才拿得到。
  给框架加新控件时在这里加一个，并在 `tests/wp03.py` 的 `demo` 部分加检查。
- 文字：语言键用 BCCE 的键，`data/<ns>/items/*.json` 里用 `components: {"minecraft:item_name": {"translate": …}}`
  给物品名；lang 只有 `assets/buildcraft/lang/{en_us,zh_cn}.json`（BCCE 的全部键都在这一个命名空间下）。
- GUI 图集（`HudAtlas`）只遍历各命名空间的 `textures/{gui,item,block,font,…}`。BCCE 把引擎贴图放在 `textures/blocks/`、
  管道放在 `textures/pipes/`，物品模型引用它们时要靠 `assets/minecraft/atlases/blocks.json`（R0 已生成，
  把 `blocks`、`pipes` 两个目录加进原版方块图集）。GUI 直接画的图标要放到 `textures/gui/` 下。
- **对照基线的条件**：`ui-baseline/bcce` 是 1280×720、GUI scale 2。Horizon 的 `options.txt` 必须写 `guiScale:2`
  （`0` = 自动时原生生模组菜单按缩放 3 布局，面板原点不是基线的 (232,97)）。用 `tools/ui-compare` 出并排图和匹配率。
- 所有者账本的头像：1878df8 的 `draw.entity` 画不出玩家头，`player_skin` 只给图集区域 → R0 降级为锁图标。
  后续 GUI 包若需要头像，先查 `sdk-doc` 有无新接口，没有就沿用降级并记录。
- 对照数字怎么读：`tools/ui-compare` 在「面板 + `--extents`」上测量，`--rect` 可以越过面板（账本在面板外）。
  未染色的面板用 `--mask` 的精确匹配率（R0：1.0000）。基线把**展开账本里的文字和图标画得比原色暗约 1%**
  （×252/255，九宫格与闭合标签不受影响；原因没有查到），所以展开账本用 `within_8`（每通道差 ≤ 8 的比例）判定，
  门槛同为 97%，精确匹配率照写进结果里。工作包 03：空态面板精确 1.0000；燃料槽有煤、动力账本展开时面板 `within_8`
  0.9997（精确 0.9977），动力账本 `within_8` 0.9928（精确 0.9137）。R0 是 0.9948 与 0.9869（精确 0.9136），
  面板不匹配的 0.52% 里约 89% 是燃料槽中的煤（基线画了、Horizon 没画，已修，3.12 第 9 条），其余在面板四角的圆角边上。

### 3.12 状态持久化与同步规则

1. **存盘的真相**在服务端：方块实体 NBT 或附件。大数据放附件并编码成少量 `Tag::ByteArray`，
   不要对大 BE 调 `entity.data(host)`。没有「存盘前」钩子（`level_save` 是存盘之后），所以周期写 + `server_stopping` 收尾。
2. **方块实体 tick 改了数据必须回 `Changed`**，哪怕只是移除了一个物品；回 `Unchanged` 会把这次写回整体丢弃且无日志。
   反过来，没变化就回 `Unchanged`，别每 tick 读大 NBT。
3. **客户端副本只经 `block_entity_update_tag`**，必须实现；标签内容不变客户端不会重画。
   要重画（含重新开始被 `keep()` 的动画）：改标签内容（纪元/版本号）+ `block_entity_sync`。
4. **高频变化不走 BE 同步**：每 tick 都变的状态用自定义载荷，每 tick 每玩家一包；BE NBT 只定期写。
   载荷类型用 `#[derive(PayloadCodec)]`，字段用 `i32/i16/u8/u16/Vec`（不支持 `u32`），`ItemStack` 不能进 derive
   （手写 `PayloadCodec`，物品以 `Tag::to_network_bytes` 编码）。
5. **区块装卸**：用 `Hooks::chunk_unload`（带维度名和区块坐标）让每维度的表摘掉该区块；
   BE 的 `on_chunk_unloaded` 在服务端拿不到维度。回来时 `block_entity_on_load` 入表。
6. **清理静态量**：WASM 的 `static` 跨世界不重置。每个子系统提供 `reset()`，在 `server_stopped`、
   `client_level_load`、`client_level_unload`、`level_unload` 里调用；按坐标记的表以（种子、维度）为键或在换世界时清空。
7. **事务**：能力 handler 在 `insert`/`extract` 里写 BE NBT 或附件，让事务能回滚；不要在 handler 里改内存表。
   事务没有提交回调；handler 写的 BE NBT 会随事务回滚。
8. **回调顺序**：`block_changed` 先于 `pre_remove_side_effects`；后者世界只读，改世界的事入队到下一个可写回调。
9. **带槽位的机器：菜单有几个容器槽，是宿主在打开菜单那一刻按方块实体物品表的长度定的**
   （Horizon `lan/menu.rs` 的 `shown`，由 `open_block_menu_with_opener` 读出后交给 `open_container`）。
   物品表一旦经 NBT 重载（`merge_data`、`replace_data`、`/data merge block`、区块加载），就被裁到最后一个非空槽
   （`save.rs` 的 `decode_mod_block_entity`）：空的机器长度为 0，这时打开的菜单**没有容器槽**，
   之后所有「槽 0」的包都被当成玩家快捷栏的第 0 格。R0 的燃料槽就是这样空着的：`open_menu` 在打开菜单前用
   `merge_data` 写 `Opens`，服务端有煤，客户端的槽却被「快捷栏第 0 格是空的」覆盖
   （实验记录 `evidence/wp03/fuel-slot-experiments.log`，它是由还在的原始记录事后整理的，来历写在 `docs/wp03.md` 第 1 节；
   这个缺陷的正式验收是 `tests/wp03.py` 的 `fuel` 部分）。
   物品表只会被一次回 `Changed` 的 tick 重新补齐（`modding/block_entity_tick_reply.rs` 的 `api_block_entity_tick`），
   而模组在 tick 里看不到它短：宿主先把视图补齐再调模组。所以要守四件事，都由 `src/gui/menu.rs` 承担：
   菜单用 `gui::menu::open` 打开，且打开它的那个回调里之前不能有 NBT 重载（宿主在钩子返回后才真正打开菜单，
   所以「先打开再写」和「先写再打开」一样坏）；`block_entity_on_load` 调 `gui::menu::on_load`；
   模组自己重载了带槽位的方块实体后调 `gui::menu::reloaded`（菜单关着时）；每个带槽位的 tick 结束时调
   `gui::menu::grown`，被标记的那一次回 `Changed`。给机器写数据尽量在给出 `entity` 的钩子里改 `event.entity.nbt`。
   实测：空闲时回 `Unchanged` 的机器，重进世界后物品表是空的，菜单打开后点进去的物品同样不显示（同一份日志的 V4）。
10. **菜单是第几次打开**由 `gui::menu::session` 告诉客户端：服务端在 `menu_extra_data` 里发 4 个字节的令牌，
    客户端用 `screen_extra_data` 读；服务器没有发时退回「客户端自己数屏幕出现的次数」。不再往 NBT 里写计数（见第 9 条）。
11. **控制台命令**（`setblock`、`/setblock`、`/fill`、`/data merge`）改模组方块或 BE 后客户端副本不更新；
   模组自己的改动要 `block_entity_sync`。验收脚本因此用下一 tick 的重连和 `getblock` 轮询。

### 3.13 回调预算防护

普通 WASM 回调约有 **100 ms 墙钟预算**，超时停用整个依赖组（重启恢复）；机器繁忙也会误触发。

- **不做回调内计时或预算机制**（WASM 内没有时钟，`Instant::now()` 会 panic）。只用宿主的 event_trace、`tick_times()` 定位。
- 防护三件事：
  1. **冷路径预热**：首次调用的钩子在重负载下会超时（spike-03 的 `use_item_on`）。
     新子系统在 `client_level_load` / `server_started` 里初始化全部静态量并把交互钩子的代码路径走一遍。
     **R0 还没有做预热**（见第 6 节），第一个 GUI/交互工作包补上。
  2. **固定数量游标分片**：随世界大小增长的循环（扫描、挖掘、建造、区块强制、同步刷新、A*）
     按每 tick 固定数量推进，余下留到下一 tick。数字以 spike 为起点：扫描 1024–2048 格、区块强制 16 个、
     载荷 1500 个半程、A* 32 格、着色 2 区块。
  3. **根因修复**：回调慢先找算法和宿主调用次数（例如每 tick `entity.data()` 拷贝、每 tick 查能力），不要靠缩短超时路径。
- 客户端回调同样 100 ms，且**钩子返回后宿主做的事不计预算但卡帧**（`keep()` 后的烘焙、整包重建）；
  同组的调用串行，客户端的重画会顶住服务端 tick。
- 任何钩子 panic 都停整组：数组索引、`unwrap`、除法都要有界。
- **重负载下会误触发**（R0 实测）：别的任务把机器占到 load 34 时，只有 4 根管、8 件物品的世界里服务端 tick 也到了
  p95 90 ms、最大 154 ms，一次回调超过预算，整个组被停用（`Horizon: ... stopped its group ... ran past its budget`）。
  Horizon 把服务端线程钉在两个 CPU 上，容易被抢占拉长。超时后先看当时的负载，低负载下重跑确认；
  `tests/slice1.py` 遇到命令没有回包会直接报错并指向 `evidence/slice1/client.log`。
  性能检查的数字同样只在机器空闲时作数：同一个 500 管、1000 件物品的场景，别的任务把 load 推到约 48 时
  服务端 mspt 23.8、帧 p95 58 ms（33 fps），机器空闲时 mspt 5.1、帧 p95 6.9 ms。负载的上限没有标定
  （已知 load 27–48 都会出错），记数字前先看 `uptime`，忙时用 `tests/slice1.py --only perf,gold` 重测
  （只替换这两部分的记录）。

### 3.14 资源、构建与导入

- 构建：`scripts/build.sh [任务名]`。共享 vendor 只读；本工程在 `.build-sdk/<提交>/` 用 reflink 铺一份私有 SDK 树，
  并优先使用该检出 `target/debug/` 里同版本的 `cargo-horizon-mod`（由 IC2 仓库的 `scripts/prepare-sdk.sh` 构建），
  再把工程拷进它的暂存目录（`cargo horizon-mod` 要求模组钉住一份游戏检出）。
  `CARGO_TARGET_DIR` 默认 `target/<任务名>`（工作包按 WP-COMMON 设到自己的 `wp<编号>/target`），
  `CARGO_BUILD_JOBS` 默认 6，工具链 `RUSTUP_TOOLCHAIN` 默认 1.99.1。首次约 5–6 分钟（编 SDK），增量 5–12 秒。
- 产物：`~/Desktop/mc/horizon/bc-dev-<任务名>/horizon-mods/buildcraft.hmod` 与 `runtime/horizon-wasm-std.wasm`；
  客户端副本 `runtime/horizon-client-bc-<任务名>`，控制套接字 `control/bc-<任务名>.sock`（**都带任务名**，并发任务互不干扰，
  只按自己记录的 PID 结束进程）。
- hmod 变化时构建脚本删除游戏目录的 `.horizon-cache`（客户端的导出缓存）：它曾在新包装上后继续提供旧内容。
- 导入：`tools/import-bcce`（通用：模型、贴图、blockstate、lang、配方、标签、战利品表，生成 `import-report.json`）
  → `tools/import-slice1`（切片的选择表 + `tools/slice1_assets.py` 生成没有 BCCE 文件可对应的声明）。
  每个工作包加自己的 `tools/import-wp<编号>`，只追加自己用到的键。
- 资源事实：模型 `elements` 用 0..16 的模型单位（`shapes` 才是 0..1）；物品外观必须有 `assets/<ns>/items/<name>.json`
  （只写 `models/item/` 显示品红棋盘格）；物品必须在 `data/<ns>/horizon/item/<name>.json` 声明；
  模型 face 的 `texture` 一律是 `textures` 里的槽位名。
- 本地化：`zh_cn` 来自 BCCE-team/Localizations（提交钉在 `ui-baseline/bcce/localizations-commit.txt`），
  导入器只收两种语言都有的键。

### 3.15 库存、事务与跨组 ItemStorage（工作包 02）

**库存的状态在哪里。** 机器的物品就是方块实体自己的物品槽：`inventory::host::BeView` 每次读写都经宿主落到
`entity.item_slot` / `entity.set_item_slot`（写用调用方的事务），没有内存表、没有「下一 tick 再写」，
所以事务中止时写入随 BE NBT 回滚（3.12 第 7 条）。对外的 `ITEMS` 能力（`SidedItems`）按 `Layout` 给出各面能到的槽：
每个 `HandlerSpec` 有 `access`（`Insert` / `Extract` / `Both` / `Phantom` / `None`）、`parts`、`limit`、`filter`；
一面什么都到不了时**返回 0 个槽而不是 `None`**——返回 `None` 会让游戏的默认 provider 接手，把机器私有的槽全暴露出去。
`Access::Phantom` 的槽对外不可见、也不掉落（BCCE `ItemHandlerManager` 里只有 `PHANTOM` 不进 `handlersToDrop`）。
每槽上限是 `min(spec.limit, 栈自己的 minecraft:max_stack_size 或物品的默认上限)`。

**跨组 `ItemStorage` 什么时候可用。**（实测 Horizon 1878df8；原始记录 `evidence/wp02/storage-matrix.log`、
`evidence/wp02/double-chest-2.log`、`evidence/wp02/experiment-client.log`）

1. 凡是有 `ITEMS` 的方块——游戏的容器、堆肥桶端口、模组用 `block_container` 或 `ITEMS` provider 的方块——
   `STORAGE` 都由**游戏的默认适配器**回答：`cap.owner() == "the game"`，`amount` / `space_for` / `insert` /
   `extract` / `page` 全部可用。默认适配器是在模组这一侧（`horizon-mod-vocab`）拿 `ITEMS` 能力搭出来的，不经过 wire，
   所以哪怕 `ITEMS` 是我们自己的 handler（held proxy），`page` 也照常能列。
2. **模组自己提供的 `STORAGE` handler**（`block_entity_capability(&STORAGE, …)`、`block_capability(…)`，
   本模组或别的模组）到模组手里是一个 held proxy：只有 `amount` / `space_for` / `insert` / `extract` 过线，
   `page` 两个方向都没有接线。模组调它的 `page` 会 panic `ItemStorage::page is not available to wasm mods yet`，
   这次 trap **停掉整个模组组**（实测：之后所有 `bc inv` 命令都变成「Unknown or incomplete command」，连 `bc stats` 也一起消失）。
   复现：`bc inv flaky <箱子> bulk` 之后 `bc inv storage <箱子> center minecraft:apple force`
   （原始记录 `evidence/wp02/trap.log`、`evidence/wp02/trap-client.log`）。

3. 所以规则只有一条：**只有 `cap.owner() == "the game"` 的 handler 才列举**（`host::storage_lists`）。
   其余的一律当作「不能回答」：`Route::Auto` 在嵌套事务里试 `STORAGE`，不能回答就回滚，改走 `ITEMS` 槽枚举
   （`Moved { route: Items, fell_back: true }`）；显式 `Route::Storage` 返回错误，由调用方结束事务不提交。
   实测三条路径（箱子 20 个苹果 → 自有方块的 `down` 面）：
   - 处理器答 `Unavailable`（停掉、忙或越界的模组）：`auto` → `moved=20 route=Items fell_back=true`；
     `storage` → `the storage handler could not answer`，两边内容不变。
   - 处理器能按种类回答但不能列举（别的模组的 bulk store）：**往里放**走 `STORAGE`
     （`moved=5 route=Storage fell_back=false`）；**从里取**要列举 → `auto` 降级
     `moved=5 route=Items fell_back=true`；`storage` 报错且内容不变。
   - 交还给游戏适配器后 `page` 恢复，`auto` 回到 `route=Storage`。
4. 列举要读到游标为 `None`：`page` 在页满时返回下一个游标，27 格的空箱子也答 `next=Some(8)`。
   `StorageError::Unavailable { owner }` 是「不能回答」，`Overanswered { owner }` 是模组答多了（那次移动会被撤销）。
5. 什么时候用哪个：SDK 自己的测量是 256 根管、每 tick 各 8 件时 `ITEMS` 2.8 ms/tick、`STORAGE` 3.7 ms/tick
   （`horizon-mod-vocab/src/item/storage.rs` 的模块文档）；`STORAGE` 的好处是大批量与按种类一次调用。
   少量物品的管道默认走 `ITEMS`。

**分面规则（实测，`ITEMS` 与 `STORAGE` 一致）**

| 方块 | center | up | down | 四个侧面 |
| --- | --- | --- | --- | --- |
| 箱子 / 木桶 / 发射器 | 全部槽 | 全部 | 全部 | 全部 |
| 双联箱 | 54 槽，两半是同一份内容 | 同 | 同 | 同 |
| 漏斗 | 5 槽全给 | 全给 | 全给 | 全给（与原版一致：漏斗不按面收窄） |
| 熔炉 | 3 槽 | 只进料槽 0 | 出料槽 2 + 燃料槽 1 | 只燃料槽 1 |
| 堆肥桶 | 1 槽（未满 7 级时） | 同 center | 只在 8 级时给 1 槽 | 没有能力（`None`） |
| 自有方块 | 只 `fuel` | `in` + `out` + `filtered` | 同 | 同 |
| 无容器的方块 | `None` | `None` | `None` | `None` |


实测每个面「放一个苹果再取一个」：漏斗七个面都能放能取；熔炉只有 center 与 up 收下苹果，侧面与底面 `went=0`；
堆肥桶 center / up 收下（低于 7 级时被消耗，取不出来），侧面没有能力；发射器七个面都能放能取。
双联箱只有**玩家放置且朝向相同**才会合并：`setblock` 两个相邻的箱子、或一个 `setblock` 加一个朝向不同的玩家放置，
都还是两个 27 槽的箱子（`evidence/wp02/double-chest.log`）；两个都由玩家从同一侧放置时，两半各答 54 槽、内容相同
（`evidence/wp02/double-chest-2.log`）。

### 3.16 合成工作台逻辑与配方查询（工作包 02）

BCCE 的 `WorkbenchCrafting`（`lib/tile/craft`）拆成两半：不依赖宿主的部分在 `src/inventory/craft.rs`（纯模块，宿主单测覆盖），
按网格查配方、取结果和剩余物的接口在 `src/inventory/craft_host.rs`。机器本体（方块、菜单、tick）归 16 包。

纯模块提供：

- `Grid::trim`：`CraftingInput` 的裁剪（去掉空行空列）并记住原点，`Grid::slot_of` 把裁剪后的槽映射回物理槽。
- `required_stacks` / `has_exact_stacks`：蓝图每槽按「物品 + 组件、数量归 1」累计，材料里每种都要够数。
- `Workbench`：蓝图脏或黑名单代数变了就重查（`tick`）；按持久化的 id 选配方（`read_selection` / `write_selection`）、
  `select_recipe` 轮换、`can_craft`、`craft` 的四步（清空网格 → 按蓝图每槽取 1 个 → 配方匹配并组装 → 剩余物与网格余量放回材料）。
- `Blacklist`：`RecipeBlacklist` 的 `generation` / `publish` / `merge_fail_closed`（deny-wins）。
- `Recipes` 抽象：`matching` / `assemble` / `assumed` / `is_exact`，由宿主侧回答。

宿主侧 `craft_host::for_grid` 就是 `LevelRef::recipe_for(host, minecraft:crafting, RecipeInput::Crafting)`，
`EngineRecipes` 把它包成 `Recipes`，同一张网格只问引擎一次。

实测（Horizon 1878df8，`evidence/wp02/craft.log`，命令 `bc inv craft <w> <h> <cells>`）：

| 网格 | 引擎答 |
|---| --- |
| 1×1 橡木 | `minecraft:oak_planks` ×4，剩余物 1 项为空 |
| 1×2 煤上木棍 | `minecraft:torch` ×4 |
| 3×3 只有中心一格橡木 | 同样匹配木板；剩余物按**传入的 9 格**返回 9 项 |
| 3×3 牛奶桶×3 / 糖 蛋 糖 / 小麦×3 | `minecraft:cake`，剩余物前 3 格各一个空桶 |
| 2×1 潜影盒 + 红色染料 | `minecraft:red_shulker_box`（特殊配方，结果由引擎组装） |
| 2×1 木棍 + 煤（横放） | 无匹配：引擎只做**同尺寸的水平镜像**，不做转置 |
| 1×1 水桶、1×1 空 | 无匹配（`Ok(None)`） |

结论与规则：

1. 查配方只走 `craft_host::for_grid` / `EngineRecipes`，不要按 `Recipe.ingredients` 自己重写匹配：有序配方的 `ingredients`
   去掉了空格位置（形状只在 `json` 的 `pattern` 里），引擎的镜像与特殊配方规则也没必要再实现一遍。
2. 剩余物按传入网格的槽序返回，所以传**裁剪后**的 `Grid`，再用 `Grid::slot_of` 映射回物理槽。
3. `can_craft` 与 `craft` 之间材料变了要调 `materials_changed()`，蓝图变了要调 `blueprint_changed()`（BCCE 的 `onInventoryChange`）。
4. `clear_inventory` 放不回材料的剩余物交给调用方的 `spill`（BCCE 那里是直接丢弃）。

降级与未验证：

- 同一蓝图匹配多个配方时，`recipe_for` 只给引擎的第一个：`matching_count() <= 1`、`select_recipe` 恒为 false，
  持久化的 `selectedCraftingRecipe` 只在等于引擎答案时生效。引擎没有「指定配方匹配网格」的接口，无法忠实移植轮换。
- `is_exact` 一律答 false（`Ingredients`）：BCCE 两条分支做的事相同（都是 `hasExactStacks`），只影响机器自己的显示。
- 没有做 `recipes_of_type` 全表缓存 + 模组内匹配；没有对单次查询计时（一次重建 = 一次宿主调用）。
- `Workbench` 的瞬时网格只在内存里、不随存档保存（与 BCCE 的瞬时容器一致）。

## 4. 检查单

提交前逐条核对。每条都来自 spike 或 R0 踩到的真实故障。

**回调**

- 没有 `Instant::now()`、线程、原子指令；没有回调内计时。
- 随世界大小增长的循环按固定数量分片；首次调用的钩子已预热。
- 数组索引、`unwrap`、除法有界；任何 panic 停整组。
- 持有本模组 `Mutex` 期间不调宿主；持锁的闭包里不再触发会回到本模组的宿主调用
  （持有服务端表的锁时再 `set_block` 会重入 `block_changed`，递归加锁 panic，R0 实测）。

**方块实体**

- tick 里改了数据（包括移除物品）一定回 `Changed`。
- 实现了 `block_entity_update_tag`；要让客户端重画时标签内容真的变了，并调了 `block_entity_sync`。
- 没有指望客户端取消 `keep()`；动画由服务端数据驱动。
- 一个方块只属于一个方块实体类型。
- 带槽位的方块实体：`block_entity_on_load` 里调了 `gui::menu::on_load`，tick 末尾调了 `gui::menu::grown`（3.12 第 9 条）。
- 对带槽位的方块实体用过 `merge_data` / `replace_data` 之后调了 `gui::menu::reloaded`，且当时菜单是关着的。
- 没有让空闲机器周期性 `block_entity_sync`（每次都是整包，观看者都要重画）。
- 被 `keep()` 的方块实体绘制只画看得见的面（每帧逐顶点花钱）；上千个同屏的画法量过帧时间。
- 大数据放附件（少量 `ByteArray`），没有对大 BE 调 `entity.data()`。
- BE 在 tick 期间被取出世界；tick 中该位置被移除时本次写回会丢弃。

**方块、菜单与资源**

- 非容器模板的方块开菜单：`block_container`（`Rules::container`）+ `use_item_on` 回 `TryWithEmptyHand`
  + `use_without_item` 里 `gui::menu::open`。
- data slot 是 i16：long 拆成 3 个 16 位字；`merge_data` 会清菜单数据槽，位置等走载荷。
- 服务端读方块状态属性用宿主的 `block_state_string` / `state_property`，不缓存状态 id，不手拆状态串。
- 模型 `elements` 是 0..16；`shapes` / `collision_shapes` 是 0..1，每态最多 16 盒。
- `draw.cube` 的 `from`/`to` 是 0..16 的纹素。
- 每个物品有 `assets/<ns>/items/<name>.json` 和 `data/<ns>/horizon/item/<name>.json`；物品名用 `item_name` 组件的翻译键。
- 每个内容方块有战利品表（SDK 的模板形状，池级 `condition` 对象）和 `mineable` 标签，否则不掉落、没有镐速。
  模板要求工具的方块（`iron_block`、`stone`）不写 `"requires_tool": false` 就只有用对工具才掉落。
- 模型不满一格的方块 `occludes: false`；BE 画到方块外的放大了 `block_entity_render_bounding_box`。
- 模型 face 的 `texture` 是 `textures` 槽位名；独立模型登记成 `minecraft:block/<name>`。
- 没有依赖 `tintindex` 的着色（已离线预染色）。
- 物品贴图在 GUI 图集能找到的目录里，或已加进 `assets/minecraft/atlases/blocks.json`。
- 不请求不存在的方块键或物品键（会直接崩溃）。
- 屏幕钩子都转给框架（`gui::frame::{draw, click, tooltip, overlay}`，`gui::background`），`Menu` 里拿到的是面板相对坐标；
  自己处理 `event.at` 时记得它是面板相对的（3.11）。
- 菜单用 `gui::menu::open` 打开；打开菜单的那个回调里，它之前没有 `merge_data` / `replace_data` / `data merge`
  （3.12 第 9 条：空容器的菜单会没有容器槽）。
- 带槽位的菜单：用界面点击（控制台的 `click-at`）放一件物品进去、取出来，截图并用 `ui` 读 `slot-300` 起的容器槽，
  确认画了出来且数量对；再关闭重开、重进世界各试一次。控制台 `container` 写入的只证明服务端有它。
  新机器要在「空闲时回 `Unchanged`」的状态下也试重进世界（R0 的燃料槽缺陷就是这一类，见第 6 节）。
- 新菜单（完整版在 `docs/wp03.md` 2.8）：菜单声明的 `slots`、`rules.container` 的槽数、`Menu::slots()` 的长度三者相等；
  控件编号互不重复（1..=2047），文本框的编号不超过 255；每帧列出全部控件，账本每帧都列、数据没到时按默认值画；
  数据槽里没有超过 16 位的数；有文本框的机器在 tick 里调了 `gui::text::drain`。
- 给框架加了新控件：调试菜单 `src/gui/demo.rs` 里有它一个，`tests/wp03.py` 的 `demo` 部分有它的检查。
  实机验收照 `docs/wp03.md` 2.9 写自己的 `tests/wp<编号>.py`。

**同步与载荷**

- `#[derive(PayloadCodec)]` 的类型里没有 `u32`、没有 `ItemStack`。
- 客户端状态在 `LazyLock<Mutex>` 里，不在 `thread_local!`。
- 换世界、退世界时清掉了本子系统的静态量。
- 拆方块的顺序：`block_changed` 只登记，`pre_remove_side_effects` 取物品，下一 tick 兜底掉落；
  每管物品数和每 tick 掉落数有上限。

**流体、能量、事务**

- 流体处理器只经附件读写，能随事务回滚。
- 桶的交互在 `right_click_block` 里两侧都处理。
- MJ 只在自有 `i64` 能力里；`EnergyHandler`（u32）只出现在 FE 边界；零头不推送。
- 需要 `block_energy` 的方块有方块实体。

**库存、过滤器与跨组存储**

- 库存状态只在 BE 物品槽或附件里；能力 handler 的写落在调用方的事务里（能回滚）。
- 一面到不了任何槽时 `ITEMS` 返回 0 个槽，不返回 `None`。
- 只对 `cap.owner() == "the game"` 的 `STORAGE` 调 `page`；对模组提供的 handler 绝不调（会 trap 并停掉整组，3.15）。
- `STORAGE` 的列举读到游标 `None`；`StorageError::Unavailable` 走降级，显式 `Route::Storage` 报错且不提交。
- 移动的两端共用一个 `Rc<RefCell<&mut dyn ServerHost>>`，任何方法都不跨「过滤器调用 / 另一端调用」持有借用。
- 合成查配方只走 `craft_host::for_grid` / `EngineRecipes`；剩余物按传入网格槽序返回，所以传裁剪后的 `Grid` 再映射回物理槽（3.16）。
- `can_craft` 与 `craft` 之间材料变了调 `materials_changed()`，蓝图变了调 `blueprint_changed()`。

**区块与世界**

- 没有调用任何区块加载票据 API。
- 强制区块经 `ChunkLoader` 服务登记；`set_chunk_areas` 经全局注册表代发。
- 游标遇到未加载区块时停下并记下，不丢方块。
- 世界生成走 `StructureType`，`find_generation_point` 是纯函数；没有在 BE `on_load` 里预约方块 tick。
- `entity_tick_pre` 入口先按类型过滤。

**验收脚本**

- 新世界先关刷怪（`gamerule minecraft:spawn_mobs false` 或 `difficulty peaceful`）并固定正午。
- 遇到 “Missing mods” 对话框不要点 “Open Without a Backup”（会永久删掉那些方块），换新世界。
- `setblock` / `fill` 后轮询 `getblock`；截图在下一帧才写，等文件出现；`wait N` 的单位是 tick。
- `tp` 的路径碰碰撞箱会被弹回；玩家要看着方块才能 `interact`（yaw 0 朝南、180 朝北）。
- `interact X Y Z FACE` 和 `break X Y Z` 都会先把视角转到那个面的中心。要精确瞄准：按眼位算 yaw/pitch 后 `look`，
  再 `mouse right click`，前后各等 2 tick（客户端的准星目标是上一帧的；点击在游戏里处理之前就 `tp` 会把它带走）。
  生存模式拆除用 `mouse left down` → `wait` → `up`。玩家的眼位、位置、血量在 `state` 里（`status` 没有）。
- 生存模式下落体不能用校验站位的封装（落体中位置一直在变）；`tp` 的落点被挡时静默不动。
- 性能对照要先等区块加载和网格化结束（连量到两次相近再取数），否则刚开世界时量的"空管"比带部件还慢。
- 模组的命中靠服务端的视角时（`bc aim`、`bc wrench`），转视角之后多等几 tick；负载 40 时 3 tick 不够。
- 测试客户端用 `taskset -c 0-3,8-9 python3 -B tests/wpXX.py` 启动，并行的任务各用自己的核：宿主把服务端线程绑在允许集合里
  最快的一个物理核上（本机 CPU 0、1），不带约束的每个实例都选同一个核，而回调预算按墙钟算。
- 只按自己记录的 PID 结束客户端；套接字、二进制、临时目录都带任务名。

## 5. 调试与验收工具

- `tools/hdb`：控制客户端（`raw <命令>`、`command`、`setblock`、`interact`、`screenshot`、`merge-nbt`…），详见 `tools/README.md`。
- `/bc stats`：各维度的管道数、在途物品、每 tick 的半程数与载荷字节、最近/最大耗时。
  `/bc perf <ticks>` 开始采样，`/bc perf` 读报告（均值、p95、最大 MSPT）。
  `/bc inject <pos> <side> <count> <item> [speed‰]`、`/bc probe <pos>`、`/bc trace`、`/bc engine <pos>`、`/bc freeze <pos>`。
- `/bc lag <ticks>`（玩家输入，客户端截获）：调客户端插值的滞后 tick 数，用来试金管的同步。
- 管道的部件（08）：`/bc plug <pos> [<面> <id 或 none>]`、`/bc wire <pos> <角 0-7> <颜色 或 none>`、
  `/bc emit <pos> <面> <颜色> <on 或 off>`、`/bc signal <pos> <面> <0-15>`、`/bc input <pos> <面>`、`/bc aim <pos>`、`/bc wrench <pos>`。
  `bc aim` 说出视线落在哪个部件、最近 4 次点击做了什么（排查装卸和命中先看它）；`bc trace` 末尾有最近 8 次拆管的掉落。
- `tests/wp08.py`：管道部件的实机验收（插件、碰撞、管线、红石、重进、1000 根的帧时间），证据写 `evidence/wp08/`；
  `tests/wp08_states.py`：占用位的形状表与启动时间测量。
- `tests/host.sh`：不需要游戏的全部测试（引擎、管道、模型、烘焙工具、管道部件、GUI 框架；可带套件名只跑一部分）。
  `tests/slice1.py`：切片的实机验收，证据写 `evidence/slice1/`。
  整套运行是一份新记录；`--only perf,gold` 这样的分部运行只替换本部分的检查与图片，命令记录写 `run-<部分>.log`，
  `summary.json` 的 `runs` 记着每部分来自哪次运行。
- `tests/wp03.py`：GUI 框架和斯特林菜单的实机验收，7 个部分（`fuel,regress,help,scale,edge,demo,persist`），
  证据写 `evidence/wp03/`；`--only` 的用法同上。后面各包的 GUI 验收照它写（`docs/wp03.md` 2.9）。
- 客户端侧没有日志（`messages()` 只在服务端）：客户端的行为靠截图和像素来判断；控制台的 `ui` 能列出模组屏幕上的
  控件和槽位（`slot-300` 起是容器槽，带物品和数量），这是读「客户端到底画了什么」的办法。

## 6. 已知差异、降级与未验证

| 项 | 状态 |
|---|---|
| 所有者账本的头像 | 降级为锁图标（无所有者时是「?」，与 BCCE 一致）；基线是人脸 |
| 帮助账本的展开状态 | **没有基线**（`ui-baseline/bcce` 只有闭合的「?」标签）。标题、行距、黑字、指针下没有控件时的提示、换行，都是照 1.21.1 源码推的（3.11），没有和原版实机对照过 |
| 账本在窗口边缘 | 只有帮助账本限宽、换行、碰到底边上移；机器的账本（所有者、动力）保持尺寸，出了窗口就被裁。`Ledger_Neptune.fitToScreen` 默认 false，上游没有「自动换边」（`docs/wp03.md` 第 4 节） |
| 帮助账本打开指南 | BCCE 没有任何菜单打开指南（只有指南书物品，`ItemGuide.use`）。工作包 03 只留了 `gui::guide::{register, show}`，指南书归 29 包 |
| 菜单背后的世界 | R0 把世界压暗了两三层（面板外平均亮度 19.9，基线 45.4），工作包 03 改成原版 1.21.1 的那一层渐变（37.3）。原版菜单下面还画着物品栏和手，Horizon 的模组屏幕下面不画 |
| 文本框提交的校验 | 1878df8 不告诉模组方块菜单什么时候关（`menu_closed`、`player_container_close` 只对模组用 `open_mod_menu` 开的菜单触发）。改为每条消息到达时校验：令牌是该玩家最新的一次打开、方块仍是本模组的菜单方块、玩家在交互距离 +4 格内、宿主的 `block_entity_viewers` 里有这个玩家 |
| 调试方块 `buildcraftlib:gui_demo` | 只在调试用：不在任何创造栏、没有配方，`/give` 或 `setblock` 才拿得到（`tests/wp03.py` 每次运行都扫一遍声明文件） |
| 活塞停下时的画面 | `tests/slice1.py` 的 `piston: it rests when the power goes` 会偶发不过：撤电后客户端的活塞回到终点有时比检查等的 30 tick 慢（`src/energy/piston.rs` 是 BCCE `ClientPistonAnimation` 的原逻辑，工作包 03 没有改）。工作包 03 收尾时的整套运行 28/29、同一构建重跑该部分 8/8，明细在 `docs/wp03.md` 3.3。检查或动画的修法不在 03 的范围 |
| 没有实机验证的 | `zh_cn` 下的界面（换行和中文经数据槽传只有宿主单测）；鼠标中键（控制套接字发不出）；多人联机（文本提交的校验、打开令牌、账本的选择只在单机跑过）；GUI scale 2 和 3 以外的缩放 |
| 木管「填充」贴图、lapis / daizuli 管的物品 | 未做（没有物品和模型；`kind` 值已占位） |
| 配方 | 未导入：BCCE 的配方依赖 BCCE 自己的齿轮等中间物品，随材料工作包一起导入 |
| 引擎链式供电与朝向 | 按 BCCE 重写了放置和旋转逻辑，只做过构建；没有专门的实测 |
| 展开账本里的文字与图标 | 基线比原色暗约 1%（×252/255），原因未查明；对照用 `within_8` 判定 |
| 燃料槽里的物品不显示 | **已修（工作包 03）**。根因不是 `block_entity_update_tag`（它只合并进 `nbt`，与物品无关）：R0 的 `open_menu` 在打开菜单前用 `merge_data` 写 `Opens` 计数，Horizon 重载方块实体时把物品表裁到最后一个非空槽，空引擎的物品表长度成了 0，服务端就按 **0 个容器槽**打开菜单，之后所有「槽 0」的同步包都被当成玩家快捷栏第 0 格，客户端燃料槽被清空。与 `block_entity_update_tag`、每 tick 回 `Changed` 都无关（实验记录 `evidence/wp03/fuel-slot-experiments.log`：去掉这次写入即好，先写后开与先开后写一样坏；这份记录是由还在的原始记录事后整理的，来历见 `docs/wp03.md` 第 1 节）。规则与做法见 3.12 第 9、10 条；正式验收是 `tests/wp03.py` 的 `fuel` 部分（13 项），结果 `evidence/wp03/fuel-*.png`。`evidence/slice1/` 里 R0 的对照图与 `fuel-slot-*.log` 是修复前的记录 |
| 冷路径预热 | 未做 |
| 管道部件的降级与未验证 | 见 `docs/wp08.md`：占用位粗粒度、线的重走分片、`tick`/`activate`/`mj`/自定义绘制只有编译通过、扳手物品未实机验证 |
| 引擎每 tick 读写 NBT | 未优化（spike 数字 60–115 µs/台） |
| `.horizon-cache` 提供旧内容 | 现象确认（同一 hmod 清缓存前后行为不同），机制未查明；已用「hmod 变则清缓存」规避 |
| 重负载下停组 | 机器繁忙时（load 13 以上）回调会偶发超过 100 ms 墙钟预算而停组，单次回调均值不到 1 ms、不随规模变。08 铺部件时五次、02 搬物品时一次；**对照实验里没有 08 代码的 master 也停过一次**（`tests/slice1.py --only perf`，load 25–31），所以不是某个包的代码造成的。客户端用 `taskset` 换核不能根除。没有缓解手段，只能分片缩小回调；解回溯用 `tools/wasm_chain.py`，见 `docs/wp08.md` |
| 模组提供的 `STORAGE` handler 的 `page` | 模组侧调用会 trap 并停掉整组，**已实测**（3.15）。宿主调 wasm handler 的 `page` 不会 trap、只答 `Err(call_refused())`，是读 `horizon-mod-api-gen/src/wire/host.rs` 的 `fallback` 得出的，没有实机验证 |
| 原生（native）模组的 `STORAGE` handler | 未验证：按 wire 生成规则，native 模组的 handler 到 wasm 模组手里同样是 held proxy，`page` 同样不可用；手边没有 native 模组可测 |
| 双联箱 | 只验证了「两个箱子都由玩家放置且朝向相同」的合并（54 槽、两半同一份内容）；`setblock` 不合并（3.15） |
| 蓝图匹配多个配方时的轮换 | 降级：Horizon 1878df8 的 `level.recipe_for` 只返回引擎的第一个匹配，`select_recipe` 恒为 false、持久化的配方 id 只在等于引擎答案时生效（3.16） |
| 有序配方的转置镜像 | 引擎只做同尺寸的水平镜像，1×2 的火把不接受 2×1 横放（实测，3.16）；BCCE / NeoForge 的转置镜像在 Horizon 上没有 |
