# Changelog

Changes of this fork (`iceboerg00/larp-amd`) on top of [gamingwithhomie/larp](https://github.com/gamingwithhomie/larp).
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.8.1] - 2026-12-24

- **Fresh-Install Pre-Warm Fix**: Created `vice8\logs\` before `Start-Process -RedirectStandardOutput logs\prepare-shaders.log` in `launch-dev-4.7.ps1` so `-WarmMain` succeeds on a clean first run.
- **Pre-Warm Error Tail**: Show the **last** 240 chars of stderr/stdout on failure so `VRAM Guard` table output never hides the actual PowerShell error.
- **Export Logs (.zip)**: Added a one-click **Export logs (.zip)** button on the **Diagnostics** tab that bundles `system-report.json`, shader pre-warm logs, configs, and the 2 latest run logs onto your Desktop (with Windows username scrubbed to `USER`) and highlights the ZIP in Explorer.

## [1.8.0] - 2026-12-24

- **Built-in Native VRAM Cleaner**: Replaced the broken external `dev\vram-cleaner.ps1` WPF script with a sleek native `#vramModal` directly inside the launcher.
  - Works on AMD, NVIDIA, and Intel GPUs without relying on `gpu.ps1` or external PowerShell windows.
  - Live GPU/VRAM bar, per-app process grouping (`×N`), `Safe` / `Реком.` tags, one-click **Select safe**, protected system & running-game exclusion, and real-time freed MiB toast after closing.
  - Removed obsolete `vram-cleaner.ps1` from the distribution.
- **Standalone `VICE8.exe` Pre-Warm & Launch Fix**: Fixed `"Shader pre-warm failed"` / `"Another runner is active"` caused by `Get-Process vice8` in `launch-dev-4.7.ps1` matching the standalone `VICE8.exe` launcher process itself. Added `Get-ActiveRunnerProcs` filtering to `*\bin\vice8.exe`, automatic `%LOCALAPPDATA%\VICE8` runner/script refresh when upgrading standalone `VICE8.exe`, and real stderr/stdout error reporting if pre-warm ever fails.

## [1.7.1] - 2026-12-24

- **Standalone `VICE8.exe` Fixes**:
  - Excluded the launcher's own PID from `is_runner_busy()` so standalone `VICE8.exe` no longer reports `"Close the runner first"` or disables **PLAY** against itself.
  - Added an inline PowerShell GPU/VRAM probe fallback in `get_vram_json()` when `dev\launcher\gpu.ps1` has not been downloaded yet (removes the raw PowerShell error in the bottom VRAM bar).
  - Seeded sensible defaults in `get_state_json()` and relaxed `keep_srv_layout` guard when missing so dropdowns never render as blank `—` and presets can be saved before the first download.
- **Ready-Made Performance Presets**: Added 3 one-click presets in **Parameters → Graphics**: **Max FPS (8 GB)**, **Balanced 8 GB (Rec.)**, and **Quality (12+ GB)**.

## [1.7.0] - 2026-12-24

- **Shadow Ringing Fix (`VICE8_D16_BIAS`, default ON)**: Scales `DepthBias` by `×256` when the title's 16-bit `D16_S8` depth target is hosted as 24-bit `D24_UNORM_S8_UINT`, eliminating concentric shadow rings around car headlights (ported from `vodka-rdna v1.5.0-pre.3` / `larp-more-better v0.8.1`). Set `VICE8_D16_BIAS=0` to disable.
- **Incomplete Streamed Mip Protection (`VICE8_MIP_REPAIR`, default ON)**: Keeps the complete texture shown when a streamed mip growth misses a piece, and re-reads all levels of a 3D volume when a gap could occur (ported from VODKA `#4020` / `vodka-rdna v1.5.0-pre.3`). Set `VICE8_MIP_REPAIR=0` to disable.
- **FSR Version Selector (`fsr_version` / `VICE8_FSR_VERSION`)**: Added a **FSR Version** dropdown in **Parameters → Graphics** (`Auto`, `FSR 3.1.6` for cleaner thin wires & less grain on RDNA 2, `FSR 4.1.2`). Zero shader-cache invalidation.

## [1.6.0] - 2026-12-24

- **Standalone Single-File `VICE8.exe`**: You can now download and run a single `VICE8.exe` (~2.2 MB) with no extra DLLs or archives required.
  - Embeds and delay-loads `WebView2Loader.dll` (`/DELAYLOAD:WebView2Loader.dll` + `delayimp.lib`), extracting and loading it into `%LOCALAPPDATA%\VICE8\WebView2Loader.dll` at startup.
  - When run outside a portable `dev`+`vice8` folder, uses `%LOCALAPPDATA%\VICE8` as its workspace and automatically bootstraps `vice8.exe` and `dev\` scripts from the latest GitHub release on first repair or launch (preserving existing saves, mods, `game-dir.txt`, and `dev-options-4.7.ini`).
  - Both **`VICE8.exe`** (single-file) and **`VICE8-v1.6.0-win64-rdna2.zip`** (portable) are published together on every release.
- **F9 Small Capsule Centering Fix**: Mathematically centered both the `VI` badge (`midY = 22.5`) and the entire telemetry text row (`y_top = (15.0 - size * 0.74) * k`) with symmetric spacing around `|`.

## [1.5.1] - 2026-12-24

- **First-Run Welcome Gate**: When the game folder is not yet configured, the launcher opens directly into a clean full-window **Welcome to VICE8** screen (`RU`/`EN`) instead of showing the full launcher behind it. After picking `game_scarlett_master.exe`, if any runtime DLLs are missing, the launcher automatically opens the **Diagnostics** tab to download them.
- **Mandatory First-Run Shader Pre-Warm**: Clicking **PLAY** on a fresh installation automatically runs the offline shader pre-warm before launching the game.
- **UI Polish**: Centered `VI` badge & `FSR 2x` pill and added a dark backdrop under `33 ms` on the F9 telemetry card; fixed wrapping header buttons in Diagnostics/Telemetry and removed duplicate game folder button on Home.

## [1.5.0] - 2026-12-24

- **Friendly 3-Step Installation & Onboarding**: Added root `START VICE8.cmd` (auto-creates a Desktop shortcut `VICE8 Launcher.lnk` and opens the launcher immediately), updated `setup.cmd` to auto-open the launcher after setup, and added a built-in First-Run 3-Step Onboarding card inside the launcher Home screen whenever the game folder is not yet selected.
- **Two-Stage Flat Frame Pacing (`VICE8_PRESENT_GATE`, default ON)**: Splits blocking flip deadlines between the title wait and the direct `swap_chain.Present` call with adaptive submit/copy reserve (`1..=5 ms` + `300 µs` margin) and exact integer-FPS period rounding (`precise_period`). Automatically yields when frame generation owns pacing (`VICE8_PRESENT_GATE=0` disables). Inspired by VODKA `v0.9.2`.
- **Launcher Telemetry & Monitoring Overhaul**: Upgraded to 6 KPI cards (`Native FPS`, `Shown FPS`, `P99`, `Peak VRAM`, `CPU prep`, `Hitches / >25ms`), theme-synced interactive SVG chart with `30`/`60 FPS` reference lines and hover crosshair/tooltip, **A/B Run Comparison** overlay with live `±Δ` deltas, and styled Advisor verdict cards.
- **Diagnostics Bug Fixes & Dual-Channel RAM Check**: Fixed false `rdna2` warnings when optional keys (`keep_srv_layout`, `alias_tiled`) use safe defaults, and added `Win32_PhysicalMemory` DIMM detection warning on single-channel RAM.
- **F9/F10 Overlay Polish**: Added `16.7 ms` (60 FPS) target line on the F9 graph, compact `OK` / `HIGH` / `LIMIT` VRAM status badge, transparent border fix outside the floating F10 window (`Canvas::finish()`), and `1.5.0` version stamps. Zero shader-cache invalidation.

## [1.4.0] - 2026-12-20

- **VICE8 F9 Telemetry Card (`Medium`)**: Both F9 modes (`Off → Small capsule → Medium card → Off`) now use the painted VICE8 renderer in all 4 launcher themes (`vice`, `obsidian`, `leonida`, `ocean`). The detailed card features the `VI` badge, large hero FPS + real FPS / FG badge, live 64-frame frame-time graph with 33 ms line, `1%`/`0.1%`/`MAX` lows, dynamic bottleneck verdict, `GPU`/`RAM`/`VRAM` progress bars, and pipeline counts.
- **VICE8 Floating F10 Menu**: Rebuilt as a centered floating rounded translucent glass window (transparent live game around it), with the `VI` badge, rounded pill tabs (`VICE8` first), compact rows with gradient accent bar, `< value >` pill controls with step dots, live `VRAM` side card, details card, and clean bottom footer keycaps. Now opens by default (`style = classic` remains available via `M` or config).

## [1.3.1] - 2026-12-20

- **Hotfix:** Make the new VICE8 **F9** capsule HUD the default first mode (`Off → Small → Medium → Off`, and `VICE8_PERF_OVERLAY=1`/`small`/`mini`/`on` opens Small; `medium`/`full`/`2` opens the detailed table).
- **Hotfix:** Make the new VICE8 **F10** menu (`look.rs`) the default instead of the legacy classic text panel (`style = classic` remains available via `M` or config).

## [1.3.0] - 2026-12-20

- Redesign the **F9** performance HUD in VICE8 style: rounded translucent dark capsule, 3px left gradient accent bar, subtle 1px glass border, bold `VI` badge, and live 4-theme sync via `VICE8_OVERLAY_THEME` (`vice`, `obsidian`, `leonida`, `ocean`). All telemetry math preserved (`base fps`, `FG~`, `1%`, `0.1%`, `MAX`, `GPU`, `VRAM`, `RAM`).
- Redesign the **F10** settings menu in VICE8 style: `VI VICE8` header with gradient underline, `Segoe UI` body font, 4-theme palette synced with the launcher, and a new compact first tab **`VICE8`** with quick live controls (`frame_rate`, `upscaler_mode`, `frame_generation`, `upscaler_sharpening`, `texture_detail`, `motion_blur`, `shadow_alpha_shadow_quality`, `shadow_grass_shadows`, `+perf_overlay`, `first_person`). All existing tabs remain available via `Q`/`E`.
- Include live bridge env-lock override (`crates/vice8-hle/src/settings/bridge.rs`) in the public `x86-64` runner build so locked settings can be adjusted at runtime.

## [1.2.8] - 2026-12-20

- Remove the `NAVIGATION` section label from the sidebar for a cleaner look.

## [1.2.7] - 2026-12-20

- Fix clipped hint text inside the **Parameters → Launcher** cards (`flex: 0 0 auto` sizing) and preserve flex layout across all parameter sub-tabs.

## [1.2.6] - 2026-12-20

- Merge Settings and Preferences into a single **Parameters** (`Settings`) tab organized into three categories: **Graphics**, **System** (engine tuning, Advisor, GPU profiling, FSR 2x reset-keep), and **Launcher** (language, themes, game folder picker).

## [1.2.5] - 2026-12-20

- Add a dedicated **Preferences** tab below Telemetry for language (`RU`/`EN`), themes (`Vice`/`Obsidian`/`Leonida`/`Ocean`), Advisor, GPU profiling, and `FSR 2x` reset-keep toggle.
- Add game **Resolution** selector (`1280x720` … `3840x2160` / ultrawide) to **Settings**.

## [1.2.4] - 2026-12-20

- Fix Mod Browser installer failing with `Existing mod protected: ViceHook.dll` when installing third-party mods such as `Kerosene` that bundle `ViceHook.dll`. Existing `ViceHook.dll` is now skipped and preserved while the requested mod finishes installing.

## [1.2.3]

- Verify and provision the runtime on Play, warm-up and manual repair. Keep mismatched files intact.
- Check CPU topology, aggregated page files, adapter memory, runtime files, shader status and FG compatibility.
- Show base FPS, estimated FG rates, 0.1% low and the worst frame in the compact HUD. Share the partial-selection algorithm with the detailed view.
- Add an in-launcher game folder picker (`vice8\game-dir.txt`) on Home (when game executable is missing) and in PC Check.
- Add one-click automatic launcher self-update from the latest GitHub release archive (downloads, validates PE header, replaces the launcher binary, and restarts without touching the runner, saves, cache, or mods).

## [1.2.2] - 2026-12-20

- Ship a baseline Windows x86-64 runner and launcher together, with an RDNA 2 profile. Drop the fixed worker override.
- Use PCI IDs for discrete Navi 21–24 VRAM counters and show the actual adapter name.
- Verify the included runner and download missing runtime dependencies only after confirmation.
- Restore the source-tree marker for cache protection and make the ultrawide output check independent of a Unix temporary directory.

## [1.2.1] - 2026-12-20

- Bundle launch support scripts and a setup wizard for the existing Zen 4 runner.
- Verify ZIP backups before replacing saves. Stage imports and restore the old directory if the swap fails.
- Preserve the mod disable flag, existing mod settings and protected binaries. Validate version comparisons and settings writes.
- Label runs by verified build or binary hash. Support both live bridge port variables.
- No runner, shader or game content changes.

## [2026.12.06-amd-4.3-test1] – 2026-12-06 (pre-release)

Test build for AMD Radeon RX 6000 (RDNA 2), on top of 2026.12.05-amd-4.2. Shader recompile: yes.

### Fixed
- RX 6000: the AMD crash fix (`heap_first_lane`) only in pixel shaders; in compute shaders the first
  thread's texture index went to every thread (crashes with damage effects and in cutscenes, #13;
  probably the green water and lights) (5d7f95f).
- RX 6000: compute 3e28ebd6128bd351 (first-cutscene crash) has its heap indices marked non-uniform,
  on by default on RX 6000; `LARP_HEAP_NONUNIFORM` / `heap_nonuniform` to change the list (39da78c).
- A second descriptor heap keeps its table until the GPU has run the list (22dd01b, from
  gamingwithhomie/larp a3eef66).
- Unfilled indirect draw and mesh records run empty; direct mesh dispatches are capped (e670613,
  from gamingwithhomie/larp 037e2b7).
- Boat mission: no hang after the binoculars scene (a128ae1, from gamingwithhomie/larp PR #103).
- Pipeline wait no longer drops one-time colour-table and skin draws (fea84bb, from
  gamingwithhomie/larp c048b3a, #335).
- The device-removed data is logged before a crash stops the game (464871e).

### Added
- First-person view: F7 or the F10 menu (1337ebc, from gamingwithhomie/larp PR #86).
- F10 menu: mouse and keyboard (Darner) on and off (464871e).
- Frame generation without the HUD in the generated frames (d2a20de, from gamingwithhomie/larp
  PR #84); off by default in the package (`fg_hudless`) after a crash report (#56).
- `LARP_DSP_GAIN` and `LARP_DSP_CONVOLVE=0` against crackling sound (e49298a).
- Package: launcher options Pipeline wait, CPU cores, Shader compile threads; `options.ini` keys
  `pipeline_wait`, `cpu_cores`, `compile_threads`, `heap_nonuniform`, `fg_hudless`, `leave_out`.

## [2026.12.05-amd-4.2] – 2026-12-05

Back to the base that worked: **2026.12.05-amd-3 with the RX 6000 fix of test build 3**. amd-4 and
amd-4.1 (upstream v1.1.0 merged) left characters drawn as their hair alone for some players and are
withdrawn; their changes come back one at a time once that is found. Built on gamingwithhomie/larp
v1.0.10.

### Fixed
- **AMD Radeon RX 6000 (RDNA 2) crash** ("device removed", exit -2005270523) a few seconds after
  entering the world: descriptor heap indices are read as one value for the wave before their handle
  is made (`heap_first_lane`, `LARP_HEAP_FIRST_LANE`). On by default on RX 6000 (AMD cards without
  byte offset views); `on` in `options.ini` (or the launcher) also on other AMD cards, which helped an
  RX 9000 that crashed at the gun shop. Found and measured on an RX 6750 XT by a tester.

### Added
- **Launcher** (`launcher.cmd`): a window to pick the console, frame rate, the AMD crash fix, mouse and
  keyboard, shader wave width, FSR frame generation version and GPU crash data, then start the game;
  it can also zip the logs for a bug report. Everything is kept in `options.ini`.
- `logs\system.log` at each start: graphics card and driver, CPU, RAM, Windows (no user names).
- `mesh_counts = exact` (`LARP_MESH_COUNTS`), a test switch ported from Darner; off, it did not fix
  the RX 6000 crash.

## [2026.12.05-amd-3] – 2026-12-05

Same `larp.exe` as 2026.12.05-amd-2; the package changes.

### Added
- **`gpu_debug = on`** in `options.ini` (`LARP_D3D12_DRED=1`): for each list of commands the runtime
  keeps how far the card came and the shader programs it ran, so a crash ("device removed",
  "device hung") names them in `logs\play.log` instead of "no breadcrumbs". Costs some speed;
  turn it on only to send a log of a crash. Off by default.

## [2026.12.05-amd-2] – 2026-12-05

Based on gamingwithhomie/larp up to **v1.0.10**.

### Added
- **Darner mouse and keyboard** as an option (`darner_mouse = on` in `options.ini`, or `LARP_MNK=1`):
  the mouse turns the camera 1:1 instead of emulating the right stick; mouse buttons follow the seat
  (on foot, driving, flying). Click into the window to capture the mouse, **F6** lets it go and takes it
  back, **[** and **]** change the sensitivity. Off by default; when on, the built-in mouse and keyboard
  is not used. Port by IndianStalker of Darner's code (GPL-3.0).
- **`bindings.ini`** beside `series-x.cmd` is read for the Darner keys without a switch
  (`LARP_MNK_BINDINGS` still wins). The package ships one with Darner's defaults.
- **Borderless fullscreen** in the F10 menu (on/off, takes effect at once, `LARP_BORDERLESS`).
  Alt+Enter still switches.
- **FSR frame generation version** can be pinned: `fsr_fg_version = 3.1 | 4.0` in `options.ini`
  (`LARP_FSR_FG_VERSION`). A pin the runtime refuses falls back to its own pick.
- **`LARP_FSR_VERSION=3`** pins the FSR upscaler to 3.1.6 (from gamingwithhomie's `amd-test`).
- `options.ini`: `wave_lanes`, `darner_mouse`, `fsr_fg_version`.
- The pipeline progress panel says that you can continue once the pipelines are compiled.

### Changed
- **English is the default language.** The OS language only when asked for (`LARP_LANGUAGE=auto`);
  any language can still be picked in F10.
- Merged gamingwithhomie/larp v1.0.7 to v1.0.10: water surface mosaic fix, letterbox/pillarbox on
  16:10, 21:9 and 32:9 monitors, faster pipeline prewarm, indexed DirectStorage checks, phone call
  audio, custom resolution fix, 7 UI languages, smoother built-in mouse look, stable shader cache keys
  across line endings.

### Fixed (AMD Radeon)
- **Faces and water:** compute programs that a card with 64-lane waves refused to translate (they were
  dropped, 14 dispatches per frame) are now tried without their early-outs and skips, and, if still
  refused, translated with the forms for 32-lane waves that are tested on NVIDIA. Every program that
  translated before stays as it was.
- Four replacement shaders made for 32-lane waves declare `WaveSize(32)`, so an AMD card runs them as
  NVIDIA does.
- **BVH builder atomic UAV fences** on AMD (`LARP_BVH_FENCES=0|1` overrides; from gamingwithhomie's
  `amd-test`, a port of VIctory-Belobug-AMD / Darner).

### Notes
- Use the **complete ZIP**: `bin\larp.exe` belongs to the `bin\shader-replace` of the same package.
- The first start translates every shader once (20 to 30 minutes).
- Known: with frame generation on as a Series X, the HUD wobbles (it goes through the interpolation);
  as a Series S it does not.
- Tested on an AMD Radeon RX 7800 XT (RDNA 3) with ray tracing on.

## [2026.12.05-amd-fix] – 2026-12-05

Based on gamingwithhomie/larp `1c2a608` with its changes up to `d5656ef3`.

### Fixed (AMD Radeon)
- **Black picture:** the descriptor heap is 1,000,000 views on every card, as on NVIDIA. On AMD it was
  2,097,152, while the replacement shaders have the slots of a 1,000,000-view heap built in (the null
  slots 606,782 and 999,999 and the heap view at 606,783): lighting and ray-traced shadows read other
  views and the picture came out black. `LARP_VIEW_HEAP=uncapped` keeps the larger heap.

### Added
- `LARP_HOST_MAX_WAVE` (32 or 64): the wave width the shader translator assumes; the card's widest by
  default.

### Notes
- The first start translates every shader once.
- Tested on an AMD Radeon RX 7800 XT (RDNA 3) with ray tracing on.
