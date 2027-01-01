import json
import stat
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "deploy"))
import panel


class PanelTest(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.folder = Path(root.name)
        self.file = self.folder / "status.json"
        self.now = 1_800_000_000
        self.data = dict(schema_version=1, authorized_peers=3, envelope_count=1000,
                         blob_count=21, total_bytes=128, quota_bytes=1024)

    def sample(self, **extras):
        panel.collect(json.dumps({**self.data, **extras}), self.folder, self.now)

    def test_minimal_snapshot_and_replacement(self):
        self.sample(label="private", peer="private", observed_at=0, ticket="private")
        self.assertEqual(json.loads(self.file.read_text()), {**self.data, "observed_at": self.now})
        self.assertEqual(stat.S_IMODE(self.file.stat().st_mode), 0o640)
        with self.file.open() as old:
            self.sample(total_bytes=256)
            self.assertEqual(json.load(old)["total_bytes"], 128)
            self.assertEqual(json.loads(self.file.read_text())["total_bytes"], 256)
        self.assertEqual(list(self.folder.iterdir()), [self.file])

    def test_failed_collection_preserves_previous_reading(self):
        self.sample()
        original = self.file.read_bytes()
        for invalid in (dict(schema_version=2), dict(total_bytes=True), dict(quota_bytes=-1),
                        dict(blob_count="private"), dict(envelope_count=2**64)):
            with self.assertRaises(ValueError):
                self.sample(**invalid)
        for invalid in (b"", b"{", bytes(4097)):
            with self.assertRaises(ValueError):
                panel.collect(invalid, self.folder, self.now)
        self.assertEqual(original, self.file.read_bytes())

    def test_stale_clock_skew_and_full_storage(self):
        self.sample(total_bytes=1024)
        self.assertEqual(panel.reading(self.folder, self.now)[0], "Quota reached")
        self.assertEqual(panel.reading(self.folder, self.now - 1), ("No reading", None))
        state, old = panel.reading(self.folder, self.now + panel.MAX_AGE)
        self.assertEqual(state, "Reading overdue")
        self.assertEqual(old["observed_at"], self.now)
        self.file.write_text('{"schema_version":2}')
        self.assertEqual(panel.reading(self.folder, self.now), ("No reading", None))

    def test_dashboard_is_offline_and_redacts_hidden_counts(self):
        self.sample(authorized_peers=379, blob_count=8012)
        state = panel.reading(self.folder, self.now)
        page = panel.dashboard(*state)
        self.assertIn(">379</strong>", page)
        self.assertIn("8,012", page)
        self.assertIn("12.50%", page)
        self.assertNotIn("@@", page)
        self.assertNotIn("https:", page)
        private = panel.dashboard(*state, counts=False)
        self.assertNotIn("8,012", private)
        self.assertNotIn(">379</strong>", private)
        self.assertIn("No reading", panel.dashboard("No reading", None))
        self.assertIn("Reading overdue", panel.dashboard(*panel.reading(self.folder, self.now + 900)))
        self.sample(total_bytes=17, quota_bytes=0)
        self.assertIn("Quota reached", panel.dashboard(*panel.reading(self.folder, self.now)))

    def test_frames(self):
        self.assertEqual(panel.reading(self.folder, self.now), ("No reading", None))
        self.sample()
        self.assertEqual(panel.reading(self.folder, self.now)[0], "Storage snapshot")
        for used, quota in ((0, 0), (0, 32), (33, 32), (2**64-1, 2**64-1)):
            self.sample(total_bytes=used, quota_bytes=quota)
            for sample in (panel.reading(self.folder, self.now), ("No reading", None)):
                light = panel.render(*sample)
                dark = panel.render(*sample, dark=True)
                self.assertEqual(light.size, (400, 300))
                self.assertEqual(light.mode, "1")
                self.assertEqual(light.getextrema(), (0, 255))
                self.assertTrue(all(a ^ b == 255 for a, b in zip(light.tobytes(), dark.tobytes())))
                if sample[1] is not None:
                    hidden = panel.render(*sample, counts=False)
                    self.assertNotEqual(hidden.tobytes(), light.tobytes())
