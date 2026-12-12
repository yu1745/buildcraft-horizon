# 工具

所有脚本都从工程根运行。**每个任务用自己的游戏目录** `~/Desktop/mc/horizon/bc-dev-<任务名>/`，
里面的客户端副本叫 `runtime/horizon-client-bc-<任务名>`、控制套接字叫 `control/bc-<任务名>.sock`：
并行的任务互不共用，结束进程只按自己记下的 PID（`tests/slice1.py` 把它写进 `evidence/slice1/client.pid`，
`tests/wp03.py` 写进 `evidence/wp03/client.pid`），不要用 `pkill -f` / `killall`。

## 构建、运行、测试

```bash
./scripts/build.sh R0          # 构建 buildcraft.hmod 与 horizon-wasm-std.wasm，装进任务的游戏目录
./scripts/run.sh R0            # 启动客户端（默认 960x540；BC_WIDTH/BC_HEIGHT 改窗口，BC_RENDER_DISTANCE 改视距）
tests/host.sh                  # 不需要游戏的测试：引擎、管道、模型、烘焙工具
tests/slice1.py                # 切片的实机验收（自己启动并结束客户端，1280x720）
python3 -B tests/wp03.py       # GUI 框架与斯特林菜单的实机验收（任务名取 --task，默认 wp03；自己构建并启动客户端）
```

`build.sh` 可设 `CARGO_TARGET_DIR`（默认 `target/<任务名>`）、`CARGO_BUILD_JOBS`（默认 6）、
`RUSTUP_TOOLCHAIN`（默认 1.99.1）、`BC_HORIZON_HOME`（默认 `~/Desktop/mc/horizon`，读客户端与资源）、
`BC_SDK_DIR`（默认工程旁的 `vendor/horizon-1878df8`）。hmod 变化时脚本会删掉游戏目录的 `.horizon-cache`，
所以**构建前先结束自己的客户端**。`host.sh` 可带 `engine|transport|models|bake|gui` 只跑一部分，
产物在 `.build-test/`（`BC_TEST_DIR` 可改）。

`tests/slice1.py --only perf,gold` 只重跑点名的部分（`gui,engines,pipes,perf,gold`）：本部分的检查与图片
替换 `evidence/slice1/summary.json` 里原有的，其它部分原样保留，命令记录写 `run-<部分>.log`。
性能数字只在机器空闲时作数：别的任务把负载推高时 mspt 和帧时间成倍变长（`ARCHITECTURE.md` 3.13），
记数字前先看 `uptime`，忙时跑出的数字用分部重跑覆盖掉。
`tests/wp03.py --task wp<编号> [--only fuel,regress,help,scale,edge,demo,persist]` 的用法一样，证据写
`evidence/wp03/`，共 92 项、约 4 分钟。它先跑 `./scripts/build.sh <任务名>`，所以**跑之前先结束这个任务的客户端**。
后面各包的 GUI 验收照它写（`docs/wp03.md` 2.9）。机器负载很高时宿主会停用模组组（`ARCHITECTURE.md` 3.13；
工作包 03 遇到的是 load 37–38，`client.log` 里有 `stopped its group`），这时检查会莫名其妙地失败，等负载降下来再跑。

## hdb：控制客户端

```bash
tools/hdb [--task 任务名] [--socket 路径] [--timeout 秒] <子命令>
tools/hdb ready | loaded | raw <控制命令> | command <聊天或原版命令>
tools/hdb setblock X Y Z "<方块状态>"
tools/hdb get-nbt X Y Z
tools/hdb merge-nbt X Y Z "<snbt>"
tools/hdb give <物品> [数量]
tools/hdb interact X Y Z [面]
tools/hdb screenshot <绝对路径>
tools/hdb click X Y
tools/hdb click-screen X Y [--right]
tools/hdb wait-for loaded --timeout 300
tools/hdb wait-log <日志> <正则>
```

`--timeout` 要放在子命令前面。任务名默认取环境变量 `BC_TASK`，否则 `R0`。`raw` 之后的词原样组成一条控制命令
（协议本身不做引号解析，带空格的参数直接写）。Python 里用 `tools/hdb.py` 的 `Hdb(control_socket(task))`，
`request(命令, 超时)` 返回解析后的 JSON。

验收脚本最常用的控制命令（完整列表见 Horizon 源码 `crates/horizon-client/src/bin/horizon-ctl/commands.rs`）：

| 用途 | 命令 | 要注意 |
|---|---|---|
| 世界 | `open <名字> <种子> creative`、`save`、`quit`、`worlds`、`world-delete <目录> --confirm` | `open` 要在标题屏；存档按命名空间记「模组」，模组集变了会弹 “Missing mods”，**不要点 `open-without-a-backup`**（会删掉模组方块），换新世界 |
| 回标题屏 | `close`、`pause`、`click-button Save and Quit to Title` | 之后才能 `open` 别的世界或删世界 |
| 位置与视角 | `tp X Y Z`、`look YAW PITCH`、`camera pose X Y Z YAW PITCH`、`camera off` | yaw 0 朝南(+z)、90 朝西、180 朝北；pitch 正数朝下；`tp` 的落点碰碰撞箱会被弹回 |
| 方块 | `setblock X Y Z <状态>`、`fill …`、`getblock X Y Z`、`blocks` | 控制台的 `setblock` 不走 `state_for_placement`；管道靠下一 tick 重连，放完要轮询 `getblock` |
| 物品放置 | `give <物品> [数量]`、`place X Y Z --item <物品>` | `place` 只在相机看得见可点击的面时生效：站到目标旁边低头看地面 |
| 容器 | `container X Y Z [物品 数量]` | 读槽位列表，或往里加物品（一次可以超过 64） |
| 交互 | `interact X Y Z north --hold 0.3` | 开模组菜单必须用它，并且玩家要看着方块；`raw use` 不行 |
| 界面 | `click-at X Y [right]`、`scroll-at X Y 格数`、`drag-at X1 Y1 X2 Y2`、`click-slot N`、`ui`、`menu`、`status` | `click-at` 的坐标是窗口的 GUI 逻辑像素（scale 2、1280×720 时即 640×360 的坐标）；`click-gui` 不触发模组的 `screen_click`。`click-slot N` 按玩家背包编号（0 起是快捷栏），不是菜单的槽位号。`scroll-at` 的格数是 0 时只把指针放到那里（悬停）；`drag-at` 从一点按住拖到另一点（拖滚动条） |
| 模组菜单里的槽 | `ui` | 回的控件里 `slot-300` 起是模组菜单的容器槽，各带 `stack`：这是读「客户端到底画了什么」的办法，服务端的 `container` 只说明服务端有它 |
| 键盘 | `key <键> down`、`key <键> up`、`key <键> tap`、`type <文字>` | Shift 按住再 `click-at` 就是 Shift 点击；点进文本框后 `type`，`key enter tap` 提交。中键发不出 |
| 截图 | `screenshot <绝对路径>` | 文件在下一帧才写，要等它出现 |
| 时间 | `wait <tick>` | 单位是 tick（每秒 20 个） |
| 设置 | `options-set <键> <值>`、`options-get <键>` | 截图前：`tutorialStep none`；量帧时间：`enableVsync false`、`maxFps 260`、`inactivityFpsLimit none` |
| 帧时间 | `bench <秒> raw`、`stats` | 回 `frame_ms` 数组和 p50/p95/p99/max、`cpu`、`gpu`、`avg_fps` |
| 聊天 | `command <原版命令>` | 回 `chat` 行；负坐标要用 `~` 相对的写法 |

实机验收的几条经验：新世界先 `gamerule doMobSpawning false` 并 `time 6000`；玩家站的平台由 `fill` 铺出来，
每换世界出生点不同；`status` 的 `server` 在标题屏是 `null`；机器忙时一条命令往返 2–5 tick。

## ui-compare：GUI 与基线对照

```bash
B=../ui-baseline/bcce/engine_stone
tools/ui-compare $B/empty-window.png 截图.png 对比图.png \
    --baseline-screen $B --current-body 232 97 176 166 --extents 22 5 24 0 \
    --mask assets/buildcraftenergy/textures/gui/steam_engine_gui.png \
    --rect 0 0 175 166 --metrics 数字.json --diff 差异图.png
```

基线是 1280×720、GUI scale 2。`--baseline-screen` 从基线目录的 `screen.json` 读面板位置；`--body X Y W H`
可以手动给（GUI 单位）。`--current-body` 是 Horizon 截图里面板的位置，不给就按居中算。
`--extents 左 上 右 下` 把面板周围的账本一起截进并排图；数字也在「面板 + 外延」上量，所以
`--rect`（面板相对、GUI 单位）可以越过面板去量账本（例如动力账本 `--rect 176 34 124 97`）。
每个 `--rect` 给出 `pixel_match`（RGB 完全相同的比例）和 `within_8`（每通道差不超过 8 的比例）；
`--mask` 只统计面板贴图上不透明的像素（`贴图@X Y W H` 可以指定贴图里的区域），排除槽位里的物品。
`--diff` 是放大 8 倍的差异图。基线把展开账本里的文字和图标画得比原色暗约 1%，所以展开的账本看 `within_8`，
未染色的面板看 `--mask` 的精确匹配率。
面板匹配率的门槛是 97%（见 `WORKPACKAGES.md`）。Horizon 游戏目录 `options.txt` 的 `guiScale` 必须是 2，
`0`（自动）时原生生模组菜单按缩放 3 布局，面板不在基线的位置上。
GUI scale 3 下没有基线可比，只验了「同一组面板坐标点中同一个控件」（`tests/wp03.py` 的 `scale` 部分）。

## bake_bcmodels：离线烘焙 BC8 变量模型

```bash
tools/bake_bcmodels 输出目录 buildcraftcore engine     # 或 gate、all
```

把 `tools/bake_bcmodels.rs` 编译到 `.build-test/` 后运行：`engine` 写 5 种引擎的外壳模型（各 6 个朝向的 blockstate），
`gate` 写门的 240 个状态，都在 `输出目录/assets/<命名空间>/` 下。模型引用的贴图名是
`<命名空间>:block/engine/<名字>`，由调用它的导入步骤拷贝贴图或改写成 BCCE 的贴图名
（`tools/import-slice1` 对引擎外壳就是这么做的）。新的变量模型在 `tests/models.rs` 里加 `bake_*` 函数，
并给 `tools/bake_bcmodels.rs` 加一个选择项。

## 资源导入

```bash
tools/import-bcce [--output 目录] [--force] [--language LOCALE]... <选择参数>...
tools/import-slice1 [--output 目录] [--force]
tools/import-wp03 [--output 目录] [--force]
python3 tools/import_resources.py --source … --output … <选择参数>...
python3 tools/bcce_source.py            # 物化 BCCE 的有效源码树，打印它的路径
```

- `tools/bcce_source.py` 用 `reference/bcce/scripts` 的 materializer 把 BCCE 的分层源码（共享、1.21.X、NeoForge 平台、
  1.21.1 叠加层）物化到 `.build-bcce-src/`，不改参考克隆。读 Java 源码或导入资源都以它为准。
- `tools/import_resources.py` 是通用导入器：把 BCCE 1.21.1 的资源与数据文件转成 Horizon 的
  （模型、贴图、blockstate、`items/*.json`、lang、配方、标签、战利品表）。不给选择参数时全部可转换的文件都导入；
  给了就只导入点名的以及它们引用到的模型和贴图：
  `--item`、`--block`、`--model`、`--texture`（`ID` 或 `路径`）、`--include`（转换后的相对路径）、
  `--lang-key`、`--language`、`--drop-property`、`--tag-member 注册表=ID`。
  导入报告写到输出目录的 `import-report.json`（`--report` 可另写一份）；清单 `.bc-import-manifest.json`
  记录每个文件来自哪里，`.bc-import.lock` 防止并发导入。已存在而不是本导入器写的文件不会覆盖，除非 `--force`。
- `tools/import-bcce` 是它的包装：先物化源码树，再把 `zh_cn` 从 BCCE-team/Localizations 取到
  `.build-localizations/`（提交钉在 `ui-baseline/bcce/localizations-commit.txt`），然后调用导入器。
- `tools/import-slice1` 是切片的导入步骤：列出需要的模型、贴图和语言键（只有两种语言都有的键才导入），
  调 `import-bcce`，再用 `tools/bake_bcmodels` 烘焙引擎外壳、用 `tools/slice1_assets.py` 生成没有 BCCE 文件可对应的声明：
  `buildcraftcore:engine` 方块与 30 态 blockstate、`pipe_holder` 方块（形状表）与 multipart 模型（按 BCCE 的
  四边形算法算出的中心与臂，含镜像贴图副本）、管道物品、战利品表、斯特林菜单、创造栏、标签，
  以及把 `textures/blocks`、`textures/pipes` 加进原版方块图集的 `assets/minecraft/atlases/blocks.json`。
  生成的文件记在 `.bc-generated.json`，下次导入会删掉不再生成的文件。
- `tools/import-wp03` 是工作包 03 的导入步骤，先物化源码树再跑 `tools/wp03_assets.py`：拷贝 BCCE 的两张图
  `buildcraftlib:gui/buttons`（按钮图集）和 `buildcraftcore:gui/list_new`（列表的图像按钮），并生成调试方块
  `buildcraftlib:gui_demo`（面板贴图、blockstate、模型、方块/物品/菜单声明、战利品表；不在任何创造栏、没有配方）。
  它不加语言键、不写创造栏。生成的文件记在 `.bc-generated-wp03.json`。

工作包为自己的资源加 `tools/import-wp<编号>`：写好自己的选择参数，**语言键只追加**。
