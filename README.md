# VICE8

High-performance Windows D3D12 compatibility layer and **native Rust WebView2 launcher** tuned for **8 GB RDNA 2 GPUs** (Windows x86-64, Fat LTO).

![VICE8 Launcher — Home](docs/preview-home.png)

> **Disclaimer:** This repository contains **NO game files**, **NO copyrighted assets**, **NO saves**, and **NO proprietary third-party DLLs**. Users must supply their own legally obtained files.

## Install v1.9.0 · Windows x64 / Radeon RDNA 2

Choose whichever option you prefer:

### Option A — Single-file launcher (`VICE8.exe`, ~2.2 MB)
1. Download **`VICE8.exe`** from the [latest release](https://github.com/oloStar1337/vice8/releases/latest) and run it from any folder (no extra DLLs needed).
2. Select your game folder (`game_scarlett_master.exe`) on the welcome screen.
3. On first repair / launch, VICE8 automatically downloads the runner (`vice8.exe`), scripts, and runtime DLLs into `%LOCALAPPDATA%\VICE8`, and warms shaders before launching the game.

### Option B — Portable archive (`VICE8-v1.6.0-win64-rdna2.zip`)
1. Download [VICE8-v1.9.0-win64-rdna2.zip](https://github.com/oloStar1337/vice8/releases/download/v1.9.0/VICE8-v1.9.0-win64-rdna2.zip). Extract into a **new writable folder** outside the source tree. Keep the `dev` and `vice8` folders together. Back up saves before migrating.
2. Double-click **`START VICE8.cmd`** (creates a `VICE8 Launcher` Desktop shortcut and opens the welcome screen).
3. Select your game folder (`game_scarlett_master.exe`). If any DLLs are missing, the **Diagnostics** tab opens automatically; the first **PLAY** click automatically runs mandatory shader pre-warm before launching the game.
4. Press **F9** for detailed telemetry, again for a compact strip and again to hide it. Base FPS excludes generated frames. FG~ marks an estimate. The compact strip shows 1% and 0.1% lows and the longest frame in the last minute once 100 frames have accumulated.

### Compatibility

- Windows x64 with current graphics drivers, [Visual C++ x64 runtime](https://aka.ms/vs/17/release/vc_redist.x64.exe) and [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Python 3.14 is optional for reports.
- Intel and AMD x86-64 CPU target. The runner chooses 2–8 translation workers based on available logical processors. No Zen 4 tuning or global AVX2 requirement in the compiler flags. The game runs native code and may need newer CPU features. Only the Ryzen 7 7700 / RX 6600 XT machine was used for local checks.
- Designed for **discrete Radeon RX 6000 series with 8 GB or more VRAM**. Lower-memory cards, integrated graphics and other GPU families are unverified. No game files or third-party runtime DLLs are bundled.
- Offline setup accepts the exact files listed in [setup.ps1](distribution/dev/setup.ps1) under vice8/bin. Use Microsoft.Direct3D.D3D12 1.620.2 x64 in D3D12/, SDL 3.4.20 x64 in bin/, and the three signed AMD FidelityFX SDK 2.4.0 DLLs in fsr/. Setup preserves existing matching files and stops on a checksum mismatch.

## Highlights

- **Native Rust WebView2 Launcher (`vice8-launcher/`):**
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
  - **Telemetry viewer** with interactive SVG FPS curve, in-launcher game folder picker, and **1-click GitHub auto-updater** (downloads, validates PE header, replaces the launcher binary, and restarts automatically).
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

From a Windows x64 MSVC developer environment with Rust 1.98.1, the Windows SDK, DXC, clang-cl, lld-link, llvm-lib, llvm-rc and llvm-cvtres on PATH, run the following from the repository root.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools/build-x64.ps1
```

The build script sets portable CPU flags for both toolchains. It stages the runner, launcher and scripts under target/release-package. Copy that folder outside the source tree before running setup.

## Verification for v1.5.1

The runner CLI, D3D12 SDK exports, launcher self-check and setup downloads were checked on a Ryzen 7 7700 / RX 6600 XT. A placeholder path was used for the launch script check. No gameplay or cross-CPU benchmark was performed. Selected library tests and launcher tests passed. The full workspace test build remains blocked by stale vice8-game tests and the standalone vice8-opus SIMD build. The shader cache uses source-based keys because the translation manifest is stale. Existing users may see a shader rebuild.

## License

`GPL-3.0-or-later` — see [LICENSE](LICENSE).
