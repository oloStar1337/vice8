# VICE8

High-performance Windows D3D12 compatibility layer and **native Rust WebView2 launcher** tuned for **8 GB RDNA 2 GPUs** (with Zen 4 Fat LTO optimization).

![VICE8 Launcher — Home](docs/preview-home.png)

> **Disclaimer:** This repository contains **NO game files**, **NO copyrighted assets**, **NO saves**, and **NO proprietary third-party DLLs**. Users must supply their own legally obtained files.

## Highlights (v1.2.0)

- **Native Rust WebView2 Launcher (`vice8-launcher/`, ~1.55 MB):**
  - Built with `tao` + `wry` on system Edge WebView2 — zero `node_modules`, zero console flash, instant startup.
  - Custom italic **`VI`** brand mark and embedded multi-size Windows icon (`256 → 16 px` PE resource + window icon).
  - Pure theme-reactive CSS aurora backdrop with subtle grid and `VI` watermark (no background photos).
  - **4 live themes** (`Vice`, `Obsidian`, `Leonida`, `Ocean`) synced to the in-game `F9`/`F10` overlay via `VICE8_OVERLAY_THEME`.
  - **Live `RU` / `EN` switch**, frameless custom window controls, and responsive 1080p / 1440p layout.
  - **Mods Manager & Mod Browser:**
    - Enable/disable `.asi`/`.dll` plugins (`.disabled`), 2-click delete, and global `VICE8_NO_MODS` toggle.
    - Curated catalog of **12 open-source GTA VI mods**, live GitHub search (`in:name,description "gta vi"`), auto-detection of installed mods, and **1-click install** into `vice8\mods\` with `.vice8-installed.json` manifest.
  - **Save Manager:**
    - Inspect live GTA VI save containers (`AUTO`, `SLOT`, `PROFILE`, `CFG`) with sizes and timestamps.
    - Create labeled ZIP backups in `vice8\save-backups\`.
    - Safe restore and ZIP import with an **automatic safety backup** taken before overwriting saves.
  - **PC Check** diagnostics (GPU/VRAM, RAM/pagefile, shader cache, disk space, RDNA 2 safety profile, game executable).
  - **Telemetry viewer** with interactive SVG FPS curve and GitHub release checker with inline release notes.
- **8 GB VRAM Stability (`vice8-gpu`):**
  - Tight-card pressure backoff unwind (`cardmem.rs`, inspired by `vodka#3040`) — decays bounce counters at any pressure level after a lowering holds.
  - Tiled alias pool (`alias_tiled`), pending VRAM accounting, and BLAS address-prefix indexing for faster RT instance lookups.
- **RDNA 2 Shader Optimizations (`vice8-shader`):**
  - `exact_chain()` integer reassociation and boolean absorption for repeated SSA values.
  - Conservative `flags::EARLY_DEPTH` (`quad_masked` + `may_test_depth_first()`).
  - Wave32 pixel lane guards and native `RT-HOST` ray queries.

## Screenshots

| Mod Browser | Save Manager |
| :---: | :---: |
| ![VICE8 Mod Browser](docs/preview-mods.png) | ![VICE8 Save Manager](docs/preview-saves.png) |

## Building from Source

```powershell
# Runner (Zen 4 / MSVC)
cargo build --release --package vice8

# Native WebView2 Launcher (~1.55 MB)
cd vice8-launcher
cargo build --release
```

## Verification

- `cargo check --workspace` & `--features diagnostics`: **0 errors**
- Unit tests (`RUST_TEST_THREADS=1`): **1,167 passed, 0 failed**
- DXIL validation: **26,148 / 26,148 translated**, 0 new errors (74 known upstream items)
- Offline shader pre-warm: **25,753 / 25,985 prepared** (232 skipped)
- `vice8-launcher.exe --self-check` (`v1.2.0`): **6/6 PC Check OK**, **12 catalog mods**, **5 save slots detected**

## License

`GPL-3.0-or-later` — see [LICENSE](LICENSE).
