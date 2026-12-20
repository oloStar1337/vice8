//! Lightweight localhost IPC bridge (`127.0.0.1:47399`) for live settings
//! changes and GPU/VRAM telemetry inspection from external tools (e.g. MCP).
//!
//! Runs a single background thread sleeping in `accept()` — 0% CPU when idle,
//! zero VRAM overhead, zero extra crate dependencies, and zero shader
//! translation/cache impact.

use std::fmt::Write as _;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Once;
use std::sync::atomic::Ordering;
use std::time::Duration;

use vice8_game::settings::{Page, Target, When, renamed_key};
use vice8_gpu::overlay;

use super::{Pick, QUEUED, menu, ours, ours_status, parse, save, state};

const DEFAULT_PORT: u16 = 47399;
const IO_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_LINE_BYTES: usize = 8192;

static STARTED: Once = Once::new();

fn enabled() -> bool {
    !std::env::var("VICE8_LIVE_BRIDGE").is_ok_and(|v| {
        let t = v.trim();
        t == "0" || t.eq_ignore_ascii_case("off") || t.eq_ignore_ascii_case("false")
    })
}

fn port() -> u16 {
    std::env::var("VICE8_LIVE_BRIDGE_PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
        .filter(|&p| p != 0)
        .unwrap_or(DEFAULT_PORT)
}

pub(super) fn start() {
    if !enabled() {
        return;
    }
    STARTED.call_once(|| {
        let bind_port = port();
        let _ = std::thread::Builder::new()
            .name("larp-live-bridge".into())
            .spawn(move || serve(bind_port));
    });
}

fn serve(bind_port: u16) {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", bind_port)) else {
        tracing::warn!(port = bind_port, "live bridge: port busy, disabled for this run");
        return;
    };
    tracing::info!(port = bind_port, "live bridge: listening on 127.0.0.1:{bind_port}");
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        handle_connection(stream, bind_port);
    }
}

fn handle_connection(stream: TcpStream, bind_port: u16) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let Ok(writer_stream) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    let mut writer = BufWriter::new(writer_stream);
    let mut line = String::new();
    loop {
        line.clear();
        let Ok(n) = reader.by_ref().take(MAX_LINE_BYTES as u64).read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        let reply = dispatch(line.trim_end_matches(['\r', '\n']), bind_port);
        if writer.write_all(reply.as_bytes()).is_err() || writer.write_all(b"\n").is_err() || writer.flush().is_err() {
            break;
        }
    }
}

fn rdna2_guard_reason(key: &str, value: &str) -> Option<&'static str> {
    let v = value.trim();
    if key == "global_illumination_quality" && (v.eq_ignore_ascii_case("low") || v == "0") {
        return Some(
            "blocked by RDNA 2 #414 safety guard (global_illumination_quality=low causes black flickering patches on RX 6000; pass force=true to override)",
        );
    }
    if key == "mirror_quality" && (v.eq_ignore_ascii_case("low") || v == "0") {
        return Some(
            "blocked by RDNA 2 #414 safety guard (mirror_quality=low causes greenish-blue water tint on RX 6000; pass force=true to override)",
        );
    }
    None
}

fn dispatch(raw: &str, bind_port: u16) -> String {
    let (cmd, rest) = raw.split_once('\t').map_or((raw, ""), |(c, r)| (c, r));
    match cmd.trim() {
        "PING" => cmd_ping(bind_port),
        "STATUS" => cmd_status(),
        "LIST" => cmd_list(),
        "GET" => cmd_get(rest.trim()),
        "SET" => {
            let mut parts = rest.splitn(4, '\t');
            let key = parts.next().unwrap_or("").trim();
            let value = parts.next().unwrap_or("").trim();
            let save_flag = parts.next().is_some_and(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"));
            let force_flag = parts.next().is_some_and(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"));
            if key.is_empty() || value.is_empty() {
                err_json("usage: SET\\t<key>\\t<value>\\t<save:0|1>\\t<force:0|1>")
            } else {
                cmd_set(key, value, save_flag, force_flag)
            }
        }
        "RESET" => {
            let mut parts = rest.splitn(2, '\t');
            let key = parts.next().unwrap_or("").trim();
            let save_flag = parts.next().is_some_and(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"));
            if key.is_empty() {
                err_json("usage: RESET\\t<key>\\t<save:0|1>")
            } else {
                cmd_set(key, "default", save_flag, false)
            }
        }
        "PERF_OVERLAY" => cmd_perf_overlay(rest.trim()),
        "NOTICE" => {
            let (title, detail) = rest.split_once('\t').unwrap_or((rest, ""));
            overlay::show_notice(title.trim(), detail.trim());
            r#"{"ok":true}"#.to_owned()
        }
        "HIDE_NOTICE" => {
            overlay::hide_notice();
            r#"{"ok":true}"#.to_owned()
        }
        other => err_json(&format!("unknown command `{other}`")),
    }
}

fn cmd_ping(bind_port: u16) -> String {
    let guard = state();
    let (live, applied, path) = match guard.as_ref() {
        Some(s) => (s.live, s.applied, s.path.display().to_string()),
        None => (false, false, String::new()),
    };
    format!(
        "{{\"ok\":true,\"pid\":{},\"port\":{bind_port},\"live\":{live},\"applied\":{applied},\"settings_path\":{}}}",
        std::process::id(),
        json_str(&path)
    )
}

fn cmd_status() -> String {
    let t = vice8_gpu::live_telemetry();
    let mut pools = String::from("{");
    for (i, (name, mb)) in t.pools_card_mb.iter().enumerate() {
        if i > 0 {
            pools.push(',');
        }
        let _ = write!(pools, "{}:{mb:.1}", json_str(name));
    }
    pools.push('}');
    format!(
        "{{\"ok\":true,\"fps\":{:.1},\"frame_ms\":{:.1},\"prep_ms\":{:.1},\"draws\":{},\"card_busy_pct\":{:.1},\"card_used_mb\":{:.1},\"card_budget_mb\":{:.1},\"card_target_mb\":{:.1},\"shared_used_mb\":{:.1},\"free_in_heaps_mb\":{:.1},\"pressure_level\":{},\"pipelines_making\":{},\"fg_running\":{},\"fg_multiplier\":{},\"pools_card_mb\":{pools},\"upscaler\":{},\"frame_gen\":{},\"antilag2\":{},\"sharpening\":{},\"texture_detail\":{}}}",
        t.fps,
        t.frame_ms,
        t.prep_ms,
        t.draws,
        t.card_busy_pct,
        t.card_used_mb,
        t.card_budget_mb,
        t.card_target_mb,
        t.shared_used_mb,
        t.free_in_heaps_mb,
        t.pressure_level,
        t.pipelines_making,
        json_str(t.fg_running),
        t.fg_multiplier,
        json_str(&vice8_gpu::dlss::status()),
        json_str(&vice8_gpu::dlssfg::status()),
        json_str(&vice8_gpu::antilag::menu_status()),
        json_str(&vice8_gpu::sharpen::status()),
        json_str(&vice8_gpu::cardmem::texture_drop_status()),
    )
}

fn opt_json(opt: &super::Opt, live: bool) -> String {
    let (when_kind, when_reason) = match opt.when(live) {
        When::Now => ("now", ""),
        When::Reset => ("reset", "frame_reset"),
        When::Start(why) => ("start", why),
    };
    let page = match opt.def.page {
        Page::Picture => "picture",
        Page::Untested => "untested",
    };
    let mut choices = String::from("[\"default\"");
    for c in opt.def.choices {
        choices.push(',');
        choices.push_str(&json_str(c.text));
    }
    choices.push(']');
    let title_str = opt.title.map_or_else(|| "null".to_owned(), |v| json_str(&opt.number(v)));
    let env_str = opt.env.as_ref().map_or_else(|| "null".to_owned(), |(t, _)| json_str(t));
    let status = if opt.def.target.in_block() {
        String::new()
    } else {
        ours_status(opt.def.target)
    };
    format!(
        "{{\"key\":{},\"label\":{},\"page\":{},\"when\":{},\"when_reason\":{},\"running\":{},\"wanted\":{},\"title\":{title_str},\"env\":{env_str},\"choices\":{choices},\"status\":{}}}",
        json_str(opt.def.key),
        json_str(opt.def.label),
        json_str(page),
        json_str(when_kind),
        json_str(when_reason),
        json_str(&opt.text(opt.running)),
        json_str(&opt.text(opt.wanted)),
        json_str(&status),
    )
}

fn cmd_list() -> String {
    let guard = state();
    let Some(s) = guard.as_ref() else {
        return err_json("settings state not initialized yet");
    };
    let mut out = format!("{{\"ok\":true,\"live\":{},\"settings\":[", s.live);
    for (i, o) in s.opts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&opt_json(o, s.live));
    }
    out.push_str("]}");
    out
}

fn cmd_get(raw_key: &str) -> String {
    let key = renamed_key(raw_key).unwrap_or(raw_key);
    let guard = state();
    let Some(s) = guard.as_ref() else {
        return err_json("settings state not initialized yet");
    };
    let Some(o) = s.opts.iter().find(|o| o.def.key == key) else {
        return err_json(&format!("unknown setting key `{raw_key}`"));
    };
    format!("{{\"ok\":true,\"live\":{},\"setting\":{}}}", s.live, opt_json(o, s.live))
}

fn cmd_set(raw_key: &str, value: &str, persist: bool, force: bool) -> String {
    let key = renamed_key(raw_key).unwrap_or(raw_key);
    if !force && let Some(reason) = rdna2_guard_reason(key, value) {
        return err_json(reason);
    }
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return err_json("settings state not initialized yet");
    };
    let Some(idx) = s.opts.iter().position(|o| o.def.key == key) else {
        return err_json(&format!("unknown setting key `{raw_key}`"));
    };
    let def = s.opts[idx].def;
    let Some(to): Option<Pick> = parse(def, value) else {
        let valid: Vec<&str> = std::iter::once("default")
            .chain(def.choices.iter().map(|c| c.text))
            .collect();
        return err_json(&format!(
            "invalid value `{value}` for `{key}`; valid choices: {}",
            valid.join(", ")
        ));
    };
    if let Some((env_val, _)) = s.opts[idx].env.take() {
        let var = def.env.unwrap_or("ENV");
        tracing::info!(
            key = def.key,
            var,
            env_val = %env_val,
            new_value = %value,
            "live bridge: overriding env lock"
        );
    }

    let was = s.opts[idx].text(s.opts[idx].wanted);
    s.opts[idx].wanted = to;
    let saved_note = if persist {
        let text = to.map_or("default", |i| def.choices[i].text);
        s.file.set(def.key, text, def.page);
        match save(&s.path, &s.file.text()) {
            Ok(()) => "saved",
            Err(e) => {
                tracing::warn!(key = def.key, error = %e, "live bridge: save failed");
                "save_failed"
            }
        }
    } else {
        "memory_only"
    };

    let opt = &mut s.opts[idx];
    let when_applied = match opt.when(s.live) {
        When::Now | When::Reset if !def.target.in_block() => {
            opt.running = to;
            ours(def.target, to.map(|i| def.choices[i].value));
            if matches!(opt.when(s.live), When::Now) {
                "now_layer"
            } else {
                "reset_layer"
            }
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, Ordering::Release);
            if w == When::Now { "now_queued" } else { "reset_queued" }
        }
        When::Start(_) => "next_start",
    };
    let now_text = s.opts[idx].text(to);
    let status = if def.target.in_block() {
        String::new()
    } else {
        ours_status(def.target)
    };
    println!("settings       bridge: {} {was} -> {now_text} ({when_applied}, {saved_note})", def.key);

    if def.target == Target::Upscaler
        && s.live
        && let Some(taa) = s.opts.iter_mut().find(|opt| opt.def.key == "taa")
        && taa.wanted.is_none()
        && taa.running.is_none()
        && taa.env.is_none()
    {
        taa.queued = Some(None);
        QUEUED.store(true, Ordering::Release);
    }
    menu::refresh_if_open(s);

    format!(
        "{{\"ok\":true,\"key\":{},\"was\":{},\"now\":{},\"applied\":{},\"saved\":{},\"status\":{}}}",
        json_str(def.key),
        json_str(&was),
        json_str(&now_text),
        json_str(when_applied),
        json_str(saved_note),
        json_str(&status),
    )
}

fn cmd_perf_overlay(mode: &str) -> String {
    use vice8_gpu::overlay::perf::{Size, set_size};
    let target = match mode.to_ascii_lowercase().as_str() {
        "off" | "0" => Size::Off,
        "small" | "mini" | "1" => Size::Small,
        "medium" | "full" | "2" => Size::Medium,
        _ => return err_json("usage: PERF_OVERLAY\\t<off|small|medium>"),
    };
    set_size(target);
    format!("{{\"ok\":true,\"perf_overlay\":{}}}", json_str(mode))
}

fn err_json(msg: &str) -> String {
    format!("{{\"ok\":false,\"error\":{}}}", json_str(msg))
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escapes_control_and_quotes() {
        assert_eq!(json_str("a\"b\\c\nd"), r#""a\"b\\c\nd""#);
    }

    #[test]
    fn rdna2_guard_blocks_unsafe_414_settings_unless_forced() {
        assert!(rdna2_guard_reason("global_illumination_quality", "low").is_some());
        assert!(rdna2_guard_reason("global_illumination_quality", "0").is_some());
        assert!(rdna2_guard_reason("global_illumination_quality", "medium").is_none());
        assert!(rdna2_guard_reason("mirror_quality", "low").is_some());
        assert!(rdna2_guard_reason("mirror_quality", "high").is_none());

        let blocked = dispatch("SET\tglobal_illumination_quality\tlow\t0\t0", DEFAULT_PORT);
        assert!(blocked.contains(r#""ok":false"#));
        assert!(blocked.contains("#414"));
    }

    #[test]
    fn ping_and_unknown_command_return_valid_json() {
        let ping = dispatch("PING", 47399);
        assert!(ping.contains(r#""ok":true"#));
        assert!(ping.contains(r#""port":47399"#));

        let bad = dispatch("FOOBAR", 47399);
        assert!(bad.contains(r#""ok":false"#));
        assert!(bad.contains("unknown command"));
    }
}
