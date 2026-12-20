import json
import os
import socketserver
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

import advisor as a

BASE = dict(ok=True, fps=30, frame_ms=33, draws=5300, card_busy_pct=96, prep_ms=4,
            card_budget_mb=7400, card_used_mb=6200, shared_used_mb=1300, pipelines_making=0)


class AdvisorTests(unittest.TestCase):
    def test_long_menu_and_repeated_export(self):
        frame = ("30 fps, 33 ms/frame (4 ms preparing: copies; 0.0 ms waiting for the GPU; "
                 "work of ours queued 98% of the time), 5000 draws/frame; "
                 "dropped per frame: 0 without a host pipeline\n")
        with tempfile.TemporaryDirectory() as td:
            p = Path(td)
            (p / "play.log.err").write_text(
                "2026-12-17T00:00:00Z " + frame.replace("5000 draws", "10 draws") +
                "2026-12-17T00:02:00Z larp_gpu::hitch: long frame: 1823 ms\n" + frame +
                "2026-12-17T00:02:05Z larp_gpu::hitch: long frame: 101 ms\n" + frame,
                encoding="utf-8")
            self.assertEqual([x["first_window"] for x in a.hitches(p)], [True, False])
            report = a.save_report(p, p / "notes")
            self.assertIn("максимум 1823 мс", report)
            self.assertIn("| 101 |", report)
            self.assertNotIn("| 1823 |", report)
            note = next((p / "notes").glob("*.md"))
            note.write_text("manual", encoding="utf8")
            a.save_report(p, p / "notes")
            self.assertEqual(note.read_text(encoding="utf8"), "manual")

    def test_signals(self):
        for expected, changes in [
            ("idle", {"draws": 0}), ("cap", {"fps": 59}), ("gpu", {}),
            ("gap", {"card_busy_pct": 45}), ("mixed", {"card_busy_pct": 90}),
            ("prep", {"card_busy_pct": 65, "prep_ms": 14}),
            ("commit", {"commit_free_mb": 1500}), ("compile", {"pipelines_making": 7}),
            ("vram", {"card_used_mb": 7500, "pipelines_making": 15}),
            ("idle", {"card_busy_pct": None}),
        ]:
            self.assertEqual(a.diagnose(BASE | changes, 60), expected)

    def test_transient_and_repeat(self):
        alerts = a.Alerts()
        raised = [i for i in range(190) if alerts.update("vram", i)]
        self.assertEqual(raised, [5, 185])
        self.assertFalse(alerts.update("compile", 190))
        self.assertFalse(alerts.update("compile", 197))
        self.assertTrue(alerts.update("compile", 200))

    def test_growth(self):
        rows = [dict(elapsed=i, v=i) for i in range(301)]
        self.assertEqual(a.trend(rows, "v"), 270 - 30)
        self.assertIsNone(a.trend(rows, "absent"))
        self.assertIsNone(a.trend(rows[:299], "v"))

    def test_recorded_run(self):
        path = a.DEV / "runs/2026-12-16_020540_4.7.3"
        if not path.exists():
            self.skipTest("local logs unavailable")
        hits = list(a.hitches(path))
        self.assertEqual(len(hits), 18)
        self.assertEqual(sum(h["startup"] for h in hits), 9)
        self.assertIn("ожидание PSO", next(h for h in hits if h["ms"] == 106)["evidence"])

    def test_notices(self):
        for mode in ("silent", "auto"):
            commands = []
            now = [0]
            def bridge(cmd):
                commands.append(cmd)
                return BASE | {"pid": 4, "card_used_mb": 8000, "draws": 5000 + now[0]}
            with tempfile.TemporaryDirectory() as folder:
                a.watch(Path(folder), 4, mode, bridge, lambda: now[0] < 14,
                        lambda: now[0], lambda t: now.__setitem__(0, now[0]+t))
                self.assertEqual(len(list(a.read_samples(Path(folder)))), 14)
            self.assertEqual(sum(cmd.startswith("NOTICE") for cmd in commands), int(mode == "auto"))
            self.assertEqual(commands.count("HIDE_NOTICE"), int(mode == "auto"))
            self.assertFalse(any(cmd.startswith("SET") for cmd in commands))

    @unittest.skipUnless(os.name == "nt", "Windows process watch")
    def test_real_stdio_and_windows_watch_with_mock_bridge(self):
        with tempfile.TemporaryDirectory(prefix="advisor test ") as td, \
                subprocess.Popen([sys.executable, "-c", "import time; time.sleep(3)"]) as game:
            class Handler(socketserver.StreamRequestHandler):
                def handle(self):
                    cmd = self.rfile.readline().strip()
                    result = {b"STATUS": BASE, b"PING": {"ok": True, "pid": game.pid},
                              b"GET\tframe_rate": {"ok": True, "setting": {"running": "30"}}}[cmd]
                    self.wfile.write(json.dumps(result).encode() + b"\n")
            with socketserver.TCPServer(("127.0.0.1", 0), Handler) as srv:
                threading.Thread(target=srv.serve_forever, daemon=True).start()
                env = dict(os.environ, LARP_LIVE_BRIDGE_PORT=str(srv.server_address[1]))
                try:
                    request = {"id": 1, "jsonrpc": "2.0", "method": "tools/call",
                               "params": {"name": "larp_diagnose", "arguments": {}}}
                    answer = subprocess.check_output([sys.executable, "-B", str(Path(a.__file__).with_name("server.py"))],
                        input=json.dumps(request).encode()+b"\n", env=env, timeout=5)
                    result = json.loads(json.loads(answer)["result"]["content"][0]["text"])
                    self.assertEqual(result["signal"], "cap")
                    subprocess.run([sys.executable, "-B", a.__file__, "--run", td, "--watch", str(game.pid),
                                    "--mode", "silent"], timeout=8, env=env, check=True)
                    self.assertTrue(list(a.read_samples(Path(td))))
                finally:
                    srv.shutdown()


class NativeFloor(unittest.TestCase):
    def test_floor(self):
        rows = [dict(BASE, elapsed=t, fps=f, draws=d) for t,f,d in
                [(45,1,8000),(46,29,8000),(47,29,8000),(48,30,8000),
                 (49,28,1500),(50,1,200),(51,25,2000),(56,21,5000)]]
        text = " ".join(a.native_floor(rows))
        for value in ("5/6", "2/3", "21.0 FPS", "1.0 с"):
            self.assertIn(value,text)

    def test_skip_missing(self):
        self.assertEqual(a.native_floor([{},dict(BASE, elapsed=100, stale=True)]), [])


if __name__ == "__main__":
    unittest.main()
