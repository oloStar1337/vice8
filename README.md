# VICE8

High-performance Windows D3D12 compatibility layer and frameless desktop launcher tuned for **8 GB RDNA 2 GPUs** (with Zen 4 Fat LTO optimization).

![VICE8 Launcher](docs/launcher-preview.png)

> **Disclaimer:** This repository contains **NO game files**, **NO copyrighted assets**, **NO saves**, and **NO proprietary third-party DLLs**. Users must supply their own legally obtained files.

## Highlights (v1.0.0)

- **8 GB VRAM Stability (`vice8-gpu`):**
  - Tight-card pressure backoff unwind (`cardmem.rs`, inspired by `vodka#3040`) — decays bounce counters at any pressure level after a lowering holds for `BOUNCE_FRAMES`.
  - Tiled alias pool (`alias_tiled`), pending VRAM accounting, and BLAS address-prefix indexing for faster RT instance lookups.
- **RDNA 2 Shader Optimizations (`vice8-shader`):**
  - `exact_chain()` integer reassociation and boolean absorption for repeated SSA values.
  - Conservative `flags::EARLY_DEPTH` (`quad_masked` + `may_test_depth_first()`).
  - Wave32 pixel lane guards and native `RT-HOST` ray queries.
- **Frameless WPF Launcher (`launcher-ui/`):**
  - Custom `WindowChrome` with zero standard Windows border.
  - 4 live themes (`Vice`, `Obsidian`, `Leonida`, `Ocean`) with persistent selection.
  - Auto-detection of CPU model, microarchitecture (`ZEN 4`, `ZEN 5`, `RAPTOR LAKE`, `ARROW LAKE`, etc.), RAM size, GPU model, and VRAM.
  - Live VRAM monitor, one-click shader pre-warm, profile backup/undo, and run telemetry dashboard.
- **Full `VICE8` Workspace:** 14 Rust crates (`apps/vice8`, `crates/vice8-*`), `VICE8_*` environment variables, and `VICE8-BUILD-ID` build stamping.

## Building from Source

Requires Rust toolchain (MSVC target) and LLVM/DXC tools:

```powershell
cargo build --release --package vice8
```

## Verification (v1.0.0)

- `cargo check --workspace` & `--features diagnostics`: **0 errors**
- Unit tests (`RUST_TEST_THREADS=1`): **1,167 passed, 0 failed**
- DXIL validation: **26,148 / 26,148 translated**, 0 new validator errors (74 known upstream items: 71 mesh output size, 3 signature interpolation)
- Offline shader pre-warm: **25,753 / 25,985 prepared** (232 skipped)

## License

`GPL-3.0-or-later` — see [LICENSE](LICENSE).
