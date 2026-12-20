#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::http::{header, Response};
use wry::WebViewBuilder;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CURRENT_VERSION: &str = "1.1.1";
const REPO_SLUG: &str = "oloStar1337/vice8";

const INDEX_HTML: &str = include_str!("../ui/index.html");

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
    coast_png: PathBuf,
    gpu_ps1: PathBuf,
    metrics_py: PathBuf,
    launch_ps1: PathBuf,
    cleaner_ps1: PathBuf,
    prepare_log: PathBuf,
    drawn_pipelines: PathBuf,
    saves_dir: PathBuf,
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
        } else {
            PathBuf::from(r"d:\Games\Grand Theft Auto VI")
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
            coast_png: launcher_dir.join("coast.png"),
            gpu_ps1: launcher_dir.join("gpu.ps1"),
            metrics_py: launcher_dir.join("metrics.py"),
            launch_ps1: dev.join("launch-dev-4.7.ps1"),
            cleaner_ps1: dev.join("vram-cleaner.ps1"),
            prepare_log: vice8.join("logs").join("prepare-shaders.log"),
            drawn_pipelines: vice8.join("cache").join("pipelines").join("drawn-pipelines.txt"),
            saves_dir: vice8.join("data").join("7952987A").join("saves"),
            game_exe: root.join("Game").join("game_scarlett_master.exe"),
            _root: root,
            dev,
            vice8,
            _launcher_dir: launcher_dir,
        }
    }
}

fn find_python() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("Programs").join("Python").join("Python314").join("python.exe");
        if p.is_file() {
            return p.to_string_lossy().into_owned();
        }
    }
    "python".to_string()
}

fn read_ini(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let clean_v = v.split(['#', ';']).next().unwrap_or("").trim();
            map.insert(k.trim().to_string(), clean_v.to_string());
        }
    }
    map
}

fn update_ini_text(orig: &str, updates: &[(String, String)]) -> String {
    let eol = if orig.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = orig.split(eol).map(|s| s.to_string()).collect();
    for (k, v) in updates {
        for line in &mut lines {
            let t = line.trim_start();
            if t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
                continue;
            }
            if let Some(eq_idx) = line.find('=') {
                let key_part = line[..eq_idx].trim();
                if key_part == k {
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
                    break;
                }
            }
        }
    }
    lines.join(eol)
}

fn run_ps(script: &str) -> Result<String, String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("powershell failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn is_runner_busy() -> bool {
    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            "if (Get-Process vice8,larp -ErrorAction SilentlyContinue) { '1' } else { '0' }",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    matches!(out, Ok(o) if String::from_utf8_lossy(&o.stdout).trim() == "1")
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
                if let (Ok(elapsed), Ok(ded)) = (cols[1].trim().parse::<f64>(), cols[2].trim().parse::<f64>()) {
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
    let script = format!(
        ". '{}'; $c = Get-RadeonUsage; $g = (Get-CimInstance Win32_VideoController | Where-Object {{ $_.Name -notmatch 'Basic|Virtual|Remote|Parsec|Citrix' }} | Select-Object -First 1).Name; @{{ used = [int]$c.Used; total = [int]$c.Total; gpu = [string]$g }} | ConvertTo-Json -Compress",
        p.gpu_ps1.to_string_lossy().replace('\'', "''")
    );
    match run_ps(&script) {
        Ok(out) => {
            let mut v: Value = serde_json::from_str(&out).unwrap_or_else(|_| json!({}));
            let peak = if is_runner_busy() { 0 } else { recent_peak_vram(&p.runs_dir) };
            let raw_gpu = v.get("gpu").and_then(Value::as_str).unwrap_or("GPU").to_string();
            let short_gpu = raw_gpu
                .replace("AMD Radeon ", "")
                .replace("NVIDIA GeForce ", "")
                .replace("Intel(R) ", "")
                .trim()
                .to_string();
            v["gpu_short"] = json!(short_gpu);
            v["peak"] = json!(peak);
            v["busy"] = json!(is_runner_busy());
            v
        }
        Err(e) => json!({ "error": e, "used": 0, "total": 0, "peak": 0, "gpu_short": "GPU", "busy": is_runner_busy() }),
    }
}

fn get_state_json(p: &Paths) -> Value {
    let opt = read_ini(&p.opt_ini);
    let game = read_ini(&p.game_ini);
    let mut settings = serde_json::Map::new();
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
        && fs::read_dir(&p.backup_dir).map(|mut r| r.next().is_some()).unwrap_or(false);
    json!({
        "version": CURRENT_VERSION,
        "repo": REPO_SLUG,
        "theme": theme,
        "lang": lang,
        "settings": settings,
        "shaders": read_prepared_shaders(&p.prepare_log),
        "busy": is_runner_busy(),
        "has_backup": has_backup,
    })
}

fn save_settings(p: &Paths, data: &Value) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Runner is currently active.".to_string());
    }
    let map = data.as_object().ok_or("Invalid settings object")?;
    let opt_orig = fs::read_to_string(&p.opt_ini).map_err(|e| format!("read opt: {e}"))?;
    let game_orig = fs::read_to_string(&p.game_ini).map_err(|e| format!("read settings: {e}"))?;
    let game_keys = ["frame_generation", "upscaler_mode", "upscaler_sharpening", "texture_detail", "motion_blur"];
    let mut opt_upd = Vec::new();
    let mut game_upd = Vec::new();
    for (k, v) in map {
        let Some(vs) = v.as_str() else { continue };
        if game_keys.contains(&k.as_str()) {
            game_upd.push((k.clone(), vs.to_string()));
        } else {
            opt_upd.push((k.clone(), vs.to_string()));
        }
    }
    let opt_new = update_ini_text(&opt_orig, &opt_upd);
    let game_new = update_ini_text(&game_orig, &game_upd);

    // Guard: FG 2x requires keep_srv_layout = off
    let fg_2x = game_new.lines().any(|l| l.trim().starts_with("frame_generation") && l.contains("2x"));
    let srv_off = opt_new.lines().any(|l| l.trim().starts_with("keep_srv_layout") && l.contains("off"));
    if fg_2x && !srv_off {
        return Err("FG 2x requires keep_srv_layout = off.".to_string());
    }

    let stamp = run_ps("Get-Date -Format 'yyyyMMdd-HHmmssfff'").unwrap_or_else(|_| "backup".to_string());
    let bdir = p.backup_dir.join(stamp);
    fs::create_dir_all(&bdir).map_err(|e| format!("mkdir backup: {e}"))?;
    let _ = fs::write(bdir.join("options.ini"), &opt_orig);
    let _ = fs::write(bdir.join("settings.ini"), &game_orig);
    fs::write(&p.opt_ini, &opt_new).map_err(|e| format!("write opt: {e}"))?;
    fs::write(&p.game_ini, &game_new).map_err(|e| format!("write settings: {e}"))?;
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
        .filter(|d| d.is_dir())
        .collect();
    dirs.sort();
    let latest = dirs.pop().ok_or("No backups found.")?;
    let opt = fs::read_to_string(latest.join("options.ini")).map_err(|e| format!("read backup opt: {e}"))?;
    let game = fs::read_to_string(latest.join("settings.ini")).map_err(|e| format!("read backup settings: {e}"))?;
    fs::write(&p.opt_ini, opt).map_err(|e| format!("write opt: {e}"))?;
    fs::write(&p.game_ini, game).map_err(|e| format!("write settings: {e}"))?;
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
            let name = d.file_name().unwrap_or_default().to_string_lossy().to_string();
            json!({ "name": name, "path": d.to_string_lossy() })
        })
        .collect();
    list.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    Value::Array(list)
}

fn get_run_metrics(p: &Paths, path_str: &str) -> Result<Value, String> {
    let py = find_python();
    let out = Command::new(py)
        .args(["-B", "-X", "utf8", &p.metrics_py.to_string_lossy(), path_str])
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

fn pc_check_json(p: &Paths) -> Value {
    let opt = read_ini(&p.opt_ini);
    let game = read_ini(&p.game_ini);
    let vram = get_vram_json(p);
    let sys_script = r#"
$os = Get-CimInstance Win32_OperatingSystem
$pf = Get-CimInstance Win32_PageFileUsage | Select-Object -First 1
$d = Get-PSDrive D -ErrorAction SilentlyContinue
@{
  ram_gb = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
  pf_name = if($pf){[string]$pf.Name}else{''}
  pf_mb = if($pf){[int]$pf.AllocatedBaseSize}else{0}
  pf_used_mb = if($pf){[int]$pf.CurrentUsage}else{0}
  d_free_gb = if($d){[math]::Round($d.Free / 1GB, 1)}else{0}
} | ConvertTo-Json -Compress
"#;
    let sys: Value = run_ps(sys_script)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let ram_gb = sys["ram_gb"].as_f64().unwrap_or(0.0);
    let pf_mb = sys["pf_mb"].as_u64().unwrap_or(0);
    let pf_used = sys["pf_used_mb"].as_u64().unwrap_or(0);
    let d_free = sys["d_free_gb"].as_f64().unwrap_or(0.0);
    let shaders = read_prepared_shaders(&p.prepare_log).unwrap_or(0);
    let drawn_ok = p.drawn_pipelines.is_file();
    let keep_srv = opt.get("keep_srv_layout").map(String::as_str).unwrap_or("off");
    let alias_tiled = opt.get("alias_tiled").map(String::as_str).unwrap_or("on");
    let gi = game.get("global_illumination_quality").map(String::as_str).unwrap_or("?");
    let mirror = game.get("mirror_quality").map(String::as_str).unwrap_or("?");
    let vhd = game.get("vehicle_hd_count").map(String::as_str).unwrap_or("?");
    let game_ok = p.game_exe.is_file();
    let gpu_name = vram["gpu_short"].as_str().unwrap_or("GPU");
    let total_vram = vram["total"].as_u64().unwrap_or(0);
    let used_vram = vram["used"].as_u64().unwrap_or(0);
    let free_vram = total_vram.saturating_sub(used_vram);

    json!([
        {
            "id": "gpu",
            "ok": free_vram > 1500,
            "val": format!("{gpu_name} · {free_vram} / {total_vram} MiB")
        },
        {
            "id": "ram",
            "ok": ram_gb >= 15.5 && pf_mb >= 16384,
            "val": format!("{ram_gb:.0} GB RAM · Pagefile {pf_mb} MB ({pf_used} used)")
        },
        {
            "id": "cache",
            "ok": shaders >= 25000 && drawn_ok,
            "val": format!("{shaders} shaders · drawn-pipelines {}", if drawn_ok { "OK" } else { "missing" })
        },
        {
            "id": "disk",
            "ok": d_free >= 20.0,
            "val": format!("D: {d_free:.1} GB free")
        },
        {
            "id": "rdna2",
            "ok": keep_srv == "off" && alias_tiled == "on" && gi == "medium" && vhd == "0",
            "val": format!("keep_srv={keep_srv} · alias_tiled={alias_tiled} · GI={gi} · mirror={mirror}")
        },
        {
            "id": "game",
            "ok": game_ok,
            "val": format!("game_scarlett_master.exe {}", if game_ok { "OK" } else { "missing" })
        }
    ])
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
            let size_kb = entry.metadata().map(|m| (m.len() + 1023) / 1024).unwrap_or(0);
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
    if file.is_empty() || file.contains(['/', '\\']) || file.contains("..") {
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
    fs::rename(&src, &dst).map_err(|e| format!("rename failed: {e}"))?;
    Ok(list_mods_json(p))
}

fn check_github_update() -> Result<Value, String> {
    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $r=Invoke-RestMethod -Uri 'https://api.github.com/repos/{REPO_SLUG}/releases/latest' -Headers @{{'User-Agent'='VICE8-Launcher'}} -TimeoutSec 6; \
         @{{ tag=[string]$r.tag_name; url=[string]$r.html_url; notes=[string]$r.body; published=[string]$r.published_at }} | ConvertTo-Json -Compress"
    );
    let out = run_ps(&script)?;
    let mut v: Value = serde_json::from_str(&out).map_err(|e| format!("parse error: {e}"))?;
    let tag = v["tag"].as_str().unwrap_or("").trim().to_string();
    let clean = tag.trim_start_matches('v');
    v["current"] = json!(CURRENT_VERSION);
    v["has_update"] = json!(!clean.is_empty() && clean != CURRENT_VERSION);
    Ok(v)
}

fn spawn_session(p: &Paths, warm: bool, data: &Value) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Runner is already running.".to_string());
    }
    let theme = fs::read_to_string(&p.theme_file).unwrap_or_else(|_| "vice".to_string());
    let mut cmd = Command::new("powershell.exe");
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
    Ok(json!({ "started": true, "warm": warm }))
}

fn handle_ipc(p: &Paths, cmd: &str, data: &Value) -> Result<Value, String> {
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
        "pc_check" => Ok(pc_check_json(p)),
        "list_mods" => Ok(list_mods_json(p)),
        "toggle_mod" => {
            let file = data["file"].as_str().ok_or("missing file")?;
            toggle_mod(p, file)
        }
        "set_mods_enabled" => {
            let en = data["enabled"].as_bool().unwrap_or(true);
            let _ = fs::write(&p.mods_toggle_file, if en { "1" } else { "0" });
            Ok(list_mods_json(p))
        }
        "check_update" => check_github_update(),
        "set_theme" => {
            let t = data["theme"].as_str().unwrap_or("vice");
            let _ = fs::write(&p.theme_file, t);
            Ok(json!({ "theme": t }))
        }
        "set_lang" => {
            let l = data["lang"].as_str().unwrap_or("ru");
            let _ = fs::write(&p.lang_file, l);
            Ok(json!({ "lang": l }))
        }
        "clean_vram" => {
            Command::new("powershell.exe")
                .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", &p.cleaner_ps1.to_string_lossy()])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("cleaner failed: {e}"))?;
            Ok(json!({ "ok": true }))
        }
        "launch_game" => spawn_session(p, false, data),
        "warm_shaders" => spawn_session(p, true, data),
        "open_folder" => {
            let target = match data["kind"].as_str().unwrap_or("") {
                "saves" => p.saves_dir.clone(),
                "runs" => p.runs_dir.clone(),
                "mods" => {
                    let _ = fs::create_dir_all(&p.mods_dir);
                    p.mods_dir.clone()
                }
                _ => PathBuf::from(data["path"].as_str().unwrap_or("")),
            };
            if target.exists() {
                Command::new("explorer.exe").arg(target).spawn().map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            } else {
                Err("Folder not found".to_string())
            }
        }
        "open_url" => {
            let url = data["url"].as_str().ok_or("missing url")?;
            if url.starts_with("https://") || url.starts_with("http://") {
                Command::new("cmd.exe").args(["/c", "start", "", url]).creation_flags(CREATE_NO_WINDOW).spawn().map_err(|e| e.to_string())?;
                Ok(json!({ "ok": true }))
            } else {
                Err("Invalid URL".to_string())
            }
        }
        _ => Err(format!("unknown cmd: {cmd}")),
    }
}

fn main() {
    let paths = Arc::new(Paths::detect());

    // Headless self-check mode for automated verification
    if std::env::args().any(|a| a == "--self-check") {
        let report = json!({
            "state": get_state_json(&paths),
            "vram": get_vram_json(&paths),
            "pc_check": pc_check_json(&paths),
            "mods": list_mods_json(&paths),
            "runs_count": list_runs(&paths).as_array().map(|a| a.len()).unwrap_or(0),
            "coast_exists": paths.coast_png.is_file(),
        });
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        return;
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("VICE8  •  Launcher")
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

    let coast_path = paths.coast_png.clone();
    let ipc_paths = Arc::clone(&paths);
    let ipc_proxy = proxy.clone();

    let webview = WebViewBuilder::new()
        .with_custom_protocol("vice8".to_string(), move |_id, req| {
            let path = req.uri().path();
            if path == "/coast.png" {
                let bytes = fs::read(&coast_path).unwrap_or_default();
                return Response::builder()
                    .header(header::CONTENT_TYPE, "image/png")
                    .header(header::CACHE_CONTROL, "no-cache")
                    .body(bytes.into())
                    .unwrap();
            }
            Response::builder()
                .status(404)
                .body(Vec::<u8>::new().into())
                .unwrap()
        })
        .with_html(INDEX_HTML)
        .with_ipc_handler(move |msg| {
            let body = msg.body();
            let Ok(req) = serde_json::from_str::<IpcReq>(body) else {
                return;
            };
            if matches!(req.cmd.as_str(), "win_drag" | "win_min" | "win_max" | "win_close") {
                let _ = ipc_proxy.send_event(UserEvent::WindowCmd(req.cmd));
                return;
            }
            let p = Arc::clone(&ipc_paths);
            let px = ipc_proxy.clone();
            std::thread::spawn(move || {
                match handle_ipc(&p, &req.cmd, &req.data) {
                    Ok(payload) => {
                        let _ = px.send_event(UserEvent::IpcReply { id: req.id, ok: true, payload });
                    }
                    Err(err) => {
                        let _ = px.send_event(UserEvent::IpcReply { id: req.id, ok: false, payload: json!(err) });
                    }
                }
            });
        })
        .build(&window)
        .expect("webview");

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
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
