"""Offline tests for the appliance controller. Do not change host networking."""
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "deploy"))
import commission


class CommissionTest(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.screen = Path(root.name) / "setup.svg"

    @patch.object(commission, "command")
    def test_connected_home_does_not_open_a_wifi_setup_window(self, command):
        command.return_value = "wpa_state=COMPLETED\nip_address=192.168.0.3"
        self.assertEqual(commission.provision("wlan0", self.screen, "heim"), "192.168.0.3")
        command.assert_called_once_with("wpa_cli", "-i", "wlan0", "status")
        self.assertFalse(self.screen.exists())

    @patch.object(commission, "command")
    def test_saved_network_never_replaced(self, command):
        command.side_effect = ["wpa_state=SCANNING", "network id\n0"]
        with self.assertRaisesRegex(RuntimeError, "Saved network"):
            commission.provision("wlan0", self.screen, "heim")
        self.assertEqual(command.call_count, 2)

    @patch.object(Path, "read_text", return_value="02:00:00:00:00:01")
    @patch.object(commission, "command")
    def test_expired_wifi_code_is_removed_and_listener_stops(self, command, _mac):
        command.side_effect = ["wpa_state=DISCONNECTED", "network id", "7", "DPP:K:test;;",
                               "<svg/>", "OK", "OK", "OK", "OK"]
        with self.assertRaises(TimeoutError):
            commission.provision("wlan0", self.screen, "heim", timeout=0)
        self.assertFalse(self.screen.exists())
        self.assertEqual(command.call_args_list[-2].args[3:], ("dpp_stop_listen",))
        self.assertEqual(command.call_args_list[-1].args[3:], ("dpp_bootstrap_remove", "7"))
        self.assertEqual(command.call_args_list[4].kwargs["data"], "DPP:K:test;;")

    @patch.object(commission, "provision", return_value="192.168.0.3")
    @patch.object(commission, "command", return_value="<svg/>")
    def test_success_clears_owner_frame_and_restart_does_not_reopen(self, command, provision):
        def confirmed(_):
            if not self.screen.exists():
                return False
            self.assertEqual(stat.S_IMODE(self.screen.stat().st_mode), 0o600)
            return True

        with patch.object(sys, "argv", ["commission", "--screen", str(self.screen)]):
            with patch.object(commission, "claimed", side_effect=confirmed):
                commission.main()
            self.assertFalse(self.screen.exists())
            self.screen.write_text("stale")
            with patch.object(commission, "claimed", return_value=True):
                commission.main()
            self.assertFalse(self.screen.exists())
            command.assert_called_once()
            provision.assert_called_once()


if __name__ == "__main__":
    unittest.main()
