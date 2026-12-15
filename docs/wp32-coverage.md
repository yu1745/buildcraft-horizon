# WP32 注册覆盖审计

运行 `python3 -B tools/coverage_audit.py --check` 复核。上游为 00392f77 的物化 1.21.1-neoforge，复用 WP01 的 Java 注册与循环展开。逐项对照 data 声明和 Rust 注册点。方块实体按本地注册名归并，引擎同类型共用菜单。语句从 BCCE 各模块构造字段、门和填充器循环展开，核对 Rust 字面量与构造模板。这是静态清单，不能证明触发条件、资源、客户端同步或存档行为。

|类别|上游|已移植|有意不移植|缺失|
|---|---:|---:|---:|---:|
|方块|66|66|0|0|
|物品|186|186|0|0|
|方块实体类型|36|36|0|0|
|菜单|29|29|0|0|
|配方|325|325|0|0|
|进度|192|185|0|7|
|语句与图案|182|151|0|31|
|实体|1|1|0|0|

## 缺失清单

- 进度 `buildcraftcore:guide`
- 进度 `buildcraftcore:list`
- 进度 `buildcraftenergy:fine_riches`
- 进度 `buildcraftenergy:sticky_dipping`
- 进度 `buildcrafttransport:colorful_electricial`
- 进度 `buildcrafttransport:logic_transportation`
- 进度 `buildcrafttransport:too_many_pipe_filters`
- 语句与图案 `BCBuildersStatements.PATTERN_ARC`
- 语句与图案 `BCBuildersStatements.PATTERN_CIRCLE`
- 语句与图案 `BCBuildersStatements.PATTERN_EIGHTH_SPHERE`
- 语句与图案 `BCBuildersStatements.PATTERN_HEMI_SPHERE`
- 语句与图案 `BCBuildersStatements.PATTERN_HEXAGON`
- 语句与图案 `BCBuildersStatements.PATTERN_OCTAGON`
- 语句与图案 `BCBuildersStatements.PATTERN_PENTAGON`
- 语句与图案 `BCBuildersStatements.PATTERN_QUARTER_SPHERE`
- 语句与图案 `BCBuildersStatements.PATTERN_SEMI_CIRCLE`
- 语句与图案 `BCBuildersStatements.PATTERN_SQUARE`
- 语句与图案 `BCBuildersStatements.PATTERN_TRIANGLE`
- 语句与图案 `buildcraft:extraction.preset.blue`
- 语句与图案 `buildcraft:extraction.preset.green`
- 语句与图案 `buildcraft:extraction.preset.red`
- 语句与图案 `buildcraft:extraction.preset.yellow`
- 语句与图案 `buildcraft:pipe.color.black`
- 语句与图案 `buildcraft:pipe.color.blue`
- 语句与图案 `buildcraft:pipe.color.brown`
- 语句与图案 `buildcraft:pipe.color.cyan`
- 语句与图案 `buildcraft:pipe.color.gray`
- 语句与图案 `buildcraft:pipe.color.green`
- 语句与图案 `buildcraft:pipe.color.light_blue`
- 语句与图案 `buildcraft:pipe.color.light_gray`
- 语句与图案 `buildcraft:pipe.color.lime`
- 语句与图案 `buildcraft:pipe.color.magenta`
- 语句与图案 `buildcraft:pipe.color.orange`
- 语句与图案 `buildcraft:pipe.color.pink`
- 语句与图案 `buildcraft:pipe.color.purple`
- 语句与图案 `buildcraft:pipe.color.red`
- 语句与图案 `buildcraft:pipe.color.white`
- 语句与图案 `buildcraft:pipe.color.yellow`

## 方块

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftbuilders:architect`|已移植|同名声明|
|`buildcraftbuilders:builder`|已移植|同名声明|
|`buildcraftbuilders:filler`|已移植|同名声明|
|`buildcraftbuilders:frame`|已移植|同名声明|
|`buildcraftbuilders:library`|已移植|同名声明|
|`buildcraftbuilders:marker_construction`|已移植|同名声明|
|`buildcraftbuilders:quarry`|已移植|同名声明|
|`buildcraftbuilders:quarry_drill_collision`|已移植|同名声明|
|`buildcraftbuilders:replacer`|已移植|同名声明|
|`buildcraftcore:engine`|已移植|同名声明|
|`buildcraftcore:marker_path`|已移植|同名声明|
|`buildcraftcore:marker_volume`|已移植|同名声明|
|`buildcraftcore:spring`|已移植|同名声明|
|`buildcraftenergy:fuel_dense`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_dense_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_dense_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_gaseous`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_gaseous_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_gaseous_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_light`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_light_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_light_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_mixed_heavy`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_mixed_heavy_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_mixed_heavy_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_mixed_light`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_mixed_light_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:fuel_mixed_light_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:mj_dynamo`|已移植|同名声明|
|`buildcraftenergy:oil`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_dense`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_dense_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_dense_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_distilled`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_distilled_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_distilled_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_heavy`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_heavy_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_heavy_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_residue`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_residue_heat_1`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:oil_residue_heat_2`|已移植|由 horizon/fluid 生成|
|`buildcraftenergy:spout_oil`|已移植|由 horizon/fluid 生成|
|`buildcraftfactory:autoworkbench_item`|已移植|同名声明|
|`buildcraftfactory:chute`|已移植|同名声明|
|`buildcraftfactory:distiller`|已移植|同名声明|
|`buildcraftfactory:flood_gate`|已移植|同名声明|
|`buildcraftfactory:heat_exchange`|已移植|同名声明|
|`buildcraftfactory:mining_well`|已移植|同名声明|
|`buildcraftfactory:pump`|已移植|同名声明|
|`buildcraftfactory:tank`|已移植|同名声明|
|`buildcraftfactory:tube`|已移植|同名声明|
|`buildcraftfactory:water_gel`|已移植|同名声明|
|`buildcraftrobotics:requester`|已移植|同名声明|
|`buildcraftrobotics:robot_processor`|已移植|同名声明|
|`buildcraftrobotics:zone_planner`|已移植|同名声明|
|`buildcraftsilicon:advanced_crafting_table`|已移植|同名声明|
|`buildcraftsilicon:assembly_table`|已移植|同名声明|
|`buildcraftsilicon:charging_table`|已移植|同名声明|
|`buildcraftsilicon:integration_table`|已移植|同名声明|
|`buildcraftsilicon:laser`|已移植|同名声明|
|`buildcraftsilicon:programming_table`|已移植|同名声明|
|`buildcrafttransport:filtered_buffer`|已移植|同名声明|
|`buildcrafttransport:pipe_holder`|已移植|同名声明|

## 物品

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftbuilders:architect`|已移植|同名声明|
|`buildcraftbuilders:blueprint`|已移植|同名声明|
|`buildcraftbuilders:builder`|已移植|同名声明|
|`buildcraftbuilders:filler`|已移植|同名声明|
|`buildcraftbuilders:filler_planner`|已移植|同名声明|
|`buildcraftbuilders:frame`|已移植|同名声明|
|`buildcraftbuilders:library`|已移植|同名声明|
|`buildcraftbuilders:marker_construction`|已移植|同名声明|
|`buildcraftbuilders:quarry`|已移植|同名声明|
|`buildcraftbuilders:replacer`|已移植|同名声明|
|`buildcraftbuilders:schematic_single`|已移植|同名声明|
|`buildcraftbuilders:template`|已移植|同名声明|
|`buildcraftcompat:pipe_item_propolis`|已移植|同名声明|
|`buildcraftcore:engine_creative`|已移植|同名声明|
|`buildcraftcore:engine_redstone`|已移植|同名声明|
|`buildcraftcore:fragile_fluid_shard`|已移植|同名声明|
|`buildcraftcore:gears/gear_diamond`|已移植|同名声明|
|`buildcraftcore:gears/gear_gold`|已移植|同名声明|
|`buildcraftcore:gears/gear_iron`|已移植|同名声明|
|`buildcraftcore:gears/gear_stone`|已移植|同名声明|
|`buildcraftcore:gears/gear_wood`|已移植|同名声明|
|`buildcraftcore:list`|已移植|同名声明|
|`buildcraftcore:map_location`|已移植|同名声明|
|`buildcraftcore:marker_connector`|已移植|同名声明|
|`buildcraftcore:marker_path`|已移植|随方块生成|
|`buildcraftcore:marker_volume`|已移植|随方块生成|
|`buildcraftcore:paintbrush/black`|已移植|同名声明|
|`buildcraftcore:paintbrush/blue`|已移植|同名声明|
|`buildcraftcore:paintbrush/brown`|已移植|同名声明|
|`buildcraftcore:paintbrush/clean`|已移植|同名声明|
|`buildcraftcore:paintbrush/cyan`|已移植|同名声明|
|`buildcraftcore:paintbrush/gray`|已移植|同名声明|
|`buildcraftcore:paintbrush/green`|已移植|同名声明|
|`buildcraftcore:paintbrush/light_blue`|已移植|同名声明|
|`buildcraftcore:paintbrush/light_gray`|已移植|同名声明|
|`buildcraftcore:paintbrush/lime`|已移植|同名声明|
|`buildcraftcore:paintbrush/magenta`|已移植|同名声明|
|`buildcraftcore:paintbrush/orange`|已移植|同名声明|
|`buildcraftcore:paintbrush/pink`|已移植|同名声明|
|`buildcraftcore:paintbrush/purple`|已移植|同名声明|
|`buildcraftcore:paintbrush/red`|已移植|同名声明|
|`buildcraftcore:paintbrush/white`|已移植|同名声明|
|`buildcraftcore:paintbrush/yellow`|已移植|同名声明|
|`buildcraftcore:redstone_control_module`|已移植|同名声明|
|`buildcraftcore:spring_oil`|已移植|同名声明|
|`buildcraftcore:spring_water`|已移植|同名声明|
|`buildcraftcore:volume_box`|已移植|同名声明|
|`buildcraftcore:wrench`|已移植|同名声明|
|`buildcraftenergy:engine_fe`|已移植|同名声明|
|`buildcraftenergy:engine_iron`|已移植|同名声明|
|`buildcraftenergy:engine_stone`|已移植|同名声明|
|`buildcraftenergy:fuel_dense/cool_bucket`|已移植|流体生成 buildcraftenergy:fuel_dense_bucket|
|`buildcraftenergy:fuel_dense/hot_bucket`|已移植|流体生成 buildcraftenergy:fuel_dense_heat_1_bucket|
|`buildcraftenergy:fuel_dense/searing_bucket`|已移植|流体生成 buildcraftenergy:fuel_dense_heat_2_bucket|
|`buildcraftenergy:fuel_gaseous/cool_bucket`|已移植|流体生成 buildcraftenergy:fuel_gaseous_bucket|
|`buildcraftenergy:fuel_gaseous/hot_bucket`|已移植|流体生成 buildcraftenergy:fuel_gaseous_heat_1_bucket|
|`buildcraftenergy:fuel_gaseous/searing_bucket`|已移植|流体生成 buildcraftenergy:fuel_gaseous_heat_2_bucket|
|`buildcraftenergy:fuel_light/cool_bucket`|已移植|流体生成 buildcraftenergy:fuel_light_bucket|
|`buildcraftenergy:fuel_light/hot_bucket`|已移植|流体生成 buildcraftenergy:fuel_light_heat_1_bucket|
|`buildcraftenergy:fuel_light/searing_bucket`|已移植|流体生成 buildcraftenergy:fuel_light_heat_2_bucket|
|`buildcraftenergy:fuel_mixed_heavy/cool_bucket`|已移植|流体生成 buildcraftenergy:fuel_mixed_heavy_bucket|
|`buildcraftenergy:fuel_mixed_heavy/hot_bucket`|已移植|流体生成 buildcraftenergy:fuel_mixed_heavy_heat_1_bucket|
|`buildcraftenergy:fuel_mixed_heavy/searing_bucket`|已移植|流体生成 buildcraftenergy:fuel_mixed_heavy_heat_2_bucket|
|`buildcraftenergy:fuel_mixed_light/cool_bucket`|已移植|流体生成 buildcraftenergy:fuel_mixed_light_bucket|
|`buildcraftenergy:fuel_mixed_light/hot_bucket`|已移植|流体生成 buildcraftenergy:fuel_mixed_light_heat_1_bucket|
|`buildcraftenergy:fuel_mixed_light/searing_bucket`|已移植|流体生成 buildcraftenergy:fuel_mixed_light_heat_2_bucket|
|`buildcraftenergy:mj_dynamo`|已移植|同名声明|
|`buildcraftenergy:oil/cool_bucket`|已移植|流体生成 buildcraftenergy:oil_bucket|
|`buildcraftenergy:oil/hot_bucket`|已移植|流体生成 buildcraftenergy:oil_heat_1_bucket|
|`buildcraftenergy:oil/searing_bucket`|已移植|流体生成 buildcraftenergy:oil_heat_2_bucket|
|`buildcraftenergy:oil_dense/cool_bucket`|已移植|流体生成 buildcraftenergy:oil_dense_bucket|
|`buildcraftenergy:oil_dense/hot_bucket`|已移植|流体生成 buildcraftenergy:oil_dense_heat_1_bucket|
|`buildcraftenergy:oil_dense/searing_bucket`|已移植|流体生成 buildcraftenergy:oil_dense_heat_2_bucket|
|`buildcraftenergy:oil_distilled/cool_bucket`|已移植|流体生成 buildcraftenergy:oil_distilled_bucket|
|`buildcraftenergy:oil_distilled/hot_bucket`|已移植|流体生成 buildcraftenergy:oil_distilled_heat_1_bucket|
|`buildcraftenergy:oil_distilled/searing_bucket`|已移植|流体生成 buildcraftenergy:oil_distilled_heat_2_bucket|
|`buildcraftenergy:oil_heavy/cool_bucket`|已移植|流体生成 buildcraftenergy:oil_heavy_bucket|
|`buildcraftenergy:oil_heavy/hot_bucket`|已移植|流体生成 buildcraftenergy:oil_heavy_heat_1_bucket|
|`buildcraftenergy:oil_heavy/searing_bucket`|已移植|流体生成 buildcraftenergy:oil_heavy_heat_2_bucket|
|`buildcraftenergy:oil_residue/cool_bucket`|已移植|流体生成 buildcraftenergy:oil_residue_bucket|
|`buildcraftenergy:oil_residue/hot_bucket`|已移植|流体生成 buildcraftenergy:oil_residue_heat_1_bucket|
|`buildcraftenergy:oil_residue/searing_bucket`|已移植|流体生成 buildcraftenergy:oil_residue_heat_2_bucket|
|`buildcraftfactory:autoworkbench_item`|已移植|同名声明|
|`buildcraftfactory:chute`|已移植|同名声明|
|`buildcraftfactory:distiller`|已移植|同名声明|
|`buildcraftfactory:flood_gate`|已移植|同名声明|
|`buildcraftfactory:gel`|已移植|同名声明|
|`buildcraftfactory:heat_exchange`|已移植|同名声明|
|`buildcraftfactory:mining_well`|已移植|同名声明|
|`buildcraftfactory:pump`|已移植|同名声明|
|`buildcraftfactory:tank`|已移植|同名声明|
|`buildcraftfactory:water_gel`|已移植|同名声明|
|`buildcraftlib:guide`|已移植|同名声明|
|`buildcraftrobotics:controller`|已移植|同名声明|
|`buildcraftrobotics:hard_disk`|已移植|同名声明|
|`buildcraftrobotics:redstone_board`|已移植|同名声明|
|`buildcraftrobotics:requester`|已移植|同名声明|
|`buildcraftrobotics:robot`|已移植|同名声明|
|`buildcraftrobotics:robot_processor`|已移植|同名声明|
|`buildcraftrobotics:robot_station`|已移植|同名声明|
|`buildcraftrobotics:zone_planner`|已移植|同名声明|
|`buildcraftsilicon:advanced_crafting_table`|已移植|同名声明|
|`buildcraftsilicon:assembly_table`|已移植|同名声明|
|`buildcraftsilicon:charging_table`|已移植|同名声明|
|`buildcraftsilicon:gate_copier`|已移植|同名声明|
|`buildcraftsilicon:integration_table`|已移植|同名声明|
|`buildcraftsilicon:laser`|已移植|同名声明|
|`buildcraftsilicon:plug/facade`|已移植|同名声明|
|`buildcraftsilicon:plug/gate`|已移植|同名声明|
|`buildcraftsilicon:plug/lens`|已移植|同名声明|
|`buildcraftsilicon:plug/light_sensor`|已移植|同名声明|
|`buildcraftsilicon:plug/pulsar`|已移植|同名声明|
|`buildcraftsilicon:plug/timer`|已移植|同名声明|
|`buildcraftsilicon:programming_table`|已移植|同名声明|
|`buildcraftsilicon:redstone_chipset/diamond`|已移植|同名声明|
|`buildcraftsilicon:redstone_chipset/gold`|已移植|同名声明|
|`buildcraftsilicon:redstone_chipset/iron`|已移植|同名声明|
|`buildcraftsilicon:redstone_chipset/quartz`|已移植|同名声明|
|`buildcraftsilicon:redstone_chipset/red`|已移植|同名声明|
|`buildcraftsilicon:redstone_crystal`|已移植|同名声明|
|`buildcrafttransport:clay_fluid`|已移植|同名声明|
|`buildcrafttransport:clay_item`|已移植|同名声明|
|`buildcrafttransport:cobblestone_fe`|已移植|同名声明|
|`buildcrafttransport:cobblestone_fluid`|已移植|同名声明|
|`buildcrafttransport:cobblestone_item`|已移植|同名声明|
|`buildcrafttransport:cobblestone_power`|已移植|同名声明|
|`buildcrafttransport:daizuli_item`|已移植|同名声明|
|`buildcrafttransport:diamond_fe`|已移植|同名声明|
|`buildcrafttransport:diamond_fluid`|已移植|同名声明|
|`buildcrafttransport:diamond_item`|已移植|同名声明|
|`buildcrafttransport:diamond_power`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_fe`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_fluid`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_item`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_power`|已移植|同名声明|
|`buildcrafttransport:emzuli_item`|已移植|同名声明|
|`buildcrafttransport:filtered_buffer`|已移植|同名声明|
|`buildcrafttransport:gold_fe`|已移植|同名声明|
|`buildcrafttransport:gold_fluid`|已移植|同名声明|
|`buildcrafttransport:gold_item`|已移植|同名声明|
|`buildcrafttransport:gold_power`|已移植|同名声明|
|`buildcrafttransport:iron_fe`|已移植|同名声明|
|`buildcrafttransport:iron_fluid`|已移植|同名声明|
|`buildcrafttransport:iron_item`|已移植|同名声明|
|`buildcrafttransport:iron_power`|已移植|同名声明|
|`buildcrafttransport:lapis_item`|已移植|同名声明|
|`buildcrafttransport:obsidian_item`|已移植|同名声明|
|`buildcrafttransport:plug_blocker`|已移植|同名声明|
|`buildcrafttransport:plug_power_adaptor`|已移植|同名声明|
|`buildcrafttransport:quartz_fe`|已移植|同名声明|
|`buildcrafttransport:quartz_fluid`|已移植|同名声明|
|`buildcrafttransport:quartz_item`|已移植|同名声明|
|`buildcrafttransport:quartz_power`|已移植|同名声明|
|`buildcrafttransport:sandstone_fe`|已移植|同名声明|
|`buildcrafttransport:sandstone_fluid`|已移植|同名声明|
|`buildcrafttransport:sandstone_item`|已移植|同名声明|
|`buildcrafttransport:sandstone_power`|已移植|同名声明|
|`buildcrafttransport:stone_fe`|已移植|同名声明|
|`buildcrafttransport:stone_fluid`|已移植|同名声明|
|`buildcrafttransport:stone_item`|已移植|同名声明|
|`buildcrafttransport:stone_power`|已移植|同名声明|
|`buildcrafttransport:stripes_item`|已移植|同名声明|
|`buildcrafttransport:structure`|已移植|同名声明|
|`buildcrafttransport:void_fluid`|已移植|同名声明|
|`buildcrafttransport:void_item`|已移植|同名声明|
|`buildcrafttransport:waterproof`|已移植|同名声明|
|`buildcrafttransport:wire/black`|已移植|同名声明|
|`buildcrafttransport:wire/blue`|已移植|同名声明|
|`buildcrafttransport:wire/brown`|已移植|同名声明|
|`buildcrafttransport:wire/cyan`|已移植|同名声明|
|`buildcrafttransport:wire/gray`|已移植|同名声明|
|`buildcrafttransport:wire/green`|已移植|同名声明|
|`buildcrafttransport:wire/light_blue`|已移植|同名声明|
|`buildcrafttransport:wire/light_gray`|已移植|同名声明|
|`buildcrafttransport:wire/lime`|已移植|同名声明|
|`buildcrafttransport:wire/magenta`|已移植|同名声明|
|`buildcrafttransport:wire/orange`|已移植|同名声明|
|`buildcrafttransport:wire/pink`|已移植|同名声明|
|`buildcrafttransport:wire/purple`|已移植|同名声明|
|`buildcrafttransport:wire/red`|已移植|同名声明|
|`buildcrafttransport:wire/white`|已移植|同名声明|
|`buildcrafttransport:wire/yellow`|已移植|同名声明|
|`buildcrafttransport:wood_fe`|已移植|同名声明|
|`buildcrafttransport:wood_fluid`|已移植|同名声明|
|`buildcrafttransport:wood_item`|已移植|同名声明|
|`buildcrafttransport:wood_power`|已移植|同名声明|

## 方块实体类型

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftbuilders:entity_architect`|已移植|Registrar.block_entity_type → architect|
|`buildcraftbuilders:entity_builder`|已移植|Registrar.block_entity_type → builder|
|`buildcraftbuilders:entity_filler`|已移植|Registrar.block_entity_type → filler|
|`buildcraftbuilders:entity_library`|已移植|Registrar.block_entity_type → library|
|`buildcraftbuilders:entity_marker_construction`|已移植|Registrar.block_entity_type → marker_construction|
|`buildcraftbuilders:entity_quarry`|已移植|Registrar.block_entity_type → quarry|
|`buildcraftbuilders:entity_quarry_drill_collision`|已移植|采石场主机持有碰撞格归属，省去独立子实体（WP22）|
|`buildcraftbuilders:entity_replacer`|已移植|Registrar.block_entity_type → replacer|
|`buildcraftcore:entity_engine_creative`|已移植|Registrar.block_entity_type → engine|
|`buildcraftcore:entity_engine_redstone`|已移植|Registrar.block_entity_type → engine|
|`buildcraftcore:entity_marker_path`|已移植|Registrar.block_entity_type → marker_path|
|`buildcraftcore:entity_marker_volume`|已移植|Registrar.block_entity_type → marker_volume|
|`buildcraftenergy:entity_fe_engine`|已移植|Registrar.block_entity_type → engine|
|`buildcraftenergy:entity_iron_engine`|已移植|Registrar.block_entity_type → engine|
|`buildcraftenergy:entity_mj_dynamo`|已移植|Registrar.block_entity_type → mj_dynamo|
|`buildcraftenergy:entity_spring`|已移植|Registrar.block_entity_type → spring|
|`buildcraftenergy:entity_stone_engine`|已移植|Registrar.block_entity_type → engine|
|`buildcraftfactory:entity_autoworkbench_item`|已移植|Registrar.block_entity_type → autoworkbench_item|
|`buildcraftfactory:entity_chute`|已移植|Registrar.block_entity_type → chute|
|`buildcraftfactory:entity_distiller`|已移植|Registrar.block_entity_type → distiller|
|`buildcraftfactory:entity_flood_gate`|已移植|Registrar.block_entity_type → flood_gate|
|`buildcraftfactory:entity_heat_exchange`|已移植|Registrar.block_entity_type → heat_exchange|
|`buildcraftfactory:entity_mining_well`|已移植|Registrar.block_entity_type → mining_well|
|`buildcraftfactory:entity_pump`|已移植|Registrar.block_entity_type → pump|
|`buildcraftfactory:entity_tank`|已移植|Registrar.block_entity_type → tank|
|`buildcraftrobotics:entity_requester`|已移植|Registrar.block_entity_type → requester|
|`buildcraftrobotics:entity_robot_processor`|已移植|Registrar.block_entity_type → robot_processor|
|`buildcraftrobotics:entity_zone_planner`|已移植|Registrar.block_entity_type → zone_planner|
|`buildcraftsilicon:entity_advanced_crafting_table`|已移植|Registrar.block_entity_type → advanced_crafting_table|
|`buildcraftsilicon:entity_assembly_table`|已移植|Registrar.block_entity_type → assembly_table|
|`buildcraftsilicon:entity_charging_table`|已移植|Registrar.block_entity_type → charging_table|
|`buildcraftsilicon:entity_integration_table`|已移植|Registrar.block_entity_type → integration_table|
|`buildcraftsilicon:entity_laser`|已移植|Registrar.block_entity_type → laser|
|`buildcraftsilicon:entity_programming_table`|已移植|Registrar.block_entity_type → programming_table|
|`buildcrafttransport:entity_filtered_buffer`|已移植|Registrar.block_entity_type → filtered_buffer|
|`buildcrafttransport:entity_pipe_holder`|已移植|Registrar.block_entity_type → pipe|

## 菜单

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftbuilders:architect_menu`|已移植|buildcraftbuilders:architect|
|`buildcraftbuilders:builder_menu`|已移植|buildcraftbuilders:builder|
|`buildcraftbuilders:elibrary_menu`|已移植|buildcraftbuilders:library|
|`buildcraftbuilders:filler_menu`|已移植|buildcraftbuilders:filler|
|`buildcraftbuilders:filler_planner_menu`|已移植|buildcraftbuilders:filler_planner|
|`buildcraftbuilders:replacer_menu`|已移植|buildcraftbuilders:replacer|
|`buildcraftcompat:propolis_pipe`|已移植|buildcraftcompat:propolis_pipe|
|`buildcraftcore:list_menu`|已移植|buildcraftcore:list|
|`buildcraftenergy:dynamo_mj_menu`|已移植|buildcraftenergy:mj_dynamo|
|`buildcraftenergy:engine_fe_menu`|已移植|buildcraftenergy:engine_stone，按引擎类型分屏|
|`buildcraftenergy:engine_iron_menu`|已移植|buildcraftenergy:engine_stone，按引擎类型分屏|
|`buildcraftenergy:engine_stone_menu`|已移植|buildcraftenergy:engine_stone，按引擎类型分屏|
|`buildcraftfactory:menu.autoworkbench_item`|已移植|buildcraftfactory:autoworkbench_item|
|`buildcraftfactory:menu.chute`|已移植|buildcraftfactory:chute|
|`buildcraftfactory:menu.heat_exchange`|已移植|buildcraftfactory:heat_exchange|
|`buildcraftfactory:menu.tank`|已移植|buildcraftfactory:tank|
|`buildcraftrobotics:menu.requester`|已移植|buildcraftrobotics:requester|
|`buildcraftrobotics:menu.robot_processor`|已移植|buildcraftrobotics:robot_processor|
|`buildcraftrobotics:menu.zone_planner`|已移植|buildcraftrobotics:zone_planner|
|`buildcraftsilicon:advanced_crafting_table_menu`|已移植|buildcraftsilicon:advanced_crafting_table|
|`buildcraftsilicon:assembly_table_menu`|已移植|buildcraftsilicon:assembly_table|
|`buildcraftsilicon:charging_table_menu`|已移植|buildcraftsilicon:charging_table|
|`buildcraftsilicon:gate_menu`|已移植|buildcraftsilicon:gate|
|`buildcraftsilicon:integration_table_menu`|已移植|buildcraftsilicon:integration_table|
|`buildcraftsilicon:programming_table_menu`|已移植|buildcraftsilicon:programming_table|
|`buildcrafttransport:pipe_diamond_menu`|已移植|buildcrafttransport:pipe_diamond|
|`buildcrafttransport:pipe_diawood_menu`|已移植|buildcrafttransport:pipe_diamond_wood|
|`buildcrafttransport:pipe_emzuli_menu`|已移植|buildcrafttransport:pipe_emzuli|
|`buildcrafttransport:pipe_filtered_buffer`|已移植|buildcrafttransport:filtered_buffer|

## 配方

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftbuilders:architect`|已移植|同名声明|
|`buildcraftbuilders:blueprint`|已移植|同名声明|
|`buildcraftbuilders:builder`|已移植|同名声明|
|`buildcraftbuilders:filler`|已移植|同名声明|
|`buildcraftbuilders:filler_planner`|已移植|同名声明|
|`buildcraftbuilders:library`|已移植|同名声明|
|`buildcraftbuilders:marker_construction`|已移植|同名声明|
|`buildcraftbuilders:quarry`|已移植|同名声明|
|`buildcraftbuilders:replacer`|已移植|同名声明|
|`buildcraftbuilders:schematic_single`|已移植|同名声明|
|`buildcraftbuilders:template`|已移植|同名声明|
|`buildcraftcompat:pipe_item_propolis`|已移植|同名声明|
|`buildcraftcore:engine_redstone`|已移植|同名声明|
|`buildcraftcore:gears/gear_diamond`|已移植|同名声明|
|`buildcraftcore:gears/gear_gold`|已移植|同名声明|
|`buildcraftcore:gears/gear_iron`|已移植|同名声明|
|`buildcraftcore:gears/gear_stone`|已移植|同名声明|
|`buildcraftcore:gears/gear_wood`|已移植|同名声明|
|`buildcraftcore:list`|已移植|同名声明|
|`buildcraftcore:map_location`|已移植|同名声明|
|`buildcraftcore:marker_connector`|已移植|同名声明|
|`buildcraftcore:marker_path`|已移植|同名声明|
|`buildcraftcore:marker_volume`|已移植|同名声明|
|`buildcraftcore:paintbrush/black`|已移植|同名声明|
|`buildcraftcore:paintbrush/blue`|已移植|同名声明|
|`buildcraftcore:paintbrush/brown`|已移植|同名声明|
|`buildcraftcore:paintbrush/clean`|已移植|同名声明|
|`buildcraftcore:paintbrush/cyan`|已移植|同名声明|
|`buildcraftcore:paintbrush/gray`|已移植|同名声明|
|`buildcraftcore:paintbrush/green`|已移植|同名声明|
|`buildcraftcore:paintbrush/light_blue`|已移植|同名声明|
|`buildcraftcore:paintbrush/light_gray`|已移植|同名声明|
|`buildcraftcore:paintbrush/lime`|已移植|同名声明|
|`buildcraftcore:paintbrush/magenta`|已移植|同名声明|
|`buildcraftcore:paintbrush/orange`|已移植|同名声明|
|`buildcraftcore:paintbrush/pink`|已移植|同名声明|
|`buildcraftcore:paintbrush/purple`|已移植|同名声明|
|`buildcraftcore:paintbrush/red`|已移植|同名声明|
|`buildcraftcore:paintbrush/white`|已移植|同名声明|
|`buildcraftcore:paintbrush/yellow`|已移植|同名声明|
|`buildcraftcore:redstone_control_module`|已移植|同名声明|
|`buildcraftcore:volume_box`|已移植|同名声明|
|`buildcraftcore:wrench`|已移植|同名声明|
|`buildcraftenergy:combustion_engine`|已移植|同名声明|
|`buildcraftenergy:fe_engine`|已移植|同名声明|
|`buildcraftenergy:mj_dynamo`|已移植|同名声明|
|`buildcraftenergy:residue_to_pipe_sealant`|已移植|buildcrafttransport:residue_to_waterproof|
|`buildcraftenergy:stirling_engine`|已移植|同名声明|
|`buildcraftfactory:autowork_bench_1`|已移植|同名声明|
|`buildcraftfactory:autowork_bench_2`|已移植|同名声明|
|`buildcraftfactory:chute`|已移植|同名声明|
|`buildcraftfactory:distiller`|已移植|同名声明|
|`buildcraftfactory:distiller/buildcraftenergy/fuel_mixed_heavy_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/fuel_mixed_light`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_dense_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_distilled`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_distilled_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_heavy_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/buildcraftenergy/oil_heavy_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/classic_oil`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/classic_oil_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/classic_oil_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/forestry/bio_ethanol`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:distiller/forestry/ethanol`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:flood_gate`|已移植|同名声明|
|`buildcraftfactory:heat_exchange`|已移植|同名声明|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_dense_heat_1_to_fuel_dense`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_dense_heat_2_to_fuel_dense_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_gaseous_heat_1_to_fuel_gaseous`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_gaseous_heat_2_to_fuel_gaseous_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_light_heat_1_to_fuel_light`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_light_heat_2_to_fuel_light_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_heavy_heat_1_to_fuel_mixed_heavy`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_heavy_heat_2_to_fuel_mixed_heavy_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_light_heat_1_to_fuel_mixed_light`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/fuel_mixed_light_heat_2_to_fuel_mixed_light_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_dense_heat_1_to_oil_dense`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_dense_heat_2_to_oil_dense_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_distilled_heat_1_to_oil_distilled`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_distilled_heat_2_to_oil_distilled_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heat_1_to_oil`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heat_2_to_oil_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heavy_heat_1_to_oil_heavy`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_heavy_heat_2_to_oil_heavy_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_residue_heat_1_to_oil_residue`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/buildcraftenergy/oil_residue_heat_2_to_oil_residue_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/cooling/minecraft/lava_consumed`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_dense_heat_1_to_fuel_dense_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_dense_to_fuel_dense_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_gaseous_heat_1_to_fuel_gaseous_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_gaseous_to_fuel_gaseous_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_light_heat_1_to_fuel_light_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_light_to_fuel_light_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_heavy_heat_1_to_fuel_mixed_heavy_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_heavy_to_fuel_mixed_heavy_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_light_heat_1_to_fuel_mixed_light_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/fuel_mixed_light_to_fuel_mixed_light_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_dense_heat_1_to_oil_dense_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_dense_to_oil_dense_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_distilled_heat_1_to_oil_distilled_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_distilled_to_oil_distilled_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_heat_1_to_oil_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_heavy_heat_1_to_oil_heavy_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_heavy_to_oil_heavy_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_residue_heat_1_to_oil_residue_heat_2`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_residue_to_oil_residue_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/buildcraftenergy/oil_to_oil_heat_1`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:heat_exchanger/heating/minecraft/water_consumed`|已移植|refinery/recipe 内的机器配方|
|`buildcraftfactory:mining_well`|已移植|同名声明|
|`buildcraftfactory:pump`|已移植|同名声明|
|`buildcraftfactory:tank`|已移植|同名声明|
|`buildcraftfactory:water_gel`|已移植|同名声明|
|`buildcraftfactory:water_gel_to_bucket`|已移植|同名声明|
|`buildcraftlib:guide_book`|已移植|同名声明|
|`buildcraftrobotics:assembly/hard_disk`|已移植|同名声明|
|`buildcraftrobotics:controller`|已移植|同名声明|
|`buildcraftrobotics:integration_table/robot_board_integration`|已移植|同名声明|
|`buildcraftrobotics:programming_table/beekeeper`|已移植|同名声明|
|`buildcraftrobotics:programming_table/bomber`|已移植|同名声明|
|`buildcraftrobotics:programming_table/builder`|已移植|同名声明|
|`buildcraftrobotics:programming_table/butcher`|已移植|同名声明|
|`buildcraftrobotics:programming_table/carrier`|已移植|同名声明|
|`buildcraftrobotics:programming_table/delivery`|已移植|同名声明|
|`buildcraftrobotics:programming_table/farmer`|已移植|同名声明|
|`buildcraftrobotics:programming_table/fisher`|已移植|同名声明|
|`buildcraftrobotics:programming_table/fluid_carrier`|已移植|同名声明|
|`buildcraftrobotics:programming_table/harvester`|已移植|同名声明|
|`buildcraftrobotics:programming_table/knight`|已移植|同名声明|
|`buildcraftrobotics:programming_table/leave_cutter`|已移植|同名声明|
|`buildcraftrobotics:programming_table/lumberjack`|已移植|同名声明|
|`buildcraftrobotics:programming_table/miner`|已移植|同名声明|
|`buildcraftrobotics:programming_table/picker`|已移植|同名声明|
|`buildcraftrobotics:programming_table/planter`|已移植|同名声明|
|`buildcraftrobotics:programming_table/pump`|已移植|同名声明|
|`buildcraftrobotics:programming_table/shepherd`|已移植|同名声明|
|`buildcraftrobotics:programming_table/shovelman`|已移植|同名声明|
|`buildcraftrobotics:programming_table/stripes`|已移植|同名声明|
|`buildcraftrobotics:redstone_board`|已移植|同名声明|
|`buildcraftrobotics:requester`|已移植|同名声明|
|`buildcraftrobotics:robot`|已移植|同名声明|
|`buildcraftrobotics:robot_processor`|已移植|同名声明|
|`buildcraftrobotics:robot_station`|已移植|同名声明|
|`buildcraftrobotics:zone_planner`|已移植|同名声明|
|`buildcraftsilicon:advanced_crafting_table`|已移植|同名声明|
|`buildcraftsilicon:assembly/diamond_chipset`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/and_gold_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/and_iron_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/and_nether_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_gold_diamond`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_gold_lapis`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_gold_quartz`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_iron_diamond`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_iron_lapis`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_iron_quartz`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_nether_brick_diamond`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_nether_brick_lapis`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/and_nether_brick_quartz`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_gold_diamond`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_gold_lapis`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_gold_quartz`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_iron_diamond`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_iron_lapis`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_iron_quartz`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_nether_brick_diamond`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_nether_brick_lapis`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/modifier/or_nether_brick_quartz`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/or_gold_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/or_iron_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate/or_nether_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gate_copier`|已移植|同名声明|
|`buildcraftsilicon:assembly/gold_chipset`|已移植|同名声明|
|`buildcraftsilicon:assembly/iron_chipset`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/black`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/blue`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/brown`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/cyan`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/gray`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/green`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/light_blue`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/light_gray`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/lime`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/magenta`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/orange`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/pink`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/purple`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/red`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/white`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/filter/yellow`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/lens_filter`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/lens_regular`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/black`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/blue`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/brown`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/cyan`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/gray`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/green`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/light_blue`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/light_gray`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/lime`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/magenta`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/orange`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/pink`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/purple`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/red`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/white`|已移植|同名声明|
|`buildcraftsilicon:assembly/lens/regular/yellow`|已移植|同名声明|
|`buildcraftsilicon:assembly/light_sensor`|已移植|同名声明|
|`buildcraftsilicon:assembly/plug_pulsar`|已移植|同名声明|
|`buildcraftsilicon:assembly/plug_timer`|已移植|同名声明|
|`buildcraftsilicon:assembly/quartz_chipset`|已移植|同名声明|
|`buildcraftsilicon:assembly/redstone_chipset`|已移植|同名声明|
|`buildcraftsilicon:assembly/redstone_crystal`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/black`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/blue`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/brown`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/cyan`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/gray`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/green`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/light_blue`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/light_gray`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/lime`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/magenta`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/orange`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/pink`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/purple`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/red`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/white`|已移植|同名声明|
|`buildcraftsilicon:assembly/wire/yellow`|已移植|同名声明|
|`buildcraftsilicon:assembly_table`|已移植|同名声明|
|`buildcraftsilicon:charging_table`|已移植|同名声明|
|`buildcraftsilicon:integration_table`|已移植|同名声明|
|`buildcraftsilicon:laser`|已移植|同名声明|
|`buildcraftsilicon:plug_gate_create/clay_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:plug_gate_create/iron_lapis`|已移植|同名声明|
|`buildcraftsilicon:plug_gate_create/iron_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:plug_gate_create/iron_quartz`|已移植|同名声明|
|`buildcraftsilicon:plug_gate_create/nether_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:programming_table`|已移植|同名声明|
|`buildcraftsilicon:special/facade`|已移植|组装台按材料动态生成|
|`buildcraftsilicon:special/facade_swap`|已移植|同名声明|
|`buildcraftsilicon:special/gate_logic_change`|已移植|同名声明|
|`buildcrafttransport:clay_fluid`|已移植|同名声明|
|`buildcrafttransport:clay_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:clay_item`|已移植|同名声明|
|`buildcrafttransport:cobblestone_fe`|已移植|同名声明|
|`buildcrafttransport:cobblestone_fe_undo`|已移植|同名声明|
|`buildcrafttransport:cobblestone_fluid`|已移植|同名声明|
|`buildcrafttransport:cobblestone_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:cobblestone_item`|已移植|同名声明|
|`buildcrafttransport:cobblestone_power`|已移植|同名声明|
|`buildcrafttransport:cobblestone_power_undo`|已移植|同名声明|
|`buildcrafttransport:daizuli_item`|已移植|同名声明|
|`buildcrafttransport:diamond_fe`|已移植|同名声明|
|`buildcrafttransport:diamond_fe_undo`|已移植|同名声明|
|`buildcrafttransport:diamond_fluid`|已移植|同名声明|
|`buildcrafttransport:diamond_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:diamond_item`|已移植|同名声明|
|`buildcrafttransport:diamond_power`|已移植|同名声明|
|`buildcrafttransport:diamond_power_undo`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_fe`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_fe_undo`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_fluid`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_item`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_power`|已移植|同名声明|
|`buildcrafttransport:diamond_wood_power_undo`|已移植|同名声明|
|`buildcrafttransport:emzuli_item`|已移植|同名声明|
|`buildcrafttransport:emzuli_item_undo`|已移植|同名声明|
|`buildcrafttransport:filtered_buffer`|已移植|同名声明|
|`buildcrafttransport:gold_fe`|已移植|同名声明|
|`buildcrafttransport:gold_fe_undo`|已移植|同名声明|
|`buildcrafttransport:gold_fluid`|已移植|同名声明|
|`buildcrafttransport:gold_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:gold_item`|已移植|同名声明|
|`buildcrafttransport:gold_power`|已移植|同名声明|
|`buildcrafttransport:gold_power_undo`|已移植|同名声明|
|`buildcrafttransport:iron_fe`|已移植|同名声明|
|`buildcrafttransport:iron_fe_undo`|已移植|同名声明|
|`buildcrafttransport:iron_fluid`|已移植|同名声明|
|`buildcrafttransport:iron_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:iron_item`|已移植|同名声明|
|`buildcrafttransport:iron_power`|已移植|同名声明|
|`buildcrafttransport:iron_power_undo`|已移植|同名声明|
|`buildcrafttransport:lapis_item`|已移植|同名声明|
|`buildcrafttransport:obsidian_item`|已移植|同名声明|
|`buildcrafttransport:plug_blocker`|已移植|同名声明|
|`buildcrafttransport:plug_power_adaptor`|已移植|同名声明|
|`buildcrafttransport:quartz_fe`|已移植|同名声明|
|`buildcrafttransport:quartz_fe_undo`|已移植|同名声明|
|`buildcrafttransport:quartz_fluid`|已移植|同名声明|
|`buildcrafttransport:quartz_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:quartz_item`|已移植|同名声明|
|`buildcrafttransport:quartz_power`|已移植|同名声明|
|`buildcrafttransport:quartz_power_undo`|已移植|同名声明|
|`buildcrafttransport:residue_to_waterproof`|已移植|同名声明|
|`buildcrafttransport:sandstone_fe`|已移植|同名声明|
|`buildcrafttransport:sandstone_fe_undo`|已移植|同名声明|
|`buildcrafttransport:sandstone_fluid`|已移植|同名声明|
|`buildcrafttransport:sandstone_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:sandstone_item`|已移植|同名声明|
|`buildcrafttransport:sandstone_power`|已移植|同名声明|
|`buildcrafttransport:sandstone_power_undo`|已移植|同名声明|
|`buildcrafttransport:stone_fe`|已移植|同名声明|
|`buildcrafttransport:stone_fe_undo`|已移植|同名声明|
|`buildcrafttransport:stone_fluid`|已移植|同名声明|
|`buildcrafttransport:stone_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:stone_item`|已移植|同名声明|
|`buildcrafttransport:stone_power`|已移植|同名声明|
|`buildcrafttransport:stone_power_undo`|已移植|同名声明|
|`buildcrafttransport:stripes_item`|已移植|同名声明|
|`buildcrafttransport:structure`|已移植|同名声明|
|`buildcrafttransport:void_fluid`|已移植|同名声明|
|`buildcrafttransport:void_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:void_item`|已移植|同名声明|
|`buildcrafttransport:waterproof`|已移植|同名声明|
|`buildcrafttransport:wood_fe`|已移植|同名声明|
|`buildcrafttransport:wood_fe_undo`|已移植|同名声明|
|`buildcrafttransport:wood_fluid`|已移植|同名声明|
|`buildcrafttransport:wood_fluid_undo`|已移植|同名声明|
|`buildcrafttransport:wood_item`|已移植|同名声明|
|`buildcrafttransport:wood_power`|已移植|同名声明|
|`buildcrafttransport:wood_power_undo`|已移植|同名声明|

## 进度

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftbuilders:architect`|已移植|同名声明|
|`buildcraftbuilders:building_for_the_future`|已移植|同名声明|
|`buildcraftbuilders:destroying_the_world`|已移植|同名声明|
|`buildcraftbuilders:diggy_diggy_hole`|已移植|同名声明|
|`buildcraftbuilders:paving_the_way`|已移植|同名声明|
|`buildcraftbuilders:shaping_the_world`|已移植|同名声明|
|`buildcraftbuilders:start_of_something_big`|已移植|同名声明|
|`buildcraftcore:free_power`|已移植|同名声明|
|`buildcraftcore:gears`|已移植|同名声明|
|`buildcraftcore:guide`|缺失|未找到对应注册|
|`buildcraftcore:list`|缺失|未找到对应注册|
|`buildcraftcore:markers`|已移植|同名声明|
|`buildcraftcore:path_markers`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/engine_redstone`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/gears/gear_diamond`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/gears/gear_gold`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/gears/gear_stone`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/gears/gear_wood`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/black`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/blue`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/brown`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/clean`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/cyan`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/gray`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/green`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/light_blue`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/light_gray`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/lime`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/magenta`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/orange`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/pink`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/purple`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/red`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/white`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/paintbrush/yellow`|已移植|同名声明|
|`buildcraftcore:recipe/buildcraft.core/wrench`|已移植|同名声明|
|`buildcraftcore:root`|已移植|同名声明|
|`buildcraftcore:wrenched`|已移植|同名声明|
|`buildcraftenergy:engine`|已移植|同名声明|
|`buildcraftenergy:fine_riches`|缺失|未找到对应注册|
|`buildcraftenergy:ice_cool`|已移植|同名声明|
|`buildcraftenergy:lava_power`|已移植|同名声明|
|`buildcraftenergy:powering_up`|已移植|同名声明|
|`buildcraftenergy:refine_and_redefine`|已移植|同名声明|
|`buildcraftenergy:sticky_dipping`|缺失|未找到对应注册|
|`buildcraftenergy:to_much_power`|已移植|同名声明|
|`buildcraftfactory:black_gold`|已移植|同名声明|
|`buildcraftfactory:draining_the_world`|已移植|同名声明|
|`buildcraftfactory:flooding_the_world`|已移植|同名声明|
|`buildcraftfactory:fluid_storage`|已移植|同名声明|
|`buildcraftfactory:heating_and_distilling`|已移植|同名声明|
|`buildcraftfactory:lazy_crafting`|已移植|同名声明|
|`buildcraftfactory:oil_platform`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/autowork_bench_1`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/autowork_bench_2`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/distiller`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/flood_gate`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/heat_exchange`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/mining_well`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/pump`|已移植|同名声明|
|`buildcraftfactory:recipe/buildcraft.core/tank`|已移植|同名声明|
|`buildcraftfactory:recipe/water_gel`|已移植|同名声明|
|`buildcraftfactory:retired_hopper`|已移植|同名声明|
|`buildcraftlib:recipe/guide_book`|已移植|同名声明|
|`buildcraftsilicon:laser_power`|已移植|同名声明|
|`buildcraftsilicon:precision_crafting`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/diamond_chipset`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/and_gold_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/and_iron_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/and_nether_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_gold_diamond`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_gold_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_gold_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_iron_diamond`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_iron_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_iron_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_nether_brick_diamond`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_nether_brick_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/and_nether_brick_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_gold_diamond`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_gold_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_gold_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_iron_diamond`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_iron_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_iron_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_nether_brick_diamond`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_nether_brick_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/modifier/or_nether_brick_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/or_gold_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/or_iron_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate/or_nether_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gate_copier`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/gold_chipset`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/iron_chipset`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/black`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/blue`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/brown`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/cyan`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/gray`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/green`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/light_blue`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/light_gray`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/lime`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/magenta`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/orange`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/pink`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/purple`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/red`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/white`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/filter/yellow`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/lens_filter`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/lens_regular`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/black`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/blue`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/brown`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/cyan`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/gray`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/green`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/light_blue`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/light_gray`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/lime`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/magenta`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/orange`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/pink`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/purple`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/red`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/white`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/lens/regular/yellow`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/light_sensor`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/plug_pulsar`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/plug_timer`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/quartz_chipset`|已移植|同名声明|
|`buildcraftsilicon:recipe/assembly/redstone_chipset`|已移植|同名声明|
|`buildcraftsilicon:recipe/plugs/plug_gate_create/clay_brick_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/plugs/plug_gate_create/iron_lapis`|已移植|同名声明|
|`buildcraftsilicon:recipe/plugs/plug_gate_create/iron_no_modifier`|已移植|同名声明|
|`buildcraftsilicon:recipe/plugs/plug_gate_create/iron_quartz`|已移植|同名声明|
|`buildcraftsilicon:recipe/plugs/plug_gate_create/nether_brick_no_modifier`|已移植|同名声明|
|`buildcrafttransport:all_plugged_up`|已移植|同名声明|
|`buildcrafttransport:categorizing_with_colors`|已移植|同名声明|
|`buildcrafttransport:colorful_electricial`|缺失|未找到对应注册|
|`buildcrafttransport:extended_logic`|已移植|同名声明|
|`buildcrafttransport:logic_transportation`|缺失|未找到对应注册|
|`buildcrafttransport:pipe_diversification`|已移植|同名声明|
|`buildcrafttransport:pipe_dream`|已移植|同名声明|
|`buildcrafttransport:pipe_fanatic`|已移植|同名声明|
|`buildcrafttransport:pipe_logic`|已移植|同名声明|
|`buildcrafttransport:plugging_the_gap`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.core/filtered_buffer`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/clay_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/clay_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/cobblestone_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/cobblestone_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/cobblestone_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/daizuli_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/diamond_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/diamond_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/diamond_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/diamond_wood_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/diamond_wood_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/diamond_wood_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/emzuli_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/gold_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/gold_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/gold_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/iron_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/iron_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/iron_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/lapis_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/obsidian_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/quartz_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/quartz_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/quartz_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/residue_to_waterproof`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/sandstone_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/sandstone_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/sandstone_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/stone_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/stone_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/stone_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/stripes_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/structure`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/void_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/void_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/waterproof`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/wood_fluid`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/wood_item`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.pipes/wood_power`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.plugs/plug_blocker`|已移植|同名声明|
|`buildcrafttransport:recipe/buildcraft.plugs/plug_power_adaptor`|已移植|同名声明|
|`buildcrafttransport:sealing_fluids`|已移植|同名声明|
|`buildcrafttransport:too_many_pipe_filters`|缺失|未找到对应注册|

## 语句与图案

|BCCE|结论|本地对应|
|---|---|---|
|`BCBuildersStatements.PATTERN_ARC`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_BOX`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_CIRCLE`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_CLEAR`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_CYLINDER`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_EIGHTH_SPHERE`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_FILL`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_FLATTEN`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_FRAME`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_HEMI_SPHERE`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_HEXAGON`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_HORIZON`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_NONE`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_OCTAGON`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_PENTAGON`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_PYRAMID`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_QUARTER_SPHERE`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_SEMI_CIRCLE`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_SPHERE`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_SQUARE`|缺失|未找到对应注册|
|`BCBuildersStatements.PATTERN_STAIRS`|已移植|填充器图案表|
|`BCBuildersStatements.PATTERN_TRIANGLE`|缺失|未找到对应注册|
|`buildcraft:energyStoredhigh`|已移植|BCCoreStatements.TRIGGER_POWER_HIGH，见 WP04 registry|
|`buildcraft:energyStoredlow`|已移植|BCCoreStatements.TRIGGER_POWER_LOW，见 WP04 registry|
|`buildcraft:engine.stage.blue`|已移植|BCCoreStatements.TRIGGER_POWER_BLUE，见 WP04 registry|
|`buildcraft:engine.stage.green`|已移植|BCCoreStatements.TRIGGER_POWER_GREEN，见 WP04 registry|
|`buildcraft:engine.stage.overheat`|已移植|BCCoreStatements.TRIGGER_POWER_OVERHEAT，见 WP04 registry|
|`buildcraft:engine.stage.red`|已移植|BCCoreStatements.TRIGGER_POWER_RED，见 WP04 registry|
|`buildcraft:engine.stage.yellow`|已移植|BCCoreStatements.TRIGGER_POWER_YELLOW，见 WP04 registry|
|`buildcraft:extraction.preset.blue`|缺失|未找到对应注册|
|`buildcraft:extraction.preset.green`|缺失|未找到对应注册|
|`buildcraft:extraction.preset.red`|缺失|未找到对应注册|
|`buildcraft:extraction.preset.yellow`|缺失|未找到对应注册|
|`buildcraft:fluid.below25`|已移植|BCCoreStatements.TRIGGER_FLUID_BELOW_25，见 WP04 registry|
|`buildcraft:fluid.below50`|已移植|BCCoreStatements.TRIGGER_FLUID_BELOW_50，见 WP04 registry|
|`buildcraft:fluid.below75`|已移植|BCCoreStatements.TRIGGER_FLUID_BELOW_75，见 WP04 registry|
|`buildcraft:fluid.contains`|已移植|BCCoreStatements.TRIGGER_FLUID_CONTAINS，见 WP04 registry|
|`buildcraft:fluid.empty`|已移植|BCCoreStatements.TRIGGER_FLUID_EMPTY，见 WP04 registry|
|`buildcraft:fluid.full`|已移植|BCCoreStatements.TRIGGER_FLUID_FULL，见 WP04 registry|
|`buildcraft:fluid.space`|已移植|BCCoreStatements.TRIGGER_FLUID_SPACE，见 WP04 registry|
|`buildcraft:inventory.contains`|已移植|BCCoreStatements.TRIGGER_INVENTORY_CONTAINS，见 WP04 registry|
|`buildcraft:inventory.empty`|已移植|BCCoreStatements.TRIGGER_INVENTORY_EMPTY，见 WP04 registry|
|`buildcraft:inventory.full`|已移植|BCCoreStatements.TRIGGER_INVENTORY_FULL，见 WP04 registry|
|`buildcraft:inventory.space`|已移植|BCCoreStatements.TRIGGER_INVENTORY_SPACE，见 WP04 registry|
|`buildcraft:inventorylevel.below25`|已移植|BCCoreStatements.TRIGGER_INVENTORY_BELOW_25，见 WP04 registry|
|`buildcraft:inventorylevel.below50`|已移植|BCCoreStatements.TRIGGER_INVENTORY_BELOW_50，见 WP04 registry|
|`buildcraft:inventorylevel.below75`|已移植|BCCoreStatements.TRIGGER_INVENTORY_BELOW_75，见 WP04 registry|
|`buildcraft:light_bright`|已移植|BCSiliconStatements.TRIGGER_LIGHT_HIGH，见 WP04 registry|
|`buildcraft:light_dark`|已移植|BCSiliconStatements.TRIGGER_LIGHT_LOW，见 WP04 registry|
|`buildcraft:machine.loop`|已移植|BCCoreStatements.ACTION_MACHINE_CONTROL_LOOP，见 WP04 registry|
|`buildcraft:machine.off`|已移植|BCCoreStatements.ACTION_MACHINE_CONTROL_OFF，见 WP04 registry|
|`buildcraft:machine.on`|已移植|BCCoreStatements.ACTION_MACHINE_CONTROL_ON，见 WP04 registry|
|`buildcraft:pipe.color.black`|缺失|未找到对应注册|
|`buildcraft:pipe.color.blue`|缺失|未找到对应注册|
|`buildcraft:pipe.color.brown`|缺失|未找到对应注册|
|`buildcraft:pipe.color.cyan`|缺失|未找到对应注册|
|`buildcraft:pipe.color.gray`|缺失|未找到对应注册|
|`buildcraft:pipe.color.green`|缺失|未找到对应注册|
|`buildcraft:pipe.color.light_blue`|缺失|未找到对应注册|
|`buildcraft:pipe.color.light_gray`|缺失|未找到对应注册|
|`buildcraft:pipe.color.lime`|缺失|未找到对应注册|
|`buildcraft:pipe.color.magenta`|缺失|未找到对应注册|
|`buildcraft:pipe.color.orange`|缺失|未找到对应注册|
|`buildcraft:pipe.color.pink`|缺失|未找到对应注册|
|`buildcraft:pipe.color.purple`|缺失|未找到对应注册|
|`buildcraft:pipe.color.red`|缺失|未找到对应注册|
|`buildcraft:pipe.color.white`|缺失|未找到对应注册|
|`buildcraft:pipe.color.yellow`|缺失|未找到对应注册|
|`buildcraft:pipe.dir.down`|已移植|BCTransportStatements.ACTION_PIPE_DIRECTION，见 WP04 registry|
|`buildcraft:pipe.dir.east`|已移植|BCTransportStatements.ACTION_PIPE_DIRECTION，见 WP04 registry|
|`buildcraft:pipe.dir.north`|已移植|BCTransportStatements.ACTION_PIPE_DIRECTION，见 WP04 registry|
|`buildcraft:pipe.dir.south`|已移植|BCTransportStatements.ACTION_PIPE_DIRECTION，见 WP04 registry|
|`buildcraft:pipe.dir.up`|已移植|BCTransportStatements.ACTION_PIPE_DIRECTION，见 WP04 registry|
|`buildcraft:pipe.dir.west`|已移植|BCTransportStatements.ACTION_PIPE_DIRECTION，见 WP04 registry|
|`buildcraft:pipe.power_limit.diamond_fe_s0`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_fe_s1`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_fe_s2`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_fe_s3`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_fe_s4`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_fe_s5`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_fe_s6`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s0`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s1`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s2`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s3`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s4`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s5`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.diamond_s6`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s0`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s1`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s2`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s3`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s4`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s5`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_fe_s6`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s0`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s1`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s2`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s3`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s4`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s5`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.power_limit.iron_s6`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.black.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.black.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.blue.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.blue.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.brown.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.brown.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.cyan.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.cyan.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.gray.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.gray.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.green.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.green.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.light_blue.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.light_blue.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.light_gray.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.light_gray.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.lime.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.lime.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.magenta.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.magenta.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.orange.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.orange.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.pink.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.pink.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.purple.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.purple.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.red.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.red.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.white.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.white.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.yellow.active`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.input.yellow.inactive`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.black`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.blue`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.brown`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.cyan`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.gray`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.green`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.light_blue`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.light_gray`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.lime`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.magenta`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.orange`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.pink`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.purple`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.red`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.white`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe.wire.output.yellow`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe_contains_fluids`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pipe_contains_items`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:powerRequested`|已移植|门首次使用时注册，见 silicon/gate|
|`buildcraft:pulsar.constant`|已移植|BCSiliconStatements.ACTION_PULSAR_CONSTANT，见 WP04 registry|
|`buildcraft:pulsar.single`|已移植|BCSiliconStatements.ACTION_PULSAR_SINGLE，见 WP04 registry|
|`buildcraft:redstone.input.active`|已移植|BCCoreStatements.TRIGGER_REDSTONE_ACTIVE，见 WP04 registry|
|`buildcraft:redstone.input.inactive`|已移植|BCCoreStatements.TRIGGER_REDSTONE_INACTIVE，见 WP04 registry|
|`buildcraft:redstone.output`|已移植|BCCoreStatements.ACTION_REDSTONE，见 WP04 registry|
|`buildcraft:robot.goto_station`|已移植|BCRoboticsStatements.ACTION_ROBOT_GOTO_STATION，见 WP04 registry|
|`buildcraft:robot.in.station`|已移植|BCRoboticsStatements.TRIGGER_ROBOT_IN_STATION，见 WP04 registry|
|`buildcraft:robot.linked`|已移植|BCRoboticsStatements.TRIGGER_ROBOT_LINKED，见 WP04 registry|
|`buildcraft:robot.load_unload_area`|已移植|BCRoboticsStatements.ACTION_ROBOT_LOAD_UNLOAD_AREA，见 WP04 registry|
|`buildcraft:robot.reserved`|已移植|BCRoboticsStatements.TRIGGER_ROBOT_RESERVED，见 WP04 registry|
|`buildcraft:robot.sleep`|已移植|BCRoboticsStatements.TRIGGER_ROBOT_SLEEP，见 WP04 registry|
|`buildcraft:robot.wakeup`|已移植|BCRoboticsStatements.ACTION_ROBOT_WAKEUP，见 WP04 registry|
|`buildcraft:robot.work_filter`|已移植|BCRoboticsStatements.ACTION_ROBOT_FILTER，见 WP04 registry|
|`buildcraft:robot.work_filter_tool`|已移植|BCRoboticsStatements.ACTION_ROBOT_FILTER_TOOL，见 WP04 registry|
|`buildcraft:robot.work_in_area`|已移植|BCRoboticsStatements.ACTION_ROBOT_WORK_IN_AREA，见 WP04 registry|
|`buildcraft:station.accept_fluids`|已移植|BCRoboticsStatements.ACTION_STATION_ACCEPT_FLUIDS，见 WP04 registry|
|`buildcraft:station.accept_items`|已移植|BCRoboticsStatements.ACTION_STATION_ACCEPT_ITEMS，见 WP04 registry|
|`buildcraft:station.forbid_robot`|已移植|BCRoboticsStatements.ACTION_STATION_FORBID_ROBOT，见 WP04 registry|
|`buildcraft:station.force_robot`|已移植|BCRoboticsStatements.ACTION_STATION_FORCE_ROBOT，见 WP04 registry|
|`buildcraft:station.provide_fluids`|已移植|BCRoboticsStatements.ACTION_STATION_PROVIDE_FLUIDS，见 WP04 registry|
|`buildcraft:station.provide_items`|已移植|BCRoboticsStatements.ACTION_STATION_PROVIDE_ITEMS，见 WP04 registry|
|`buildcraft:station.provide_machine_request`|已移植|BCRoboticsStatements.ACTION_STATION_MACHINE_REQUEST，见 WP04 registry|
|`buildcraft:station.request_items`|已移植|BCRoboticsStatements.ACTION_STATION_REQUEST_ITEMS，见 WP04 registry|
|`buildcraft:timer_long`|已移植|BCSiliconStatements.TRIGGER_TIMER_LONG，见 WP04 registry|
|`buildcraft:timer_medium`|已移植|BCSiliconStatements.TRIGGER_TIMER_MEDIUM，见 WP04 registry|
|`buildcraft:timer_short`|已移植|BCSiliconStatements.TRIGGER_TIMER_SHORT，见 WP04 registry|
|`buildcraft:work.done`|已移植|BCCoreStatements.TRIGGER_MACHINE_INACTIVE，见 WP04 registry|
|`buildcraft:work.scheduled`|已移植|BCCoreStatements.TRIGGER_MACHINE_ACTIVE，见 WP04 registry|
|`buildcraftcore:trigger.true`|已移植|BCCoreStatements.TRIGGER_TRUE，见 WP04 registry|

## 实体

|BCCE|结论|本地对应|
|---|---|---|
|`buildcraftrobotics:robot`|已移植|同名声明|
