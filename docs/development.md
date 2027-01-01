# Build and test

The release targets the Horizon 26.4.1 SDK at
`a397caeaceaf33013856fcc42e439022effa5edb`. The assets and game data required
to build are included in this repository.

## Build the WASM package

Use a Horizon 26.4.1 installation containing `horizon-client`. The default path
is `~/Desktop/mc/horizon`. Set `BC_HORIZON_HOME` to use another installation.

From the BuildCraft repository root, prepare the SDK once.

```bash
sdk_rev=a397caeaceaf33013856fcc42e439022effa5edb
git clone https://github.com/horizon-rust/horizon.git ../horizon-sdk
git -C ../horizon-sdk checkout --detach "$sdk_rev"
rustup toolchain install 1.99.1 --component rust-src
cargo +1.99.1 build --locked --manifest-path ../horizon-sdk/Cargo.toml -p cargo-horizon-mod
```

Set `BC_SDK_DIR` to this checkout and give the build an instance name.

```bash
export BC_SDK_DIR="$(cd ../horizon-sdk && pwd)"
export BC_HORIZON_HOME="$HOME/Desktop/mc/horizon"
bash scripts/build.sh release
```

The build produces `$BC_HORIZON_HOME/bc-dev-release/horizon-mods/buildcraft.hmod`
and a matching `runtime/horizon-wasm-std.wasm` inside the instance.

## Tests

`bash tests/host.sh` runs the host-side regression suite. For in-game tests, use a
separate instance name. A local client, the game's resource directory and a
working display are required.

```bash
bash scripts/build.sh smoke
python3 -B tests/slice1.py --task smoke --only engines,pipes
```

The game tests write logs and screenshots to `evidence/`. The extended regression
scripts and Java comparisons are documented in the [integration report](wp32.md)
and [Java compatibility notes](java-parity.md).

## Repository layout

| Directory | Contents |
| --- | --- |
| `src/` | Rust code and in-game guide data |
| `assets/`, `data/` | Packaged resources and game declarations |
| `scripts/` | Build and isolated client launch |
| `tests/` | Host and in-game regression suites |
| `tools/` | Resource importers, guide generators and audit tools |
| `tools/manifests/` | Import reports and file lists used for repeatable imports |
| `docs/` | Architecture, settings and work package notes |

See the [tool reference](../tools/README.md) for optional BCCE and localization
imports. See [NOTICE.md](../NOTICE.md) for the upstream commits and attribution.

The pre-release [development history](https://github.com/yu1745/buildcraft-horizon/commits/main/)
was recovered from the original local branch at `1751792`. The public history
includes the code, scripts, tests and documentation. Historical asset snapshots,
world data and local test captures are held with the original local history.
The `v0.1.0` tag identifies the source used for the published package.
