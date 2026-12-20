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
use tao::window::{Icon, WindowBuilder};
use wry::http::{header, Response};
use wry::WebViewBuilder;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CURRENT_VERSION: &str = "1.2.0";
const REPO_SLUG: &str = "oloStar1337/vice8";

const INDEX_HTML: &str = include_str!("../ui/index.html");
const APP_ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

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
            save_backups_dir: vice8.join("save-backups"),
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

fn read_installed_manifest(p: &Paths) -> HashMap<String, Value> {
    let path = p.mods_dir.join(".vice8-installed.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return HashMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn write_installed_manifest(p: &Paths, map: &HashMap<String, Value>) {
    let _ = fs::create_dir_all(&p.mods_dir);
    let path = p.mods_dir.join(".vice8-installed.json");
    if let Ok(text) = serde_json::to_string_pretty(map) {
        let _ = fs::write(&path, text);
    }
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
                || (!name_l.is_empty() && name_l.len() >= 4 && local.iter().any(|f| f.contains(&name_l)));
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
    let _ = fs::create_dir_all(&p.mods_dir);

    let script = format!(
        "$ErrorActionPreference='Stop'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12; \
         $repo='{repo}'; $hint='{safe_hint}'; $mods='{mods_dir}'; \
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
           $dl=Join-Path $tmp $pick.name; \
           Invoke-WebRequest -Uri $pick.browser_download_url -OutFile $dl -Headers $hdr -TimeoutSec 60 -UseBasicParsing; \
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
             $roots=@($bins | ForEach-Object {{ $_.DirectoryName }} | Sort-Object -Unique); \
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
           @{{ installed=$true; tag=[string]$rel.tag_name; asset=[string]$pick.name; files=@($copied) }} | ConvertTo-Json -Compress \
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
        write_installed_manifest(p, &manifest);
        res["mods"] = list_mods_json(p);
    }
    Ok(res)
}

fn delete_mod(p: &Paths, file: &str) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before deleting mods.".to_string());
    }
    if file.is_empty() || file.contains(['/', '\\']) || file.contains("..") {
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
                    (0, 15, "AUTO", "Автосохранение".to_string(), "Autosave".to_string())
                } else if upper.starts_with("SARC") && upper.len() >= 8 {
                    let n = upper[4..8].parse::<u32>().unwrap_or(0);
                    (
                        1,
                        n,
                        "SLOT",
                        format!("Слот {}", n + 1),
                        format!("Slot {}", n + 1),
                    )
                } else if upper.starts_with("PLAYER~") {
                    (2, 0, "PROFILE", "Профиль игрока".to_string(), "Player profile".to_string())
                } else if upper.starts_with("SETTINGSPROFILESETTINGS~") {
                    (3, 0, "CFG", "Настройки профиля".to_string(), "Profile settings".to_string())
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
    if !p.saves_dir.is_dir() {
        return Err("Saves folder not found.".to_string());
    }
    let _ = fs::create_dir_all(&p.save_backups_dir);
    let safe_lbl = sanitize_backup_label(label);
    let saves_s = p.saves_dir.to_string_lossy().replace('\'', "''");
    let bak_s = p.save_backups_dir.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $saves='{saves_s}'; $bak='{bak_s}'; \
         $items=@(Get-ChildItem -Path $saves -Force -ErrorAction SilentlyContinue); \
         if ($items.Count -eq 0) {{ throw 'Saves folder is empty.' }}; \
         $ts=(Get-Date).ToString('yyyy-MM-dd_HH-mm-ss'); \
         $lbl='{safe_lbl}'; \
         $name=if ($lbl) {{ '{prefix}_' + $ts + '_' + $lbl + '.zip' }} else {{ '{prefix}_' + $ts + '.zip' }}; \
         $zip=Join-Path $bak $name; \
         Compress-Archive -Path (Join-Path $saves '*') -DestinationPath $zip -Force; \
         $name"
    );
    run_ps(&script)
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
        || file.contains(['/', '\\'])
        || file.contains("..")
        || !file.to_ascii_lowercase().ends_with(".zip")
    {
        return Err("Invalid backup filename.".to_string());
    }
    let zip = p.save_backups_dir.join(file);
    if !zip.is_file() {
        return Err("Backup archive not found.".to_string());
    }
    // Always take a safety snapshot of current saves before overwriting
    if p.saves_dir.is_dir() {
        let _ = make_backup_archive(p, "auto-before-restore", "");
    }
    let zip_s = zip.to_string_lossy().replace('\'', "''");
    let saves_s = p.saves_dir.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $zip='{zip_s}'; $saves='{saves_s}'; \
         $tmp=Join-Path $env:TEMP (\"vice8-save-restore-$PID-\" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()); \
         New-Item -ItemType Directory -Force -Path $tmp | Out-Null; \
         try {{ \
           Expand-Archive -Path $zip -DestinationPath $tmp -Force; \
           $files=@(Get-ChildItem -Path $tmp -Recurse -File -Force); \
           if ($files.Count -eq 0) {{ throw 'Backup archive is empty.' }}; \
           New-Item -ItemType Directory -Force -Path $saves | Out-Null; \
           Get-ChildItem -Path $saves -Force -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force; \
           Copy-Item -Path (Join-Path $tmp '*') -Destination $saves -Recurse -Force; \
         }} finally {{ \
           Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue \
         }}"
    );
    run_ps(&script)?;
    Ok(json!({ "restored": file, "saves": list_saves_json(p) }))
}

fn import_save_zip(p: &Paths) -> Result<Value, String> {
    if is_runner_busy() {
        return Err("Close the runner before importing saves.".to_string());
    }
    let saves_s = p.saves_dir.to_string_lossy().replace('\'', "''");
    let slot_root_s = find_save_slot_root(&p.saves_dir)
        .unwrap_or_else(|| {
            p.saves_dir
                .join("0009000000000001")
                .join("00000000-0000-0000-0000-00007952987a")
        })
        .to_string_lossy()
        .replace('\'', "''");
    let pick_script = "Add-Type -AssemblyName System.Windows.Forms; \
        $d=New-Object System.Windows.Forms.OpenFileDialog; \
        $d.Filter='Save archives (*.zip)|*.zip'; \
        $d.Title='Import GTA VI Save Archive'; \
        if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $d.FileName }";
    let picked = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", pick_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("dialog failed: {e}"))?;
    let zip_path = String::from_utf8_lossy(&picked.stdout).trim().to_string();
    if zip_path.is_empty() {
        return Ok(json!({ "cancelled": true }));
    }
    if p.saves_dir.is_dir() {
        let _ = make_backup_archive(p, "auto-before-import", "");
    }
    let zip_s = zip_path.replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $zip='{zip_s}'; $saves='{saves_s}'; $slotRoot='{slot_root_s}'; \
         $tmp=Join-Path $env:TEMP (\"vice8-save-import-$PID-\" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()); \
         New-Item -ItemType Directory -Force -Path $tmp | Out-Null; \
         try {{ \
           Expand-Archive -Path $zip -DestinationPath $tmp -Force; \
           $hasTop=Get-ChildItem -Path $tmp -Directory -Recurse | Where-Object {{ $_.Name -eq '0009000000000001' }} | Select-Object -First 1; \
           if ($hasTop) {{ \
             New-Item -ItemType Directory -Force -Path $saves | Out-Null; \
             Copy-Item -Path $hasTop.FullName -Destination $saves -Recurse -Force; \
           }} else {{ \
             $containers=@(Get-ChildItem -Path $tmp -Directory -Recurse | Where-Object {{ $_.Name -match '^(SARC|Player~|SettingsProfileSettings~)' }}); \
             if ($containers.Count -eq 0) {{ throw 'No GTA VI save containers found in archive.' }}; \
             New-Item -ItemType Directory -Force -Path $slotRoot | Out-Null; \
             foreach ($c in $containers) {{ \
               Copy-Item -Path $c.FullName -Destination (Join-Path $slotRoot $c.Name) -Recurse -Force; \
             }} \
           }}; \
           [System.IO.Path]::GetFileName($zip) \
         }} finally {{ \
           Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue \
         }}"
    );
    let imported = run_ps(&script)?;
    Ok(json!({ "imported": imported, "saves": list_saves_json(p) }))
}

fn delete_save_backup(p: &Paths, file: &str) -> Result<Value, String> {
    if file.is_empty()
        || file.contains(['/', '\\'])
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
            "saves": list_saves_json(&paths),
            "catalog": curated_mod_catalog(&paths),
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
