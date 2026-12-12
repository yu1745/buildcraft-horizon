# WP01 注册表对账

由 `python3 -B tools/registry_audit.py` 生成，**不要手改**；`--check` 用来核对已提交的这份与脚本的结果一致。
机器可读的一份在 `docs/wp01-registry.json`。基线是 BCCE `00392f77` 的 1.21.1-neoforge 目标（`tools/bcce_source.py` 物化）；「现在」一列取自本移植当次运行时的 `data/` 与 `assets/`。

已有的 id 不得改名或重排；新内容只追加。

## 数字

| 注册表 | BCCE 的项数 | 本移植已有 |
|---|---|---|
| 物品 | 186 | 60 |
| 方块 | 66 | 2 |
| 创造栏 | 6 | 3 |
| 配方 | 325 | 0 |
| 战利品表 | 32 | 1 |
| 方块/物品标签 | 16 | 1 |

- `block_entity_type`：BCCE 36 项（方块实体类型、菜单等，见文末）。
- `creative_mode_tab`：BCCE 6 项（方块实体类型、菜单等，见文末）。
- `entity_type`：BCCE 1 项（方块实体类型、菜单等，见文末）。
- `fluid`：BCCE 62 项（方块实体类型、菜单等，见文末）。
- `fluid_type`：BCCE 30 项（方块实体类型、菜单等，见文末）。
- `menu`：BCCE 29 项（方块实体类型、菜单等，见文末）。
- `recipe_serializer`：BCCE 10 项（方块实体类型、菜单等，见文末）。
- `recipe_type`：BCCE 1 项（方块实体类型、菜单等，见文末）。
- `worldgen/feature`：BCCE 1 项（方块实体类型、菜单等，见文末）。
- `neoforge:biome_modifier_serializers`：BCCE 1 项（方块实体类型、菜单等，见文末）。
- `neoforge:ingredient_types`：BCCE 1 项（方块实体类型、菜单等，见文末）。

## 管型（`pipe_holder` 的 `kind`）

BCCE 登记 46 种管型（`BCTransportPipes.preInit` 的顺序），本移植的 `kind` 值表有 40 种。
值表已在 R0 定死；缺的只能追加在末尾（已有的值不改名、不重排）。

- 缺：`buildcrafttransport:wood_fe`、`buildcrafttransport:stone_fe`、`buildcrafttransport:cobblestone_fe`、`buildcrafttransport:quartz_fe`、`buildcrafttransport:gold_fe`、`buildcrafttransport:sandstone_fe`。
- 多出（BCCE 没有）：无。
- 共有的部分顺序与 BCCE 相同。

本移植自己的、BCCE 没有的 id（调试用，不在任何创造栏里）：`buildcraftlib:gui_demo`、`buildcraftlib:inv_test`。

## 按工作包

| 工作包 | 物品（已有/总数） | 方块（已有/总数） |
|---|---|---|
| R0 | 5/5 | 2/2 |
| 01 | — | — |
| 05 | — | — |
| 06 | — | — |
| 08 | 17/17 | — |
| 09 | 18/15 | — |
| 10 | 12/11 | — |
| 11 | 18/12 | — |
| 12 | — | — |
| 13 | — | — |
| 14 | — | — |
| 15 | — | — |
| 16 | — | — |
| 17 | — | — |
| 18 | — | — |
| 19 | — | — |
| 20 | — | — |
| 21 | — | — |
| 22 | — | — |
| 23 | — | — |
| 24 | — | — |
| 25 | — | — |
| 26 | — | — |
| 27 | — | — |
| 28 | — | — |
| 29 | — | — |
| 31 | — | — |

## 物品清单

| id | 归属 | 现在 | 备注 |
|---|---|---|---|
| `buildcraftbuilders:blueprint` | 20 | 无 |  |
| `buildcraftbuilders:template` | 20 | 无 |  |
| `buildcraftbuilders:schematic_single` | 20 | 无 |  |
| `buildcraftbuilders:filler_planner` | 23 | 无 |  |
| `buildcraftbuilders:filler` | 23 | 无 |  |
| `buildcraftbuilders:builder` | 21 | 无 |  |
| `buildcraftbuilders:architect` | 20 | 无 |  |
| `buildcraftbuilders:library` | 20 | 无 |  |
| `buildcraftbuilders:replacer` | 23 | 无 |  |
| `buildcraftbuilders:marker_construction` | 22 | 无 |  |
| `buildcraftbuilders:frame` | 22 | 无 |  |
| `buildcraftbuilders:quarry` | 22 | 无 |  |
| `buildcraftcompat:pipe_item_propolis` | 31 | 无 |  |
| `buildcraftcore:wrench` | 01 | 无 | 扳手 |
| `buildcraftcore:redstone_control_module` | 01/04 | 无 | 物品归 01，装卸行为归 04 |
| `buildcraftcore:gears/gear_wood` | 01 | 无 | 齿轮 |
| `buildcraftcore:gears/gear_stone` | 01 | 无 | 齿轮 |
| `buildcraftcore:gears/gear_iron` | 01 | 无 | 齿轮 |
| `buildcraftcore:gears/gear_gold` | 01 | 无 | 齿轮 |
| `buildcraftcore:gears/gear_diamond` | 01 | 无 | 齿轮 |
| `buildcraftcore:paintbrush/clean` | 01 | 无 | 画刷 |
| `buildcraftcore:marker_connector` | 19 | 无 |  |
| `buildcraftcore:volume_box` | 19 | 无 |  |
| `buildcraftcore:map_location` | 01 | 无 | 地图位置（区域的读写归 28，路径/区域提供者归 19） |
| `buildcraftcore:list` | 28 | 无 | 列表 |
| `buildcraftcore:fragile_fluid_shard` | 01 | 无 | 易碎流体容器（流体内容归 05） |
| `buildcraftcore:engine_redstone` | R0/07 | 已有（模型断链） | 物品与方块已在 R0，行为归 07 |
| `buildcraftcore:engine_creative` | R0/07 | 已有（模型断链） | 物品与方块已在 R0，行为归 07 |
| `buildcraftcore:spring_water` | 18 | 无 | 油泉/水泉 |
| `buildcraftcore:spring_oil` | 18 | 无 | 油泉/水泉 |
| `buildcraftcore:marker_path` | 19 | 无 |  |
| `buildcraftcore:marker_volume` | 19 | 无 |  |
| `buildcraftcore:paintbrush/white` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/orange` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/magenta` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/light_blue` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/yellow` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/lime` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/pink` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/gray` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/light_gray` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/cyan` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/purple` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/blue` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/brown` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/green` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/red` | 01 | 无 | 画刷 |
| `buildcraftcore:paintbrush/black` | 01 | 无 | 画刷 |
| `buildcraftenergy:engine_stone` | R0/07 | 已有（模型断链） | 物品与方块已在 R0，行为归 07 |
| `buildcraftenergy:engine_iron` | R0/07 | 已有（模型断链） | 物品与方块已在 R0，行为归 07 |
| `buildcraftenergy:engine_fe` | R0/07 | 已有（模型断链） | 物品与方块已在 R0，行为归 07 |
| `buildcraftenergy:mj_dynamo` | 06 | 无 |  |
| `buildcraftenergy:oil/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_residue/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_residue/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_residue/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_heavy/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_heavy/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_heavy/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_dense/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_dense/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_dense/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_distilled/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_distilled/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:oil_distilled/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_dense/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_dense/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_dense/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_mixed_heavy/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_mixed_heavy/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_mixed_heavy/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_light/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_light/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_light/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_mixed_light/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_mixed_light/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_mixed_light/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_gaseous/cool_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_gaseous/hot_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftenergy:fuel_gaseous/searing_bucket` | 05/18 | 无 | `declare_world_fluid` 的桶；油归 18 |
| `buildcraftfactory:pump` | 15 | 无 |  |
| `buildcraftfactory:tank` | 14 | 无 |  |
| `buildcraftfactory:chute` | 16 | 无 |  |
| `buildcraftfactory:flood_gate` | 15 | 无 |  |
| `buildcraftfactory:mining_well` | 15 | 无 |  |
| `buildcraftfactory:distiller` | 17 | 无 |  |
| `buildcraftfactory:heat_exchange` | 17 | 无 |  |
| `buildcraftfactory:autoworkbench_item` | 16 | 无 |  |
| `buildcraftfactory:water_gel` | 18 | 无 | `BlockWaterGel` 归 18 |
| `buildcraftfactory:gel` | 18 | 无 | 水凝胶的产物 |
| `buildcraftlib:guide` | 29 | 无 | 指南书 |
| `buildcraftrobotics:robot` | 26 | 无 |  |
| `buildcraftrobotics:robot_station` | 26 | 无 |  |
| `buildcraftrobotics:redstone_board` | 27 | 无 |  |
| `buildcraftrobotics:zone_planner` | 28 | 无 |  |
| `buildcraftrobotics:requester` | 28 | 无 |  |
| `buildcraftrobotics:controller` | 27 | 无 |  |
| `buildcraftrobotics:robot_processor` | 27 | 无 |  |
| `buildcraftrobotics:hard_disk` | 27 | 无 |  |
| `buildcraftsilicon:redstone_crystal` | 24 | 无 |  |
| `buildcraftsilicon:plug/gate` | 12 | 无 |  |
| `buildcraftsilicon:plug/facade` | 13 | 无 |  |
| `buildcraftsilicon:plug/lens` | 13 | 无 |  |
| `buildcraftsilicon:plug/light_sensor` | 13 | 无 |  |
| `buildcraftsilicon:plug/timer` | 13 | 无 |  |
| `buildcraftsilicon:plug/pulsar` | 13 | 无 |  |
| `buildcraftsilicon:gate_copier` | 12 | 无 |  |
| `buildcraftsilicon:laser` | 24 | 无 |  |
| `buildcraftsilicon:assembly_table` | 24 | 无 |  |
| `buildcraftsilicon:charging_table` | 25 | 无 |  |
| `buildcraftsilicon:integration_table` | 25 | 无 |  |
| `buildcraftsilicon:advanced_crafting_table` | 25 | 无 |  |
| `buildcraftsilicon:programming_table` | 25 | 无 |  |
| `buildcraftsilicon:redstone_chipset/red` | 12/24 | 无 | 物品归 12，组装配方归 24 |
| `buildcraftsilicon:redstone_chipset/iron` | 12/24 | 无 | 物品归 12，组装配方归 24 |
| `buildcraftsilicon:redstone_chipset/gold` | 12/24 | 无 | 物品归 12，组装配方归 24 |
| `buildcraftsilicon:redstone_chipset/quartz` | 12/24 | 无 | 物品归 12，组装配方归 24 |
| `buildcraftsilicon:redstone_chipset/diamond` | 12/24 | 无 | 物品归 12，组装配方归 24 |
| `buildcrafttransport:filtered_buffer` | 09 | 无 |  |
| `buildcrafttransport:waterproof` | 10 | 无 | 流体管的防水剂 |
| `buildcrafttransport:plug_blocker` | 08 | 已有 |  |
| `buildcrafttransport:plug_power_adaptor` | 13 | 无 |  |
| `buildcrafttransport:wire/white` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/orange` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/magenta` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/light_blue` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/yellow` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/lime` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/pink` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/gray` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/light_gray` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/cyan` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/purple` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/blue` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/brown` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/green` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/red` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:wire/black` | 08 | 已有（模型断链） |  |
| `buildcrafttransport:structure` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:wood_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:cobblestone_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:stone_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:quartz_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:iron_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:gold_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:clay_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:sandstone_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:void_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:obsidian_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:diamond_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:diamond_wood_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:lapis_item` | 09 | 无 |  |
| `buildcrafttransport:daizuli_item` | 09 | 无 |  |
| `buildcrafttransport:emzuli_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:stripes_item` | 09 | 已有（模型断链） |  |
| `buildcrafttransport:wood_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:cobblestone_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:stone_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:quartz_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:gold_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:iron_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:clay_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:sandstone_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:void_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:diamond_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:diamond_wood_fluid` | 10 | 已有（模型断链） |  |
| `buildcrafttransport:wood_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:wood_fe` | 11 | 无 | FE 管 |
| `buildcrafttransport:cobblestone_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:cobblestone_fe` | 11 | 无 | FE 管 |
| `buildcrafttransport:stone_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:stone_fe` | 11 | 无 | FE 管 |
| `buildcrafttransport:quartz_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:quartz_fe` | 11 | 无 | FE 管 |
| `buildcrafttransport:iron_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:iron_fe` | 11 | 已有（模型断链） | FE 管 |
| `buildcrafttransport:gold_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:gold_fe` | 11 | 无 | FE 管 |
| `buildcrafttransport:sandstone_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:sandstone_fe` | 11 | 无 | FE 管 |
| `buildcrafttransport:diamond_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:diamond_fe` | 11 | 已有（模型断链） | FE 管 |
| `buildcrafttransport:diamond_wood_power` | 11 | 已有（模型断链） |  |
| `buildcrafttransport:diamond_wood_fe` | 11 | 已有（模型断链） | FE 管 |

## 方块清单

| id | 归属 | 现在 | 备注 |
|---|---|---|---|
| `buildcraftbuilders:filler` | 23 | 无 |  |
| `buildcraftbuilders:builder` | 21 | 无 |  |
| `buildcraftbuilders:architect` | 20 | 无 |  |
| `buildcraftbuilders:library` | 20 | 无 |  |
| `buildcraftbuilders:replacer` | 23 | 无 |  |
| `buildcraftbuilders:marker_construction` | 22 | 无 |  |
| `buildcraftbuilders:frame` | 22 | 无 |  |
| `buildcraftbuilders:quarry` | 22 | 无 |  |
| `buildcraftbuilders:quarry_drill_collision` | 22 | 无 |  |
| `buildcraftcore:engine` | R0/07 | 已有 | 方块已在 R0，行为归 07 |
| `buildcraftcore:spring` | 18 | 无 |  |
| `buildcraftcore:marker_path` | 19 | 无 |  |
| `buildcraftcore:marker_volume` | 19 | 无 |  |
| `buildcraftenergy:mj_dynamo` | 06 | 无 |  |
| `buildcraftenergy:spout_oil` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_residue` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_residue_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_residue_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_heavy` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_heavy_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_heavy_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_dense` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_dense_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_dense_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_distilled` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_distilled_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:oil_distilled_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_dense` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_dense_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_dense_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_mixed_heavy` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_mixed_heavy_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_mixed_heavy_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_light` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_light_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_light_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_mixed_light` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_mixed_light_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_mixed_light_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_gaseous` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_gaseous_heat_1` | 05/18 | 无 | 液体方块 |
| `buildcraftenergy:fuel_gaseous_heat_2` | 05/18 | 无 | 液体方块 |
| `buildcraftfactory:pump` | 15 | 无 |  |
| `buildcraftfactory:tank` | 14 | 无 |  |
| `buildcraftfactory:chute` | 16 | 无 |  |
| `buildcraftfactory:flood_gate` | 15 | 无 |  |
| `buildcraftfactory:tube` | 15 | 无 |  |
| `buildcraftfactory:mining_well` | 15 | 无 |  |
| `buildcraftfactory:distiller` | 17 | 无 |  |
| `buildcraftfactory:heat_exchange` | 17 | 无 |  |
| `buildcraftfactory:water_gel` | 18 | 无 |  |
| `buildcraftfactory:autoworkbench_item` | 16 | 无 |  |
| `buildcraftrobotics:zone_planner` | 28 | 无 |  |
| `buildcraftrobotics:requester` | 28 | 无 |  |
| `buildcraftrobotics:robot_processor` | 27 | 无 |  |
| `buildcraftsilicon:laser` | 24 | 无 |  |
| `buildcraftsilicon:assembly_table` | 24 | 无 |  |
| `buildcraftsilicon:charging_table` | 25 | 无 |  |
| `buildcraftsilicon:integration_table` | 25 | 无 |  |
| `buildcraftsilicon:advanced_crafting_table` | 25 | 无 |  |
| `buildcraftsilicon:programming_table` | 25 | 无 |  |
| `buildcrafttransport:filtered_buffer` | 09 | 无 |  |
| `buildcrafttransport:pipe_holder` | R0 | 已有 |  |

## 创造栏

顺序是 BCCE 实际显示的顺序（`CreativeTabManager`：按 `createItemOrders` 稳定排序，`volume_box` 挪到 `filler_planner` 之后）。
「变体」是该物品在栏里的不同物品栈个数（NBT 不同的）；带变体的条目只列物品。

### `buildcraft:main`（itemGroup.buildcraft.main）

- 图标：`buildcraftcore:wrench`；条目 75 个物品；现在：不一致（图标 buildcraftcore:engine_redstone，条目 5）（本移植的栏是 `buildcraftcore:main`）

- 1. `buildcraftlib:guide`，2. `buildcraftcore:wrench`，3. `buildcraftcore:marker_connector`，4. `buildcraftsilicon:gate_copier`，5. `buildcraftcore:marker_volume`，6. `buildcraftcore:marker_path`
- 7. `buildcraftbuilders:marker_construction`，8. `buildcraftcore:engine_redstone`，9. `buildcraftenergy:engine_stone`，10. `buildcraftenergy:engine_iron`，11. `buildcraftcore:engine_creative`，12. `buildcraftenergy:engine_fe`
- 13. `buildcraftenergy:mj_dynamo`，14. `buildcraftcore:gears/gear_wood`，15. `buildcraftcore:gears/gear_stone`，16. `buildcraftcore:gears/gear_iron`，17. `buildcraftcore:gears/gear_gold`，18. `buildcraftcore:gears/gear_diamond`
- 19. `buildcraftcore:paintbrush/clean`，20. `buildcraftcore:paintbrush/black`，21. `buildcraftcore:paintbrush/red`，22. `buildcraftcore:paintbrush/green`，23. `buildcraftcore:paintbrush/brown`，24. `buildcraftcore:paintbrush/blue`
- 25. `buildcraftcore:paintbrush/purple`，26. `buildcraftcore:paintbrush/cyan`，27. `buildcraftcore:paintbrush/light_gray`，28. `buildcraftcore:paintbrush/gray`，29. `buildcraftcore:paintbrush/pink`，30. `buildcraftcore:paintbrush/lime`
- 31. `buildcraftcore:paintbrush/yellow`，32. `buildcraftcore:paintbrush/light_blue`，33. `buildcraftcore:paintbrush/magenta`，34. `buildcraftcore:paintbrush/orange`，35. `buildcraftcore:paintbrush/white`，36. `buildcraftcore:list`
- 37. `buildcraftcore:map_location`，38. `buildcraftbuilders:blueprint`，39. `buildcraftbuilders:template`，40. `buildcraftbuilders:schematic_single`，41. `buildcraftbuilders:filler`，42. `buildcraftbuilders:builder`
- 43. `buildcraftbuilders:architect`，44. `buildcraftbuilders:library`，45. `buildcraftbuilders:replacer`，46. `buildcraftbuilders:frame`，47. `buildcraftbuilders:quarry`，48. `buildcraftfactory:autoworkbench_item`
- 49. `buildcraftfactory:mining_well`，50. `buildcraftfactory:pump`，51. `buildcraftfactory:flood_gate`，52. `buildcraftfactory:tank`，53. `buildcraftfactory:chute`，54. `buildcraftfactory:distiller`
- 55. `buildcraftfactory:heat_exchange`，56. `buildcraftfactory:water_gel`，57. `buildcraftfactory:gel`，58. `buildcrafttransport:filtered_buffer`，59. `buildcraftrobotics:zone_planner`，60. `buildcraftrobotics:requester`
- 61. `buildcraftsilicon:laser`，62. `buildcraftsilicon:assembly_table`，63. `buildcraftsilicon:advanced_crafting_table`，64. `buildcraftsilicon:integration_table`，65. `buildcraftsilicon:charging_table`，66. `buildcraftsilicon:programming_table`
- 67. `buildcraftsilicon:redstone_chipset/red`，68. `buildcraftsilicon:redstone_chipset/iron`，69. `buildcraftsilicon:redstone_chipset/gold`，70. `buildcraftsilicon:redstone_chipset/quartz`，71. `buildcraftsilicon:redstone_chipset/diamond`，72. `buildcraftsilicon:redstone_crystal`
- 73. `buildcraftcore:redstone_control_module`，74. `buildcraftbuilders:filler_planner`，75. `buildcraftcore:volume_box`

### `buildcraft:pipes`（itemGroup.buildcraft.pipes）

- 图标：`buildcrafttransport:diamond_item`；条目 48 个物品；现在：不一致（图标 buildcrafttransport:wood_item，条目 38）（本移植的栏是 `buildcraftcore:pipes`）

- 1. `buildcrafttransport:waterproof`，2. `buildcrafttransport:structure`，3. `buildcrafttransport:wood_item`，4. `buildcrafttransport:cobblestone_item`，5. `buildcrafttransport:stone_item`，6. `buildcrafttransport:quartz_item`
- 7. `buildcrafttransport:iron_item`，8. `buildcrafttransport:gold_item`，9. `buildcrafttransport:clay_item`，10. `buildcrafttransport:sandstone_item`，11. `buildcrafttransport:void_item`，12. `buildcrafttransport:obsidian_item`
- 13. `buildcrafttransport:diamond_item`，14. `buildcrafttransport:diamond_wood_item`，15. `buildcrafttransport:lapis_item`，16. `buildcrafttransport:daizuli_item`，17. `buildcrafttransport:emzuli_item`，18. `buildcrafttransport:stripes_item`
- 19. `buildcrafttransport:wood_fluid`，20. `buildcrafttransport:cobblestone_fluid`，21. `buildcrafttransport:stone_fluid`，22. `buildcrafttransport:quartz_fluid`，23. `buildcrafttransport:gold_fluid`，24. `buildcrafttransport:iron_fluid`
- 25. `buildcrafttransport:clay_fluid`，26. `buildcrafttransport:sandstone_fluid`，27. `buildcrafttransport:void_fluid`，28. `buildcrafttransport:diamond_fluid`，29. `buildcrafttransport:diamond_wood_fluid`，30. `buildcrafttransport:wood_power`
- 31. `buildcrafttransport:cobblestone_power`，32. `buildcrafttransport:stone_power`，33. `buildcrafttransport:quartz_power`，34. `buildcrafttransport:iron_power`，35. `buildcrafttransport:gold_power`，36. `buildcrafttransport:sandstone_power`
- 37. `buildcrafttransport:diamond_power`，38. `buildcrafttransport:diamond_wood_power`，39. `buildcrafttransport:wood_fe`，40. `buildcrafttransport:cobblestone_fe`，41. `buildcrafttransport:stone_fe`，42. `buildcrafttransport:quartz_fe`
- 43. `buildcrafttransport:iron_fe`，44. `buildcrafttransport:gold_fe`，45. `buildcrafttransport:sandstone_fe`，46. `buildcrafttransport:diamond_fe`，47. `buildcrafttransport:diamond_wood_fe`，48. `buildcraftcompat:pipe_item_propolis`

### `buildcraft:plugs`（itemGroup.buildcraft.plugs）

- 图标：`buildcrafttransport:plug_blocker`；条目 23 个物品；现在：不一致（图标 buildcrafttransport:plug_blocker，条目 17）（本移植的栏是 `buildcrafttransport:plugs`）

- 1. `buildcrafttransport:plug_blocker`，2. `buildcrafttransport:plug_power_adaptor`，3. `buildcrafttransport:wire/black`，4. `buildcrafttransport:wire/red`，5. `buildcrafttransport:wire/green`，6. `buildcrafttransport:wire/brown`
- 7. `buildcrafttransport:wire/blue`，8. `buildcrafttransport:wire/purple`，9. `buildcrafttransport:wire/cyan`，10. `buildcrafttransport:wire/light_gray`，11. `buildcrafttransport:wire/gray`，12. `buildcrafttransport:wire/pink`
- 13. `buildcrafttransport:wire/lime`，14. `buildcrafttransport:wire/yellow`，15. `buildcrafttransport:wire/light_blue`，16. `buildcrafttransport:wire/magenta`，17. `buildcrafttransport:wire/orange`，18. `buildcrafttransport:wire/white`
- 19. `buildcraftsilicon:plug/gate`（25 个变体），20. `buildcraftsilicon:plug/lens`（34 个变体），21. `buildcraftsilicon:plug/pulsar`，22. `buildcraftsilicon:plug/light_sensor`，23. `buildcraftsilicon:plug/timer`

### `buildcraft:fluid`（itemGroup.buildcraft.fluid）

- 图标：`buildcraftenergy:oil/cool_bucket`；条目 30 个物品；现在：无

- 1. `buildcraftenergy:oil/cool_bucket`，2. `buildcraftenergy:oil/hot_bucket`，3. `buildcraftenergy:oil/searing_bucket`，4. `buildcraftenergy:oil_residue/cool_bucket`，5. `buildcraftenergy:oil_residue/hot_bucket`，6. `buildcraftenergy:oil_residue/searing_bucket`
- 7. `buildcraftenergy:oil_heavy/cool_bucket`，8. `buildcraftenergy:oil_heavy/hot_bucket`，9. `buildcraftenergy:oil_heavy/searing_bucket`，10. `buildcraftenergy:oil_dense/cool_bucket`，11. `buildcraftenergy:oil_dense/hot_bucket`，12. `buildcraftenergy:oil_dense/searing_bucket`
- 13. `buildcraftenergy:oil_distilled/cool_bucket`，14. `buildcraftenergy:oil_distilled/hot_bucket`，15. `buildcraftenergy:oil_distilled/searing_bucket`，16. `buildcraftenergy:fuel_dense/cool_bucket`，17. `buildcraftenergy:fuel_dense/hot_bucket`，18. `buildcraftenergy:fuel_dense/searing_bucket`
- 19. `buildcraftenergy:fuel_mixed_heavy/cool_bucket`，20. `buildcraftenergy:fuel_mixed_heavy/hot_bucket`，21. `buildcraftenergy:fuel_mixed_heavy/searing_bucket`，22. `buildcraftenergy:fuel_light/cool_bucket`，23. `buildcraftenergy:fuel_light/hot_bucket`，24. `buildcraftenergy:fuel_light/searing_bucket`
- 25. `buildcraftenergy:fuel_mixed_light/cool_bucket`，26. `buildcraftenergy:fuel_mixed_light/hot_bucket`，27. `buildcraftenergy:fuel_mixed_light/searing_bucket`，28. `buildcraftenergy:fuel_gaseous/cool_bucket`，29. `buildcraftenergy:fuel_gaseous/hot_bucket`，30. `buildcraftenergy:fuel_gaseous/searing_bucket`

### `buildcraft:boards`（itemGroup.buildcraft.boards）

- 图标：`buildcraftrobotics:robot`；条目 6 个物品；现在：无

- 1. `buildcraftrobotics:robot`（41 个变体），2. `buildcraftrobotics:redstone_board`（21 个变体），3. `buildcraftrobotics:robot_station`，4. `buildcraftrobotics:robot_processor`，5. `buildcraftrobotics:controller`，6. `buildcraftrobotics:hard_disk`

### `buildcraft:facades`（itemGroup.buildcraft.facades）

- 图标：`buildcraftsilicon:plug/facade`；条目 1 个物品；现在：无

- 1. `buildcraftsilicon:plug/facade`


## 配方

`类型` 是序列化器。Horizon 遇到没登记的序列化器会拒绝整次配方加载，所以只导入原版序列化器的（`buildcrafttransport:pipe` 由导入器转成有序合成）。

- **已有**：本移植的 `data/<命名空间>/recipe/` 里有它。
- **可导入**：原料都在（本移植的物品、原版物品和标签、`c:` 公共标签换成它们在原版里的成员），结果物品已登记，还没导入。
- **等 N**：原料或结果里有还没移植的东西，N 是该等的包，缺的见最后一列。
- **自定义（…）**：机器配方或管道配方的升级/降级模式，要等登记那个序列化器的包。

| 配方 | 类型 | 结果 | 归属 | 现在 | 缺的原料 |
|---|---|---|---|---|---|
| `buildcraftcore:gears/gear_diamond` | `minecraft:crafting_shaped` | `buildcraftcore:gears/gear_diamond` | 01 | 等 01 | `buildcraftcore:gears/gear_gold` |
| `buildcraftcore:gears/gear_gold` | `minecraft:crafting_shaped` | `buildcraftcore:gears/gear_gold` | 01 | 等 01 | `buildcraftcore:gears/gear_stone` |
| `buildcraftcore:gears/gear_iron` | `minecraft:crafting_shaped` | `buildcraftcore:gears/gear_iron` | 01 | 等 01 | `buildcraftcore:gears/gear_stone` |
| `buildcraftcore:gears/gear_stone` | `minecraft:crafting_shaped` | `buildcraftcore:gears/gear_stone` | 01 | 等 01 | `buildcraftcore:gears/gear_wood` |
| `buildcraftcore:gears/gear_wood` | `minecraft:crafting_shaped` | `buildcraftcore:gears/gear_wood` | 01 | 等 01 | — |
| `buildcraftcore:map_location` | `minecraft:crafting_shaped` | `buildcraftcore:map_location` | 01 | 等 01 | — |
| `buildcraftcore:paintbrush/black` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/black` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/blue` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/blue` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/brown` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/brown` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/clean` | `minecraft:crafting_shaped` | `buildcraftcore:paintbrush/clean` | 01 | 等 01 | `buildcraftcore:gears/gear_wood` |
| `buildcraftcore:paintbrush/cyan` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/cyan` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/gray` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/gray` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/green` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/green` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/light_blue` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/light_blue` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/light_gray` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/light_gray` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/lime` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/lime` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/magenta` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/magenta` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/orange` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/orange` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/pink` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/pink` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/purple` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/purple` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/red` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/red` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/white` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/white` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:paintbrush/yellow` | `minecraft:crafting_shapeless` | `buildcraftcore:paintbrush/yellow` | 01 | 等 01 | `buildcraftcore:paintbrush/clean` |
| `buildcraftcore:wrench` | `minecraft:crafting_shaped` | `buildcraftcore:wrench` | 01 | 等 01 | `buildcraftcore:gears/gear_stone` |
| `buildcraftcore:redstone_control_module` | `minecraft:crafting_shaped` | `buildcraftcore:redstone_control_module` | 01/04 | 等 01 | — |
| `buildcraftenergy:mj_dynamo` | `minecraft:crafting_shaped` | `buildcraftenergy:mj_dynamo` | 06 | 等 06 | `buildcraftcore:gears/gear_iron` |
| `buildcrafttransport:plug_blocker` | `minecraft:crafting_shapeless` | `buildcrafttransport:plug_blocker` | 08 | 可导入 | — |
| `buildcrafttransport:clay_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:clay_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:clay_item` | `buildcrafttransport:pipe` | `buildcrafttransport:clay_item` | 09 | 可导入 | — |
| `buildcrafttransport:cobblestone_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:cobblestone_item` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_item` | 09 | 可导入 | — |
| `buildcrafttransport:cobblestone_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:daizuli_item` | `buildcrafttransport:pipe` | `buildcrafttransport:daizuli_item` | 09 | 等 09 | — |
| `buildcrafttransport:diamond_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:diamond_item` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_item` | 09 | 可导入 | — |
| `buildcrafttransport:diamond_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:diamond_wood_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:diamond_wood_item` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_item` | 09 | 可导入 | — |
| `buildcrafttransport:diamond_wood_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:emzuli_item` | `buildcrafttransport:pipe` | `buildcrafttransport:emzuli_item` | 09 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:emzuli_item_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:filtered_buffer` | `minecraft:crafting_shaped` | `buildcrafttransport:filtered_buffer` | 09 | 等 09 | — |
| `buildcrafttransport:gold_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:gold_item` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_item` | 09 | 可导入 | — |
| `buildcrafttransport:gold_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:iron_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:iron_item` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_item` | 09 | 可导入 | — |
| `buildcrafttransport:iron_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:lapis_item` | `buildcrafttransport:pipe` | `buildcrafttransport:lapis_item` | 09 | 等 09 | — |
| `buildcrafttransport:obsidian_item` | `buildcrafttransport:pipe` | `buildcrafttransport:obsidian_item` | 09 | 可导入 | — |
| `buildcrafttransport:quartz_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:quartz_item` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_item` | 09 | 可导入 | — |
| `buildcrafttransport:quartz_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:sandstone_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:sandstone_item` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_item` | 09 | 可导入 | — |
| `buildcrafttransport:sandstone_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:stone_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:stone_item` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_item` | 09 | 可导入 | — |
| `buildcrafttransport:stone_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:stripes_item` | `buildcrafttransport:pipe` | `buildcrafttransport:stripes_item` | 09 | 等 09 | `buildcraftcore:gears/gear_gold` |
| `buildcrafttransport:structure` | `minecraft:crafting_shaped` | `buildcrafttransport:structure` | 09 | 可导入 | — |
| `buildcrafttransport:void_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:void_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:void_item` | `buildcrafttransport:pipe` | `buildcrafttransport:void_item` | 09 | 可导入 | — |
| `buildcrafttransport:wood_fluid_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:wood_item` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_item` | 09 | 可导入 | — |
| `buildcrafttransport:wood_power_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_item` | 09 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcraftenergy:residue_to_pipe_sealant` | `minecraft:crafting_shapeless` | `buildcrafttransport:waterproof` | 10 | 等 10 | `buildcraftenergy:oil_residue/cool_bucket` |
| `buildcrafttransport:clay_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:clay_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:cobblestone_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:diamond_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:diamond_wood_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:gold_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:iron_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:quartz_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:residue_to_waterproof` | `minecraft:crafting_shapeless` | `buildcrafttransport:waterproof` | 10 | 等 10 | `buildcraftenergy:oil_residue/cool_bucket` |
| `buildcrafttransport:sandstone_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:stone_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:void_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:void_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:waterproof` | `minecraft:crafting_shapeless` | `buildcrafttransport:waterproof` | 10 | 等 10 | — |
| `buildcrafttransport:wood_fluid` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_fluid` | 10 | 自定义（buildcrafttransport:pipe upgrade） | `buildcrafttransport:waterproof` |
| `buildcrafttransport:cobblestone_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:cobblestone_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | `buildcrafttransport:cobblestone_fe` |
| `buildcrafttransport:cobblestone_power` | `buildcrafttransport:pipe` | `buildcrafttransport:cobblestone_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:diamond_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:diamond_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:diamond_power` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:diamond_wood_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:diamond_wood_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:diamond_wood_power` | `buildcrafttransport:pipe` | `buildcrafttransport:diamond_wood_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:gold_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:gold_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | `buildcrafttransport:gold_fe` |
| `buildcrafttransport:gold_power` | `buildcrafttransport:pipe` | `buildcrafttransport:gold_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:iron_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:iron_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | — |
| `buildcrafttransport:iron_power` | `buildcrafttransport:pipe` | `buildcrafttransport:iron_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:quartz_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:quartz_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | `buildcrafttransport:quartz_fe` |
| `buildcrafttransport:quartz_power` | `buildcrafttransport:pipe` | `buildcrafttransport:quartz_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:sandstone_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:sandstone_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | `buildcrafttransport:sandstone_fe` |
| `buildcrafttransport:sandstone_power` | `buildcrafttransport:pipe` | `buildcrafttransport:sandstone_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:stone_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:stone_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | `buildcrafttransport:stone_fe` |
| `buildcrafttransport:stone_power` | `buildcrafttransport:pipe` | `buildcrafttransport:stone_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:wood_fe` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_fe` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcrafttransport:wood_fe_undo` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_power` | 11 | 自定义（buildcrafttransport:pipe downgrade） | `buildcrafttransport:wood_fe` |
| `buildcrafttransport:wood_power` | `buildcrafttransport:pipe` | `buildcrafttransport:wood_power` | 11 | 自定义（buildcrafttransport:pipe upgrade） | — |
| `buildcraftsilicon:plug_gate_create/clay_brick_no_modifier` | `minecraft:crafting_shaped` | `buildcraftsilicon:plug/gate` | 12 | 等 12 | — |
| `buildcraftsilicon:plug_gate_create/iron_lapis` | `minecraft:crafting_shaped` | `buildcraftsilicon:plug/gate` | 12 | 等 12 | — |
| `buildcraftsilicon:plug_gate_create/iron_no_modifier` | `minecraft:crafting_shaped` | `buildcraftsilicon:plug/gate` | 12 | 等 12 | — |
| `buildcraftsilicon:plug_gate_create/iron_quartz` | `minecraft:crafting_shaped` | `buildcraftsilicon:plug/gate` | 12 | 等 12 | — |
| `buildcraftsilicon:plug_gate_create/nether_brick_no_modifier` | `minecraft:crafting_shaped` | `buildcraftsilicon:plug/gate` | 12 | 等 12 | — |
| `buildcraftsilicon:special/gate_logic_change` | `buildcraftsilicon:gate_logic_change` | `None` | 12 | 自定义（buildcraftsilicon:gate_logic_change） | — |
| `buildcraftsilicon:special/facade` | `buildcraftsilicon:facade` | `None` | 13 | 自定义（buildcraftsilicon:facade） | — |
| `buildcraftsilicon:special/facade_swap` | `buildcraftsilicon:facade_swap` | `None` | 13 | 自定义（buildcraftsilicon:facade_swap） | — |
| `buildcrafttransport:plug_power_adaptor` | `minecraft:crafting_shaped` | `buildcrafttransport:plug_power_adaptor` | 13 | 等 13 | `buildcraftcore:gears/gear_stone` |
| `buildcraftfactory:tank` | `minecraft:crafting_shaped` | `buildcraftfactory:tank` | 14 | 等 14 | — |
| `buildcraftfactory:flood_gate` | `minecraft:crafting_shaped` | `buildcraftfactory:flood_gate` | 15 | 等 15 | `buildcraftcore:gears/gear_iron`、`buildcraftfactory:tank` |
| `buildcraftfactory:mining_well` | `minecraft:crafting_shaped` | `buildcraftfactory:mining_well` | 15 | 等 15 | `buildcraftcore:gears/gear_iron` |
| `buildcraftfactory:pump` | `minecraft:crafting_shaped` | `buildcraftfactory:pump` | 15 | 等 15 | `buildcraftcore:gears/gear_iron`、`buildcraftfactory:tank` |
| `buildcraftfactory:autowork_bench_1` | `minecraft:crafting_shaped` | `buildcraftfactory:autoworkbench_item` | 16 | 等 16 | `buildcraftcore:gears/gear_stone` |
| `buildcraftfactory:autowork_bench_2` | `minecraft:crafting_shaped` | `buildcraftfactory:autoworkbench_item` | 16 | 等 16 | `buildcraftcore:gears/gear_stone` |
| `buildcraftfactory:chute` | `minecraft:crafting_shaped` | `buildcraftfactory:chute` | 16 | 等 16 | `buildcraftcore:gears/gear_stone` |
| `buildcraftfactory:distiller` | `minecraft:crafting_shaped` | `buildcraftfactory:distiller` | 17 | 等 17 | `buildcraftcore:gears/gear_diamond`、`buildcraftfactory:tank` |
| `buildcraftfactory:distiller/buildcraftenergy/fuel_mixed_heavy_heat_1` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/fuel_mixed_light` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_dense_heat_2` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_distilled` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_distilled_heat_1` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_heat_1` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_heat_2` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_heavy_heat_1` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/buildcraftenergy/oil_heavy_heat_2` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/classic_oil` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/classic_oil_heat_1` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/classic_oil_heat_2` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/forestry/bio_ethanol` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:distiller/forestry/ethanol` | `buildcraftfactory:distillation` | `None` | 17 | 自定义（buildcraftfactory:distillation） | — |
| `buildcraftfactory:heat_exchange` | `minecraft:crafting_shaped` | `buildcraftfactory:heat_exchange` | 17 | 等 17 | `buildcraftcore:gears/gear_iron` |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_dense_heat_1_to_fuel_dense` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_dense_heat_2_to_fuel_dense_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_gaseous_heat_1_to_fuel_gaseous` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_gaseous_heat_2_to_fuel_gaseous_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_light_heat_1_to_fuel_light` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_light_heat_2_to_fuel_light_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_heavy_heat_1_to_fuel_mixed_heavy` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_heavy_heat_2_to_fuel_mixed_heavy_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_light_heat_1_to_fuel_mixed_light` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_light_heat_2_to_fuel_mixed_light_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_dense_heat_1_to_oil_dense` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_dense_heat_2_to_oil_dense_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_distilled_heat_1_to_oil_distilled` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_distilled_heat_2_to_oil_distilled_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heat_1_to_oil` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heat_2_to_oil_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heavy_heat_1_to_oil_heavy` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heavy_heat_2_to_oil_heavy_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_residue_heat_1_to_oil_residue` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_residue_heat_2_to_oil_residue_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/cooling/minecraft/lava_consumed` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange cooling） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_dense_heat_1_to_fuel_dense_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_dense_to_fuel_dense_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_gaseous_heat_1_to_fuel_gaseous_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_gaseous_to_fuel_gaseous_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_light_heat_1_to_fuel_light_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_light_to_fuel_light_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_heavy_heat_1_to_fuel_mixed_heavy_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_heavy_to_fuel_mixed_heavy_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_light_heat_1_to_fuel_mixed_light_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_light_to_fuel_mixed_light_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_dense_heat_1_to_oil_dense_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_dense_to_oil_dense_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_distilled_heat_1_to_oil_distilled_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_distilled_to_oil_distilled_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_heat_1_to_oil_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_heavy_heat_1_to_oil_heavy_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_heavy_to_oil_heavy_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_residue_heat_1_to_oil_residue_heat_2` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_residue_to_oil_residue_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_to_oil_heat_1` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:heat_exchanger/heating/minecraft/water_consumed` | `buildcraftfactory:heat_exchange` | `None` | 17 | 自定义（buildcraftfactory:heat_exchange heating） | — |
| `buildcraftfactory:water_gel` | `minecraft:crafting_shaped` | `buildcraftfactory:water_gel` | 18 | 等 18 | `buildcraftenergy:oil_residue/cool_bucket` |
| `buildcraftfactory:water_gel_to_bucket` | `minecraft:crafting_shaped` | `minecraft:water_bucket` | 18 | 等 18 | `buildcraftfactory:gel` |
| `buildcraftcore:marker_connector` | `minecraft:crafting_shaped` | `buildcraftcore:marker_connector` | 19 | 等 19 | `buildcraftcore:gears/gear_wood`、`buildcraftcore:wrench` |
| `buildcraftcore:marker_path` | `minecraft:crafting_shaped` | `buildcraftcore:marker_path` | 19 | 等 19 | — |
| `buildcraftcore:marker_volume` | `minecraft:crafting_shaped` | `buildcraftcore:marker_volume` | 19 | 等 19 | — |
| `buildcraftcore:volume_box` | `minecraft:crafting_shaped` | `buildcraftcore:volume_box` | 19 | 等 19 | — |
| `buildcraftbuilders:architect` | `minecraft:crafting_shaped` | `buildcraftbuilders:architect` | 20 | 等 20 | `buildcraftbuilders:blueprint`、`buildcraftcore:gears/gear_diamond`、`buildcraftcore:marker_volume` |
| `buildcraftbuilders:blueprint` | `minecraft:crafting_shaped` | `buildcraftbuilders:blueprint` | 20 | 等 20 | — |
| `buildcraftbuilders:library` | `minecraft:crafting_shaped` | `buildcraftbuilders:library` | 20 | 等 20 | `buildcraftbuilders:blueprint`、`buildcraftcore:gears/gear_iron` |
| `buildcraftbuilders:schematic_single` | `minecraft:crafting_shaped` | `buildcraftbuilders:schematic_single` | 20 | 等 20 | — |
| `buildcraftbuilders:template` | `minecraft:crafting_shaped` | `buildcraftbuilders:template` | 20 | 等 20 | — |
| `buildcraftbuilders:builder` | `minecraft:crafting_shaped` | `buildcraftbuilders:builder` | 21 | 等 21 | `buildcraftcore:gears/gear_diamond`、`buildcraftcore:marker_volume` |
| `buildcraftbuilders:marker_construction` | `minecraft:crafting_shaped` | `buildcraftbuilders:marker_construction` | 22 | 等 22 | `buildcraftcore:gears/gear_gold` |
| `buildcraftbuilders:quarry` | `minecraft:crafting_shaped` | `buildcraftbuilders:quarry` | 22 | 等 22 | `buildcraftcore:gears/gear_diamond`、`buildcraftcore:gears/gear_gold`、`buildcraftcore:gears/gear_iron` |
| `buildcraftbuilders:filler` | `minecraft:crafting_shaped` | `buildcraftbuilders:filler` | 23 | 等 23 | `buildcraftcore:gears/gear_gold`、`buildcraftcore:marker_volume` |
| `buildcraftbuilders:filler_planner` | `minecraft:crafting_shaped` | `buildcraftbuilders:filler_planner` | 23 | 等 23 | `buildcraftcore:gears/gear_gold` |
| `buildcraftbuilders:replacer` | `minecraft:crafting_shaped` | `buildcraftbuilders:replacer` | 23 | 等 23 | `buildcraftcore:gears/gear_iron` |
| `buildcraftrobotics:assembly/hard_disk` | `buildcraftsilicon:assembly` | `buildcraftrobotics:hard_disk` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/gold` |
| `buildcraftsilicon:assembly/diamond_chipset` | `buildcraftsilicon:assembly` | `buildcraftsilicon:redstone_chipset/diamond` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/and_gold_no_modifier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/and_iron_no_modifier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/and_nether_brick_no_modifier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/and_gold_diamond` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/diamond` |
| `buildcraftsilicon:assembly/gate/modifier/and_gold_lapis` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/and_gold_quartz` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/quartz` |
| `buildcraftsilicon:assembly/gate/modifier/and_iron_diamond` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/diamond` |
| `buildcraftsilicon:assembly/gate/modifier/and_iron_lapis` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/and_iron_quartz` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/quartz` |
| `buildcraftsilicon:assembly/gate/modifier/and_nether_brick_diamond` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/diamond` |
| `buildcraftsilicon:assembly/gate/modifier/and_nether_brick_lapis` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/and_nether_brick_quartz` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/quartz` |
| `buildcraftsilicon:assembly/gate/modifier/or_gold_diamond` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/diamond` |
| `buildcraftsilicon:assembly/gate/modifier/or_gold_lapis` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/or_gold_quartz` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/quartz` |
| `buildcraftsilicon:assembly/gate/modifier/or_iron_diamond` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/diamond` |
| `buildcraftsilicon:assembly/gate/modifier/or_iron_lapis` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/or_iron_quartz` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/quartz` |
| `buildcraftsilicon:assembly/gate/modifier/or_nether_brick_diamond` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/diamond` |
| `buildcraftsilicon:assembly/gate/modifier/or_nether_brick_lapis` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/modifier/or_nether_brick_quartz` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftsilicon:redstone_chipset/quartz` |
| `buildcraftsilicon:assembly/gate/or_gold_no_modifier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/or_iron_no_modifier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate/or_nether_brick_no_modifier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/gate` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/gate_copier` | `buildcraftsilicon:assembly` | `buildcraftsilicon:gate_copier` | 24 | 自定义（buildcraftsilicon:assembly） | `buildcraftcore:wrench`、`buildcraftsilicon:redstone_chipset/iron` |
| `buildcraftsilicon:assembly/gold_chipset` | `buildcraftsilicon:assembly` | `buildcraftsilicon:redstone_chipset/gold` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/iron_chipset` | `buildcraftsilicon:assembly` | `buildcraftsilicon:redstone_chipset/iron` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/black` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/blue` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/brown` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/cyan` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/gray` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/green` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/light_blue` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/light_gray` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/lime` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/magenta` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/orange` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/pink` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/purple` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/red` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/white` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/filter/yellow` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/lens_filter` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/lens_regular` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/black` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/blue` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/brown` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/cyan` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/gray` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/green` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/light_blue` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/light_gray` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/lime` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/magenta` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/orange` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/pink` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/purple` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/red` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/white` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/lens/regular/yellow` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/lens` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/light_sensor` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/light_sensor` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/plug_pulsar` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/pulsar` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/plug_timer` | `buildcraftsilicon:assembly` | `buildcraftsilicon:plug/timer` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/quartz_chipset` | `buildcraftsilicon:assembly` | `buildcraftsilicon:redstone_chipset/quartz` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/redstone_chipset` | `buildcraftsilicon:assembly` | `buildcraftsilicon:redstone_chipset/red` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/redstone_crystal` | `buildcraftsilicon:assembly` | `buildcraftsilicon:redstone_crystal` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/black` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/black` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/blue` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/blue` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/brown` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/brown` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/cyan` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/cyan` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/gray` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/gray` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/green` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/green` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/light_blue` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/light_blue` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/light_gray` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/light_gray` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/lime` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/lime` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/magenta` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/magenta` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/orange` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/orange` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/pink` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/pink` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/purple` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/purple` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/red` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/red` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/white` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/white` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly/wire/yellow` | `buildcraftsilicon:assembly` | `buildcrafttransport:wire/yellow` | 24 | 自定义（buildcraftsilicon:assembly） | — |
| `buildcraftsilicon:assembly_table` | `minecraft:crafting_shaped` | `buildcraftsilicon:assembly_table` | 24 | 等 24 | `buildcraftcore:gears/gear_diamond` |
| `buildcraftsilicon:laser` | `minecraft:crafting_shaped` | `buildcraftsilicon:laser` | 24 | 等 24 | — |
| `buildcraftrobotics:programming_table/beekeeper` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/bomber` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/builder` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/butcher` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/carrier` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/delivery` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/farmer` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/fisher` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/fluid_carrier` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/harvester` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/knight` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/leave_cutter` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/lumberjack` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/miner` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/picker` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/planter` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/pump` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/shepherd` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/shovelman` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftrobotics:programming_table/stripes` | `buildcraftsilicon:programming` | `None` | 25 | 自定义（buildcraftsilicon:programming） | — |
| `buildcraftsilicon:advanced_crafting_table` | `minecraft:crafting_shaped` | `buildcraftsilicon:advanced_crafting_table` | 25 | 等 25 | `buildcraftsilicon:redstone_chipset/red` |
| `buildcraftsilicon:charging_table` | `minecraft:crafting_shaped` | `buildcraftsilicon:charging_table` | 25 | 等 25 | `buildcraftcore:gears/gear_gold`、`buildcraftsilicon:redstone_chipset/red` |
| `buildcraftsilicon:integration_table` | `minecraft:crafting_shaped` | `buildcraftsilicon:integration_table` | 25 | 等 25 | `buildcraftcore:gears/gear_diamond`、`buildcraftsilicon:redstone_chipset/iron` |
| `buildcraftsilicon:programming_table` | `minecraft:crafting_shaped` | `buildcraftsilicon:programming_table` | 25 | 等 25 | `buildcraftcore:gears/gear_gold`、`buildcraftrobotics:redstone_board`、`buildcraftsilicon:redstone_chipset/red` |
| `buildcraftrobotics:robot` | `minecraft:crafting_shaped` | `buildcraftrobotics:robot` | 26 | 等 26 | `buildcraftsilicon:redstone_chipset/diamond`、`buildcraftsilicon:redstone_crystal` |
| `buildcraftrobotics:robot_station` | `minecraft:crafting_shaped` | `buildcraftrobotics:robot_station` | 26 | 等 26 | `buildcraftsilicon:redstone_chipset/gold` |
| `buildcraftrobotics:controller` | `minecraft:crafting_shaped` | `buildcraftrobotics:controller` | 27 | 等 27 | `buildcraftcore:gears/gear_gold`、`buildcraftrobotics:redstone_board` |
| `buildcraftrobotics:integration_table/robot_board_integration` | `buildcraftsilicon:robot_board_integration` | `None` | 27 | 自定义（buildcraftsilicon:robot_board_integration） | — |
| `buildcraftrobotics:redstone_board` | `minecraft:crafting_shaped` | `buildcraftrobotics:redstone_board` | 27 | 等 27 | — |
| `buildcraftrobotics:robot_processor` | `minecraft:crafting_shaped` | `buildcraftrobotics:robot_processor` | 27 | 等 27 | `buildcraftcore:gears/gear_gold`、`buildcraftrobotics:zone_planner`、`buildcraftsilicon:programming_table`、`buildcraftsilicon:redstone_crystal` |
| `buildcraftcore:list` | `minecraft:crafting_shaped` | `buildcraftcore:list` | 28 | 等 28 | — |
| `buildcraftrobotics:requester` | `minecraft:crafting_shaped` | `buildcraftrobotics:requester` | 28 | 等 28 | `buildcraftcore:gears/gear_iron` |
| `buildcraftrobotics:zone_planner` | `minecraft:crafting_shaped` | `buildcraftrobotics:zone_planner` | 28 | 等 28 | `buildcraftcore:gears/gear_diamond`、`buildcraftcore:gears/gear_gold` |
| `buildcraftlib:guide_book` | `minecraft:crafting_shapeless` | `buildcraftlib:guide` | 29 | 等 29 | `buildcraftcore:gears/gear_wood` |
| `buildcraftcompat:pipe_item_propolis` | `buildcrafttransport:pipe` | `buildcraftcompat:pipe_item_propolis` | 31 | 等 31 | `forestry:propolis` |
| `buildcraftcore:engine_redstone` | `minecraft:crafting_shaped` | `buildcraftcore:engine_redstone` | R0/07 | 等 R0 | `buildcraftcore:gears/gear_wood` |
| `buildcraftenergy:combustion_engine` | `minecraft:crafting_shaped` | `buildcraftenergy:engine_iron` | R0/07 | 等 R0 | `buildcraftcore:gears/gear_iron` |
| `buildcraftenergy:fe_engine` | `minecraft:crafting_shaped` | `buildcraftenergy:engine_fe` | R0/07 | 等 R0 | `buildcraftcore:gears/gear_iron` |
| `buildcraftenergy:stirling_engine` | `minecraft:crafting_shaped` | `buildcraftenergy:engine_stone` | R0/07 | 等 R0 | `buildcraftcore:gears/gear_stone` |

### 序列化器

| 序列化器 | 配方数 |
|---|---|
| `buildcraftfactory:distillation` | 15 |
| `buildcraftfactory:heat_exchange` | 42 |
| `buildcraftsilicon:assembly` | 85 |
| `buildcraftsilicon:facade` | 1 |
| `buildcraftsilicon:facade_swap` | 1 |
| `buildcraftsilicon:gate_logic_change` | 1 |
| `buildcraftsilicon:programming` | 20 |
| `buildcraftsilicon:robot_board_integration` | 1 |
| `buildcrafttransport:pipe` | 76 |
| `minecraft:crafting_shaped` | 62 |
| `minecraft:crafting_shapeless` | 21 |

## 战利品表

| 表 | 归属 | 现在 |
|---|---|---|
| `buildcraftbuilders:blocks/architect` | 20 | 无 |
| `buildcraftbuilders:blocks/builder` | 21 | 无 |
| `buildcraftbuilders:blocks/filler` | 23 | 无 |
| `buildcraftbuilders:blocks/frame` | 22 | 无 |
| `buildcraftbuilders:blocks/library` | 20 | 无 |
| `buildcraftbuilders:blocks/marker_construction` | 22 | 无 |
| `buildcraftbuilders:blocks/quarry` | 22 | 无 |
| `buildcraftbuilders:blocks/quarry_drill_collision` | 22 | 无 |
| `buildcraftbuilders:blocks/replacer` | 23 | 无 |
| `buildcraftcore:blocks/engine` | R0/07 | 已有 |
| `buildcraftcore:blocks/marker_path` | 19 | 无 |
| `buildcraftcore:blocks/marker_volume` | 19 | 无 |
| `buildcraftcore:blocks/spring` | 18 | 无 |
| `buildcraftenergy:blocks/mj_dynamo` | 06 | 无 |
| `buildcraftfactory:blocks/autoworkbench_item` | 16 | 无 |
| `buildcraftfactory:blocks/chute` | 16 | 无 |
| `buildcraftfactory:blocks/distiller` | 17 | 无 |
| `buildcraftfactory:blocks/flood_gate` | 15 | 无 |
| `buildcraftfactory:blocks/heat_exchange` | 17 | 无 |
| `buildcraftfactory:blocks/mining_well` | 15 | 无 |
| `buildcraftfactory:blocks/pump` | 15 | 无 |
| `buildcraftfactory:blocks/tank` | 14 | 无 |
| `buildcraftrobotics:blocks/requester` | 28 | 无 |
| `buildcraftrobotics:blocks/robot_processor` | 27 | 无 |
| `buildcraftrobotics:blocks/zone_planner` | 28 | 无 |
| `buildcraftsilicon:blocks/advanced_crafting_table` | 25 | 无 |
| `buildcraftsilicon:blocks/assembly_table` | 24 | 无 |
| `buildcraftsilicon:blocks/charging_table` | 25 | 无 |
| `buildcraftsilicon:blocks/integration_table` | 25 | 无 |
| `buildcraftsilicon:blocks/laser` | 24 | 无 |
| `buildcraftsilicon:blocks/programming_table` | 25 | 无 |
| `buildcrafttransport:blocks/filtered_buffer` | 09 | 无 |

## 标签

| 标签 | 成员数 | 成员归属 | 现在 |
|---|---|---|---|
| `c:item/gears/diamond` | 1 | 01 | 无 |
| `c:item/gears/gold` | 1 | 01 | 无 |
| `c:item/gears/iron` | 1 | 01 | 无 |
| `c:item/gears/stone` | 1 | 01 | 无 |
| `c:item/gears/wood` | 1 | 01 | 无 |
| `c:item/gears/wooden` | 1 | 01 | 无 |
| `c:item/gears` | 5 | 01 | 无 |
| `c:item/hidden_from_recipe_viewers` | 1 | 13 | 无 |
| `c:item/tools/wrench` | 1 | 01 | 无 |
| `minecraft:block/mineable/pickaxe` | 30 | 06、09、15、16、17、19、20、21、22、23、24、25、27、28、R0、R0/07 | 已有 |
| `minecraft:block/mineable/shovel` | 1 | 18 | 无 |
| `minecraft:item/enchantable/durability` | 1 | 22 | 无 |
| `minecraft:item/enchantable/mining` | 1 | 22 | 无 |
| `minecraft:item/enchantable/mining_loot` | 1 | 22 | 无 |
| `minecraft:item/enchantable/vanishing` | 1 | 22 | 无 |
| `randomium:item/randomium_blacklist` | 1 | 13 | 无 |

## 其它注册表

方块实体类型和菜单随各自的机器走；创造栏、实体类型列出备查。

- **block_entity_type**（36）：`buildcraftbuilders:entity_filler`（23）、`buildcraftbuilders:entity_builder`（21）、`buildcraftbuilders:entity_architect`（20）、`buildcraftbuilders:entity_library`（20）、`buildcraftbuilders:entity_replacer`（23）、`buildcraftbuilders:entity_marker_construction`（22）、`buildcraftbuilders:entity_quarry`（22）、`buildcraftbuilders:entity_quarry_drill_collision`（22）、`buildcraftcore:entity_engine_redstone`（R0/07）、`buildcraftcore:entity_engine_creative`（R0/07）、`buildcraftcore:entity_marker_path`（19）、`buildcraftcore:entity_marker_volume`（19）、`buildcraftenergy:entity_stone_engine`（R0/07）、`buildcraftenergy:entity_iron_engine`（R0/07）、`buildcraftenergy:entity_fe_engine`（R0/07）、`buildcraftenergy:entity_mj_dynamo`（06）、`buildcraftenergy:entity_spring`（18）、`buildcraftfactory:entity_tank`（14）、`buildcraftfactory:entity_pump`（15）、`buildcraftfactory:entity_flood_gate`（15）、`buildcraftfactory:entity_mining_well`（15）、`buildcraftfactory:entity_distiller`（17）、`buildcraftfactory:entity_heat_exchange`（17）、`buildcraftfactory:entity_autoworkbench_item`（16）、`buildcraftfactory:entity_chute`（16）、`buildcraftrobotics:entity_zone_planner`（28）、`buildcraftrobotics:entity_requester`（28）、`buildcraftrobotics:entity_robot_processor`（27）、`buildcraftsilicon:entity_laser`（24）、`buildcraftsilicon:entity_assembly_table`（24）、`buildcraftsilicon:entity_charging_table`（25）、`buildcraftsilicon:entity_integration_table`（25）、`buildcraftsilicon:entity_advanced_crafting_table`（25）、`buildcraftsilicon:entity_programming_table`（25）、`buildcrafttransport:entity_filtered_buffer`（09）、`buildcrafttransport:entity_pipe_holder`（R0/09）
- **creative_mode_tab**（6）：`buildcraft:main`（R0+各包）、`buildcraft:fluid`（05/18）、`buildcraft:boards`（26/27）、`buildcraft:facades`（13）、`buildcraft:pipes`（09/10/11）、`buildcraft:plugs`（08/12/13）
- **entity_type**（1）：`buildcraftrobotics:robot`（26）
- **fluid**（62）：`buildcraftenergy:spout_oil`（05/18）、`buildcraftenergy:spout_oil_flowing`（05/18）、`buildcraftenergy:oil`（05/18）、`buildcraftenergy:oil_flowing`（05/18）、`buildcraftenergy:oil_heat_1`（05/18）、`buildcraftenergy:oil_heat_1_flowing`（05/18）、`buildcraftenergy:oil_heat_2`（05/18）、`buildcraftenergy:oil_heat_2_flowing`（05/18）、`buildcraftenergy:oil_residue`（05/18）、`buildcraftenergy:oil_residue_flowing`（05/18）、`buildcraftenergy:oil_residue_heat_1`（05/18）、`buildcraftenergy:oil_residue_heat_1_flowing`（05/18）、`buildcraftenergy:oil_residue_heat_2`（05/18）、`buildcraftenergy:oil_residue_heat_2_flowing`（05/18）、`buildcraftenergy:oil_heavy`（05/18）、`buildcraftenergy:oil_heavy_flowing`（05/18）、`buildcraftenergy:oil_heavy_heat_1`（05/18）、`buildcraftenergy:oil_heavy_heat_1_flowing`（05/18）、`buildcraftenergy:oil_heavy_heat_2`（05/18）、`buildcraftenergy:oil_heavy_heat_2_flowing`（05/18）、`buildcraftenergy:oil_dense`（05/18）、`buildcraftenergy:oil_dense_flowing`（05/18）、`buildcraftenergy:oil_dense_heat_1`（05/18）、`buildcraftenergy:oil_dense_heat_1_flowing`（05/18）、`buildcraftenergy:oil_dense_heat_2`（05/18）、`buildcraftenergy:oil_dense_heat_2_flowing`（05/18）、`buildcraftenergy:oil_distilled`（05/18）、`buildcraftenergy:oil_distilled_flowing`（05/18）、`buildcraftenergy:oil_distilled_heat_1`（05/18）、`buildcraftenergy:oil_distilled_heat_1_flowing`（05/18）、`buildcraftenergy:oil_distilled_heat_2`（05/18）、`buildcraftenergy:oil_distilled_heat_2_flowing`（05/18）、`buildcraftenergy:fuel_dense`（05/18）、`buildcraftenergy:fuel_dense_flowing`（05/18）、`buildcraftenergy:fuel_dense_heat_1`（05/18）、`buildcraftenergy:fuel_dense_heat_1_flowing`（05/18）、`buildcraftenergy:fuel_dense_heat_2`（05/18）、`buildcraftenergy:fuel_dense_heat_2_flowing`（05/18）、`buildcraftenergy:fuel_mixed_heavy`（05/18）、`buildcraftenergy:fuel_mixed_heavy_flowing`（05/18）、`buildcraftenergy:fuel_mixed_heavy_heat_1`（05/18）、`buildcraftenergy:fuel_mixed_heavy_heat_1_flowing`（05/18）、`buildcraftenergy:fuel_mixed_heavy_heat_2`（05/18）、`buildcraftenergy:fuel_mixed_heavy_heat_2_flowing`（05/18）、`buildcraftenergy:fuel_light`（05/18）、`buildcraftenergy:fuel_light_flowing`（05/18）、`buildcraftenergy:fuel_light_heat_1`（05/18）、`buildcraftenergy:fuel_light_heat_1_flowing`（05/18）、`buildcraftenergy:fuel_light_heat_2`（05/18）、`buildcraftenergy:fuel_light_heat_2_flowing`（05/18）、`buildcraftenergy:fuel_mixed_light`（05/18）、`buildcraftenergy:fuel_mixed_light_flowing`（05/18）、`buildcraftenergy:fuel_mixed_light_heat_1`（05/18）、`buildcraftenergy:fuel_mixed_light_heat_1_flowing`（05/18）、`buildcraftenergy:fuel_mixed_light_heat_2`（05/18）、`buildcraftenergy:fuel_mixed_light_heat_2_flowing`（05/18）、`buildcraftenergy:fuel_gaseous`（05/18）、`buildcraftenergy:fuel_gaseous_flowing`（05/18）、`buildcraftenergy:fuel_gaseous_heat_1`（05/18）、`buildcraftenergy:fuel_gaseous_heat_1_flowing`（05/18）、`buildcraftenergy:fuel_gaseous_heat_2`（05/18）、`buildcraftenergy:fuel_gaseous_heat_2_flowing`（05/18）
- **fluid_type**（30）：`buildcraftenergy:oil`（05/18）、`buildcraftenergy:oil_heat_1`（05/18）、`buildcraftenergy:oil_heat_2`（05/18）、`buildcraftenergy:oil_residue`（05/18）、`buildcraftenergy:oil_residue_heat_1`（05/18）、`buildcraftenergy:oil_residue_heat_2`（05/18）、`buildcraftenergy:oil_heavy`（05/18）、`buildcraftenergy:oil_heavy_heat_1`（05/18）、`buildcraftenergy:oil_heavy_heat_2`（05/18）、`buildcraftenergy:oil_dense`（05/18）、`buildcraftenergy:oil_dense_heat_1`（05/18）、`buildcraftenergy:oil_dense_heat_2`（05/18）、`buildcraftenergy:oil_distilled`（05/18）、`buildcraftenergy:oil_distilled_heat_1`（05/18）、`buildcraftenergy:oil_distilled_heat_2`（05/18）、`buildcraftenergy:fuel_dense`（05/18）、`buildcraftenergy:fuel_dense_heat_1`（05/18）、`buildcraftenergy:fuel_dense_heat_2`（05/18）、`buildcraftenergy:fuel_mixed_heavy`（05/18）、`buildcraftenergy:fuel_mixed_heavy_heat_1`（05/18）、`buildcraftenergy:fuel_mixed_heavy_heat_2`（05/18）、`buildcraftenergy:fuel_light`（05/18）、`buildcraftenergy:fuel_light_heat_1`（05/18）、`buildcraftenergy:fuel_light_heat_2`（05/18）、`buildcraftenergy:fuel_mixed_light`（05/18）、`buildcraftenergy:fuel_mixed_light_heat_1`（05/18）、`buildcraftenergy:fuel_mixed_light_heat_2`（05/18）、`buildcraftenergy:fuel_gaseous`（05/18）、`buildcraftenergy:fuel_gaseous_heat_1`（05/18）、`buildcraftenergy:fuel_gaseous_heat_2`（05/18）
- **menu**（29）：`buildcraftbuilders:architect_menu`（20）、`buildcraftbuilders:builder_menu`（21）、`buildcraftbuilders:elibrary_menu`（20）、`buildcraftbuilders:filler_menu`（23）、`buildcraftbuilders:filler_planner_menu`（23）、`buildcraftbuilders:replacer_menu`（23）、`buildcraftcompat:propolis_pipe`（31）、`buildcraftcore:list_menu`（28）、`buildcraftenergy:engine_stone_menu`（R0/07）、`buildcraftenergy:engine_iron_menu`（R0/07）、`buildcraftenergy:engine_fe_menu`（R0/07）、`buildcraftenergy:dynamo_mj_menu`（?）、`buildcraftfactory:menu.autoworkbench_item`（16）、`buildcraftfactory:menu.heat_exchange`（17）、`buildcraftfactory:menu.chute`（16）、`buildcraftfactory:menu.tank`（14）、`buildcraftrobotics:menu.zone_planner`（28）、`buildcraftrobotics:menu.requester`（28）、`buildcraftrobotics:menu.robot_processor`（27）、`buildcraftsilicon:advanced_crafting_table_menu`（25）、`buildcraftsilicon:charging_table_menu`（25）、`buildcraftsilicon:assembly_table_menu`（24）、`buildcraftsilicon:gate_menu`（12）、`buildcraftsilicon:integration_table_menu`（25）、`buildcraftsilicon:programming_table_menu`（25）、`buildcrafttransport:pipe_diawood_menu`（R0/09）、`buildcrafttransport:pipe_diamond_menu`（R0/09）、`buildcrafttransport:pipe_filtered_buffer`（09）、`buildcrafttransport:pipe_emzuli_menu`（R0/09）
- **recipe_serializer**（10）：`buildcraftfactory:distillation`（17）、`buildcraftfactory:heat_exchange`（17）、`buildcraftsilicon:assembly`（24）、`buildcraftsilicon:gate_logic_change`（12）、`buildcraftsilicon:facade`（13）、`buildcraftsilicon:facade_swap`（13）、`buildcraftsilicon:integration`（?）、`buildcraftsilicon:programming`（25）、`buildcraftsilicon:robot_board_integration`（27）、`buildcrafttransport:pipe`（?）
- **recipe_type**（1）：`buildcraftsilicon:assembly`（24）
- **worldgen/feature**（1）：`buildcraftenergy:worldgen.feature.oil`（18）
- **neoforge:biome_modifier_serializers**（1）：`buildcraftenergy:oil_feature_injection`（18）
- **neoforge:ingredient_types**（1）：`buildcraftlib:strict_nbt`（?）
