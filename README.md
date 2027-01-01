# BuildCraft Horizon（WASM）

将 BuildCraft Community Edition（1.21.1 NeoForge）移植到 Horizon 26.4.1（提交 `a397cae`，与 AE2、IC2 移植相同）。模组 ID 为 `buildcraft`，一个 WASM 模组沿用上游各命名空间、资源路径与语言键。

## 功能索引

| 工作包 | 内容 |
|---|---|
| 01–06 | 材料、工具、库存事务、菜单和账本、语句、流体与 MJ 能力。内部按微 MJ 计，边界换算 1 MJ = 10 FE |
| 07–13 | 红石、斯特林、内燃、创造和 FE 引擎，物品、流体和动力管网，管线、门、过滤和管道插件 |
| 14–18 | 储罐、泵、矿井、自动工作台、滑槽、蒸馏、换热、油田与泉 |
| 19–23 | 范围和路径标记、区块管理、建筑师台、蓝图资料库、建造者、采石场、填充与替换 |
| 24–25 | 激光供能、组装和加工台、芯片与门部件 |
| 26–28 | 机器人、停靠和任务板、处理器、区域规划与请求 |
| 29–31 | [游戏内指南](docs/guide.md)（指南书、长按 G、机器界面的“?”或 `/bcguide`）、配置、准星提示与兼容替代方案 |

[注册表逐项对账](docs/wp32-coverage.md)列出了缺项和取舍。注册同名内容不保证行为一致。实机回归、界面对照、性能口径及未验证场景见[集成报告](docs/wp32.md)，各包实现边界见 `docs/wpNN.md`。

## 构建和测试

需要 Rust 1.99.1、`rust-src`、`cargo-horizon-mod`、只读 SDK `../vendor/horizon-a397cae`（可设 `BC_SDK_DIR`，缺失时在 IC2 仓库运行 `scripts/prepare-sdk.sh` 准备），以及 `~/Desktop/mc/horizon/` 下的客户端和资源（可设 `BC_HORIZON_HOME`）。

```bash
export CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR="$PWD/target"
./scripts/build.sh wp32
tests/host.sh
python3 -B tools/bcce_source.py
python3 -B tools/registry_audit.py --check
python3 -B tools/coverage_audit.py --check
```

构建脚本将 `horizon-mods/buildcraft.hmod`、`runtime/horizon-wasm-std.wasm` 和启用清单装入 `bc-dev-wp32/`。其他安装目录需将标准库放在客户端旁，并在 `horizon-mods.txt` 加入 `mod.buildcraft:true`。每个任务使用独立目录、套接字和缓存。

本工程实机测试使用 103 调度器，以下命令逐条运行。更改产品后重新构建再用 `--no-build`。各套件会写回对应的 `evidence/` 子目录。

```bash
../bc103/bc103 run --no-build -- python3 -B tests/slice1.py --task wp32
../bc103/bc103 run --no-build -- python3 -B tests/wp03.py --task wp32
../bc103/bc103 run --max 75 --no-build -- python3 -B tests/wp32.py --task wp32 --only chain
../bc103/bc103 run --no-build -- python3 -B tests/wp32.py --task wp32 --only awards
../bc103/bc103 run --no-build -- python3 -B tests/wp32.py --task wp32 --only multi
../bc103/bc103 run --no-build -- python3 -B tests/wp32.py --task wp32 --only perf --scenes engines,item500
python3 -B tools/wp32_perf.py
```

[架构与检查单](ARCHITECTURE.md) · [工作包与验收标准](WORKPACKAGES.md) · [资源导入、控制与界面对照工具](tools/README.md) · [库存接口](docs/wp02.md) · [菜单接口](docs/wp03.md)

## 与 BCCE 的已知差异

- 静态注册覆盖、当前功能差距和新 SDK 实机状态见 [Java 功能补全清单](docs/java-parity.md)。进度 192 项均有对应，仍需逐项核验触发。部分菜单使用简化的所有者图标或提示。
- 机器人爆破板缺少主动任务，处理器硬盘地图仍缺编辑和回写。配置入口、文件作用域和运行读取点见 [配置盘点](docs/configuration-inventory.md)。
- 跨世界后服务端可能保留上一世界的快捷栏位置。首次操作前切换到另一格再切回可重新同步。
- 指南里的“本版状态”逐条说明缺少或不同的功能，来源是 `tools/guide_status.json`。补全功能时请同步删除对应说明。
- JEI、EMI、REI 的 Java 插件依赖各自的配方浏览器。用指南书检索物品、配方和用途，未接入外部查看器的配方树、一键转移或界面避让。
- ProjectE 的 EMC 映射、Create 的流体物品适配依赖外部注册表和能力，本移植不提供这些跨模组交互。
- 养蜂员管道可直接合成。蜂巢蜜可制蜂胶，替代 Forestry 原料。普通物品可以走“物品”和“任意物品”出口，“匹配样本”按物品与组件分流。蜂、树和基因条件读取约定的个体数据，未移植 Forestry 育种、发现册和列表适配。
- 准星提示由 Horizon 绘制，可按住潜行查看详情。未接入 Jade 的设置、所有者、机器人实体、区域规划器和药水效果提示。Sable 的物理属性用于显示质量和详情，不模拟其刚体、碰撞或破坏。
- 使用步骤、数据格式及验收范围见 [WP31](docs/wp31.md)。
