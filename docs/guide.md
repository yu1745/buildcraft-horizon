# 游戏内指南

指南沿用 BCCE 指南书的目录、正文和版式（来历与原版对照见 [WP29](wp29.md)），在此之上参照 AE2、IC2 两个 Horizon 移植的指南，补了教程、可转动的立体图、机器界面入口、快捷键和完整性检查。

## 打开方式

| 方式 | 说明 |
|---|---|
| 指南书右键 | `buildcraftlib:guide`，木齿轮加三张纸。书会记住上次的位置 |
| 长按 G | 指针停在 BuildCraft 物品上，或在世界里对准 BuildCraft 方块，按住 10 刻，打开对应页面。对准天空或原版方块时打开目录。物品提示会显示读条。按键可在“控制”里改 |
| 机器界面右上角的“?” | 打开这台机器的页面，关闭后回到原界面 |
| `/bcguide [页面]` | 不带参数打开目录。页面可以写条目 id、物品 id 或教程短名，例如 `/bcguide gates` |
| `/bcguide audit` | 检查整本书，结果写进日志和聊天 |

阅读时，左右键、滚轮和页角箭头翻页。退格和书脊箭头后退，前进箭头与鼠标侧键前进。立体图可以拖动旋转，在图上滚动滚轮缩放。游戏语言以 `zh` 开头时显示简体中文，其他语言显示英文。开着书切换语言会停留在同一篇。

## 内容从哪里来

`tools/import-wp29` 按以下顺序生成 `src/guide/*.tsv`，生成的文件不要手改：

1. BCCE 的条目清单、英文正文和锁定版本的中文翻译。
2. `tools/guide_corrections.py`：统一中文术语，改正与本版不符的句子。规则找不到原文时报错。
3. `tools/guide_status.json`：在条目开头加“本版状态”，说明还没移植或行为不同的部分。**功能补全后，请删掉对应的条目再重新导入。**
4. `tools/guide-pages/*.guide`：本版自己写的教程和条目，按文件名前的数字排序。同目录下也可以放 WP29 说明的 JSON 条目。
5. `data/` 下的配方，以及机器人编程与集成配方。

导入时检查：链接、图标、配方和场景都存在；两种语言的章节、链接、配方和场景一致；每个玩家可见的 BuildCraft 物品、方块、流体和界面都有对应页面。新增内容没有页面时导入失败，要么写一页，要么在 `tools/guide_pages.py` 的 `FAMILIES` 里归到已有页面。

## `.guide` 格式

```text
id buildcraftlib:guide/example
type guide
group tutorial
stack buildcraftcore:wrench
zh_cn 示例
en_us Example

@scene example 145 30
fill 0 -1 0 3 -1 0 minecraft:stone
block 0 0 0 minecraft:chest[facing=south]
pipe 1 0 0 stone_item we
note 0 0 0 1 1 1 | 箱子 | Chest

@zh_cn
正文。
# 标题
<scene id="example"/>
<recipe_id id="buildcraftcore:wrench"/>
<link to="buildcraftcore:item/wrench"/>

@en_us
……结构标签与中文逐个相同
```

- `type` 和 `group` 省略时就是教程。教程只显示正文点名的配方，其他条目会在末尾自动列出 `stack` 的配方与用途。
- `@scene 名称 yaw pitch`。`block x y z 状态`、`fill` 和 `frame`（采石场框架的棱）写两个角和状态，`pipe x y z 种类 方向` 的方向用 `d u n s w e`。相邻管道必须双向连接。
- `note` 写六个范围坐标，再写中文和英文说明，按顺序编号，同时在图里画框。
- 界面里画不出流体，请用浅蓝色玻璃代替水。
- 立体图和它的说明放在同一页。标题不会单独留在页末。

## 代码

- `src/guide/book.rs`：条目、解析、排版、历史，与宿主无关。
- `src/guide/render.rs`、`scene.rs`：绘制书页和立体图。
- `src/guide/entry.rs`：快捷键、物品提示、机器界面入口和命令。
- `src/guide/audit.rs`：游戏内检查，分散在多个刻里进行。

## 验证

```bash
tools/import-wp29                    # 重新生成并检查全部内容
tests/host.sh guide                  # 两种语言的排版、链接、配方、历史
../bc103/bc103 run --task sdk -- python3 -B tests/guide_ingame.py --task sdk
../bc103/bc103 run --task sdk -- python3 -B tests/wp29.py --task sdk
```

`tests/guide_ingame.py` 可用 `--only` 选择 `audit,entries,menus,items,scene,lang,pages,perf`，证据写入 `evidence/guide/`。两个脚本都只在 103 上运行。
