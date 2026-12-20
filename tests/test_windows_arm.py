# SPDX-License-Identifier: MPL-2.0
import ctypes
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch, Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'launcher'))
from hunter_launcher import app, windows_arm


class HostDetection(unittest.TestCase):
    def tearDown(self):
        windows_arm.is_arm_windows.cache_clear()

    def verify_host(self, machine, succeeded=True):
        kernel = Mock()

        def query(_handle, process, native):
            process._obj.value = 0x8664
            native._obj.value = machine
            return succeeded

        kernel.IsWow64Process2.side_effect = query
        windows_arm.is_arm_windows.cache_clear()
        with patch.object(ctypes, 'WinDLL', return_value=kernel):
            return windows_arm.is_arm_windows()

    @unittest.skipUnless(sys.platform == 'win32', 'Windows launcher')
    def test_detects_arm64_host_under_x64_emulation(self):
        self.assertTrue(self.verify_host(0xAA64))

    @unittest.skipUnless(sys.platform == 'win32', 'Windows launcher')
    def test_intel_amd_and_failed_query_stay_in_appcontainer(self):
        self.assertFalse(self.verify_host(0x8664))
        self.assertFalse(self.verify_host(0xAA64, succeeded=False))

    @unittest.skipUnless(sys.platform == 'win32', 'Windows launcher')
    def test_missing_older_windows_api_stays_in_appcontainer(self):
        with patch.object(ctypes, 'WinDLL', return_value=object()):
            self.assertFalse(windows_arm.is_arm_windows())


class LaunchSelection(unittest.TestCase):
    def test_only_arm_package_on_arm_host_uses_compatibility(self):
        for package in (False, True):
            for host in (False, True):
                with self.subTest(package=package, host=host), \
                        patch.object(windows_arm, 'ARM_PACKAGE', package), \
                        patch.object(windows_arm, 'is_arm_windows', return_value=host):
                    self.assertEqual(windows_arm.enabled(), package and host)

    @unittest.skipUnless(sys.platform == 'win32', 'AppContainer requires Windows')
    def test_standard_package_never_retries_outside_container_on_arm(self):
        with patch.object(windows_arm, 'ARM_PACKAGE', False), \
                patch.object(windows_arm, 'is_arm_windows', return_value=True), \
                patch.object(windows_arm, 'launch') as launch, \
                patch('hunter_launcher.isolation.Container') as container:
            container.return_value.probe.side_effect = RuntimeError('probe failed')
            with self.assertRaisesRegex(RuntimeError, 'probe failed'):
                app.launch_game(Mock(), Path('touchHLE.exe'), [], 5)
            container.return_value.launch.assert_not_called()
            container.return_value.close.assert_called_once()
            launch.assert_not_called()

    @patch.object(windows_arm, 'ARM_PACKAGE', True)
    def test_arm_uses_separate_profile_unless_specified(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            with patch.dict(app.os.environ, LOCALAPPDATA=str(root)), \
                    patch.object(windows_arm, 'is_arm_windows', return_value=True), \
                    patch.object(app, 'gui') as gui:
                app.main([])
                self.assertEqual(gui.call_args.args[0].root, root / 'HunterIslandPreservation-Arm')
                custom = root / 'custom'
                app.main(['--data-root', str(custom)])
                self.assertEqual(gui.call_args.args[0].root, custom)

    @unittest.skipUnless(sys.platform == 'win32', 'AppContainer requires Windows')
    @patch.object(windows_arm, 'ARM_PACKAGE', True)
    def test_arm_play_keeps_launcher_settings_and_skips_container(self):
        with tempfile.TemporaryDirectory() as directory:
            store = app.Store(directory)
            release = Path(directory) / 'package'
            executable = store.run / 'touchHLE.exe'
            app.atomic_json(store.config, {'language': 'de', 'mods': {'--zalibas-expansion': True}})
            with patch.object(store, 'stage_runtime', return_value=executable), \
                    patch.object(store, 'backup') as backup, \
                    patch.object(windows_arm, 'is_arm_windows', return_value=True), \
                    patch.object(windows_arm, 'launch', return_value={'exit_code': 0}) as launch, \
                    patch('hunter_launcher.isolation.Container') as container:
                self.assertEqual(app.play(store, release, timeout=5), {'exit_code': 0})
                args = launch.call_args.args[2]
                self.assertIn('--preferred-languages=de', args)
                self.assertIn('--zalibas-expansion', args)
                self.assertEqual(launch.call_args.kwargs['timeout'], 5)
                self.assertEqual(backup.call_count, 2)
                container.assert_not_called()


if __name__ == '__main__':
    unittest.main()
