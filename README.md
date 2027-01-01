# BuildCraft Horizon

[简体中文](docs/README.zh-CN.md) · [Download](https://github.com/yu1745/buildcraft-horizon/releases/latest)

An unofficial WASM port of [BuildCraft Community Edition](https://github.com/BCCE-team/BuildCraft)
for Horizon on Minecraft 26.4.1. Build networks that move items, fluids and MJ,
refine oil into engine fuel, and automate mining, construction and logistics.

## Install and play

1. Download `buildcraft-0.1.0.hmod` from the [release page](https://github.com/yu1745/buildcraft-horizon/releases/tag/v0.1.0).
2. Put it in the Horizon game's `horizon-mods/` directory and enable BuildCraft.
   For a manual installation, add `mod.buildcraft:true` to `horizon-mods.txt`.
3. Install the same build on the server and each client for multiplayer.

Start with the in-game Guide Book. Craft it with a Wooden Gear and three sheets of
paper, hold **G** while pointing at a BuildCraft item or block, or run `/bcguide`.
The book offers 14 tutorials and 16 rotatable 3D scenes in English and Simplified
Chinese. The [guide reference](docs/guide.md) lists all the entry points and controls.

## What's included

- Pipes, filters, gates and pipe wires for automated routing.
- Natural oil spouts, pumps, tanks, distillers and engines.
- Quarries, fillers, builders and reusable blueprints.
- Lasers, assembly tables, robots and docking stations.

Robot and processor features are partial. Large pipe networks have shown slowdowns,
and the Horizon SDK skips six advancements that use custom triggers. See the
[Java compatibility notes](docs/java-parity.md) for known gaps and test results.

## Development

[Build and test](docs/development.md) · [Architecture](docs/architecture.md) ·
[Work packages](docs/work-packages.md) · [Settings](docs/configuration-inventory.md)

BuildCraft and BuildCraft Community Edition are the work of their original
contributors. See [NOTICE.md](NOTICE.md) for the MPL-2.0 and LGPL-3.0-only terms
and upstream credits.
