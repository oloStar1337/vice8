#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use wry::WebViewBuilder;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
mod saves;
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO_SLUG: &str = "oloStar1337/vice8";

const INDEX_HTML: &str = include_str!("../ui/index.html");
const APP_ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");
const WEBVIEW2_LOADER_DLL: &[u8] = include_bytes!("../assets/WebView2Loader.dll");

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut core::ffi::c_void;
}

fn ensure_webview2_loader() {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = PathBuf::from(local).join("VICE8");
    let _ = fs::create_dir_all(&dir);
    let dll_path = dir.join("WebView2Loader.dll");
    let needs_write = fs::metadata(&dll_path)
        .map(|m| m.len() != WEBVIEW2_LOADER_DLL.len() as u64)
        .unwrap_or(true);
    if needs_write {
        let _ = fs::write(&dll_path, WEBVIEW2_LOADER_DLL);
    }
    if dll_path.is_file() {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = dll_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = LoadLibraryW(wide.as_ptr());
        }
    }
}

#[derive(Debug)]
enum UserEvent {
    IpcReply { id: u64, ok: bool, payload: Value },
    WindowCmd(String),
}

#[derive(Debug, Deserialize)]
struct IpcReq {
    id: u64,
    cmd: String,
    #[serde(default)]
    data: Value,
}

#[derive(Clone)]
struct Paths {
    _root: PathBuf,
    dev: PathBuf,
    vice8: PathBuf,
    _launcher_dir: PathBuf,
    opt_ini: PathBuf,
    game_ini: PathBuf,
    runs_dir: PathBuf,
    backup_dir: PathBuf,
    theme_file: PathBuf,
    lang_file: PathBuf,
    mods_toggle_file: PathBuf,
    mods_dir: PathBuf,
    gpu_ps1: PathBuf,
    metrics_py: PathBuf,
    launch_ps1: PathBuf,
    prepare_log: PathBuf,
    drawn_pipelines: PathBuf,
    saves_dir: PathBuf,
    save_backups_dir: PathBuf,
    game_exe: PathBuf,
}

impl Paths {
    fn detect() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        let root = if exe_dir.join("dev").is_dir() {
            exe_dir.clone()
        } else if exe_dir.parent().is_some_and(|p| p.join("dev").is_dir()) {
            exe_dir.parent().unwrap().to_path_buf()
        } else if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            // Standalone single-file VICE8.exe: keep runtime/config in %LOCALAPPDATA%\VICE8
            PathBuf::from(local).join("VICE8")
        } else {
            exe_dir.clone()
        };
        let dev = root.join("dev");
        let vice8 = root.join("vice8");
        let launcher_dir = dev.join("launcher");
        Self {
            opt_ini: dev.join("dev-options-4.7.ini"),
            game_ini: vice8.join("data").join("7952987A").join("settings.ini"),
            runs_dir: dev.join("runs"),
            backup_dir: launcher_dir.join("recovery"),
            theme_file: launcher_dir.join("theme.txt"),
            lang_file: launcher_dir.join("lang.txt"),
            mods_toggle_file: launcher_dir.join("mods_enabled.txt"),
            mods_dir: vice8.join("mods"),
            gpu_ps1: launcher_dir.join("gpu.ps1"),
            metrics_py: launcher_dir.join("metrics.py"),
            launch_ps1: dev.join("launch-dev-4.7.ps1"),
            prepare_log: vice8.join("logs").join("prepare-shaders.log"),
            drawn_pipelines: vice8
                .join("cache")
                .join("pipelines")
                .join("drawn-pipelines.txt"),
            saves_dir: vice8.join("data").join("7952987A").join("saves"),
            save_backups_dir: vice8.join("save-backups"),
            game_exe: fs::read_to_string(vice8.join("game-dir.txt"))
                .ok()
                .map(|s|PathBuf::from(s.trim_start_matches('\u{feff}').trim()))
                .unwrap_or_else(||root.join("Game"))
                .join("game_scarlett_master.exe"),
            _root: root,
            dev,
            vice8,
            _launcher_dir: launcher_dir,
        }
    }
}

fn find_python() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local)
            .join("Programs")
            .join("Python")
            .join("Python314")
            .join("python.exe");
        if p.is_file() {
            return p.to_string_lossy().into_owned();
        }
    }
    "python".to_string()
}

fn read_ini(path: &Path) -> HashMap<String, String> {
    let map = HashMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    parse_ini(&text)
}
fn parse_ini(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let clean_v = v.split(['#', ';']).next().unwrap_or("").trim();
            map.insert(k.trim().to_ascii_lowercase(), clean_v.to_string());
        }
    }
    map
}

fn update_ini_text(orig: &str, updates: &[(String, String)]) -> String {
    let eol = if orig.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = orig.split(eol).map(|s| s.to_string()).collect();
    for (k, v) in updates {
        let mut matched = false;
        for line in &mut lines {
            let t = line.trim_start();
            if t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
                continue;
            }
            if let Some(eq_idx) = line.find('=') {
                let key_part = line[..eq_idx].trim();
                if key_part
                    .trim_start_matches('\u{feff}')
                    .trim()
                    .eq_ignore_ascii_case(k)
                {
                    let prefix = &line[..=eq_idx];
                    let after = &line[eq_idx + 1..];
                    let lead_ws: String = after.chars().take_while(|c| c.is_whitespace()).collect();
                    let rest = &after[lead_ws.len()..];
                    let comment_pos = rest.find(['#', ';']);
                    let tail = if let Some(cp) = comment_pos {
                        let pre = rest[..cp].trim_end();
                        let ws_len = rest[pre.len()..cp].len();
                        format!("{}{}", &rest[pre.len()..pre.len() + ws_len], &rest[cp..])
                    } else {
                        String::new()
                    };
                    *line = format!("{prefix}{lead_ws}{v}{tail}");
                    matched = true;
                }
            }
        }
        if !matched {
            let at = lines.len() - usize::from(lines.last().is_some_and(String::is_empty));
            lines.insert(at, format!("{k} = {v}"));
        }
    }
    lines.join(eol)
}

fn run_ps(script: &str) -> Result<String, String> {
    let script = format!(
        "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $ErrorActionPreference='Stop'; {script}"
    );
    let out = Command::new("powershell.exe").env_remove("PSModulePath")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("powershell failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn runner_mode() -> &'static str {
    let my_pid = std::process::id();
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; \
         $procs=@(Get-CimInstance Win32_Process -Filter \"Name='vice8.exe' OR Name='larp.exe' OR Name='game_scarlett_master.exe'\" | Where-Object {{ $_.ProcessId -ne {my_pid} }}); \
         $warming=$false; $playing=$false; \
         foreach ($pr in $procs) {{ \
           $n=[string]$pr.Name; $ep=[string]$pr.ExecutablePath; $cl=[string]$pr.CommandLine; \
           if ($n -ieq 'vice8.exe') {{ \
             if ($ep -like '*\\bin\\vice8.exe' -or $cl -match 'prepare-shaders') {{ \
               if ($cl -match 'prepare-shaders') {{ $warming=$true }} else {{ $playing=$true }} \
             }} \
           }} else {{ \
             $playing=$true \
           }} \
         }}; \
         if ($warming) {{ 'warming' }} elseif ($playing) {{ 'playing' }} else {{ 'idle' }}"
    );
    let out = Command::new("powershell.exe")
        .env_remove("PSModulePath")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(o) if o.status.success() => match String::from_utf8_lossy(&o.stdout).trim() {
            "warming" => "warming",
            "playing" => "playing",
            "idle" => "idle",
            _ => "idle",
        },
        _ => "idle",
    }
}

fn is_runner_busy() -> bool {
    runner_mode() != "idle"
}

fn parse_pair_slash(s: &str) -> Option<(u64, u64)> {
    let (a, b) = s.split_once('/')?;
    let a = a.trim().split_whitespace().next()?.parse::<u64>().ok()?;
    let b = b.trim().split_whitespace().next()?.parse::<u64>().ok()?;
    Some((a, b))
}

fn parse_prepare_log(text: &str) -> Value {
    let mut reading: Option<u64> = None;
    let mut progress: Option<(u64, u64)> = None;
    let mut prepared: Option<(u64, u64, String)> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("READING ") {
            if let Some((x, total)) = parse_pair_slash(rest) {
                if total > 0 {
                    reading = Some(((x.saturating_mul(100)) / total).min(100));
                }
            }
        } else if let Some(rest) = t.strip_prefix("PROGRESS ") {
            if let Some((d, total)) = parse_pair_slash(rest) {
                if total > 0 {
                    progress = Some((d, total));
                }
            }
        } else if let Some(rest) = t.strip_prefix("prepared") {
            let rest = rest.trim();
            if let Some((ok, total)) = parse_pair_slash(rest) {
                prepared = Some((ok, total, t.to_string()));
            }
        }
    }
    if let Some((ok, total, summary)) = prepared {
        return json!({
            "phase": "done",
            "percent": 100,
            "done": ok,
            "total": total,
            "raw_pct": 100,
            "summary": summary
        });
    }
    if let Some((d, total)) = progress {
        let raw_pct = ((d.saturating_mul(100)) / total).min(100);
        let percent = 25 + ((d.saturating_mul(75)) / total).min(75);
        return json!({
            "phase": "compiling",
            "percent": percent,
            "done": d,
            "total": total,
            "raw_pct": raw_pct,
            "summary": ""
        });
    }
    if let Some(x) = reading {
        let percent = ((x.saturating_mul(25)) / 100).min(25);
        return json!({
            "phase": "scanning",
            "percent": percent,
            "done": x,
            "total": 100,
            "raw_pct": x,
            "summary": ""
        });
    }
    json!({
        "phase": "starting",
        "percent": 2,
        "done": 0,
        "total": 0,
        "raw_pct": 0,
        "summary": ""
    })
}

fn get_runner_status_json(p: &Paths) -> Value {
    let mode = runner_mode();
    let log_text = fs::read_to_string(&p.prepare_log).unwrap_or_default();
    let mut v = parse_prepare_log(&log_text);
    v["mode"] = json!(mode);
    let mut err_msg = String::new();
    if mode == "idle" && v["phase"].as_str() != Some("done") {
        let err_path = p.vice8.join("logs").join("prepare-shaders.log.err");
        if let Ok(err_text) = fs::read_to_string(&err_path) {
            if let Some(line) = err_text
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty() && l.contains("Error:"))
            {
                err_msg = line.chars().take(260).collect();
            }
        }
    }
    v["error"] = json!(err_msg);
    v
}

fn cancel_warmup() -> Result<Value, String> {
    let script = "$ErrorActionPreference='SilentlyContinue'; \
        Get-CimInstance Win32_Process -Filter \"Name='vice8.exe'\" | Where-Object { $_.CommandLine -match 'prepare-shaders' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; \
        Get-CimInstance Win32_Process -Filter \"Name='powershell.exe'\" | Where-Object { $_.CommandLine -match '-WarmMain' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; \
        'OK'";
    let _ = run_ps(script);
    Ok(json!({ "cancelled": true }))
}

fn read_prepared_shaders(log: &Path) -> Option<u64> {
    let text = fs::read_to_string(log).ok()?;
    for line in text.lines().rev().take(20) {
        if let Some(pos) = line.find("prepared") {
            let tail = line[pos + 8..].trim();
            if let Some((num, _)) = tail.split_once('/') {
                if let Ok(n) = num.trim().parse::<u64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn recent_peak_vram(runs_dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(runs_dir) else {
        return 0;
    };
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.reverse();
    for d in dirs.into_iter().take(12) {
        let csv = d.join("vram-telemetry.csv");
        let Ok(text) = fs::read_to_string(&csv) else {
            continue;
        };
        let mut peak = 0.0_f64;
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split(',').collect();
            if cols.len() >= 3 {
                if let (Ok(elapsed), Ok(ded)) =
                    (cols[1].trim().parse::<f64>(), cols[2].trim().parse::<f64>())
                {
                    if elapsed > 45.0 && ded > peak {
                        peak = ded;
                    }
                }
            }
        }
        if peak > 1000.0 {
            return peak.ceil() as u64;
        }
    }
    0
}

fn get_vram_json(p: &Paths) -> Value {
    let script = if p.gpu_ps1.is_file() {
        format!(
            ". '{}'; $c = Get-RadeonUsage; $g = $c.Model; @{{ used = [int]$c.Used; total = [int]$c.Total; gpu = [string]$g }} | ConvertTo-Json -Compress",
            p.gpu_ps1.to_string_lossy().replace('\'', "''")
        )
    } else {
        // Standalone fallback before runner/scripts are downloaded
        "$g = Get-CimInstance Win32_VideoController | Where-Object { $_.AdapterRAM -gt 0 } | Sort-Object AdapterRAM -Descending | Select-Object -First 1; \
         $tot = if ($g) { [int][math]::Round($g.AdapterRAM / 1MB) } else { 0 }; \
         $used = 0; \
         try { $s = (Get-Counter '\\GPU Adapter Memory(*)\\Dedicated Usage' -ErrorAction Stop).CounterSamples; if ($s) { $used = [int][math]::Round((($s | Measure-Object CookedValue -Maximum).Maximum) / 1MB) } } catch {}; \
         $name = if ($g) { [string]$g.Name } else { 'GPU' }; \
         @{ used = $used; total = $tot; gpu = $name } | ConvertTo-Json -Compress"
            .to_string()
    };
    let busy = is_runner_busy();
    match run_ps(&script) {
        Ok(out) => {
            let mut v: Value = serde_json::from_str(&out).unwrap_or_else(|_| json!({}));
            let peak = if busy {
                0
            } else {
                recent_peak_vram(&p.runs_dir)
            };
            let raw_gpu = v
                .get("gpu")
                .and_then(Value::as_str)
                .unwrap_or("GPU")
                .to_string();
            let short_gpu = raw_gpu
                .replace("AMD Radeon ", "")
                .replace("NVIDIA GeForce ", "")
                .replace("Intel(R) ", "")
                .trim()
                .to_string();
            v["gpu_short"] = json!(short_gpu);
            v["peak"] = json!(peak);
            v["busy"] = json!(busy);
            v
        }
        Err(e) => {
            json!({ "error": e, "used": 0, "total": 0, "peak": 0, "gpu_short": "GPU", "busy": busy })
        }
    }
}

fn get_state_json(p: &Paths) -> Value {
    let opt = read_ini(&p.opt_ini);
    let game = read_ini(&p.game_ini);
    let mut settings = serde_json::Map::new();
    // Seed sensible defaults so fresh standalone installs never display blank "—" dropdowns.
    for (k, v) in [
        ("resolution", "1920x1080"),
        ("frame_rate", "60"),
        ("frame_generation", "2x"),
        ("upscaler", "fsr"),
        ("upscaler_mode", "quality"),
        ("fsr_version", "default"),
        ("upscaler_sharpening", "0.2"),
        ("texture_detail", "1 level down"),
        ("motion_blur", "off"),
        ("anisotropy", "16"),
        ("rt_fast_trace", "tlasonly"),
        ("perf_overlay", "off"),
        ("stream_budget", "2200"),
        ("list_priority", "demand"),
        ("thin_boost", "above"),
        ("dstorage_yield_ms", "4"),
        ("alias_tiled", "on"),
        ("even_pacing", "on"),
        ("keep_srv_layout", "off"),
    ] {
        settings.insert(k.to_string(), json!(v));
    }
    let opt_keys = [
        "frame_rate",
        "stream_budget",
        "anisotropy",
        "rt_fast_trace",
        "list_priority",
        "thin_boost",
        "dstorage_yield_ms",
        "alias_tiled",
        "even_pacing",
        "perf_overlay",
        "keep_srv_layout",
        "fsr_version",
    ];
    for k in opt_keys {
        if let Some(v) = opt.get(k) {
            settings.insert(k.to_string(), json!(v));
        }
    }
    let game_keys = [
        "frame_generation",
        "upscaler_mode",
        "upscaler_sharpening",
        "texture_detail",
        "motion_blur",
        "resolution",
        "upscaler",
    ];
    for k in game_keys {
        if let Some(v) = game.get(k) {
            settings.insert(k.to_string(), json!(v));
        }
    }
    let theme = fs::read_to_string(&p.theme_file)
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| matches!(s.as_str(), "vice" | "obsidian" | "leonida" | "ocean"))
        .unwrap_or_else(|| "vice".to_string());
    let lang = fs::read_to_string(&p.lang_file)
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| matches!(s.as_str(), "ru" | "en"))
        .unwrap_or_else(|| "ru".to_string());
    let has_backup = p.backup_dir.is_dir()
        && fs::read_dir(&p.backup_dir)
            .map(|r| {
                r.flatten().any(|e| {
                    e.path().join("settings.ini").is_file()
                        && e.path().join("options.ini").is_file()
                })
            })
            .unwrap_or(false);
    let game_exe = Paths::detect().game_exe;
    let game_ok = game_exe.is_file();
    let game_dir = game_exe
        .parent()
        .map(|d| d.to_string_lossy().to_string())
        .unwrap_or_default();
    let runtime_ok = p.vice8.join("bin/vice8.exe").is_file()
        && p.dev.join("setup.ps1").is_file()
        && p.vice8.join("bin/D3D12/D3D12Core.dll").is_file()
        && p.vice8.join("bin/SDL3.dll").is_file()
        && p.vice8.join("bin/fsr/amd_fidelityfx_loader_dx12.dll").is_file();
    let shaders_warmed =
        read_prepared_shaders(&p.prepare_log).unwrap_or(0) > 0 || p.drawn_pipelines.is_file();
    json!({
        "version": CURRENT_VERSION,
        "repo": REPO_SLUG,
        "theme": theme,
        "lang": lang,
        "settings": settings,
        "shaders": read_prepared_shaders(&p.prepare_log),
        "busy": is_runner_busy(),
        "has_backup": has_backup,
        "game_ok": game_ok,
        "game_dir": game_dir,
        "runtime_ok": runtime_ok,
        "shaders_warmed": shaders_warmed,
    })
}

fn write_ini_or_manifest(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("{}.tmp", saves::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn write_pair(first: &Path, second: &Path, a: &str, b: &str) -> Result<(), String> {
    let old = fs::read_to_string(first).map_err(|e| e.to_string())?;
    write_ini_or_manifest(first, a).map_err(|e| e.to_string())?;
    if let Err(e) = write_ini_or_manifest(second, b) {
        write_ini_or_manifest(first, &old)
            .map_err(|r| format!("Settings failed: {e}, rollback failed: {r}"))?;
        return Err(e.to_string());
    }
    Ok(())
}

#[test]
fn ini_roundtrip() {
    let orig = "\u{feff}FPS = 20 ; old\r\nfps=25\r\n";
    let out = update_ini_text(
        orig,
        &[("fps".into(), "60".into()), ("missing".into(), "on".into())],
    );
    assert_eq!(out, "\u{feff}FPS = 60 ; old\r\nfps=60\r\nmissing = on\r\n");
    assert_eq!(parse_ini(&out)["fps"], "60");
}

fn save_settings(p: &Paths, data: &Value) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Runner is currently active.".to_string());
    }
    let map = data.as_object().ok_or("Invalid settings object")?;
    let opt_orig = fs::read_to_string(&p.opt_ini).map_err(|e| format!("read opt: {e}"))?;
    let game_orig = fs::read_to_string(&p.game_ini).map_err(|e| format!("read settings: {e}"))?;
    let game_keys = [
        "resolution",
        "frame_generation",
        "upscaler_mode",
        "upscaler_sharpening",
        "texture_detail",
        "motion_blur",
    ];
    let mut opt_upd = Vec::new();
    let mut game_upd = Vec::new();
    for (k, v) in map {
        let vs = v.as_str().ok_or("Invalid setting")?;
        if vs.contains(['\r', '\n', '#', ';'])
            || (!game_keys.contains(&k.as_str())
                && !matches!(
                    k.as_str(),
                    "frame_rate"
                        | "stream_budget"
                        | "anisotropy"
                        | "rt_fast_trace"
                        | "list_priority"
                        | "thin_boost"
                        | "dstorage_yield_ms"
                        | "alias_tiled"
                        | "even_pacing"
                        | "perf_overlay"
                        | "fsr_version"
                ))
        {
            return Err(format!("Invalid setting {k}"));
        }
        if game_keys.contains(&k.as_str()) {
            game_upd.push((k.clone(), vs.to_string()));
        } else {
            opt_upd.push((k.clone(), vs.to_string()));
        }
    }
    let opt_new = update_ini_text(&opt_orig, &opt_upd);
    let game_new = update_ini_text(&game_orig, &game_upd);

    // Guard: FG 2x requires keep_srv_layout != on (missing defaults to off)
    let fg_2x = parse_ini(&game_new)
        .get("frame_generation")
        .is_some_and(|s| s.eq_ignore_ascii_case("2x"));
    let srv_on = parse_ini(&opt_new)
        .get("keep_srv_layout")
        .is_some_and(|s| s.eq_ignore_ascii_case("on"));
    if fg_2x && srv_on {
        return Err("FG 2x requires keep_srv_layout = off.".to_string());
    }

    if let Some(par) = p.opt_ini.parent() {
        let _ = fs::create_dir_all(par);
    }
    if let Some(par) = p.game_ini.parent() {
        let _ = fs::create_dir_all(par);
    }
    let stamp = run_ps("Get-Date -Format 'yyyyMMdd-HHmmssfff'")?;
    let bdir = p.backup_dir.join(stamp);
    fs::create_dir_all(&p.backup_dir).map_err(|e| e.to_string())?;
    fs::create_dir(&bdir).map_err(|e| format!("mkdir backup: {e}"))?;
    fs::write(bdir.join("options.ini"), &opt_orig).map_err(|e| e.to_string())?;
    fs::write(bdir.join("settings.ini"), &game_orig).map_err(|e| e.to_string())?;
    write_pair(&p.opt_ini, &p.game_ini, &opt_new, &game_new)?;
    Ok(get_state_json(p))
}

fn restore_settings(p: &Paths) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Runner is currently active.".to_string());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(&p.backup_dir)
        .map_err(|_| "No backups found.".to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.join("options.ini").is_file() && d.join("settings.ini").is_file())
        .collect();
    dirs.sort();
    let latest = dirs.pop().ok_or("No backups found.")?;
    let opt = fs::read_to_string(latest.join("options.ini"))
        .map_err(|e| format!("read backup opt: {e}"))?;
    let game = fs::read_to_string(latest.join("settings.ini"))
        .map_err(|e| format!("read backup settings: {e}"))?;
    write_pair(&p.opt_ini, &p.game_ini, &opt, &game)?;
    Ok(get_state_json(p))
}

fn list_runs(p: &Paths) -> Value {
    let Ok(rd) = fs::read_dir(&p.runs_dir) else {
        return json!([]);
    };
    let mut list: Vec<Value> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.is_dir() && d.join("play.log.err").is_file())
        .map(|d| {
            let name = d
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            json!({ "name": name, "path": d.to_string_lossy() })
        })
        .collect();
    list.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    Value::Array(list)
}

fn get_run_metrics(p: &Paths, path_str: &str) -> Result<Value, String> {
    let py = find_python();
    let out = Command::new(py)
        .args([
            "-B",
            "-X",
            "utf8",
            &p.metrics_py.to_string_lossy(),
            path_str,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("metrics.py failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("bad json: {e}"))?;
    let advisor_path = Path::new(path_str).join("advisor.md");
    if let Ok(md) = fs::read_to_string(&advisor_path) {
        let cleaned = md.lines().skip(1).collect::<Vec<_>>().join("\n");
        v["advisor_md"] = json!(cleaned.trim());
    } else {
        v["advisor_md"] = json!("");
    }
    Ok(v)
}

fn runtime_report(p:&Paths)->Result<Value,String>{
    let file=p.dev.join("setup.ps1").to_string_lossy().replace('\'',"''");
    let text=run_ps(&format!("& '{file}' -ReportOnly"))?;
    serde_json::from_str(&text).map_err(|e|format!("Runtime check: {e}"))
}
fn bootstrap_runner_if_needed(p: &Paths) -> Result<bool, String> {
    let files_present = p.vice8.join("bin/vice8.exe").is_file()
        && p.vice8.join("bin/shader-replace").is_dir()
        && p.vice8.join("bin/D3D12/D3D12Core.dll").is_file()
        && p.dev.join("setup.ps1").is_file()
        && p.launch_ps1.is_file();
    let is_standalone = std::env::var_os("LOCALAPPDATA")
        .is_some_and(|l| p._root == PathBuf::from(l).join("VICE8"));
    let version_matches = !is_standalone
        || fs::read_to_string(p.vice8.join("BUILD.txt"))
            .is_ok_and(|t| t.contains(CURRENT_VERSION));
    if files_present && version_matches {
        return Ok(false);
    }
    let root_s = p._root.to_string_lossy().replace('\'', "''");
    let pid = std::process::id();
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $root='{root_s}'; \
         New-Item -ItemType Directory -Force -Path $root | Out-Null; \
         $r=Invoke-RestMethod -Uri 'https://api.github.com/repos/{REPO_SLUG}/releases/latest' -Headers @{{'User-Agent'='VICE8-Launcher'}} -TimeoutSec 15; \
         $zipAsset=$r.assets | Where-Object {{ $_.name -match '\\.zip$' }} | Select-Object -First 1; \
         if (-not $zipAsset) {{ throw 'No portable ZIP asset found in latest GitHub release.' }}; \
         $url=[string]$zipAsset.browser_download_url; \
         $tmp=Join-Path $env:TEMP ('vice8-boot-{pid}-' + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()); \
         New-Item -ItemType Directory -Force -Path $tmp | Out-Null; \
         try {{ \
           $zip=Join-Path $tmp 'release.zip'; \
           & \"$env:SystemRoot\\System32\\curl.exe\" --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 2 --max-time 240 --output $zip $url; \
           if ($LASTEXITCODE) {{ throw 'Failed to download VICE8 runner archive from GitHub.' }}; \
           $ex=Join-Path $tmp 'ex'; \
           Expand-Archive -LiteralPath $zip -DestinationPath $ex -Force; \
           $srcDev=Join-Path $ex 'dev'; \
           $dstDev=Join-Path $root 'dev'; \
           if (Test-Path -LiteralPath $srcDev) {{ \
             New-Item -ItemType Directory -Force -Path $dstDev | Out-Null; \
             Get-ChildItem -LiteralPath $srcDev -Recurse | ForEach-Object {{ \
               $rel=$_.FullName.Substring($srcDev.Length).TrimStart('\\','/'); \
               $dst=Join-Path $dstDev $rel; \
               if ($_.PSIsContainer) {{ New-Item -ItemType Directory -Force -Path $dst | Out-Null }} \
               elseif ($rel -ieq 'dev-options-4.7.ini' -and (Test-Path -LiteralPath $dst)) {{ }} \
               else {{ \
                 New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null; \
                 Copy-Item -LiteralPath $_.FullName -Destination $dst -Force \
               }} \
             }} \
           }}; \
           $srcBin=Join-Path $ex 'vice8\\bin\\vice8.exe'; \
           if (Test-Path -LiteralPath $srcBin) {{ \
             $dstBinDir=Join-Path $root 'vice8\\bin'; \
             New-Item -ItemType Directory -Force -Path $dstBinDir | Out-Null; \
             Copy-Item -LiteralPath $srcBin -Destination (Join-Path $dstBinDir 'vice8.exe') -Force \
           }}; \
           $srcSr=Join-Path $ex 'vice8\\bin\\shader-replace'; \
           if (Test-Path -LiteralPath $srcSr) {{ \
             $dstSr=Join-Path $root 'vice8\\bin\\shader-replace'; \
             New-Item -ItemType Directory -Force -Path $dstSr | Out-Null; \
             Copy-Item -Path (Join-Path $srcSr '*') -Destination $dstSr -Recurse -Force \
           }}; \
           $srcD3d=Join-Path $ex 'vice8\\bin\\D3D12'; \
           if (Test-Path -LiteralPath $srcD3d) {{ \
             $dstD3d=Join-Path $root 'vice8\\bin\\D3D12'; \
             New-Item -ItemType Directory -Force -Path $dstD3d | Out-Null; \
             Copy-Item -Path (Join-Path $srcD3d '*') -Destination $dstD3d -Recurse -Force \
           }}; \
           $srcBuild=Join-Path $ex 'vice8\\BUILD.txt'; \
           if (Test-Path -LiteralPath $srcBuild) {{ \
             $dstV8=Join-Path $root 'vice8'; \
             New-Item -ItemType Directory -Force -Path $dstV8 | Out-Null; \
             Copy-Item -LiteralPath $srcBuild -Destination (Join-Path $dstV8 'BUILD.txt') -Force \
           }}; \
           foreach ($doc in @('README.md','CHANGELOG.md','LICENSE')) {{ \
             $sd=Join-Path $ex $doc; \
             if (Test-Path -LiteralPath $sd) {{ Copy-Item -LiteralPath $sd -Destination (Join-Path $root $doc) -Force }} \
           }}; \
           'OK' \
         }} finally {{ \
           Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue \
         }}"
    );
    let _ = run_ps(&script)?;
    if !p.vice8.join("bin/vice8.exe").is_file()
        || !p.vice8.join("bin/shader-replace").is_dir()
        || !p.vice8.join("bin/D3D12/D3D12Core.dll").is_file()
        || !p.dev.join("setup.ps1").is_file()
    {
        return Err("Runner bootstrap completed but vice8.exe, shader-replace, D3D12Core.dll, or setup.ps1 is missing.".into());
    }
    Ok(true)
}

fn ensure_runtime(p:&Paths)->Result<(),String>{
    bootstrap_runner_if_needed(p)?;
    let info=runtime_report(p)?;
    if let Some(bad)=info["invalid"].as_array().filter(|a|!a.is_empty()){
        return Err(format!("SHA-256 mismatch. Existing files preserved: {bad:?}"))
    }
    if info["vc"].as_array().is_some_and(|v|!v.is_empty()){
        return Err("Install Microsoft Visual C++ Redistributable x64 (see PC Check)".into())
    }
    if info["missing"].as_array().is_some_and(|a|!a.is_empty()){
        let file=p.dev.join("setup.ps1").to_string_lossy().replace('\'',"''");
        run_ps(&format!("& '{file}' -RuntimeOnly -Launcher"))?;
        let after=runtime_report(p)?;
        if ["missing","invalid"].iter().any(|k|after[*k].as_array().is_none_or(|a|!a.is_empty())){
            return Err("Runtime verification failed".into())
        }
    }
    Ok(())
}

fn pc_check_json(p: &Paths) -> Value {
    let opt = read_ini(&p.opt_ini);
    let game = read_ini(&p.game_ini);
    let vram = get_vram_json(p);
    let drive = p.vice8.to_string_lossy().chars().next().filter(char::is_ascii_alphabetic).unwrap_or('?');
    let sys_script = r#"
$os = Get-CimInstance Win32_OperatingSystem
$pf = @(Get-CimInstance Win32_PageFileUsage)
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$dimms = @(Get-CimInstance Win32_PhysicalMemory -ErrorAction SilentlyContinue).Count
$d = Get-PSDrive __DRIVE__ -ErrorAction SilentlyContinue
$rebar = $null
try {
  $gpuIds = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Where-Object { $_.PNPDeviceID -like 'PCI\*' } | ForEach-Object { $_.PNPDeviceID })
  $memRanges = @(Get-CimInstance Win32_DeviceMemoryAddress -ErrorAction SilentlyContinue | Where-Object { $_.EndingAddress -gt $_.StartingAddress })
  $maxMb = 0
  if ($gpuIds.Count -gt 0 -and $memRanges.Count -gt 0) {
    $alloc = @(Get-CimInstance Win32_AllocatedResource -ErrorAction SilentlyContinue)
    foreach ($a in $alloc) {
      if ($a.Dependent -match 'Win32_DeviceMemoryAddress\.StartingAddress="(\d+)"') {
        $sa = [uint64]$Matches[1]
        if ($gpuIds | Where-Object { $a.Antecedent -like "*$($_ -replace '\\','\\')*" }) {
          $m = $memRanges | Where-Object { [uint64]$_.StartingAddress -eq $sa } | Select-Object -First 1
          if ($m) {
            $mb = ([uint64]$m.EndingAddress - [uint64]$m.StartingAddress + 1) / 1MB
            if ($mb -gt $maxMb) { $maxMb = $mb }
          }
        }
      }
    }
    if ($maxMb -gt 0) { $rebar = ($maxMb -ge 512) }
  }
} catch {}
$vbsOn = $false
try {
  $dg = Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard -ErrorAction SilentlyContinue
  if ($dg -and $dg.VirtualizationBasedSecurityStatus -eq 2) { $vbsOn = $true }
} catch {}
$lpOk = $false
try {
  $lpOk = ((& whoami.exe /priv 2>$null) -match 'SeLockMemoryPrivilege').Count -gt 0
} catch {}
@{
  ram_gb = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
  ram_sticks = [int]$dimms
  cpu = [string]$cpu.Name
  cores = [int]$cpu.NumberOfCores
  threads = [Environment]::ProcessorCount
  pf_mb = if($pf){[int]($pf | Measure-Object AllocatedBaseSize -Sum).Sum}else{0}
  pf_used_mb = if($pf){[int]($pf | Measure-Object CurrentUsage -Sum).Sum}else{0}
  d_free_gb = if($d){[math]::Round($d.Free / 1GB, 1)}else{0}
  rebar_ok = $rebar
  vbs_on = $vbsOn
  large_pages_ok = $lpOk
} | ConvertTo-Json -Compress
"#;
    let sys: Value = run_ps(&sys_script.replace("__DRIVE__", &drive.to_string()))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let ram_gb = sys["ram_gb"].as_f64().unwrap_or(0.0);
    let ram_sticks = sys["ram_sticks"].as_u64().unwrap_or(0);
    let pf_mb = sys["pf_mb"].as_u64().unwrap_or(0);
    let pf_used = sys["pf_used_mb"].as_u64().unwrap_or(0);
    let d_free = sys["d_free_gb"].as_f64().unwrap_or(0.0);
    let shaders = read_prepared_shaders(&p.prepare_log).unwrap_or(0);
    let drawn_ok = p.drawn_pipelines.is_file();
    let keep_srv = opt
        .get("keep_srv_layout")
        .map(String::as_str)
        .unwrap_or("off");
    let alias_tiled = opt.get("alias_tiled").map(String::as_str).unwrap_or("on");
    let gi = game
        .get("global_illumination_quality")
        .map(String::as_str)
        .unwrap_or("?");
    let mirror = game
        .get("mirror_quality")
        .map(String::as_str)
        .unwrap_or("?");
    let _vhd = game
        .get("vehicle_hd_count")
        .map(String::as_str)
        .unwrap_or("?");
    let game_ok = Paths::detect().game_exe.is_file();
    let gpu_name = vram["gpu_short"].as_str().unwrap_or("GPU");
    let total_vram = vram["total"].as_u64().unwrap_or(0);
    let used_vram = vram["used"].as_u64().unwrap_or(0);
    let free_vram = total_vram.saturating_sub(used_vram);

    let has_runner_files = p.dev.join("setup.ps1").is_file() && p.vice8.join("bin/vice8.exe").is_file();
    let (runtime_ok, runtime_msg) = if !has_runner_files {
        (
            false,
            "VICE8 runner & runtime DLLs will be downloaded on repair / first launch".to_string(),
        )
    } else {
        let report=runtime_report(p).unwrap_or_else(|e|json!({"error":e}));
        let list=|key:&str|report[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        let (missing,bad,vc)=(list("missing"),list("invalid"),list("vc"));
        let ok=report["total"]==6 && missing.is_empty() && bad.is_empty() && vc.is_empty();
        let mut issues=Vec::new();
        if let Some(e)=report["error"].as_str(){issues.push(e.to_string())}
        if !missing.is_empty(){issues.push(format!("Missing: {missing}"))}
        if !bad.is_empty(){issues.push(format!("SHA-256 mismatch: {bad}"))}
        if !vc.is_empty(){issues.push(format!("Install Visual C++ x64: {vc}"))}
        let msg = if ok {
            "6/6 SHA-256 · D3D12 · SDL3 · FSR · VC++".to_string()
        } else {
            issues.join(" · ")
        };
        (ok, msg)
    };
    let cpu=sys["cpu"].as_str().unwrap_or("Unknown");
    let cores=sys["cores"].as_u64().unwrap_or(0);
    let threads=sys["threads"].as_u64().unwrap_or(0);
    let sys_ok=sys["ram_gb"].is_number();
    let fg=game.get("frame_generation").map(String::as_str).unwrap_or("off");
    let ch_note = match ram_sticks {
        1 => " · Single-Channel (!)",
        n if n >= 2 => " · Dual-Channel",
        _ => "",
    };
    let ram_ok = sys_ok && ram_gb >= 15.5 && pf_mb > 0 && ram_sticks != 1;
    let rebar_ok = sys["rebar_ok"].as_bool();
    let vbs_on = sys["vbs_on"].as_bool().unwrap_or(false);
    let lp_ok = sys["large_pages_ok"].as_bool().unwrap_or(false);
    let ready = game_ok;
    json!([
        {
            "id":"cpu","ok":threads>0,"val":format!("{cpu} · {cores}C / {threads}T")
        },
        {"id":"runtime","ok":runtime_ok,"val":runtime_msg},
        {
            "id": "gpu",
            "ok": total_vram >= 7600 && free_vram > 1500,
            "val": if total_vram==0 {"RDNA 2 / VRAM counters unavailable".into()}else{format!("{gpu_name} · {free_vram} / {total_vram} MiB free")}
        },
        {
            "id": "rebar",
            "ok": rebar_ok.unwrap_or(true),
            "val": match rebar_ok {
                Some(true) => "Enabled (Above 4G + SAM/ReBAR active)".to_string(),
                Some(false) => "Disabled — enable Above 4G + ReBAR in BIOS".to_string(),
                None => "Unknown (WMI BAR unavailable)".to_string(),
            }
        },
        {
            "id": "ram",
            "ok": ram_ok,
            "val": if sys_ok {format!("{ram_gb:.1} GiB RAM{ch_note} · Pagefile {pf_used}/{pf_mb} MiB used")} else {"Windows counters unavailable".to_string()}
        },
        {
            "id": "vbs",
            "ok": !vbs_on,
            "val": if vbs_on { "Active — disabling can reduce D3D12 overhead".to_string() } else { "Off (optimal)".to_string() }
        },
        {
            "id": "large_pages",
            "ok": lp_ok,
            "val": if lp_ok { "Granted (SeLockMemoryPrivilege)".to_string() } else { "Not granted (optional — click Large Pages button)".to_string() }
        },
        {
            "id": "cache",
            "ok": shaders > 0 && drawn_ok,
            "val": format!("{shaders} shaders · drawn-pipelines {}", if drawn_ok { "OK" } else { "missing" })
        },
        {
            "id": "disk",
            "ok": d_free >= 20.0,
            "val": format!("{drive}: {d_free:.1} GB free")
        },
        {
            "id": "rdna2",
            "ok": ready && (fg != "2x" || keep_srv == "off") && alias_tiled == "on",
            "val": format!("FG={fg} · keep_srv={keep_srv} · alias_tiled={alias_tiled} · GI={gi} · mirror={mirror}")
        },
        {
            "id": "game",
            "ok": game_ok,
            "val": format!("game_scarlett_master.exe {}", if game_ok { "OK" } else { "missing" })
        }
    ])
}

fn enable_large_pages() -> Result<Value, String> {
    let script = r#"
$ErrorActionPreference='Stop'
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$tmp = Join-Path $env:TEMP ('vice8-lp-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$cfg = Join-Path $tmp 'sec.inf'
$db  = Join-Path $tmp 'sec.sdb'
$inner = @"
`$ErrorActionPreference='Stop'
secedit /export /cfg '$cfg' | Out-Null
`$c = Get-Content -LiteralPath '$cfg' -Raw
if (`$c -match '(?m)^SeLockMemoryPrivilege\s*=\s*(.*)$') {
  `$cur = `$Matches[1].Trim()
  if (`$cur -notlike '*$sid*') {
    `$new = if (`$cur) { "`$cur,*$sid" } else { "*$sid" }
    `$c = `$c -replace '(?m)^SeLockMemoryPrivilege\s*=.*$', "SeLockMemoryPrivilege = `$new"
  }
} else {
  `$c = `$c -replace '(?m)^\[Privilege Rights\]\s*$', "[Privilege Rights]`r`nSeLockMemoryPrivilege = *$sid"
}
Set-Content -LiteralPath '$cfg' -Value `$c -Encoding Unicode
secedit /configure /db '$db' /cfg '$cfg' /areas USER_RIGHTS | Out-Null
Remove-Item -LiteralPath '$tmp' -Recurse -Force -ErrorAction SilentlyContinue
"@
$enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($inner))
$p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$enc)
if ($p.ExitCode -ne 0) { throw "UAC/secedit exited with code $($p.ExitCode)" }
'OK'
"#;
    let _ = run_ps(script)?;
    Ok(json!({ "ok": true, "relogin": true }))
}

fn fix_pagefile() -> Result<Value, String> {
    let script = r#"
$ErrorActionPreference='Stop'
$inner = @'
$ErrorActionPreference='Stop'
$cs = Get-CimInstance Win32_ComputerSystem
if ($cs.AutomaticManagedPagefile) {
  Set-CimInstance -InputObject $cs -Property @{ AutomaticManagedPagefile = $false }
}
$pf = Get-CimInstance Win32_PageFileSetting -Filter "Name='C:\\pagefile.sys'" -ErrorAction SilentlyContinue
if ($pf) {
  Set-CimInstance -InputObject $pf -Property @{ InitialSize = 16384; MaximumSize = 32768 }
} else {
  New-CimInstance -ClassName Win32_PageFileSetting -Property @{ Name = 'C:\pagefile.sys'; InitialSize = 16384; MaximumSize = 32768 } | Out-Null
}
'@
$enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($inner))
$p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$enc)
if ($p.ExitCode -ne 0) { throw "UAC/pagefile exited with code $($p.ExitCode)" }
'OK'
"#;
    let _ = run_ps(script)?;
    Ok(json!({ "ok": true, "reboot": true }))
}

fn mods_globally_enabled(p: &Paths) -> bool {
    fs::read_to_string(&p.mods_toggle_file)
        .map(|s| s.trim() != "0")
        .unwrap_or(true)
}

fn list_mods_json(p: &Paths) -> Value {
    let _ = fs::create_dir_all(&p.mods_dir);
    let enabled_global = mods_globally_enabled(p);
    let mut mods: Vec<Value> = Vec::new();
    if let Ok(rd) = fs::read_dir(&p.mods_dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file = entry.file_name().to_string_lossy().to_string();
            let lower = file.to_ascii_lowercase();
            let (base, kind, enabled) = if lower.ends_with(".asi.disabled") {
                (&file[..file.len() - 13], "ASI", false)
            } else if lower.ends_with(".dll.disabled") {
                (&file[..file.len() - 13], "DLL", false)
            } else if lower.ends_with(".asi") {
                (&file[..file.len() - 4], "ASI", true)
            } else if lower.ends_with(".dll") {
                (&file[..file.len() - 4], "DLL", true)
            } else {
                continue;
            };
            let size_kb = entry
                .metadata()
                .map(|m| (m.len() + 1023) / 1024)
                .unwrap_or(0);
            mods.push(json!({
                "name": base,
                "file": file,
                "kind": kind,
                "size_kb": size_kb,
                "enabled": enabled,
            }));
        }
    }
    mods.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    json!({ "enabled": enabled_global, "mods": mods })
}

fn toggle_mod(p: &Paths, file: &str) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before toggling mods.".to_string());
    }
    if file.is_empty() || file.contains(['/', '\\', ':']) || file.contains("..") {
        return Err("Invalid mod filename.".to_string());
    }
    let src = p.mods_dir.join(file);
    if !src.is_file() {
        return Err("Mod file not found.".to_string());
    }
    let lower = file.to_ascii_lowercase();
    let new_name = if lower.ends_with(".disabled") {
        file[..file.len() - 9].to_string()
    } else if lower.ends_with(".asi") || lower.ends_with(".dll") {
        format!("{file}.disabled")
    } else {
        return Err("Unsupported mod extension.".to_string());
    };
    let dst = p.mods_dir.join(&new_name);
    if dst.try_exists().map_err(|e| e.to_string())? {
        return Err("The destination mod already exists.".into());
    }
    fs::rename(&src, &dst).map_err(|e| format!("rename failed: {e}"))?;
    Ok(list_mods_json(p))
}

fn read_installed_manifest(p: &Paths) -> HashMap<String, Value> {
    let path = p.mods_dir.join(".vice8-installed.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return HashMap::new();
    };
    let mut map: HashMap<String, Value> = serde_json::from_str(&text).unwrap_or_default();
    map.retain(|_, entry| {
        entry["files"].as_array().is_some_and(|files| {
            files.iter().filter_map(Value::as_str).any(|file| {
                !file.contains(['/', '\\', ':'])
                    && (p.mods_dir.join(file).is_file()
                        || p.mods_dir.join(format!("{file}.disabled")).is_file())
            })
        })
    });
    map
}

fn write_installed_manifest(p: &Paths, map: &HashMap<String, Value>) -> Result<(), String> {
    let path = p.mods_dir.join(".vice8-installed.json");
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    write_ini_or_manifest(&path, &text)
        .map_err(|e| format!("Mod files copied, manifest failed: {e}"))
}

fn valid_repo_slug(repo: &str) -> bool {
    if repo.is_empty() || repo.contains("..") {
        return false;
    }
    let Some((owner, name)) = repo.split_once('/') else {
        return false;
    };
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return false;
    }
    let ok_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    owner.chars().all(ok_char) && name.chars().all(ok_char)
}

fn local_mod_entries_lower(p: &Paths) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&p.mods_dir) {
        for e in rd.flatten() {
            out.push(e.file_name().to_string_lossy().to_ascii_lowercase());
        }
    }
    out
}

fn curated_mod_catalog(p: &Paths) -> Value {
    let _ = fs::create_dir_all(&p.mods_dir);
    let local = local_mod_entries_lower(p);
    let manifest = read_installed_manifest(p);

    let defs: &[(&str, &str, &str, &str, &str, &str, &str, &str)] = &[
        (
            "kerosene",
            "Kerosene",
            "ACDevkit/Kerosene",
            "trainer",
            "Продвинутый трейнер для сюжетного режима: спавн авто и NPC, freecam, телепорты и темы.",
            "Advanced story-mode trainer: vehicle/ped spawner, freecam, teleport bookmarks and themes.",
            "larp.zip",
            "kerosene",
        ),
        (
            "vicehook",
            "ViceHook",
            "0x000NULL/vicehook",
            "framework",
            "Скрипт-хук, загрузчик .asi и встроенное меню ViceMenu с поддержкой Lua и консолью.",
            "Script hook, .asi plugin loader and built-in ViceMenu trainer with Lua support and console.",
            "windows-x64.zip",
            "vicehook",
        ),
        (
            "viper",
            "VIper Framework",
            "viper-community/viper",
            "framework",
            "Open-source загрузчик модов (.asi / DLL), трейнер и Rust SDK для Windows и Linux.",
            "Open-source mod loader (.asi / DLL), trainer and Rust SDK for Windows and Linux.",
            "install.zip",
            "viper",
        ),
        (
            "gta6master",
            "GTA6 Master",
            "dliedke/gta6master-vodka",
            "trainer",
            "Синглплеер-трейнер с управлением параметрами Джейсона и Лусии, бессмертием и Lua 5.4.",
            "Single-player trainer with Jason/Lucia profile controls, god mode and Lua 5.4 scripting.",
            "x64.zip",
            "gta6master",
        ),
        (
            "m0",
            "M0 Mod Menu",
            "AntiDajjal/m0-mod-menu",
            "trainer",
            "Универсальный трейнер и меню модов для PC-портов GTA VI с быстрыми переключателями.",
            "Universal trainer and mod menu for GTA VI PC ports with quick toggles and presets.",
            "Manual-Windows-x64.zip",
            "m0",
        ),
        (
            "kerosene-mp",
            "Kerosene Multiplayer",
            "Satanas1275/Kerosene-multiplayer",
            "gameplay",
            "P2P-аддон (Multi.asi) к Kerosene для небольших совместных сессий через реле.",
            "Peer-to-peer addon (Multi.asi) for Kerosene allowing small co-op lobbies via relay nodes.",
            ".zip",
            "multi.asi",
        ),
        (
            "modmee",
            "Character Editor",
            "Modmee/modmee-character-editor",
            "gameplay",
            "Внутриигровой редактор персонажей (F5): пропорции, одежда и готовые образы.",
            "In-game character editor (F5): body sliders, clothes fit and saved looks.",
            ".zip",
            "modmee",
        ),
        (
            "4p-coop",
            "4Players Co-op",
            "vyksav/4PlayersCoop",
            "gameplay",
            "Локальный кооперативный режим на 2–4 игрока для сюжетного режима GTA VI.",
            "2–4 player local co-op mod for GTA VI story mode.",
            ".zip",
            "coop",
        ),
        (
            "sumonoir",
            "SumoNoir Achievements",
            "Sumo1433/SumoNoir-Achievements",
            "utility",
            "Всплывающие достижения, список прогресса и чек-лист 100% прохождения.",
            "Achievement unlock popups, progress tracker and 100% completion checklist.",
            ".zip",
            "sumonoir",
        ),
        (
            "leonida-patrol",
            "Leonida Patrol",
            "Zockernext/leonida-patrol",
            "gameplay",
            "Полицейский мод: смены, рация, остановки, погони, аресты и патрульные авто.",
            "Police roleplay mod: duty, dispatch radio, traffic stops, pursuits, arrests and patrol cars.",
            ".zip",
            "leonida",
        ),
        (
            "rich-presence",
            "Discord Rich Presence",
            "michaelpopi1/GTA-VI-Rich-Presence",
            "utility",
            "Статус в Discord с районами Леониды, машинами и радиостанциями без спойлеров.",
            "Spoiler-free Discord Rich Presence with Leonida regions, vehicles and radio stations.",
            ".zip",
            "rich",
        ),
        (
            "fpv-drone",
            "FPV Drone",
            "noclipfpv/noclip-fpv-drone",
            "gameplay",
            "Полёт на FPV-дроне для свободного исследования карты и съёмки роликов.",
            "FPV drone flight mod for free-roam exploration and cinematic shots.",
            ".zip",
            "drone",
        ),
    ];

    let items: Vec<Value> = defs
        .iter()
        .map(|(id, name, repo, cat, desc_ru, desc_en, hint, detect)| {
            let m_entry = manifest.get(*repo);
            let installed_fs = local.iter().any(|f| f.contains(detect));
            let installed = installed_fs || m_entry.is_some();
            let installed_tag = m_entry
                .and_then(|v| v["tag"].as_str())
                .unwrap_or("")
                .to_string();
            json!({
                "id": id,
                "name": name,
                "repo": repo,
                "category": cat,
                "desc_ru": desc_ru,
                "desc_en": desc_en,
                "asset_hint": hint,
                "detect": detect,
                "url": format!("https://github.com/{repo}"),
                "installed": installed,
                "installed_tag": installed_tag,
                "curated": true,
            })
        })
        .collect();
    Value::Array(items)
}

fn search_github_mods(p: &Paths, query: &str) -> Result<Value, String> {
    let clean: String = query
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return Ok(curated_mod_catalog(p));
    }
    let ps_q = trimmed.replace('\'', "");
    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $q=[Uri]::EscapeDataString('{ps_q}'); \
         $u=\"https://api.github.com/search/repositories?q=$q+in%3Aname%2Cdescription+%22gta+vi%22&sort=stars&per_page=12\"; \
         $r=Invoke-RestMethod -Uri $u -Headers @{{'User-Agent'='VICE8-Launcher'}} -TimeoutSec 10; \
         @($r.items | ForEach-Object {{ @{{ name=[string]$_.name; repo=[string]$_.full_name; stars=[int]$_.stargazers_count; desc=[string]$_.description; url=[string]$_.html_url }} }}) | ConvertTo-Json -Compress"
    );
    let out = run_ps(&script)?;
    if out.is_empty() {
        return Ok(json!([]));
    }
    let mut parsed: Value = serde_json::from_str(&out).map_err(|e| format!("parse error: {e}"))?;
    if parsed.is_object() {
        parsed = Value::Array(vec![parsed]);
    }
    let local = local_mod_entries_lower(p);
    let manifest = read_installed_manifest(p);
    if let Some(arr) = parsed.as_array_mut() {
        for item in arr.iter_mut() {
            let repo = item["repo"].as_str().unwrap_or("").to_string();
            let name_l = item["name"].as_str().unwrap_or("").to_ascii_lowercase();
            let installed = manifest.contains_key(&repo)
                || (!name_l.is_empty()
                    && name_l.len() >= 4
                    && local.iter().any(|f| f.contains(&name_l)));
            let tag = manifest
                .get(&repo)
                .and_then(|v| v["tag"].as_str())
                .unwrap_or("")
                .to_string();
            item["installed"] = json!(installed);
            item["installed_tag"] = json!(tag);
            item["category"] = json!("github");
            item["asset_hint"] = json!(".zip");
            item["curated"] = json!(false);
        }
    }
    Ok(parsed)
}

fn install_github_mod(p: &Paths, repo: &str, asset_hint: &str) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before installing mods.".to_string());
    }
    if !valid_repo_slug(repo) {
        return Err("Invalid repository name.".to_string());
    }
    let safe_hint: String = asset_hint
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let mods_dir = p.mods_dir.to_string_lossy().replace('\'', "''");
    fs::create_dir_all(&p.mods_dir).map_err(|e| e.to_string())?;
    let manifest = read_installed_manifest(p);
    let owned = manifest
        .get(repo)
        .and_then(|v| v["files"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| format!("'{}'", s.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");
    let publish = include_str!("publish-mod.ps1");
    let script = format!(
        "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $repo='{repo}'; $hint='{safe_hint}'; $dest='{mods_dir}'; $owned=@({owned}); \
         $relUrl=\"https://api.github.com/repos/$repo/releases\"; \
         $hdr=@{{'User-Agent'='VICE8-Launcher'}}; \
         $rel=$null; \
         try {{ $rel=Invoke-RestMethod -Uri \"$relUrl/latest\" -Headers $hdr -TimeoutSec 15 }} catch {{ $rel=$null }}; \
         if (-not $rel) {{ \
           @{{ installed=$false; open_url=\"https://github.com/$repo/releases\"; reason='no_release' }} | ConvertTo-Json -Compress; exit 0 \
         }}; \
         $assets=@($rel.assets | Where-Object {{ $_.name -notmatch '\\.(sha256|sig|txt|md|vsix|exe)$' -and $_.name -match '\\.(zip|asi|dll)$' }}); \
         $pick=$null; \
         if ($hint) {{ $pick=$assets | Where-Object {{ $_.name -like \"*$hint*\" }} | Select-Object -First 1 }}; \
         if (-not $pick) {{ $pick=$assets | Where-Object {{ $_.name -match '\\.(asi|dll)$' }} | Select-Object -First 1 }}; \
         if (-not $pick) {{ $pick=$assets | Where-Object {{ $_.name -match '\\.zip$' }} | Select-Object -First 1 }}; \
         if (-not $pick) {{ \
           @{{ installed=$false; open_url=[string]$rel.html_url; reason='no_compatible_asset' }} | ConvertTo-Json -Compress; exit 0 \
         }}; \
         $tmp=Join-Path $env:TEMP (\"vice8-mod-dl-$PID-\" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()); \
         New-Item -ItemType Directory -Force -Path $tmp | Out-Null; \
         try {{ \
           $mods=Join-Path $tmp 'stage'; New-Item -ItemType Directory -Path $mods | Out-Null; $dl=Join-Path $tmp $pick.name; \
           & \"$env:SystemRoot\\System32\\curl.exe\" --fail --silent --show-error --location --proto '=https' --proto-redir '=https' -H 'User-Agent: VICE8-Launcher' --retry 2 --max-time 90 --output $dl $pick.browser_download_url; \
           if ($LASTEXITCODE) {{ throw 'Mod download failed.' }}; \
           $copied=New-Object System.Collections.Generic.List[string]; \
           if ($pick.name -match '\\.(asi|dll)$') {{ \
             Copy-Item -Path $dl -Destination (Join-Path $mods $pick.name) -Force; \
             $copied.Add($pick.name) | Out-Null; \
           }} else {{ \
             $ex=Join-Path $tmp 'ex'; \
             Expand-Archive -Path $dl -DestinationPath $ex -Force; \
             $bins=@(Get-ChildItem -Path $ex -Recurse -File | Where-Object {{ $_.Extension -match '^\\.(asi|dll|lua|luau)$' }}); \
             if ($bins.Count -eq 0) {{ \
               @{{ installed=$false; open_url=[string]$rel.html_url; reason='manual_install_required' }} | ConvertTo-Json -Compress; exit 0 \
             }}; \
             if ($bins | Group-Object Name | Where-Object Count -gt 1) {{ throw 'Ambiguous mod filenames' }}; $roots=@($bins | ForEach-Object {{ $_.DirectoryName }} | Sort-Object -Unique); \
             foreach ($f in $bins) {{ \
               if ($f.Extension -match '^\\.(asi|dll)$') {{ \
                 Copy-Item -Path $f.FullName -Destination (Join-Path $mods $f.Name) -Force; \
                 $copied.Add($f.Name) | Out-Null; \
               }} \
             }}; \
             $extras=@(Get-ChildItem -Path $ex -Recurse -File | Where-Object {{ $_.Extension -match '^\\.(ini|json|toml|lua|luau)$' }}); \
             foreach ($r in $roots) {{ \
               Get-ChildItem -Path $r -Directory -ErrorAction SilentlyContinue | ForEach-Object {{ \
                 if ($_.Name -match '^(Kerosene|scripts|plugins|mods|config|themes|lang|data)$') {{ \
                   Copy-Item -Path $_.FullName -Destination (Join-Path $mods $_.Name) -Recurse -Force; \
                 }} \
               }} \
             }}; \
             foreach ($ef in $extras) {{ \
               if ($ef.DirectoryName -in $roots) {{ \
                 Copy-Item -Path $ef.FullName -Destination (Join-Path $mods $ef.Name) -Force; \
               }} \
             }}; \
           }}; \
           {publish} \
           @{{ installed=$true; tag=[string]$rel.tag_name; asset=[string]$pick.name; files=$copied.ToArray() }} | ConvertTo-Json -Compress \
         }} finally {{ \
           Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue \
         }}"
    );

    let out = run_ps(&script)?;
    let mut res: Value = serde_json::from_str(&out).map_err(|e| format!("parse error: {e}"))?;
    if res["installed"].as_bool() == Some(true) {
        let mut manifest = read_installed_manifest(p);
        manifest.insert(
            repo.to_string(),
            json!({
                "tag": res["tag"],
                "asset": res["asset"],
                "files": res["files"],
            }),
        );
        write_installed_manifest(p, &manifest)?;
        res["mods"] = list_mods_json(p);
    }
    Ok(res)
}

fn delete_mod(p: &Paths, file: &str) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before deleting mods.".to_string());
    }
    if file.is_empty() || file.contains(['/', '\\', ':']) || file.contains("..") {
        return Err("Invalid mod filename.".to_string());
    }
    let lower = file.to_ascii_lowercase();
    if !(lower.ends_with(".asi")
        || lower.ends_with(".dll")
        || lower.ends_with(".asi.disabled")
        || lower.ends_with(".dll.disabled"))
    {
        return Err("Unsupported mod extension.".to_string());
    }
    let target = p.mods_dir.join(file);
    if !target.is_file() {
        return Err("Mod file not found.".to_string());
    }
    fs::remove_file(&target).map_err(|e| format!("delete failed: {e}"))?;
    Ok(list_mods_json(p))
}

fn dir_size_and_mtime(path: &Path) -> (u64, u64) {
    let mut total = 0u64;
    let mut max_mt = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(meta) = e.metadata() {
                total += meta.len();
                if let Ok(mt) = meta.modified() {
                    if let Ok(d) = mt.duration_since(std::time::UNIX_EPOCH) {
                        max_mt = max_mt.max(d.as_secs());
                    }
                }
            }
        }
    }
    (total, max_mt)
}

fn find_save_slot_root(saves_dir: &Path) -> Option<PathBuf> {
    let preferred = saves_dir
        .join("0009000000000001")
        .join("00000000-0000-0000-0000-00007952987a");
    if preferred.is_dir() {
        return Some(preferred);
    }
    let rd1 = fs::read_dir(saves_dir).ok()?;
    for e1 in rd1.flatten() {
        let p1 = e1.path();
        if !p1.is_dir() {
            continue;
        }
        if let Ok(rd2) = fs::read_dir(&p1) {
            for e2 in rd2.flatten() {
                let p2 = e2.path();
                if !p2.is_dir() {
                    continue;
                }
                if let Ok(rd3) = fs::read_dir(&p2) {
                    let has_save = rd3.flatten().any(|e3| {
                        let n = e3.file_name().to_string_lossy().to_ascii_uppercase();
                        n.starts_with("SARC") || n.starts_with("PLAYER~")
                    });
                    if has_save {
                        return Some(p2);
                    }
                }
            }
        }
    }
    None
}

fn list_saves_json(p: &Paths) -> Value {
    let mut slots: Vec<(u8, u32, Value)> = Vec::new();
    let mut total_bytes = 0u64;

    if let Some(root) = find_save_slot_root(&p.saves_dir) {
        if let Ok(rd) = fs::read_dir(&root) {
            for e in rd.flatten() {
                let path = e.path();
                if !path.is_dir() {
                    continue;
                }
                let folder = e.file_name().to_string_lossy().to_string();
                let upper = folder.to_ascii_uppercase();
                let (bytes, mtime) = dir_size_and_mtime(&path);
                total_bytes += bytes;
                let size_kb = (bytes + 1023) / 1024;

                let (order, num, kind, label_ru, label_en) = if upper.starts_with("SARC0015~") {
                    (
                        0,
                        15,
                        "AUTO",
                        "Автосохранение".to_string(),
                        "Autosave".to_string(),
                    )
                } else if upper.starts_with("SARC")
                    && upper
                        .get(4..8)
                        .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()))
                {
                    let n = upper[4..8].parse::<u32>().unwrap_or(0);
                    (
                        1,
                        n,
                        "SLOT",
                        format!("Слот {}", n + 1),
                        format!("Slot {}", n + 1),
                    )
                } else if upper.starts_with("PLAYER~") {
                    (
                        2,
                        0,
                        "PROFILE",
                        "Профиль игрока".to_string(),
                        "Player profile".to_string(),
                    )
                } else if upper.starts_with("SETTINGSPROFILESETTINGS~") {
                    (
                        3,
                        0,
                        "CFG",
                        "Настройки профиля".to_string(),
                        "Profile settings".to_string(),
                    )
                } else {
                    let short = folder.split('~').next().unwrap_or(&folder).to_string();
                    (4, 0, "DATA", short.clone(), short)
                };

                slots.push((
                    order,
                    num,
                    json!({
                        "kind": kind,
                        "folder": folder,
                        "label_ru": label_ru,
                        "label_en": label_en,
                        "size_kb": size_kb,
                        "mtime": mtime,
                    }),
                ));
            }
        }
    }
    slots.sort_by_key(|(o, n, _)| (*o, *n));
    let slots_out: Vec<Value> = slots.into_iter().map(|(_, _, v)| v).collect();

    let mut backups: Vec<(u64, Value)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&p.save_backups_dir) {
        for e in rd.flatten() {
            let path = e.path();
            if !path.is_file() {
                continue;
            }
            let file = e.file_name().to_string_lossy().to_string();
            if !file.to_ascii_lowercase().ends_with(".zip") {
                continue;
            }
            let meta = e.metadata().ok();
            let size_kb = meta.as_ref().map(|m| (m.len() + 1023) / 1024).unwrap_or(0);
            let mtime = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let label = file.trim_end_matches(".zip").to_string();
            let full_path = path.to_string_lossy().to_string();
            backups.push((
                mtime,
                json!({
                    "file": file,
                    "label": label,
                    "path": full_path,
                    "size_kb": size_kb,
                    "mtime": mtime,
                }),
            ));
        }
    }
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    let backups_out: Vec<Value> = backups.into_iter().map(|(_, v)| v).collect();

    json!({
        "saves_dir": p.saves_dir.to_string_lossy(),
        "backups_dir": p.save_backups_dir.to_string_lossy(),
        "total_kb": (total_bytes + 1023) / 1024,
        "slots": slots_out,
        "backups": backups_out,
    })
}

fn sanitize_backup_label(label: &str) -> String {
    let s: String = label
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else if c.is_whitespace() {
                '-'
            } else {
                '\0'
            }
        })
        .filter(|&c| c != '\0')
        .take(32)
        .collect();
    s.trim_matches('-').to_string()
}

fn make_backup_archive(p: &Paths, prefix: &str, label: &str) -> Result<String, String> {
    if is_runner_busy() {
        return Err("Close the runner before backing up saves.".into());
    }
    let label = sanitize_backup_label(label);
    let name = if label.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}-{label}")
    };
    saves::backup(&p.saves_dir, &p.save_backups_dir, &name).map_err(|e| e.to_string())
}

fn create_save_backup(p: &Paths, label: &str) -> Result<Value, String> {
    let file = make_backup_archive(p, "backup", label)?;
    Ok(json!({ "file": file, "saves": list_saves_json(p) }))
}

fn restore_save_backup(p: &Paths, file: &str) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before restoring saves.".to_string());
    }
    if file.is_empty()
        || file.contains(['/', '\\', ':'])
        || file.contains("..")
        || !file.to_ascii_lowercase().ends_with(".zip")
    {
        return Err("Invalid backup filename.".to_string());
    }
    let zip = p.save_backups_dir.join(file);
    if !zip.is_file() {
        return Err("Backup archive not found.".to_string());
    }
    saves::apply(
        &p.saves_dir,
        &p.save_backups_dir,
        &zip,
        false,
        is_runner_busy,
    )
    .map_err(|e| e.to_string())?;
    Ok(json!({ "restored": file, "saves": list_saves_json(p) }))
}

fn import_save_zip(p: &Paths) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before importing saves.".to_string());
    }
    let pick_script = "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Windows.Forms; \
        $d=New-Object System.Windows.Forms.OpenFileDialog; \
        $d.Filter='Save archives (*.zip)|*.zip'; \
        $d.Title='Import GTA VI Save Archive'; \
        if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileName }";
    let picked = Command::new("powershell.exe").env_remove("PSModulePath")
        .args(["-NoProfile", "-STA", "-Command", pick_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("dialog failed: {e}"))?;
    if !picked.status.success() {
        return Err("Failed to open save dialog.".into());
    }
    let zip_path = String::from_utf8_lossy(&picked.stdout).trim().to_string();
    if zip_path.is_empty() {
        return Ok(json!({ "cancelled": true }));
    }
    let archive = Path::new(&zip_path);
    saves::apply(
        &p.saves_dir,
        &p.save_backups_dir,
        archive,
        true,
        is_runner_busy,
    )
    .map_err(|e| e.to_string())?;
    let imported = archive.file_name().unwrap_or_default().to_string_lossy();
    Ok(json!({ "imported": imported, "saves": list_saves_json(p) }))
}

fn delete_save_backup(p: &Paths, file: &str) -> Result<Value, String> {
    if file.is_empty()
        || file.contains(['/', '\\', ':'])
        || file.contains("..")
        || !file.to_ascii_lowercase().ends_with(".zip")
    {
        return Err("Invalid backup filename.".to_string());
    }
    let target = p.save_backups_dir.join(file);
    if !target.is_file() {
        return Err("Backup archive not found.".to_string());
    }
    fs::remove_file(&target).map_err(|e| format!("delete failed: {e}"))?;
    Ok(list_saves_json(p))
}

fn newer(tag: &str, current: &str) -> bool {
    fn parse(s: &str) -> Option<[u32; 3]> {
        let s = s.split('+').next()?.trim_start_matches('v');
        let mut parts = s.split('.');
        let version = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ];
        parts.next().is_none().then_some(version)
    }
    matches!((parse(tag),parse(current)),(Some(a),Some(b)) if a>b)
}

fn cleanup_old_updater_files() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old_path = PathBuf::from(format!("{}.old", exe.to_string_lossy()));
    if old_path.is_file() {
        let _ = fs::remove_file(&old_path);
    }
}

fn is_valid_update_url(asset_url: &str) -> bool {
    let expected_prefix = format!("https://github.com/{REPO_SLUG}/releases/download/");
    if !asset_url.starts_with(&expected_prefix)
        || asset_url.contains('\'')
        || asset_url.chars().any(|c| c.is_whitespace())
    {
        return false;
    }
    let lower = asset_url.to_ascii_lowercase();
    lower.ends_with(".exe") || lower.ends_with(".zip")
}

fn check_github_update() -> Result<Value, String> {
    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $repo='{REPO_SLUG}'; \
         try {{ \
           $r=Invoke-RestMethod -Uri \"https://api.github.com/repos/$repo/releases/latest\" -Headers @{{'User-Agent'='VICE8-Launcher'}} -TimeoutSec 12; \
           $exe=$r.assets | Where-Object {{ $_.name -ieq 'VICE8.exe' }} | Select-Object -First 1; \
           $zip=$r.assets | Where-Object {{ $_.name -match '\\.zip$' }} | Select-Object -First 1; \
           $pick = if ($exe) {{ $exe }} else {{ $zip }}; \
           @{{ tag=[string]$r.tag_name; url=[string]$r.html_url; notes=[string]$r.body; published=[string]$r.published_at; asset_url=[string]$pick.browser_download_url; asset_name=[string]$pick.name }} | ConvertTo-Json -Compress \
         }} catch {{ \
           $hdr = & \"$env:SystemRoot\\System32\\curl.exe\" -sSI --max-time 12 \"https://github.com/$repo/releases/latest\" 2>$null; \
           $loc = $hdr | Where-Object {{ $_ -match '^Location:\\s*(.+)$' }} | Select-Object -Last 1; \
           if ($loc -and ($loc -match '/releases/tag/([^\\s/\\r\\n]+)')) {{ \
             $tag = $Matches[1].Trim(); \
             @{{ tag=$tag; url=\"https://github.com/$repo/releases/tag/$tag\"; notes=''; published=''; asset_url=\"https://github.com/$repo/releases/download/$tag/VICE8.exe\"; asset_name='VICE8.exe' }} | ConvertTo-Json -Compress \
           }} else {{ \
             throw \
           }} \
         }}"
    );
    let out = run_ps(&script)?;
    let mut v: Value = serde_json::from_str(&out).map_err(|e| format!("parse error: {e}"))?;
    let tag = v["tag"].as_str().unwrap_or("").trim().to_string();
    let clean = tag.trim_start_matches('v');
    v["current"] = json!(CURRENT_VERSION);
    v["has_update"] = json!(newer(clean, CURRENT_VERSION));
    Ok(v)
}

fn install_launcher_update(p: &Paths, asset_url: &str) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before updating the launcher.".to_string());
    }
    if !is_valid_update_url(asset_url) {
        return Err("Invalid update URL.".to_string());
    }
    let is_exe = asset_url.to_ascii_lowercase().ends_with(".exe");
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let exe_s = exe.to_string_lossy().replace('\'', "''");
    let pid = std::process::id();
    let stage_script = if is_exe {
        format!(
            "$ErrorActionPreference='Stop'; \
             [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
             $tmp=Join-Path $env:TEMP ('vice8-upd-{pid}-' + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()); \
             New-Item -ItemType Directory -Force -Path $tmp | Out-Null; \
             try {{ \
               $staged=Join-Path $tmp 'staged.exe'; \
               & \"$env:SystemRoot\\System32\\curl.exe\" --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 3 --retry-delay 1 --max-time 180 --output $staged '{asset_url}'; \
               if ($LASTEXITCODE) {{ throw 'Download failed.' }}; \
               $fi=Get-Item -LiteralPath $staged -ErrorAction Stop; \
               if ($fi.Length -lt 512000) {{ throw 'Downloaded launcher binary is unexpectedly small.' }}; \
               $fs=[IO.File]::OpenRead($staged); \
               try {{ $b=New-Object byte[] 2; [void]$fs.Read($b,0,2) }} finally {{ $fs.Dispose() }}; \
               if ($b[0] -ne 0x4D -or $b[1] -ne 0x5A) {{ throw 'Downloaded file is not a valid Windows executable.' }}; \
               $staged \
             }} catch {{ \
               Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue; \
               throw \
             }}"
        )
    } else {
        format!(
            "$ErrorActionPreference='Stop'; \
             [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
             $tmp=Join-Path $env:TEMP ('vice8-upd-{pid}-' + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()); \
             New-Item -ItemType Directory -Force -Path $tmp | Out-Null; \
             try {{ \
               $zip=Join-Path $tmp 'release.zip'; \
               & \"$env:SystemRoot\\System32\\curl.exe\" --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --retry 3 --retry-delay 1 --max-time 180 --output $zip '{asset_url}'; \
               if ($LASTEXITCODE) {{ throw 'Download failed.' }}; \
               $ex=Join-Path $tmp 'ex'; \
               Expand-Archive -LiteralPath $zip -DestinationPath $ex -Force; \
               $newExe=Get-ChildItem -LiteralPath $ex -Recurse -File | Where-Object {{ $_.Name -ieq 'vice8-launcher.exe' -or $_.Name -ieq 'VICE8.exe' }} | Select-Object -First 1; \
               if (-not $newExe) {{ throw 'Launcher executable not found in release archive.' }}; \
               if ($newExe.Length -lt 512000) {{ throw 'Downloaded launcher binary is unexpectedly small.' }}; \
               $fs=[IO.File]::OpenRead($newExe.FullName); \
               try {{ $b=New-Object byte[] 2; [void]$fs.Read($b,0,2) }} finally {{ $fs.Dispose() }}; \
               if ($b[0] -ne 0x4D -or $b[1] -ne 0x5A) {{ throw 'Downloaded file is not a valid Windows executable.' }}; \
               $staged=Join-Path $tmp 'staged.exe'; \
               Copy-Item -LiteralPath $newExe.FullName -Destination $staged -Force; \
               $staged \
             }} catch {{ \
               Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue; \
               throw \
             }}"
        )
    };
    let staged_exe = run_ps(&stage_script)?;
    if staged_exe.is_empty() || !Path::new(&staged_exe).is_file() {
        return Err("Failed to stage launcher update.".to_string());
    }
    let expected_size = fs::metadata(&staged_exe)
        .map_err(|e| format!("staged metadata failed: {e}"))?
        .len();
    let logs_dir = p.vice8.join("logs");
    let _ = fs::create_dir_all(&logs_dir);
    let log_path = logs_dir.join("updater.log");
    let log_s = log_path.to_string_lossy().replace('\'', "''");
    let staged_s = staged_exe.replace('\'', "''");
    let apply_script = format!(
        "$ErrorActionPreference='Stop'; \
         $target='{exe_s}'; $staged='{staged_s}'; $tmp=Split-Path -Parent $staged; $log='{log_s}'; $bak=\"$target.old\"; $expected={expected_size}; $swapped=$false; \
         function Write-UpdLog($msg) {{ try {{ Add-Content -LiteralPath $log -Value ((Get-Date -Format 'yyyy-MM-dd HH:mm:ss') + ' ' + $msg) -ErrorAction SilentlyContinue }} catch {{}} }}; \
         try {{ \
           Wait-Process -Id {pid} -Timeout 20 -ErrorAction SilentlyContinue; \
           Start-Sleep -Milliseconds 350; \
           for ($i=0; $i -lt 40; $i++) {{ \
             try {{ \
               if (Test-Path -LiteralPath $bak) {{ Remove-Item -LiteralPath $bak -Force -ErrorAction SilentlyContinue }}; \
               Move-Item -LiteralPath $target -Destination $bak -Force -ErrorAction Stop; \
               Move-Item -LiteralPath $staged -Destination $target -Force -ErrorAction Stop; \
               if ((Get-Item -LiteralPath $target -ErrorAction Stop).Length -ne $expected) {{ throw 'Size mismatch after swap' }}; \
               $swapped=$true; \
               break \
             }} catch {{ \
               if ((-not (Test-Path -LiteralPath $target)) -and (Test-Path -LiteralPath $bak)) {{ \
                 Move-Item -LiteralPath $bak -Destination $target -Force -ErrorAction SilentlyContinue \
               }}; \
               Start-Sleep -Milliseconds 250 \
             }} \
           }}; \
           if (-not $swapped) {{ \
             if ((-not (Test-Path -LiteralPath $target)) -and (Test-Path -LiteralPath $bak)) {{ \
               Move-Item -LiteralPath $bak -Destination $target -Force -ErrorAction SilentlyContinue \
             }}; \
             Write-UpdLog 'Swap failed after 40 attempts.' \
           }} \
         }} catch {{ \
           Write-UpdLog ('Updater error: ' + $_.Exception.Message) \
         }} finally {{ \
           try {{ \
             if (Test-Path -LiteralPath $target) {{ \
               Start-Process -FilePath $target -WorkingDirectory (Split-Path -Parent $target) \
             }} \
           }} catch {{ \
             Write-UpdLog ('Relaunch error: ' + $_.Exception.Message) \
           }}; \
           Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue \
         }}"
    );
    Command::new("powershell.exe")
        .env_remove("PSModulePath")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &apply_script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("updater spawn failed: {e}"))?;
    Ok(json!({ "updating": true }))
}

fn spawn_session(p: &Paths, warm: bool, data: &Value) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Runner is already running.".to_string());
    }
    let theme = fs::read_to_string(&p.theme_file).unwrap_or_else(|_| "vice".to_string());
    bootstrap_runner_if_needed(p)?;
    if !p.launch_ps1.is_file() || !p.vice8.join("bin/vice8.exe").is_file() {
        return Err("Missing VICE8 runner or launch script.".into());
    }
    if !Paths::detect().game_exe.is_file() || !p.vice8.join("game-dir.txt").is_file() || !p.opt_ini.is_file() {
        let file=p.dev.join("setup.ps1").to_string_lossy().replace('\'',"''");
        run_ps(&format!("& '{file}' -Launcher"))?;
        if !Paths::detect().game_exe.is_file() || !p.opt_ini.is_file() {
            return Err("Select the game executable first.".into());
        }
    }
    ensure_runtime(p)?;
    let needs_auto_warm = !warm
        && read_prepared_shaders(&p.prepare_log).unwrap_or(0) == 0
        && !p.drawn_pipelines.is_file();
    let logs_dir = p.vice8.join("logs");
    let prepare_err = logs_dir.join("prepare-shaders.log.err");
    if needs_auto_warm {
        let _ = fs::create_dir_all(&logs_dir);
        let _ = fs::write(&p.prepare_log, "");
        let _ = fs::remove_file(&prepare_err);
        let mut wcmd = Command::new("powershell.exe");
        wcmd.env_remove("PSModulePath")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &p.launch_ps1.to_string_lossy(),
                "-LauncherUI",
                "-Profile",
                "current",
                "-SkipVramPrompt",
                "-WarmMain",
            ])
            .env("VICE8_OVERLAY_THEME", theme.trim())
            .current_dir(&p.dev)
            .creation_flags(CREATE_NO_WINDOW);
        let out = wcmd
            .output()
            .map_err(|e| format!("shader pre-warm failed to start: {e}"))?;
        if !out.status.success() {
            let err_s = String::from_utf8_lossy(&out.stderr);
            let out_s = String::from_utf8_lossy(&out.stdout);
            let raw = if !err_s.trim().is_empty() {
                err_s.trim()
            } else {
                out_s.trim()
            };
            let chars: Vec<char> = raw.chars().collect();
            let start = chars.len().saturating_sub(240);
            let tail: String = chars[start..].iter().collect();
            return Err(if tail.is_empty() {
                "Shader pre-warm failed. Run Pre-warm cache manually to inspect.".into()
            } else {
                format!("Shader pre-warm failed: {tail}")
            });
        }
    }
    let mut cmd = Command::new("powershell.exe");
    cmd.env_remove("PSModulePath");
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &p.launch_ps1.to_string_lossy(),
        "-LauncherUI",
        "-Profile",
        "current",
        "-SkipVramPrompt",
    ]);
    if warm {
        let _ = fs::create_dir_all(&logs_dir);
        let _ = fs::write(&p.prepare_log, "");
        let _ = fs::remove_file(&prepare_err);
        cmd.arg("-WarmMain");
    } else {
        let advisor = data["advisor"].as_str().unwrap_or("auto");
        cmd.args(["-AdvisorMode", advisor]);
        if data["gpu_profile"].as_bool().unwrap_or(false) {
            cmd.arg("-GpuProfile");
        }
        if data["fsr_reset_keep"].as_bool().unwrap_or(false) {
            cmd.arg("-FsrResetKeep");
        }
    }
    if !mods_globally_enabled(p) {
        cmd.env("VICE8_NO_MODS", "1");
    }
    cmd.env("VICE8_OVERLAY_THEME", theme.trim())
        .current_dir(&p.dev)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("spawn failed: {e}"))?;
    Ok(json!({ "started": true, "warm": warm, "auto_warmed": needs_auto_warm }))
}

fn pick_game_dir(p: &Paths) -> Result<Value, String> {
    let pick_script = "Add-Type -AssemblyName System.Windows.Forms; \
        $d=New-Object System.Windows.Forms.OpenFileDialog; \
        $d.Filter='Game executable|game_scarlett_master.exe'; \
        $d.Title='Select GTA VI game_scarlett_master.exe'; \
        if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileName }";
    let picked = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", pick_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("dialog failed: {e}"))?;
    let exe_str = String::from_utf8_lossy(&picked.stdout).trim().to_string();
    if exe_str.is_empty() {
        return Ok(json!({ "cancelled": true }));
    }
    let exe_path = PathBuf::from(&exe_str);
    let fname = exe_path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if fname != "game_scarlett_master.exe" || !exe_path.is_file() {
        return Err("Selected file must be an existing game_scarlett_master.exe.".to_string());
    }
    let dir = exe_path
        .parent()
        .ok_or_else(|| "Invalid game folder.".to_string())?;
    let dir_str = dir.to_string_lossy().to_string();
    fs::create_dir_all(&p.vice8).map_err(|e| format!("create dir failed: {e}"))?;
    fs::write(p.vice8.join("game-dir.txt"), &dir_str)
        .map_err(|e| format!("write game-dir.txt failed: {e}"))?;
    Ok(json!({
        "ok": true,
        "game_dir": dir_str,
        "state": get_state_json(p),
        "pc_check": pc_check_json(p),
    }))
}

fn export_logs_zip(p: &Paths) -> Result<Value, String> {
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    let out_dir = std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Desktop"))
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| p._root.clone());
    let stamp = run_ps("Get-Date -Format 'yyyyMMdd-HHmmss'")
        .unwrap_or_else(|_| saves::id());
    let zip_path = out_dir.join(format!("vice8-logs-{stamp}.zip"));
    let username = std::env::var("USERNAME").unwrap_or_default();
    let sanitize = |s: &str| -> String {
        if username.len() >= 2 {
            s.replace(&username, "USER")
        } else {
            s.to_string()
        }
    };

    let file = fs::File::create(&zip_path).map_err(|e| format!("create zip: {e}"))?;
    let mut zw = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // 1. System report JSON
    let sys_report = json!({
        "version": CURRENT_VERSION,
        "state": get_state_json(p),
        "vram": get_vram_json(p),
        "pc_check": pc_check_json(p),
    });
    let sys_txt = sanitize(&serde_json::to_string_pretty(&sys_report).unwrap_or_default());
    zw.start_file("system-report.json", opts).map_err(|e| e.to_string())?;
    zw.write_all(sys_txt.as_bytes()).map_err(|e| e.to_string())?;

    let add_tail = |zw: &mut ZipWriter<fs::File>, name: &str, path: &Path, max_bytes: usize| {
        if !path.is_file() {
            return;
        }
        let Ok(bytes) = fs::read(path) else { return };
        let slice = if bytes.len() > max_bytes {
            &bytes[bytes.len() - max_bytes..]
        } else {
            &bytes[..]
        };
        let txt = sanitize(&String::from_utf8_lossy(slice));
        if zw.start_file(name, opts).is_ok() {
            let _ = zw.write_all(txt.as_bytes());
        }
    };

    // 2. Shader pre-warm logs
    add_tail(&mut zw, "logs/prepare-shaders.log", &p.prepare_log, 256 * 1024);
    add_tail(
        &mut zw,
        "logs/prepare-shaders.log.err",
        &p.vice8.join("logs").join("prepare-shaders.log.err"),
        256 * 1024,
    );

    // 3. Configs & BUILD.txt
    add_tail(&mut zw, "config/dev-options-4.7.ini", &p.opt_ini, 64 * 1024);
    add_tail(&mut zw, "config/settings.ini", &p.game_ini, 64 * 1024);
    add_tail(&mut zw, "config/BUILD.txt", &p.vice8.join("BUILD.txt"), 16 * 1024);

    // 4. Last 2 run logs
    if let Ok(rd) = fs::read_dir(&p.runs_dir) {
        let mut dirs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|d| d.is_dir())
            .collect();
        dirs.sort();
        dirs.reverse();
        for d in dirs.into_iter().take(2) {
            let dname = d.file_name().and_then(|n| n.to_str()).unwrap_or("run");
            add_tail(&mut zw, &format!("runs/{dname}/play.log"), &d.join("play.log"), 256 * 1024);
            add_tail(&mut zw, &format!("runs/{dname}/play.log.err"), &d.join("play.log.err"), 256 * 1024);
        }
    }

    zw.finish().map_err(|e| format!("finish zip: {e}"))?;
    let _ = Command::new("explorer.exe")
        .arg(format!("/select,{}", zip_path.to_string_lossy()))
        .spawn();
    Ok(json!({ "ok": true, "path": zip_path.to_string_lossy() }))
}

fn list_vram_apps_json(p: &Paths) -> Result<Value, String> {
    let my_pid = std::process::id();
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; \
         $myPid={my_pid}; \
         $blocked=@('dwm','csrss','wininit','services','lsass','svchost','System','Idle','explorer','SearchHost','StartMenuExperienceHost','ShellExperienceHost','TextInputHost','vice8','vice8-launcher','larp','game_scarlett_master','msedgewebview2'); \
         $safe=@('chrome','msedge','firefox','brave','opera','vivaldi','yandex','Obsidian','Telegram','Discord','Spotify','RadeonSoftware','steam','steamwebhelper','vlc','mpv','obs64','Signal','WhatsApp','Slack','ms-teams'); \
         $procs=@{{}}; Get-Process | ForEach-Object {{ $procs[$_.Id]=$_ }}; \
         $groups=@{{}}; \
         Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory | ForEach-Object {{ \
           if ($_.Name -match '^pid_(\\d+)_' -and $_.DedicatedUsage -gt 0) {{ \
             $id=[int]$Matches[1]; \
             if ($id -eq $myPid) {{ return }}; \
             $pr=$procs[$id]; if (-not $pr) {{ return }}; \
             $nm=$pr.ProcessName; \
             if ($blocked -contains $nm) {{ return }}; \
             if (-not $groups.ContainsKey($nm)) {{ $groups[$nm]=@{{ name=$nm; bytes=0.0; pids=@{{}} }} }}; \
             $groups[$nm].bytes += [double]$_.DedicatedUsage; \
             $groups[$nm].pids[$id]=$true \
           }} \
         }}; \
         $apps=@($groups.Values | ForEach-Object {{ \
           $mb=[int][math]::Round($_.bytes / 1MB); \
           if ($mb -ge 5) {{ \
             [pscustomobject]@{{ name=$_.name; mb=$mb; count=$_.pids.Count; safe=($safe -contains $_.name) }} \
           }} \
         }} | Sort-Object -Property mb -Descending); \
         ConvertTo-Json -InputObject $apps -Compress -Depth 3"
    );
    let apps: Value = match run_ps(&script) {
        Ok(out) => {
            let trimmed = out.trim();
            if trimmed.is_empty() || trimmed == "null" {
                json!([])
            } else {
                let parsed: Value = serde_json::from_str(trimmed).unwrap_or_else(|_| json!([]));
                if parsed.is_array() { parsed } else { json!([parsed]) }
            }
        }
        Err(_) => json!([]),
    };
    Ok(json!({
        "vram": get_vram_json(p),
        "apps": apps,
    }))
}

fn close_vram_apps_json(p: &Paths, data: &Value) -> Result<Value, String> {
    match runner_mode() {
        "warming" => {
            return Err(
                "Shader pre-warming is in progress — wait or cancel it first.".to_string(),
            );
        }
        "playing" => return Err("Close the game first.".to_string()),
        _ => {}
    }
    let protected = [
        "dwm",
        "csrss",
        "wininit",
        "services",
        "lsass",
        "svchost",
        "system",
        "idle",
        "explorer",
        "searchhost",
        "startmenuexperiencehost",
        "shellexperiencehost",
        "textinputhost",
        "vice8",
        "vice8-launcher",
        "larp",
        "game_scarlett_master",
        "msedgewebview2",
    ];
    let names: Vec<String> = data["names"]
        .as_array()
        .ok_or("No applications selected.")?
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('\'') && !protected.contains(&s.to_ascii_lowercase().as_str()))
        .map(str::to_string)
        .collect();
    if names.is_empty() {
        return Err("No eligible applications selected.".to_string());
    }
    let before = get_vram_json(p)["used"].as_u64().unwrap_or(0);
    let my_pid = std::process::id();
    let list_ps = names
        .iter()
        .map(|n| format!("'{n}'"))
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; \
         $myPid={my_pid}; $names=@({list_ps}); $closed=0; \
         foreach ($n in $names) {{ \
           $ps=@(Get-Process -Name $n -ErrorAction SilentlyContinue | Where-Object {{ $_.Id -ne $myPid }}); \
           foreach ($pr in $ps) {{ if ($pr.MainWindowHandle -ne 0) {{ [void]$pr.CloseMainWindow() }} }}; \
         }}; \
         Start-Sleep -Milliseconds 800; \
         foreach ($n in $names) {{ \
           $ps=@(Get-Process -Name $n -ErrorAction SilentlyContinue | Where-Object {{ $_.Id -ne $myPid }}); \
           foreach ($pr in $ps) {{ \
             try {{ Stop-Process -Id $pr.Id -Force -ErrorAction Stop; $closed++ }} catch {{}} \
           }}; \
           if ($ps.Count -eq 0) {{ $closed++ }} \
         }}; \
         Start-Sleep -Milliseconds 600; \
         $closed"
    );
    let closed_count: u64 = run_ps(&script)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(names.len() as u64);
    let after = get_vram_json(p);
    let after_mb = after["used"].as_u64().unwrap_or(0);
    let freed_mb = before.saturating_sub(after_mb);
    Ok(json!({
        "closed": closed_count,
        "freed_mb": freed_mb,
        "vram": after,
    }))
}

fn handle_ipc(p: &Paths, cmd: &str, data: &Value) -> Result<Value, String> {
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = match cmd {
        "save_settings"
        | "restore_settings"
        | "launch_game"
        | "repair_runtime"
        | "install_launcher_update"
        | "warm_shaders"
        | "create_save_backup"
        | "restore_save_backup"
        | "import_save_zip"
        | "delete_save_backup"
        | "toggle_mod"
        | "delete_mod"
        | "install_github_mod"
        | "set_mods_enabled"
        | "close_vram_apps" => Some(
            WRITER
                .try_lock()
                .map_err(|_| "Another operation is in progress.")?,
        ),
        _ => None,
    };
    match cmd {
        "get_state" => Ok(get_state_json(p)),
        "get_vram" => Ok(get_vram_json(p)),
        "save_settings" => save_settings(p, data),
        "restore_settings" => restore_settings(p),
        "list_runs" => Ok(list_runs(p)),
        "get_run_metrics" => {
            let path = data["path"].as_str().ok_or("missing path")?;
            get_run_metrics(p, path)
        }
        "repair_runtime" => {
            if is_runner_busy(){return Err("Close the runner first".into())}
            ensure_runtime(p)?;
            Ok(json!(true))
        }
        "pc_check" => Ok(pc_check_json(p)),
        "pick_game_dir" => pick_game_dir(p),
        "list_mods" => Ok(list_mods_json(p)),
        "list_saves" => Ok(list_saves_json(p)),
        "create_save_backup" => {
            let label = data["label"].as_str().unwrap_or("");
            create_save_backup(p, label)
        }
        "restore_save_backup" => {
            let file = data["file"].as_str().ok_or("missing file")?;
            restore_save_backup(p, file)
        }
        "import_save_zip" => import_save_zip(p),
        "delete_save_backup" => {
            let file = data["file"].as_str().ok_or("missing file")?;
            delete_save_backup(p, file)
        }
        "catalog_mods" => Ok(curated_mod_catalog(p)),
        "search_github_mods" => {
            let query = data["query"].as_str().unwrap_or("");
            search_github_mods(p, query)
        }
        "install_github_mod" => {
            let repo = data["repo"].as_str().ok_or("missing repo")?;
            let hint = data["asset_hint"].as_str().unwrap_or("");
            install_github_mod(p, repo, hint)
        }
        "delete_mod" => {
            let file = data["file"].as_str().ok_or("missing file")?;
            delete_mod(p, file)
        }
        "toggle_mod" => {
            let file = data["file"].as_str().ok_or("missing file")?;
            toggle_mod(p, file)
        }
        "set_mods_enabled" => {
            let en = data["enabled"].as_bool().unwrap_or(true);
            fs::write(&p.mods_toggle_file, if en { "1" } else { "0" })
                .map_err(|e| e.to_string())?;
            Ok(list_mods_json(p))
        }
        "check_update" => check_github_update(),
        "install_launcher_update" => {
            let asset_url = data["asset_url"].as_str().ok_or("missing asset_url")?;
            install_launcher_update(p, asset_url)
        }
        "set_theme" => {
            let t = data["theme"].as_str().unwrap_or("vice");
            fs::write(&p.theme_file, t).map_err(|e| e.to_string())?;
            Ok(json!({ "theme": t }))
        }
        "set_lang" => {
            let l = data["lang"].as_str().unwrap_or("ru");
            fs::write(&p.lang_file, l).map_err(|e| e.to_string())?;
            Ok(json!({ "lang": l }))
        }
        "list_vram_apps" => list_vram_apps_json(p),
        "close_vram_apps" => close_vram_apps_json(p, data),
        "get_runner_status" => Ok(get_runner_status_json(p)),
        "cancel_warmup" => cancel_warmup(),
        "enable_large_pages" => enable_large_pages(),
        "fix_pagefile" => fix_pagefile(),
        "export_logs_zip" => export_logs_zip(p),
        "launch_game" => spawn_session(p, false, data),
        "warm_shaders" => spawn_session(p, true, data),
        "open_folder" => {
            if let Some(sel) = data["select_path"].as_str() {
                let sp = PathBuf::from(sel);
                if sp.exists() {
                    Command::new("explorer.exe")
                        .arg(format!("/select,{}", sp.to_string_lossy()))
                        .spawn()
                        .map_err(|e| e.to_string())?;
                    return Ok(json!({ "ok": true }));
                }
                return Err("File not found".to_string());
            }
            let target = match data["kind"].as_str().unwrap_or("") {
                "saves" => p.saves_dir.clone(),
                "backups" => {
                    let _ = fs::create_dir_all(&p.save_backups_dir);
                    p.save_backups_dir.clone()
                }
                "runs" => p.runs_dir.clone(),
                "mods" => {
                    let _ = fs::create_dir_all(&p.mods_dir);
                    p.mods_dir.clone()
                }
                _ => PathBuf::from(data["path"].as_str().unwrap_or("")),
            };
            if target.exists() {
                Command::new("explorer.exe")
                    .arg(target)
                    .spawn()
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            } else {
                Err("Folder not found".to_string())
            }
        }
        "open_url" => {
            let url = data["url"].as_str().ok_or("missing url")?;
            if url.starts_with("https://") || url.starts_with("http://") {
                Command::new("explorer.exe")
                    .arg(url)
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            } else {
                Err("Invalid URL".to_string())
            }
        }
        _ => Err(format!("unknown cmd: {cmd}")),
    }
}

fn main() {
    ensure_webview2_loader();
    cleanup_old_updater_files();
    let paths = Arc::new(Paths::detect());

    if std::env::args().any(|a| a == "--repair-runtime") {
        if let Err(e)=handle_ipc(&paths,"repair_runtime",&json!({})) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        println!("Runtime verified");
        return;
    }
    // Headless self-check mode for automated verification
    if std::env::args().any(|a| a == "--self-check") {
        let report = json!({
            "state": get_state_json(&paths),
            "vram": get_vram_json(&paths),
            "pc_check": pc_check_json(&paths),
            "mods": list_mods_json(&paths),
            "saves": list_saves_json(&paths),
            "catalog": curated_mod_catalog(&paths),
            "runs_count": list_runs(&paths).as_array().map(|a| a.len()).unwrap_or(0),
        });
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        return;
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("VICE8  •  Launcher")
        .with_window_icon(Icon::from_rgba(APP_ICON_RGBA.to_vec(), 64, 64).ok())
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1140.0, 720.0))
        .with_min_inner_size(LogicalSize::new(920.0, 600.0))
        .build(&event_loop)
        .expect("window");

    // Center window on primary monitor
    if let Some(m) = window.current_monitor() {
        let ms = m.size();
        let sf = m.scale_factor();
        let lw = ms.width as f64 / sf;
        let lh = ms.height as f64 / sf;
        let x = ((lw - 1140.0) / 2.0).max(0.0);
        let y = ((lh - 720.0) / 2.0).max(0.0);
        window.set_outer_position(LogicalPosition::new(x, y));
    }

    let ipc_paths = Arc::clone(&paths);
    let ipc_proxy = proxy.clone();

    let webview = WebViewBuilder::new()
        .with_html(INDEX_HTML)
        .with_ipc_handler(move |msg| {
            let body = msg.body();
            let Ok(req) = serde_json::from_str::<IpcReq>(body) else {
                return;
            };
            if matches!(
                req.cmd.as_str(),
                "win_drag" | "win_min" | "win_max" | "win_close"
            ) {
                let _ = ipc_proxy.send_event(UserEvent::WindowCmd(req.cmd));
                return;
            }
            let p = Arc::clone(&ipc_paths);
            let px = ipc_proxy.clone();
            std::thread::spawn(move || match handle_ipc(&p, &req.cmd, &req.data) {
                Ok(payload) => {
                    let _ = px.send_event(UserEvent::IpcReply {
                        id: req.id,
                        ok: true,
                        payload,
                    });
                }
                Err(err) => {
                    let _ = px.send_event(UserEvent::IpcReply {
                        id: req.id,
                        ok: false,
                        payload: json!(err),
                    });
                }
            });
        })
        .build(&window)
        .expect("webview");

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::WindowCmd(cmd)) => match cmd.as_str() {
                "win_drag" => {
                    let _ = window.drag_window();
                }
                "win_min" => window.set_minimized(true),
                "win_max" => window.set_maximized(!window.is_maximized()),
                "win_close" => *control_flow = ControlFlow::Exit,
                _ => {}
            },
            Event::UserEvent(UserEvent::IpcReply { id, ok, payload }) => {
                let js = format!(
                    "window.__vice8_reply && window.__vice8_reply({}, {}, {})",
                    id,
                    if ok { "true" } else { "false" },
                    payload
                );
                let _ = webview.evaluate_script(&js);
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod updater_tests {
    use super::{is_valid_update_url, newer};

    #[test]
    fn test_newer_semver() {
        assert!(newer("v1.8.2", "1.8.1"));
        assert!(newer("2.0.0", "1.9.9"));
        assert!(!newer("1.8.1", "1.8.1"));
        assert!(!newer("1.8.0", "1.8.1"));
        assert!(!newer("invalid", "1.8.1"));
    }

    #[test]
    fn test_valid_update_url() {
        assert!(is_valid_update_url(
            "https://github.com/oloStar1337/vice8/releases/download/v1.8.2/VICE8.exe"
        ));
        assert!(is_valid_update_url(
            "https://github.com/oloStar1337/vice8/releases/download/v1.8.2/VICE8-v1.8.2-win64-rdna2.zip"
        ));
        assert!(!is_valid_update_url(
            "https://evil.example/oloStar1337/vice8/releases/download/v1.8.2/VICE8.exe"
        ));
        assert!(!is_valid_update_url(
            "https://github.com/oloStar1337/vice8/releases/download/v1.8.2/VICE8.msi"
        ));
        assert!(!is_valid_update_url(
            "https://github.com/oloStar1337/vice8/releases/download/v1.8.2/VICE8'.exe"
        ));
    }

    #[test]
    fn test_parse_prepare_log() {
        let s0 = super::parse_prepare_log("");
        assert_eq!(s0["phase"], "starting");
        assert_eq!(s0["percent"], 2);

        let s1 = super::parse_prepare_log("cache_dir foo\nREADING 48/100\n");
        assert_eq!(s1["phase"], "scanning");
        assert_eq!(s1["percent"], 12);
        assert_eq!(s1["raw_pct"], 48);

        let s2 = super::parse_prepare_log("READING 100/100\nPROGRESS 6400/12800\n");
        assert_eq!(s2["phase"], "compiling");
        assert_eq!(s2["done"], 6400);
        assert_eq!(s2["total"], 12800);
        assert_eq!(s2["percent"], 62);

        let s3 = super::parse_prepare_log(
            "PROGRESS 12800/12800\nprepared     12750/12800 shaders (0 cached, 12750 newly translated, 12750 pipelines, 50 skipped)\n",
        );
        assert_eq!(s3["phase"], "done");
        assert_eq!(s3["percent"], 100);
        assert_eq!(s3["done"], 12750);
        assert_eq!(s3["total"], 12800);
    }
}
