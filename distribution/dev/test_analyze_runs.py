import tempfile
import unittest
from pathlib import Path

from analyze_runs import analyze_run, avg, comparison_issue


class AnalysisTests(unittest.TestCase):
    def test_gpu_windows(self):
        from analyze_runs import gpu_text
        prefix = "the card's time by what ran (LARP_CARD_TIMES), per frame over "
        st = self.parse(prefix + "10 frames: graphics queue 4.00 ms in 4 kinds, compute queue 1.00 ms cs 39f0e9aeb156a61c\n"
                        + prefix + "30 frames: graphics queue 8.00 ms in 6 kinds, compute queue 2.00 ms\n")
        self.assertIn("7.00", gpu_text(st))
        self.assertIn("1.75", gpu_text(st))
        self.assertIn("39f0e9aeb156a61c", gpu_text(st))

    def test_pressure_reports(self):
        from analyze_runs import pressure_text
        line = "card memory summary pool_mb=2765 pool_budget_mb=2912 refused=3 level=4"
        old = self.parse(line + "\n")
        self.assertEqual(old.pressure[-1]["pool_milli"], 949)
        self.assertIn("94.9%", pressure_text(old))
        new = self.parse(line + " pool_milli=950 pressure_reason=refused untracked_mb=121 free_in_layer_heaps_mb=17\n")
        self.assertIn("121", pressure_text(new))
        self.assertEqual(new.pressure[-1]["pool_milli"], 950)
        self.assertFalse(self.parse("card memory summary pool_mb=bad\n").pressure)

    def test_pager_formats(self):
        prefix = "larp_gpu::pager: "
        current = self.parse(prefix + "category budgets (4 of 64 MiB or less kept)\n"
            + prefix + "lending past the budget in_use_mb=2200 budget_mb=2200 loan_mb=384\n"
            + prefix + "the pause ended; no more lent past the budget loans=12\n")
        self.assertEqual((current.protected_small, current.loan_events, current.peak_lent_mb,
                          current.max_loans, current.lending_ended, current.repaid_count),
                         (4, 1, 384, 12, 1, 0))
        old = self.parse(prefix + "protected_small_categories=0 lending up to 128 MB\n"
                         + prefix + "lent budget back")
        self.assertEqual((old.protected_small, old.peak_lent_mb, old.repaid_count), (0, 128, 1))
        self.assertIsNone(self.parse("").protected_small)

    def test_ab_requires_measured_threads_and_frames(self):
        a, b = self.parse(""), self.parse("")
        a.name, b.name = "run_ab-thin-8", "run_ab-thin-6"
        a.threads, b.threads = 8, 6
        self.assertIn("no active", comparison_issue(a,b))
        a.fps_list, b.fps_list = [30], [31]
        self.assertIsNone(comparison_issue(a,b))
        for b.threads in (8, None):
            self.assertIn("expected 6", comparison_issue(a,b))

    def parse(self, log):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            (path / "play.log.err").write_text(log, encoding="utf-8")
            return analyze_run(path)

    def test_wait_is_not_gpu_duration(self):
        line = ("30 fps, 33 ms/frame (4 ms preparing: copies; 0.0 ms waiting for the GPU; "
                "work of ours queued 98% of the time), 5000 draws/frame; "
                "dropped per frame: 0 without a host pipeline\n")
        st = self.parse(line)
        self.assertEqual(st.gpu_wait_ms, [0.0])
        self.assertEqual(st.queued_pct, [98])
        self.assertIsNone(avg(st.gpu_ms_list))
        old = self.parse(line.replace("waiting for", "on"))
        self.assertEqual(old.gpu_ms_list, [0])
        self.assertFalse(old.gpu_wait_ms)
        self.assertFalse(self.parse(line.replace("5000 draws", "10 draws") * 12 + line).softlock_suspected())

    def test_empty_and_ansi(self):
        self.assertFalse(self.parse("").shown)
        st = self.parse("timestamp  \x1b[33mWARN\x1b[0m module: example\n"
                        "larp_gpu::hitch: long frame: 120 ms (usual 30); nothing to run for 42 ms")
        self.assertEqual((st.warn_count, st.hitches, st.idle_ms), (1, [120], [42]))
        self.assertFalse(st.active_hitches)

    def test_reference_run(self):
        path = Path(__file__).parent / "runs" / "2026-12-16_020540_4.7.3"
        if not path.is_dir():
            self.skipTest("local reference run unavailable")
        st = analyze_run(path)
        self.assertEqual((st.threads, st.gameplay_samples, len(st.fg), len(st.shown)), (8, 212, 220, 216))
        self.assertEqual((st.intervals, st.early, st.late, st.title_late, st.fg_lost), (66744, 2017, 1198, 15, 0))
        self.assertEqual((len(st.hitches), sum(t >= 100 for t in st.hitches)), (18, 7))
        self.assertEqual((st.warn_count, st.error_count), (19, 0))
        self.assertAlmostEqual(avg(st.fps_list), 30.94, places=2)


if __name__ == "__main__":
    unittest.main()
