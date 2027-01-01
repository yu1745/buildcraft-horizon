# BuildCraft Horizon

[English](../README.md) · [下载](https://github.com/yu1745/buildcraft-horizon/releases/latest)

这是 [BuildCraft Community Edition](https://github.com/BCCE-team/BuildCraft)
面向 Horizon 26.4.1 的非官方 WASM 移植。用管道运输物品、流体和 MJ，
从天然油泉抽取原油并炼成燃料，再用引擎为采石、建造和自动化设备供能。

## 安装与入门

1. 从[发布页](https://github.com/yu1745/buildcraft-horizon/releases/tag/v0.1.0)
   下载 `buildcraft-0.1.0.hmod`。
2. 将文件放入 Horizon 游戏目录的 `horizon-mods/` 并启用 BuildCraft。
   手动安装时可在 `horizon-mods.txt` 中添加 `mod.buildcraft:true`。
3. 联机时，服务端和客户端都安装同一版本。

用一个木齿轮和三张纸合成指南书，也可以对着 BuildCraft 方块或物品长按 **G**，
或者输入 `/bcguide`。指南包含中英双语的 14 篇教程，以及 16 个可拖动旋转的
3D 场景。详细操作见[游戏内指南](guide.md)。

可用功能包括管道、闸门和过滤器，油泉、泵和炼油设备，采石场、填充器与蓝图建造，
以及激光装配和机器人。部分机器人与处理器功能仍在补全，大规模管网可能出现性能下降。
当前 SDK 会跳过 6 项使用自定义触发器的进度。详见 [Java 版差异与实测](java-parity.md)。

[构建与测试](development.md) · [架构](architecture.md) · [工作包记录](work-packages.md) ·
[配置](configuration-inventory.md) · [许可与署名](../NOTICE.md)
