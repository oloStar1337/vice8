import argparse
import re
import statistics
from dataclasses import dataclass, field
from pathlib import Path
from typing import Optional

ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")
HELD_RE = re.compile(r"held_ms=(\d+)")
PRESENT_RE = re.compile(
    r"times between presents over (\d+) frames: shortest ([\d.]+) ms, median ([\d.]+), "
    r"95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+)"
)
FPS_RE = re.compile(
    r"([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms preparing:.*?; ([\d.]+) ms (?:on|waiting for) the GPU;.*?\), "
    r"(\d+) draws/frame; dropped per frame: (\d+) without a host pipeline"
)
LOAN_RE = re.compile(r"(?:lending up to |\bloan_mb=)(\d+)\b")
LOANS_COUNT_RE = re.compile(r"loans=(\d+)")
PROTECTED_RE = re.compile(r"protected_small_categories=(\d+)|\((\d+) of 64 MiB or less kept\)")
SHADER_CACHE_RE = re.compile(r'shader cache: (.+)')
WARN_ERR_RE = re.compile(r"^\S+\s+(WARN|ERROR)\s+(\S+):\s+(.*)$")


FG_RE = re.compile(r"frame generation .+?: per second ([\d.]+) of the title's frames, ([\d.]+) presented by it")
SHOWN_RE = re.compile(r"pictures shown ([\d.]+) a second; .*?(\d+) of (\d+) under 8 ms, (\d+) over 25 ms; (\d+) of the title's own shown late, (\d+) generated let go")
HITCH_RE = re.compile(r"(?:vice8|larp)_gpu::hitch: long frame: (\d+) ms")
IDLE_RE = re.compile(r"nothing to run for (\d+) ms")
QUEUED_RE = re.compile(r"work of ours queued ([\d.]+)%")
THREADS_RE = re.compile(r"deferred lists: .*?threads=(\d+)")


@dataclass
class RunStats:
    name: str
    path: Path
    profile: str = "unknown"
    upscaler_mode: str = "?"
    texture_detail: str = "?"
    stream_budget: str = "?"
    startup_held_s: Optional[float] = None
    shader_cache_msg: str = ""
    gameplay_samples: int = 0
    menu_samples: int = 0
    gpu_windows: list[tuple] = field(default_factory=list)
    pressure: list[dict] = field(default_factory=list)
    fps_list: list[float] = field(default_factory=list)
    frame_ms_list: list[float] = field(default_factory=list)
    median_present_list: list[float] = field(default_factory=list)
    p95_present_list: list[float] = field(default_factory=list)
    p99_present_list: list[float] = field(default_factory=list)
    longest_present_list: list[float] = field(default_factory=list)
    prep_ms_list: list[float] = field(default_factory=list)
    gpu_ms_list: list[float] = field(default_factory=list)
    gpu_wait_ms: list[float] = field(default_factory=list)
    queued_pct: list[float] = field(default_factory=list)
    threads: Optional[int] = None
    fg: list[tuple[float, float]] = field(default_factory=list)
    shown: list[float] = field(default_factory=list)
    intervals: int = 0
    early: int = 0
    late: int = 0
    title_late: int = 0
    fg_lost: int = 0
    hitches: list[int] = field(default_factory=list)
    active_hitches: list[int] = field(default_factory=list)
    idle_ms: list[int] = field(default_factory=list)
    low_draw_tail: int = 0
    draws_list: list[int] = field(default_factory=list)
    dropped_list: list[int] = field(default_factory=list)
    menu_draws_list: list[int] = field(default_factory=list)
    protected_small: Optional[int] = None
    loan_events: int = 0
    max_loans: int = 0
    peak_lent_mb: int = 0
    repaid_count: int = 0
    lending_ended: int = 0
    warn_count: int = 0
    error_count: int = 0
    unique_errors: list[str] = field(default_factory=list)
    vram_ded_avg: Optional[float] = None
    vram_ded_max: Optional[float] = None
    vram_shr_avg: Optional[float] = None
    vram_shr_max: Optional[float] = None
    vram_bg_avg: Optional[float] = None
    vram_source: str = ""

    def softlock_suspected(self) -> bool:
        return self.low_draw_tail >= 12


def parse_ini_kv(path: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    if not path.is_file():
        return out
    for raw in path.read_text(encoding="utf-8", errors="replace").splitlines():
        clean = raw.split(";", 1)[0].split("#", 1)[0].strip()
        if not clean or clean.startswith("[") or "=" not in clean:
            continue
        k, v = clean.split("=", 1)
        out[k.strip()] = v.strip()
    return out


def parse_vram(run_dir: Path, st: RunStats) -> None:
    csv_path = run_dir / "vram-telemetry.csv"
    if csv_path.is_file():
        ded, shr, bg = [], [], []
        lines = csv_path.read_text(encoding="utf-8", errors="replace").splitlines()
        for raw in lines[1:]:
            parts = raw.strip().split(",")
            try:
                if len(parts) == 7:
                    el = float(parts[1])
                    d = float(parts[2])
                    s = float(parts[3])
                    b = float(parts[4])
                elif len(parts) == 13:
                    # Legacy ru-RU decimal comma formatting: 6 numeric fields split into 12 parts
                    el = float(f"{parts[1]}.{parts[2]}")
                    d = float(f"{parts[3]}.{parts[4]}")
                    s = float(f"{parts[5]}.{parts[6]}")
                    b = float(f"{parts[7]}.{parts[8]}")
                else:
                    continue
                if el > 45.0 and d > 1000.0:
                    ded.append(d)
                    shr.append(s)
                    bg.append(b)
            except ValueError:
                continue
        if ded:
            st.vram_ded_avg = statistics.mean(ded)
            st.vram_ded_max = max(ded)
            st.vram_shr_avg = statistics.mean(shr)
            st.vram_shr_max = max(shr)
            st.vram_bg_avg = statistics.mean(bg)
            st.vram_source = f"csv ({len(ded)} active samples)"
            return

    snap_path = run_dir / "vram-snapshot.txt"
    if snap_path.is_file():
        txt = snap_path.read_text(encoding="utf-8", errors="replace")
        m_ded = re.search(r"Process=(?:vice8|larp)\s+Counter=dedicated usage\s+MB=([\d.]+)", txt) or re.search(
            r"Dedicated[= ]+([\d.]+)", txt
        )
        m_shr = re.search(r"Process=(?:vice8|larp)\s+Counter=shared usage\s+MB=([\d.]+)", txt) or re.search(
            r"Shared[= ]+([\d.]+)", txt
        )
        if m_ded:
            st.vram_ded_max = st.vram_ded_avg = float(m_ded.group(1))
        if m_shr:
            st.vram_shr_max = st.vram_shr_avg = float(m_shr.group(1))
        if m_ded or m_shr:
            st.vram_source = "snapshot"


# Candidate IDs from https://github.com/skuza-oss/vodka/pull/3953
# and the screen-probe program in #3964. Profiling only, no compiler flags.
RDNA_CANDIDATES = frozenset("""
052a2316a03b9ba1 0753e7f1ebeb1681 0926a680fc26dcba 0a5d4f9047b3dce4 0bb64e3e583c4899 0d0e7097e89fd890
17e736204a05a105 19c48e8df2525284 1cd9bc634417a981 1f7d589e25ac7ae7 26b8bbb2e7ae4dc6 2c3c2602cf51d780
2fe078146e7045ff 3b9d6c2ddaae83d8 43e24028d4a1faef 488b12f581b37bfc 4a55d212cc63c4ad 5002dc855d7c1bdd
511b165e8c6f13f1 59b1ba494f18c894 5a51983c7d66607b 5cf00dc39042edaf 5d31643ffcd84085 6336cb3769fc53d7
64ea0f3428db6a24 6539386abadf88c7 6f225b641c5b0708 776d835da5ffa646 78a7a69c077ecfdc 7a071f906f98311b
84eafa50504bc9ef 87df99711607dd60 89cc3adb9b3b587e 8bbcbda6008eaa37 8cb27ccf2d50c606 915ed81ea580a276
919bafe017d59512 9a6eb0b35e956927 9d4962b03185c07b a47d0bb7c7e1e8ca a5399b214713f180 a53a7977fe762268
a5dcdb5ab74beaeb a9a0b814cd938ec0 ab619d0b7b7684d2 b74ef432b1989b12 b80cd30e37e3fa05 ba8d7e9186d13c60
bff8660bf8e29c26 ccb2ef0f61223a15 d43289c11944a7a1 ebd66fe3453f755d f3c00fa863debb3b fd46520032208bed
39f0e9aeb156a61c
""".split())


def gpu_window(line):
    m = re.search(r"over (\d+) frames: graphics queue ([\d.]+) ms in \d+ kinds, compute queue ([\d.]+) ms", line)
    if not m or not int(m[1]):
        return None
    ids = set(re.findall(r"(?<![a-f0-9])([a-f0-9]{16})(?![a-f0-9])", line.lower()))
    try:
        return int(m[1]), float(m[2]), float(m[3]), ids & RDNA_CANDIDATES
    except ValueError:
        return None


def gpu_text(st):
    if not st.gpu_windows:
        return ""
    frames = sum(w[0] for w in st.gpu_windows)
    graphics, compute = (sum(w[0]*w[i] for w in st.gpu_windows)/frames for i in (1, 2))
    hits = sorted(set().union(*(w[3] for w in st.gpu_windows)))
    return (f"GPU за {frames} кадров · графика {graphics:.2f} мс · вычисления {compute:.2f} мс"
            f"\nКандидаты RDNA 2 в топе ({len(hits)}) " + ", ".join(hits))


def pressure_sample(line):
    fields = dict(re.findall(r"\b(\w+)=(\w+)", line))
    try:
        values = {k: int(fields[k]) for k in ("pool_mb", "pool_budget_mb", "refused", "level")}
        if values["pool_budget_mb"] <= 0:
            return None
        values["pool_milli"] = int(fields.get("pool_milli", values["pool_mb"] * 1000 // values["pool_budget_mb"]))
        for key in ("free_in_layer_heaps_mb", "untracked_mb", "layer_mb"):
            if key in fields:
                values[key] = int(fields[key])
        values["reason"] = fields.get("pressure_reason", "legacy")
        return values
    except (ValueError, KeyError):
        return None


def pressure_text(st):
    if not st.pressure:
        return "Нет сводок пула текстур"
    p = st.pressure[-1]
    reasons = {"refused": "отказы пула", "budget": "выше бюджета карты", "target": "выше цели VRAM",
               "pool": "пул заполнен", "cooldown": "ожидание снижения", "idle": "без давления"}
    reason = reasons.get(p["reason"], "причина не записана")
    if p["reason"] == "legacy" and p["refused"]:
        reason = "есть отказы"
    msg = (f"Последняя сводка · пул {p['pool_mb']}/{p['pool_budget_mb']} МиБ ({p['pool_milli']/10:.1f}%)"
           f" · уровень {p['level']} · {reason} · отказов за шаг {p['refused']}")
    if "untracked_mb" in p:
        msg += f"\nВне учёта слоя ≈ {p['untracked_mb']} МиБ"
    if "free_in_layer_heaps_mb" in p:
        msg += f" · свободно внутри куч {p['free_in_layer_heaps_mb']} МиБ"
    return msg


def analyze_run(run_dir: Path) -> RunStats:
    st = RunStats(name=run_dir.name, path=run_dir)
    sys_log = run_dir / "system.log"
    if sys_log.is_file():
        for line in sys_log.read_text(encoding="utf-8", errors="replace").splitlines():
            if line.startswith("profile:"):
                st.profile = line.split(":", 1)[1].strip()
    if st.profile == "unknown":
        parts = run_dir.name.split("_", 2)
        if len(parts) == 3:
            st.profile = parts[2]

    s_kv = parse_ini_kv(run_dir / "settings.ini")
    st.upscaler_mode = f"{s_kv.get('upscaler', '?')} {s_kv.get('upscaler_mode', '?')}".strip()
    st.texture_detail = s_kv.get("texture_detail", "?")

    opt_kv = parse_ini_kv(run_dir / "dev-options.ini") or parse_ini_kv(run_dir / "options.ini")
    st.stream_budget = opt_kv.get("stream_budget", "?")

    parse_vram(run_dir, st)

    log_err = run_dir / "play.log.err"
    if not log_err.is_file():
        return st

    last_present: Optional[tuple[float, float, float, float]] = None
    pending_hitches: list[int] = []
    seen_errors: set[str] = set()

    for raw in log_err.read_text(encoding="utf-8", errors="replace").splitlines():
        line = ANSI_RE.sub("", raw).strip()
        if not line:
            continue

        if "the card's time by what ran (VICE8_CARD_TIMES)" in line or "the card's time by what ran (LARP_CARD_TIMES)" in line:
            window = gpu_window(line)
            if window:
                st.gpu_windows.append(window)
        if "card memory summary" in line:
            sample = pressure_sample(line)
            if sample:
                st.pressure.append(sample)

        if "the title gets its input" in line:
            m = HELD_RE.search(line)
            if m:
                st.startup_held_s = int(m.group(1)) / 1000.0

        if "shader cache:" in line and not st.shader_cache_msg:
            m = SHADER_CACHE_RE.search(line)
            if m:
                st.shader_cache_msg = m.group(1)[:90]

        if m := THREADS_RE.search(line):
            st.threads = int(m[1])
        if m := FG_RE.search(line):
            st.fg.append((float(m[1]), float(m[2])))
        if m := SHOWN_RE.search(line):
            st.shown.append(float(m[1]))
            st.early += int(m[2])
            st.intervals += int(m[3])
            st.late += int(m[4])
            st.title_late += int(m[5])
            st.fg_lost += int(m[6])
        if m := HITCH_RE.search(line):
            st.hitches.append(int(m[1]))
            pending_hitches.append(int(m[1]))
            if idle := IDLE_RE.search(line):
                st.idle_ms.append(int(idle[1]))

        m_p = PRESENT_RE.search(line)
        if m_p:
            last_present = (
                float(m_p.group(3)),  # median
                float(m_p.group(4)),  # p95
                float(m_p.group(5)),  # p99
                float(m_p.group(6)),  # longest
            )
            continue

        m_f = FPS_RE.search(line)
        if m_f:
            fps = float(m_f.group(1))
            frame_ms = float(m_f.group(2))
            prep_ms = float(m_f.group(3))
            gpu_ms = float(m_f.group(4))
            draws = int(m_f.group(5))
            dropped = int(m_f.group(6))
            st.low_draw_tail = st.low_draw_tail + 1 if draws <= 250 else 0
            if draws >= 1000:
                # The host prints its summary at the end of each window.
                st.active_hitches.extend(pending_hitches)
                if q := QUEUED_RE.search(line):
                    st.queued_pct.append(float(q[1]))
                st.gameplay_samples += 1
                st.fps_list.append(fps)
                st.frame_ms_list.append(frame_ms)
                st.prep_ms_list.append(prep_ms)
                if "waiting for the GPU" in m_f[0]:
                    st.gpu_wait_ms.append(gpu_ms)
                else:
                    st.gpu_ms_list.append(gpu_ms)
                st.draws_list.append(draws)
                st.dropped_list.append(dropped)
                if last_present:
                    st.median_present_list.append(last_present[0])
                    st.p95_present_list.append(last_present[1])
                    st.p99_present_list.append(last_present[2])
                    st.longest_present_list.append(last_present[3])
            else:
                st.menu_samples += 1
                st.menu_draws_list.append(draws)
            pending_hitches.clear()
            last_present = None
            continue

        if "vice8_gpu::pager:" in line or "larp_gpu::pager:" in line:
            m_pr = PROTECTED_RE.search(line)
            if m_pr:
                st.protected_small = int(m_pr[1] or m_pr[2])
            m_ln = LOAN_RE.search(line)
            if m_ln:
                st.loan_events += 1
                st.peak_lent_mb = max(st.peak_lent_mb, int(m_ln.group(1)))
            m_lc = LOANS_COUNT_RE.search(line)
            if m_lc:
                st.max_loans = max(st.max_loans, int(m_lc.group(1)))
            if "lent budget back" in line:
                st.repaid_count += 1
            if "no more lent past the budget" in line:
                st.lending_ended += 1

        m_we = WARN_ERR_RE.search(line)
        if m_we:
            lvl, mod, msg = m_we.group(1), m_we.group(2), m_we.group(3)
            if lvl == "WARN":
                st.warn_count += 1
            else:
                st.error_count += 1
                key = f"{mod}: {msg[:80]}"
                if key not in seen_errors and len(st.unique_errors) < 5:
                    seen_errors.add(key)
                    st.unique_errors.append(key)

    return st


def fmt(val: Optional[float], unit: str = "", prec: int = 1) -> str:
    if val is None:
        return "n/a"
    return f"{val:.{prec}f}{unit}"


def avg(samples):
    return statistics.mean(samples) if samples else None


def print_single(st: RunStats) -> None:
    print(f"=== Run: {st.name} (profile={st.profile}) ===")
    print(f"  Settings : {st.upscaler_mode}, tex={st.texture_detail}, stream_budget={st.stream_budget}")
    print(f"  Startup  : held={fmt(st.startup_held_s, ' s')}")
    if not (st.path / "play.log.err").is_file():
        print("  Log missing: no frame or diagnostic data")
        return
    if st.fg:
        for label, rows in (("all", st.fg), ("presented>0", [x for x in st.fg if x[1] > 0])):
            if rows:
                native, presented = zip(*rows)
                print(f"  FG {label}: {len(rows)} windows | title {avg(native):.2f}, presented {avg(presented):.2f} FPS")
    if st.intervals:
        print(f"  Display  : shown {avg(st.shown):.2f} FPS ({len(st.shown)} windows), "
              f"intervals={st.intervals}, <8ms={st.early} ({st.early/st.intervals:.2%}), "
              f">25ms={st.late} ({st.late/st.intervals:.2%}), title late={st.title_late}, FG lost={st.fg_lost}")
    print(f"  Hitch log: all={len(st.hitches)}, >=100ms={sum(t >= 100 for t in st.hitches)}, "
          f"active-window estimate={len(st.active_hitches)}, max GPU idle={fmt(max(st.idle_ms, default=None))} ms")
    if st.gameplay_samples:
        print(f"  Active 3D: {st.gameplay_samples} windows (>=1000 draws/frame) | "
              f"native {avg(st.fps_list):.2f} FPS (med {statistics.median(st.fps_list):.2f}) | "
              f"translators={st.threads or 'n/a'}")
        print(f"  Frametime: avg {avg(st.frame_ms_list):.1f} ms | CPU prep {avg(st.prep_ms_list):.2f} ms | "
              f"GPU wait {fmt(avg(st.gpu_wait_ms))} ms | on GPU {fmt(avg(st.gpu_ms_list))} ms | "
              f"work queued {fmt(avg(st.queued_pct), '%')}")
        print(f"  Presents : mean of window P95/P99 {fmt(avg(st.p95_present_list))}/"
              f"{fmt(avg(st.p99_present_list))} ms | max {fmt(max(st.longest_present_list, default=None))} ms")
        print(
            f"  Draws    : avg {statistics.mean(st.draws_list):.0f} draws/frame | "
            f"dropped {statistics.mean(st.dropped_list):.1f}/frame"
        )
    else:
        print("  Gameplay : 0 active 3D windows")
    print(
        f"  Low draws: {st.menu_samples} windows | "
        f"softlock_suspected={'YES' if st.softlock_suspected() else 'no'}"
    )
    print(
        f"  Pager    : protected_small={st.protected_small if st.protected_small is not None else 'n/a'} | "
        f"logged_loans={st.max_loans} (triggers={st.loan_events}, limit={st.peak_lent_mb} MB, "
        f"lending_ended={st.lending_ended}, explicit_repayments={st.repaid_count})"
    )
    if st.vram_ded_avg is not None or st.vram_shr_avg is not None:
        print(
            f"  VRAM ({st.vram_source}): Dedicated avg {fmt(st.vram_ded_avg, ' MB')} (max {fmt(st.vram_ded_max, ' MB')}) | "
            f"Shared Spill avg {fmt(st.vram_shr_avg, ' MB')} (max {fmt(st.vram_shr_max, ' MB')})"
        )
    print(f"  Log diag : WARN={st.warn_count} | ERROR={st.error_count}")
    for err in st.unique_errors:
        print(f"    ERR: {err}")


def comparison_issue(a: RunStats, b: RunStats) -> Optional[str]:
    for s in (a, b):
        requested = re.search(r"ab-thin-([68])$", s.name)
        if requested and s.threads != int(requested[1]):
            return f"{s.name}: expected {requested[1]} threads, log shows {s.threads or 'n/a'}"
        if requested and not s.fps_list:
            return f"{s.name}: no active windows"
    return None


def print_compare(a: RunStats, b: RunStats, obsidian: bool) -> None:
    print_single(a)
    print()
    print_single(b)
    if issue := comparison_issue(a, b):
        print(f"\nA/B excluded: {issue}")
        return
    if not all((s.path / "play.log.err").is_file() for s in (a, b)):
        return
    print("\n=== A/B Comparison (B vs A) ===")
    if a.fps_list and b.fps_list:
        af, bf = statistics.mean(a.fps_list), statistics.mean(b.fps_list)
        pct_fps = ((bf - af) / af * 100.0) if af else 0.0
        print(f"  Avg FPS      : {af:.1f} -> {bf:.1f} ({bf - af:+.1f} FPS / {pct_fps:+.1f}%)")
        for label, key in [("GPU wait ms", "gpu_wait_ms"), ("On GPU ms", "gpu_ms_list"),
                           ("Prep ms", "prep_ms_list"), ("Mean P99 ms", "p99_present_list"),
                           ("Shown FPS (all)", "shown")]:
            print(f"  {label:15}: {fmt(avg(getattr(a,key)))} -> {fmt(avg(getattr(b,key)))}")
        print(f"  Threads: {a.threads or 'n/a'} -> {b.threads or 'n/a'}")
        if a.intervals and b.intervals:
            print(f"  Display >25ms: {a.late/a.intervals:.2%} -> {b.late/b.intervals:.2%}")
    if a.startup_held_s is not None and b.startup_held_s is not None:
        print(f"  Startup hold : {a.startup_held_s:.1f}s -> {b.startup_held_s:.1f}s ({b.startup_held_s - a.startup_held_s:+.1f}s)")
    if a.vram_shr_max is not None and b.vram_shr_max is not None:
        print(f"  Max Shared   : {a.vram_shr_max:.0f} MB -> {b.vram_shr_max:.0f} MB ({b.vram_shr_max - a.vram_shr_max:+.0f} MB)")
    print(f"  ERROR count  : {a.error_count} -> {b.error_count}")

    if obsidian:
        print("\n=== Obsidian Markdown Rows ===")
        print("| Прогон | Профиль | Старт | Gameplay FPS (avg / med) | Threads | Shown FPS (all) | Mean P99 ms | GPU wait ms | GPU ms | Max Shared VRAM | Pager loans | Errors |")
        print("|---|---|---|---|---|---|---|---|---|---|---|---|")
        for s in (a, b):
            fps_s = f"{statistics.mean(s.fps_list):.1f} / {statistics.median(s.fps_list):.1f}" if s.fps_list else "n/a"
            gpu_s = f"{statistics.mean(s.gpu_ms_list):.1f} мс" if s.gpu_ms_list else "n/a"
            shr_s = f"{s.vram_shr_max:.0f} МБ" if s.vram_shr_max is not None else "n/a"
            print(
                f"| `{s.name}` | `{s.profile}` | {fmt(s.startup_held_s, 'с')} | {fps_s} | {s.threads or 'n/a'} | {fmt(avg(s.shown))} | {fmt(avg(s.p99_present_list))} | {fmt(avg(s.gpu_wait_ms))} | {gpu_s} | "
                f"{shr_s} | {s.max_loans} | {s.error_count} |"
            )


def resolve_run(runs_root: Path, spec: str) -> Path:
    p = Path(spec)
    if p.is_dir():
        return p
    cand = runs_root / spec
    if cand.is_dir():
        return cand
    matches = sorted(runs_root.glob(f"*{spec}*"))
    if len(matches) == 1 and matches[0].is_dir():
        return matches[0]
    raise SystemExit(f"Run folder not found: {spec}")


def main() -> int:
    runs_root = Path(__file__).resolve().parent / "runs"
    ap = argparse.ArgumentParser(description="Analyze larp-amd run logs and VRAM telemetry")
    ap.add_argument("--run", help="Analyze single run directory or name")
    ap.add_argument("--compare", nargs=2, metavar=("RUN_A", "RUN_B"), help="Compare two runs (A baseline vs B test)")
    ap.add_argument("--latest", type=int, default=5, help="List/analyze latest N runs")
    ap.add_argument("--obsidian", action="store_true", help="Print Obsidian Markdown comparison table")
    args = ap.parse_args()

    if args.run:
        st = analyze_run(resolve_run(runs_root, args.run))
        print_single(st)
        return 0

    if args.compare:
        a = analyze_run(resolve_run(runs_root, args.compare[0]))
        b = analyze_run(resolve_run(runs_root, args.compare[1]))
        print_compare(a, b, args.obsidian)
        return 0

    dirs = sorted([d for d in runs_root.iterdir() if d.is_dir()], key=lambda d: d.name, reverse=True)
    for d in dirs[: args.latest]:
        print_single(analyze_run(d))
        print()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
