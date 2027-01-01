# BuildCraft Horizon

The Horizon port is distributed under the Mozilla Public License 2.0. See
[LICENSE](LICENSE). The following upstream material retains its original terms.

- [BuildCraft Community Edition](https://github.com/BCCE-team/BuildCraft/tree/00392f777c8d84aadcf0dadeb126c08a0269641b)
  (1.21.1 NeoForge), by the BuildCraft and BCCE contributors, under MPL-2.0.
  The port uses its models, textures, language strings and game data, adapts
  Guide Book tutorials and scenes, and reimplements gameplay for Horizon.
- [BCCE Localizations](https://github.com/BCCE-team/Localizations/tree/7758739383dad53cf0b50e9ad992be60ec57e1b2),
  by the BuildCraft localization contributors, under
  [MPL-2.0](LICENSES/BCCE-Localizations.txt). Simplified Chinese strings and
  guide content were imported and edited for Horizon.
- [Forestry 3.0.0-alpha9](https://github.com/thedarkcolour/ForestryMC/tree/3a11894b99906ac3bfaef5689c26a57f6687b1a7),
  by the Forestry contributors including thedarkcolour, SirSengir, mezz and
  Nedelosk. The filter interface sheets and analyzer glyphs imported by
  `tools/import-wp31` under `assets/buildcraftcompat/textures/gui/` retain
  [LGPL-3.0-only](LICENSES/Forestry.txt). The sapling glyph and propolis item
  icon are original to this port, as is the inactive redstone input icon.

The game supplies the water animations used by world fluids and filled
buckets, the moon, the redstone torch, and standard GUI widgets referenced
at runtime. Tank and pipe fluid strips, the three rebuilt machine panels,
and the button glyphs drawn by the port are original to this port.

The first release is based on the Horizon port's gameplay-tested revision
`1751792` and includes new or reworked icons and masks for redistribution.
The published source contains the assets used to build the release, so a
build does not need to rerun the Java asset importers.
