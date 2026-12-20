import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import analyze_runs as logs


def metrics(path):
    s = logs.analyze_run(path)
    return dict(gpu=logs.gpu_text(s), pressure=logs.pressure_text(s), native=logs.fmt(logs.avg(s.fps_list)), shown=logs.fmt(logs.avg(s.shown)),
                p99=logs.fmt(logs.avg(s.p99_present_list)), vram=logs.fmt(s.vram_ded_max, prec=0),
                fps=s.fps_list, count=len(s.fps_list), hitches=len(s.hitches),
                prep=logs.fmt(logs.avg(s.prep_ms_list)), warnings=s.warn_count, errors=s.error_count,
                threads=s.threads, shared=logs.fmt(s.vram_shr_max, prec=0),
                late=f"{s.late/s.intervals:.2%}" if s.intervals else "—")


if __name__ == "__main__":
    print(json.dumps(metrics(Path(sys.argv[1]))))
