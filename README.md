# BuildCraft Horizon（WASM）

BCCE（BuildCraft Community Edition，1.21.1-neoforge 目标）在 Horizon `1878df8` 上的纯 WASM 重写，模组 id `buildcraft`。
一个模组拥有 BCCE 的全部命名空间，注册名、贴图路径、语言键沿用原版，资源由工具从 BCCE 导入。

当前是 **R0**：地基（构建与运行脚本、控制与对照工具、资源导入、`ARCHITECTURE.md` 的 14 项架构决策与检查单、
`WORKPACKAGES.md` 的 32 个工作包）和第一条纵向切片：红石引擎、斯特林引擎及其界面 → 木质管道（MJ 驱动抽取）→
石质管道 → 箱子。其余内容还没有移植。

## R0 已有内容

| 项 | 内容 |
|---|---|
| 方块 | `buildcraftcore:engine`（`type` 五种 × `facing` 六向，30 态；红石与斯特林有行为，内燃、创造、FE 三种只有方块和物品）、`buildcrafttransport:pipe_holder`（`kind` 40 种 × 6 个连接位，2560 态；38 种有模型，木管「填充」与 lapis、daizuli 两种还没有物品和模型） |
| 物品 | 5 种引擎、38 种管道，中英名称（各 70 个语言键） |
| 界面 | 斯特林引擎菜单：面板、燃料槽、动力与所有者两个账本、帮助账本；工作包 03 起写在所有菜单共用的 GUI 框架上 |
| 能力 | MJ：自有 `i64` 微 MJ 能力 `buildcraft:mj`（1 MJ = 10 FE = 10 EU，只在边界换算） |
| 行为 | 引擎模拟（活塞、热量五个阶段、朝向）；每维度一个管理器推进管道里的物品，每 tick 给每个玩家一包载荷，客户端按到达时刻插值绘制；在途物品存维度附件 |
| 调试 | `/bc stats`、`/bc perf [ticks]`、`/bc inject <pos> <side> <count> <item> [speed‰]`、`/bc probe <pos>`、`/bc trace`、`/bc engine <pos>`、`/bc freeze <pos>`；客户端 `/bc lag <ticks>` |

没有配方（BCCE 的配方依赖它自己的齿轮等中间物品，随材料工作包一起导入）。

## 目录

| 路径 | 内容 |
|---|---|
| `src/lib.rs`、`src/commands.rs`、`src/util.rs`、`src/mj.rs` | 入口、`/bc` 命令、工具、MJ 单位 |
| `src/energy/` | 引擎：模拟、活塞动画、运动件绘制、方块实体与注册 |
| `src/transport/` | 物品管道：推进、路由、载荷、世界读写与存档、客户端插值、管理器；`plug/` 是管道的部件（08）：插件框架、命中、绘制、管线 |
| `src/gui/` | 所有菜单共用的 GUI 框架：位置系统、按钮、槽位规则、幽灵槽、记录槽、滚动条、文本框、悬停提示、帮助与账本；斯特林菜单；每种控件各一个的调试菜单。写菜单见 `docs/wp03.md` 第 2 节 |
| `src/inventory/` | 库存、事务、过滤器与工作台合成的公用代码；调试方块与 `bc inv`。用法见 `docs/wp02.md` 第 1 节 |
| `src/models/` | BC8 变量模型的表达式解释器与求值（只进宿主工具，不进 hmod） |
| `scripts/` | `env.sh`、`build.sh`、`run.sh` |
| `tools/` | `hdb`、`ui-compare`、`bake_bcmodels`、`import_resources.py`、`import-bcce`、`import-slice1`、`import-wp03`、`import-wp08`、`wasm_chain.py`（见 `tools/README.md`） |
| `tests/` | `host.sh`（宿主测试）、`slice1.py`（切片的实机验收）、`wp02.py`（库存与事务的实机验收）、`wp03.py`（GUI 框架的实机验收）、`wp08.py`（管道部件的实机验收）、`wp08_states.py`（占用位测量） |
| `assets/`、`data/` | 模组的资源与声明：导入的记在 `.bc-import-manifest.json`，生成的记在 `.bc-generated.json` |
| `evidence/slice1/` | 验收的截图、对比图、原始数字与日志 |
| `evidence/wp03/`、`docs/wp03.md` | 工作包 03（GUI 控件库）的验收证据与交付文档 |

新代码放哪、每个子系统怎么定，见 `ARCHITECTURE.md`；剩余内容的 32 个工作包见 `WORKPACKAGES.md`。

## 构建

前提：Horizon 客户端与资源在 `~/Desktop/mc/horizon/`（`horizon-client`、`resources/`；`BC_HORIZON_HOME` 可改）；
Horizon `1878df8` 的源码在工程旁的 `vendor/horizon-1878df8`（共享只读；`BC_SDK_DIR` 可改）；
`cargo-horizon-mod` 与 Rust 1.99.1（含 `rust-src`）。

```bash
./scripts/build.sh R0        # 或别的工作名：产出装进 ~/Desktop/mc/horizon/bc-dev-<工作名>/
```

产物在 `~/Desktop/mc/horizon/bc-dev-R0/`：`horizon-mods/buildcraft.hmod`、`runtime/horizon-wasm-std.wasm`、
客户端副本 `runtime/horizon-client-bc-R0`、`horizon-mods.txt`（`mod.buildcraft:true`）。
机器空闲时首次约 5–6 分钟（编 SDK），之后 5–12 秒。
共享的 vendor 从不被写入：脚本在 `.build-sdk/` 用硬链接铺一份私有 SDK 树，再把工程拷进它的暂存目录。
几个任务并行时各用自己的 `CARGO_TARGET_DIR`（默认 `target/<工作名>`），`CARGO_BUILD_JOBS` 默认 6。
hmod 变化时脚本会删掉该游戏目录的 `.horizon-cache`（客户端的导出缓存曾在新包装上后继续提供旧内容），
所以**构建前先结束自己的客户端**。

要装进别的游戏目录：把 `buildcraft.hmod` 放进它的 `horizon-mods/`，`horizon-wasm-std.wasm` 放在
`horizon-client` 旁边，在 `horizon-mods.txt` 里加一行 `mod.buildcraft:true`（任务目录就是这样装的，别的目录没有单独试过）。

## 运行

```bash
./scripts/run.sh R0          # 真实显示器上的 960x540 窗口；BC_WIDTH、BC_HEIGHT 改窗口，BC_RENDER_DISTANCE 改视距
tools/hdb ready              # 控制套接字 control/bc-R0.sock；子命令见 tools/README.md
```

每个任务有自己的游戏目录、客户端副本（`horizon-client-bc-<任务名>`）和控制套接字（`bc-<任务名>.sock`），
并行的任务互不共用；结束客户端只按自己记下的进程号，不要用 `pkill -f` 或 `killall`。

## 测试

```bash
tests/host.sh                # 不需要游戏：引擎、管道、模型、烘焙工具、GUI 框架
tests/host.sh gui            # 只跑 GUI 框架的 21 项
./scripts/build.sh R0 && python3 -B tests/slice1.py        # 切片的实机验收（1280x720、GUI scale 2）
python3 -B tests/slice1.py --only perf,gold               # 只重跑点名的部分，其余证据不动
python3 -B tests/wp03.py --task wp03                      # GUI 框架与斯特林菜单的实机验收（自己构建；92 项，约 4 分钟）
./scripts/build.sh wp08 && python3 -B tests/wp08.py       # 管道部件的实机验收（960x540），同样可以 --only 分部
```

`slice1.py` 自己启动并结束客户端，每个部分用一个新世界，结束后删掉；截图、对比图、原始数字和每条控制命令
写进 `evidence/slice1/`，有检查不过时退出码为 1。整套约 4–5 分钟（机器空闲时）。
**性能数字只在机器空闲时作数**：别的任务把负载推高时 mspt 和帧时间成倍变长，记数字前先看 `uptime`。
`wp03.py` 的用法相同（任务名换成自己的，`--only` 的部分见它开头的说明），证据写 `evidence/wp03/`。

## R0 的验收结果

`tests/slice1.py` 共 29 项检查。全部检查与原始数字在 `evidence/slice1/summary.json`，每条控制命令与回复在 `run*.log`。
下表的非性能部分取自最终代码在 15:10–15:16 的整套运行。

| 部分 | 结果 | 证据 |
|---|---|---|
| GUI 对照 | 空态面板的不透明像素精确匹配 **1.0000**。动力账本展开态：面板 `within_8` **0.9948**，账本 `within_8` **0.9869**（精确 0.9136） | `engine-stone-empty-compare.png`、`engine-stone-active-compare.png`、`*-diff.png`、`*.json` |
| 引擎 | 红石引擎的物品放置后朝上、旁边放下木管后转向、贴着管道放置即朝向；有红石信号时泵动、撤掉后走完当前行程停下；热量 30、100、150、200、225 °C 依次是 blue、green、yellow、red、overheat | `engine-piston-strip.png` |
| 管道 | 斯特林引擎 → 木质管道 → 三根石质管道 → 箱子：32 件圆石约 42 秒送到，途中 26 次采样不多不少、无掉落 | `pipe-travel-strip.png` |
| 保存 | 退出客户端时在管道里的 8 块铁锭，重进后仍在并送达 | — |
| 性能 | 500 根管道建成、1000 件物品在途且无掉落；金管环建成、200 件循环且不丢不落地。数字见下表 | `perf-500-pipes.png`、`gold-travel-strip.png` |

| 场景 | 服务端 mspt（均值 / p95 / 最大） | 管道回调 | 客户端帧（p50 / p95 / 最大） | fps |
|---|---|---|---|---|
| 500 根石质管道（25 个 20 管的环）+ 1000 件在途物品 | 5.11 / 8.58 / 10.03 ms | 1935 µs 每 tick | 5.36 / 6.89 / 8.82 ms | 180 |
| 只有这 500 根空管 | — | — | p95 5.08 ms | 517 |
| 32 根金管组成的环 + 200 件物品（速度 250‰） | 3.75 / — / 7.11 ms | 579 µs 每 tick | 2.93 / 4.57 / 6.71 ms | 323 |
| 只有金管的环 | — | — | p95 1.79 ms | 810 |

金管的结论（spike-01 的未决项）：每 tick 100 个半程、载荷约 8.3 KiB，每 tick 一包的同步方案在金管速度下量得上、跟得上，
物品不丢不落地。

这些数字取自机器空闲时的一次整套运行（14:02–14:06，输出在 `evidence/slice1/run-idle-1406.log`）。
当天下午机器被别的任务占到 load 27–48，之后没有再取到干净的数字：最终代码的记录
（`evidence/slice1/summary.json`，15:10–15:20）是 **27 项通过、2 项不过**，不过的是 `perf` 与 `gold` 的两项数字门槛
（mspt 23–32、帧 p95 39–91 ms）。`summary.json` 的 `runs` 记着每部分来自哪一次运行；
机器空闲后跑 `python3 -B tests/slice1.py --only perf,gold` 就把这两项换成干净的记录。

宿主测试：`tests/host.sh` 的引擎 14 项、管道 18 项、模型 11 项通过；烘焙工具写出 5 个引擎外壳模型和门的 240 个状态。

## 工作包 03：GUI 控件库

`src/gui/` 现在是所有菜单共用的框架。**怎么写一个新菜单、每个控件的接口、提交前的检查单都在 `docs/wp03.md` 第 2 节**；
结果、与 BCCE 的差异、没有验证的也在那里。`tests/wp03.py` 的 92 项检查全过，证据在 `evidence/wp03/`：

| 项 | 结果 |
|---|---|
| 燃料槽里的物品不显示（R0 的缺陷） | 已修。根因是打开菜单前的 NBT 重载把空容器的物品表裁成长度 0，服务端因此按 0 个容器槽开菜单。界面点击放 1 个、2 个、3 个，取出、放回，槽里的数量每次都对；烧掉一个后变 2；关闭重开逐像素相同；存盘重进后仍在（13 项） |
| 斯特林界面回归 | 空态面板精确匹配 **1.0000**。燃料槽有煤、动力账本展开：面板 `within_8` **0.9997**（R0 0.9948），动力账本 **0.9928**（R0 0.9869） |
| 控件 | 按钮九种图集样式、图像按钮、原版样式按钮、开关与单选；宿主槽位的规则（输出、固定）；幽灵槽；记录槽；滚动条两种；文本框；悬停提示；帮助；账本三类；量条、储罐。调试菜单 `buildcraftlib:gui_demo` 逐个验证了绘制、点击、悬停、滚动、输入（42 项），它不在创造栏里 |
| GUI scale 2 与 3 | 同一组面板坐标在两种缩放下点中同一个控件（15 项） |
| 账本在窗口边缘 | **只有帮助账本**限宽、换行、碰到底边上移；机器的账本保持尺寸（BCCE 就是这样，没有「自动换边」） |
| 帮助账本 | 闭合与展开的尺寸、指针下控件的描边与说明、黑字与换行（8 项）。展开态没有基线截图，是照源码推的 |
| 打开指南书 | 只留了接口（`gui::guide`），指南书归工作包 29 |
| R0 切片回归 `tests/slice1.py` | 收尾时整套 28 项通过、1 项不过，同一构建重跑那一部分 8 项全过。不过的是 `piston: it rests when the power goes`，原因是检查只等 30 tick，而客户端活塞最多要 69 tick 才静止（BCCE 的动画逻辑，`docs/wp03.md` 3.3）；合并时检查改为先多等 90 tick |

宿主测试加了 GUI 框架的 21 项（`tests/host.sh gui`）。

## 08 追加：管道的部件

- `buildcrafttransport:pipe_holder` 多了 `plug`、`wire` 两个布尔（共 10240 态）和方块实体里的部件：每个面一个插件、
  每个角一根线。第一个插件是管塞（`plug_blocker`，BCCE 的 `PluggableBlocker`）；管线 `wire/<颜色>` 16 种。
  插件框架的接口说明、最小示例和给 12、13、26 包的话都在 `docs/wp08.md` 的「怎么加一个新插件」。
- 行为：六面装卸、按部件命中与线框、扳手或徒手只拆命中的一件、插件挡住连接、拆整根管掉落全部部件；
  管线沿管道连通、同色成一个系统、有红石读写接口；重进世界状态一致。
- 管子进了 `mineable/pickaxe`，并声明 `requires_tool: false`：徒手拆也掉落（BCCE 的管子不要求工具）。
- 调试：`/bc plug`、`/bc wire`、`/bc emit`、`/bc signal`、`/bc input`、`/bc aim`、`/bc wrench`。
- `tests/wp08.py` 的 42 项检查、`tests/host.sh plug` 的 14 项通过；证据在 `evidence/wp08/`。
  占用位为什么放方块实体：`ARCHITECTURE.md` 3.2 与 `evidence/wp08/occupancy-*`。
- 导入顺序：`tools/import-slice1` 之后必须再跑 `tools/import-wp08`。

## 已知差异、降级与未验证

与 BCCE 相比，R0 交付时留着这些（详见 `ARCHITECTURE.md` 第 6 节）：

- 燃料槽里的物品不显示（R0 的缺陷）已由工作包 03 修好：根因是打开菜单前的 NBT 重载把空容器的物品表裁成长度 0，
  服务端因此按 0 个容器槽开菜单（`ARCHITECTURE.md` 3.12 第 9 条）。R0 留在 `evidence/slice1/` 里的展开态对照图
  仍是修复前的（基线的槽中有煤、Horizon 是空的）；工作包 03 的数字见 `docs/wp03.md`。
- 所有者账本的头像画成锁图标（基线是人脸）：1878df8 的 `draw.entity` 画不出玩家头。
- 基线把展开账本里的文字和图标画得比原色暗约 1%，原因没有查到；账本用 `within_8` 判定。
- 账本在窗口边缘不换边：BCCE 只有帮助账本迁就窗口，机器的账本出了窗口就被裁。
- 帮助账本的展开状态没有基线截图，排版照源码推，没有和原版实机对照过。
- 木管「填充」贴图、lapis 与 daizuli 管的物品没有做；门、伪装、透镜与流体、动力管道都还没有行为。
  插件只有管塞，管线（16 色）已可用，见上面的「08 追加：管道的部件」。
- 内燃、创造、FE 引擎只有方块和物品；引擎链式供电与朝向逻辑只做了构建，没有专门实测；引擎每 tick 读写 NBT 没有优化。
- 冷路径预热没有做。普通回调约有 100 ms 预算，机器被别的任务占满时会误触发，整个组被停用，重启客户端恢复。
  08 在成千条命令铺部件时实测到五次（load 13 以上；单次回调均值不到 1 ms，换核启动后仍有一次，没有解决），
  见 `docs/wp08.md`「停组的五次」。测试客户端请用 `taskset -c 0-3,8-9` 启动（`tools/README.md`）。
- 没有验证的：多人联机下的载荷同步和菜单文本提交（只在单机实机跑过）、`zh_cn` 下的界面、鼠标中键、生存模式的合成。
  GUI scale 3 下的模组菜单已由工作包 03 验证。

## 文档

- `ARCHITECTURE.md`：工程布局、14 项架构决策（把 `spikes/*/NOTES.md` 的结论落成规则）、提交前的检查单。
- `WORKPACKAGES.md`：32 个工作包的上游边界、依赖、验收方式与派包顺序。
- `tools/README.md`：构建、运行、`hdb`、`ui-compare`、资源导入的用法与实机经验。
- `docs/wp02.md`：工作包 02（库存、事务与过滤器）的交付文档：机器怎么声明库存、推送抽取、用过滤器。
- `docs/wp03.md`：工作包 03（GUI 控件库）的交付文档：怎么用这套框架写一个新菜单、验收结果、差异与降级。
- `docs/wp08.md`：管道多部件框架（08）的交付文档：结论、怎么加一个新插件、验收数字、差异与未验证。
- 工程根 `AGENTS.md`、`docs/`（`SPIKE-COMMON.md`、`PLAN.md`、`WP-COMMON.md`）：Horizon 文档索引、通用约定与进度。

## 与 BCCE 的已知差异

- JEI、EMI、REI 的 Java 插件依赖各自的配方浏览器。用指南书检索物品、配方和用途，未接入外部查看器的配方树、一键转移或界面避让。
- ProjectE 的 EMC 映射、Create 的流体物品适配依赖外部注册表和能力，本移植不提供这些跨模组交互。
- 养蜂员管道可直接合成。蜂巢蜜可制蜂胶，替代 Forestry 原料。普通物品可以走“物品”和“任意物品”出口，“匹配样本”按物品与组件分流。蜂、树和基因条件读取约定的个体数据，未移植 Forestry 育种、发现册和列表适配。
- 准星提示由 Horizon 绘制，可按住潜行查看详情。未接入 Jade 的设置、所有者、机器人实体、区域规划器和药水效果提示。Sable 的物理属性用于显示质量和详情，不模拟其刚体、碰撞或破坏。
- 使用步骤、数据格式及验收范围见 [WP31](docs/wp31.md)。
