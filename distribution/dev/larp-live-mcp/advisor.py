"""Read-only performance analysis for the local live bridge and recorded runs."""
import argparse
import ctypes
import json
import os
import re
import statistics
import sys
import time
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path

DEV = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(DEV))
import analyze_runs as logs

LABELS = {
    "idle": ("Мало данных", "Дождись активной сцены."),
    "vram": ("Давление на VRAM", "Проверь фоновую VRAM и рост пулов."),
    "commit": ("Мало системной памяти", "Проверь расход памяти фоновыми программами."),
    "compile": ("Очередь пайплайнов", "Повтори маршрут после прогрева."),
    "cap": ("Близко к лимиту FPS", "Сверь лимит с нативным FPS."),
    "gpu": ("Очередь GPU заполнена", "Возможен упор в GPU. Сверь время GPU на той же сцене."),
    "prep": ("Долгая подготовка CPU", "Сравни подготовку на 8 и 6 потоках."),
    "gap": ("Простой очереди GPU", "Проверь ожидания, стриминг и копирование в логе."),
    "mixed": ("Смешанная нагрузка", "Однозначного ограничения не видно."),
}
ALERTS = {"vram": 5, "commit": 5, "compile": 3}


def commit_free():
    # Windows system commit headroom, not the physical RAM counter.
    class Memory(ctypes.Structure):
        _fields_ = [("length", ctypes.c_uint32), ("load", ctypes.c_uint32)] + [
            (k, ctypes.c_uint64) for k in ("physical", "available", "page", "free", "virtual", "unused", "ext")]
    m = Memory()
    m.length = ctypes.sizeof(m)
    if os.name == "nt" and ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(m)):
        return m.free // 1048576
    return None


def diagnose(s, cap=None):
    fps, ms = s.get("fps", 0), s.get("frame_ms", 0)
    used, budget = s.get("card_used_mb", 0), s.get("card_budget_mb", 0)
    busy, prep = s.get("card_busy_pct"), s.get("prep_ms")
    level, waiting = s.get("pressure_level", 0), s.get("pipelines_making", 0)
    free = s.get("commit_free_mb")
    impaired = fps < (cap * .90 if cap else 45)
    if not fps or not ms or s.get("draws", 0) < 1000:
        return "idle"
    if budget and (used >= budget or (level >= 2 and used >= (s.get("card_target_mb") or budget))
                   or (impaired and used >= budget * (.95 if level else .98))):
        return "vram"
    if free is not None and free < 2048:
        return "commit"
    if waiting >= 20 or (waiting >= 4 and impaired):
        return "compile"
    if cap and .95 * cap <= fps <= cap * 1.05:
        return "cap"
    if busy is None or not 0 <= busy <= 100:
        return "idle"
    if busy >= 95:
        return "gpu"
    if busy < 85:
        return "prep" if prep is not None and prep >= ms * .30 else "gap"
    return "mixed"


def describe(s, cap):
    key = diagnose(s, cap)
    title, tip = LABELS[key]
    return dict(ok=True, signal=key, title=title, tip=tip, cap=cap,
                note="Очередь GPU — косвенный показатель. Мгновенный снимок, не доказательство причины.",
                metrics=s)


class Alerts:
    def __init__(self):
        self.prev = self.start = self.last = None
        self.cooldown = {}

    def update(self, key, now):
        if self.prev != key or self.last is None or now - self.last > 3:
            self.prev, self.start = key, now
        self.last = now
        if key in ALERTS and now - self.start >= ALERTS[key] and now >= self.cooldown.get(key, 0):
            self.cooldown[key] = now + 180
            return True
        return False


def cap_for(path):
    raw = logs.parse_ini_kv(path / "dev-options.ini").get("frame_rate", "")
    return int(raw) if raw.isdigit() and int(raw) > 0 else None


def summarize_hitch(line):
    hit = logs.HITCH_RE.search(line)
    if not hit:
        return None
    idle = logs.IDLE_RE.search(line)
    measures = {}
    for term, name in (("waiting for pipelines", "ожидание PSO"), ("sending textures", "текстуры"),
                       ("making copies of other buffers", "копии буферов"),
                       ("preparing submissions", "подготовка"), ("sending small buffers", "мелкие буферы")):
        m = re.search(term + r" (\d+) ms", line)
        if m and int(m[1]) >= 5:
            measures[name] = int(m[1])
    signals = sorted(measures, key=measures.get, reverse=True)
    evidence = ", ".join(f"{k} {measures[k]} мс" for k in signals)
    if not evidence:
        evidence = "очередь без простоя" if idle and int(idle[1]) == 0 else "причина не установлена"
    return dict(utc=line.split()[0], ms=int(hit[1]), idle=int(idle[1]) if idle else None, evidence=evidence)


def hitches(path):
    # Assign events to the following host summary. Never call this an exact scene boundary.
    pending = []
    start = None
    seen_active = False
    with (path / "play.log.err").open(encoding="utf-8", errors="replace") as stream:
        for raw in stream:
            line = logs.ANSI_RE.sub("", raw).strip()
            if start is None and line:
                try:
                    start = datetime.fromisoformat(line.split()[0]).timestamp()
                except ValueError:
                    pass
            if "long frame:" in line:
                hit = summarize_hitch(line)
                if hit:
                    try:
                        hit["startup"] = start is not None and datetime.fromisoformat(hit["utc"]).timestamp() - start < 45
                    except ValueError:
                        hit["startup"] = False
                    pending.append(hit)
            if fps := logs.FPS_RE.search(line):
                active = int(fps[5]) >= 1000
                for h in pending:
                    yield {**h, "active": active, "first_window": active and not seen_active}
                seen_active |= active
                pending.clear()
    for h in pending:
        yield {**h, "active": None, "first_window": False}


def trend(samples, key):
    # Three 60 s bands, at least 5 min apart end-to-end. No extrapolation across missing pools.
    if not samples or samples[-1]["elapsed"] - samples[0]["elapsed"] < 300:
        return None
    first, last = samples[0]["elapsed"], samples[-1]["elapsed"]
    medians = []
    for center in (first + 30, (first + last) / 2, last - 30):
        vals = [s[key] for s in samples if abs(s["elapsed"] - center) <= 30 and key in s]
        if len(vals) < 15:
            return None
        medians.append(statistics.median(vals))
    a, b, c = medians
    return round(c - a) if a < b < c and c - a >= 128 else None


def read_samples(path):
    file = path / "advisor.jsonl"
    if file.exists():
        with file.open(encoding="utf-8") as f:
            for line in f:
                try:
                    row = json.loads(line)
                    if row.get("signal") in LABELS:
                        yield row
                except json.JSONDecodeError:
                    continue


def native_floor(samples):
    """Count active snapshots, never interpolate across pauses or missing data."""
    total = low = dense = dense_low = 0
    start = prev = None
    longest = 0.0
    worst = float("inf")
    for row in samples:
        t, fps, draws = (row.get(k) for k in ("elapsed", "fps", "draws"))
        if (row.get("stale") or not row.get("ok", True)
                or not all(isinstance(v, (int, float)) and 0 < v < float("inf") for v in (t, fps, draws))
                or t <= 45 or draws < 1000):
            start = prev = None
            continue
        total += 1
        worst = min(worst, fps)
        dense += draws >= 8000
        if fps < 30:
            low += 1
            dense_low += draws >= 8000
            if prev is None or not 0 < t - prev <= 1.6:
                start = t
            longest = max(longest, t - start)
            prev = t
        else:
            start = prev = None
    if not total:
        return []
    lines = ["", "## До генерации кадров · после первых 45 с", "",
             f"- Ниже 30 FPS в {low}/{total} активных снимках ({100*low/total:.1f}%). Минимум {worst:.1f} FPS.",
             f"- Самая длинная серия ниже 30 FPS от первого до последнего снимка — {longest:.1f} с."]
    if dense:
        lines.append(f"- При ≥8000 вызовов отрисовки за кадр ниже 30 FPS в {dense_low}/{dense} снимках ({100*dense_low/dense:.1f}%).")
    return lines


def report(path):
    st = logs.analyze_run(path)
    samples = list(read_samples(path))
    events = list(hitches(path))
    candidates = [h for h in events if h["active"] and not h["startup"]]
    entry = [h for h in candidates if h["first_window"]]
    active = [h for h in candidates if not h["first_window"]]
    shown = logs.fmt(logs.avg(st.shown), prec=2)
    native = logs.fmt(logs.avg(st.fps_list), prec=2)
    out = [f"# Заезд {path.name}", "", f"[Логи]({path.resolve().as_uri()}/)", "",
           "Связано: [[Заезды]] · [[Журнал разработки]]", "",
           f"**{native} FPS** в активных окнах · **{shown} FPS** вывода по всем окнам pictures shown.",
           f"Трансляторов по логу {st.threads or 'н/д'}. Окон с ≥1000 draws/frame — {st.gameplay_samples}.",
           "", "| Метрика | Значение |", "|---|---:|",
           f"| Среднее оконных P99, мс | {logs.fmt(logs.avg(st.p99_present_list))} |",
           f"| CPU prep, мс | {logs.fmt(logs.avg(st.prep_ms_list), prec=2)} |",
           f"| Ожидание GPU, мс | {logs.fmt(logs.avg(st.gpu_wait_ms))} |",
           f"| Пик Dedicated / Shared, МиБ | {logs.fmt(st.vram_ded_max)} / {logs.fmt(st.vram_shr_max)} |",
           f"| WARN / ERROR | {st.warn_count} / {st.error_count} |",
           f"| Длинные кадры всего / ≥100 мс | {len(events)} / {sum(h['ms'] >= 100 for h in events)} |"]
    if st.intervals:
        out.append(f"| Интервалы >25 мс / потери FG | {st.late/st.intervals:.2%} / {st.fg_lost} |")
    requested = re.search(r"ab-thin-([68])$", path.name)
    if requested and st.threads != int(requested[1]):
        out += ["", "**Внимание. Число потоков не подтверждено. Исключить из A/B.**"]
    out += native_floor(samples)
    out += ["", "## Ограничения во время заезда", "", logs.pressure_text(st), logs.gpu_text(st), ""]
    counts = Counter(s["signal"] for s in samples if s["signal"] != "idle")
    if not counts:
        out.append("Нет активных снимков моста. Доступны только данные журнала.")
    for key, n in counts.most_common():
        out.append(f"- {LABELS[key][0]} — {n} из {counts.total()} активных снимков. {LABELS[key][1]}")
    if samples:
        out += ["", "Вывод по очереди GPU косвенный. Её заполнение не измеряет загрузку вычислительных блоков.",
                f"Срабатываний устойчивых предупреждений — {sum(bool(s.get('alert')) for s in samples)}."]
        rows = [dict(elapsed=s["elapsed"], card=s["card_used_mb"], shared=s["shared_used_mb"],
                     **s.get("pools_card_mb", {})) for s in samples
                if s["signal"] != "idle" and s.get("card_budget_mb") and "shared_used_mb" in s]
        if rows:
            for key in sorted(set().union(*(row.keys() for row in rows)) - {"elapsed"}):
                change = trend(rows, key)
                if change:
                    out.append(f"- {key} вырос на {change} МиБ по трём минутным медианам. Проверь на повторе маршрута, это не доказательство утечки.")
    out += ["", f"## Длинные кадры после первых 45 с и первого активного окна ({len(active)})", "",
            f"В первые 45 с — {sum(h['startup'] for h in events)} из {len(events)}. "
            f"Первое активное окно после исключения старта — {len(entry)} "
            f"(максимум {max((h['ms'] for h in entry), default='н/д')} мс). Оно может включать переход в игру. "
            "Ниже до 10 самых длинных в остальных активных окнах. "
            "Окно определяется по следующей сводке. Времена потоков пересекаются, их нельзя складывать. Снимок в пределах 1,5 с даёт контекст.",
            "", "| UTC | Кадр, мс | Простой GPU, мс | Наблюдения | Ближайший сигнал |", "|---|---:|---:|---|---|"]
    times = [(datetime.fromisoformat(s["utc"]).timestamp(), s) for s in samples if not s.get("stale")]
    for h in sorted(active, key=lambda x: -x["ms"])[:10]:
        context = "н/д"
        if times:
            stamp = datetime.fromisoformat(h["utc"]).timestamp()
            near, s = min(times, key=lambda pair: abs(pair[0]-stamp))
            if abs(near-stamp) <= 1.5:
                context = LABELS[s["signal"]][0]
        out.append(f"| {h['utc'][11:19]} | {h['ms']} | {h['idle'] if h['idle'] is not None else 'н/д'} | {h['evidence']} | {context} |")
    return "\n".join(out) + "\n"


def watch(path, pid, mode, bridge, alive, clock=time.monotonic, sleep=time.sleep):
    start = clock()
    alerts = Alerts()
    visible_until = 0
    cap = cap_for(path)
    last_frame = last_change = None
    with (path / "advisor.jsonl").open("a", encoding="utf-8", buffering=1) as stream:
        while alive():
            t = clock()
            ping = bridge("PING")
            if ping.get("pid") != pid:
                if ping.get("ok"):
                    print("Bridge is owned by a different session.")
                    break
                sleep(1)
                continue
            if visible_until and t >= visible_until:
                bridge("HIDE_NOTICE")
                visible_until = 0
            s = bridge("STATUS")
            if s.get("ok"):
                s["commit_free_mb"] = commit_free()
                frame = tuple(s.get(k) for k in ("fps", "frame_ms", "draws", "prep_ms"))
                if last_frame != frame:
                    last_frame, last_change = frame, t
                stale = t - last_change > 7
                key = "idle" if stale else diagnose(s, cap)
                raised = alerts.update(key, t)
                title, tip = LABELS[key]
                if mode != "silent" and not visible_until and (raised or (mode == "always" and key != "idle")):
                    info = f"{s.get('fps', 0):.1f} FPS | {s.get('card_used_mb', 0):.0f} MiB"
                    if bridge(f"NOTICE\t{title} · {info}\t{tip}").get("ok"):
                        visible_until = t + (6 if mode == "auto" else 3)
                row = dict(s, pid=pid, utc=datetime.now(timezone.utc).isoformat(), elapsed=round(t-start, 2),
                           signal=key, alert=raised, stale=stale, mode=mode)
                stream.write(json.dumps(row, ensure_ascii=False) + "\n")
            sleep(max(.1, 1 - (clock()-t)))


def watch_process(path, pid, mode):
    from server import bridge_call
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = kernel.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        watch(path, pid, mode, bridge_call, lambda: kernel.WaitForSingleObject(handle, 0) == 258)
    finally:
        kernel.CloseHandle(handle)


def save_report(path, folder=None):
    text = report(path)
    (path / "advisor.md").write_text(text, encoding="utf-8")
    if folder:
        folder.mkdir(parents=True, exist_ok=True)
        dest = folder / f"Заезд {path.name}.md"
        try:
            with dest.open("x", encoding="utf-8") as f:
                f.write(text)
        except FileExistsError:
            print(f"Existing note preserved: {dest}. Updated local advisor.md.")
    return text


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--run", required=True)
    parser.add_argument("--watch", type=int)
    parser.add_argument("--mode", choices=["auto", "always", "silent"], default="auto")
    parser.add_argument("--obsidian", action="store_true")
    args = parser.parse_args()
    run = logs.resolve_run(DEV / "runs", args.run)
    if args.watch:
        watch_process(run, args.watch, args.mode)
    else:
        folder = None
        if args.obsidian:
            dev = Path.home() / "Documents/Obsidian Vault/Grand Theft Auto VI/Dev"
            if dev.is_dir():
                folder = dev / "Заезды"
            else:
                print("Vault not found. Keeping local report.")
        print(save_report(run, folder))
