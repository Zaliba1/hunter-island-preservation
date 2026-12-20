# SPDX-License-Identifier: MPL-2.0
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'launcher'))
from hunter_launcher import diagnostics, ipa, save_archive
from hunter_launcher.app import EXPANSION, EXTRA_ARENA, HARDMODE, ROGUELIKE, TEST_PROFILES
from hunter_launcher.storage import Store, atomic_json
from test_launcher import make_ipa


class SaveProfiles(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.store = Store(self.root / 'profile')
        self.variants = [dict(mods={EXPANSION: expansion, **({mode: True} if mode else {})},
                              device='iphone', language='de', output_filter='fsr', fullscreen=True)
                         for expansion in (False, True) for mode in (None, ROGUELIKE, *TEST_PROFILES)]
        self.payload = {}
        fixtures = os.environ.get('HI_SAVE_TEST_ROOT')
        for index, variant in enumerate(self.variants):
            bundle = self.store.bundle_for(variant)
            slot = bundle / 'Documents/saves4/sv_7'
            slot.parent.mkdir(parents=True)
            data = bytes([index + 1])
            if fixtures:
                data = sorted(Path(fixtures).glob('*/Documents/saves*/sv_*'))[index].read_bytes()
            slot.write_bytes(data)
            (bundle / 'profile-tag').write_text(bundle.name)
            self.payload[bundle.name] = data
        self.assertEqual(len(self.payload), 10)

    def test_all_profile_pairs_use_visible_selection_and_leave_disk_settings_unchanged(self):
        self.store.logs.mkdir()
        target = self.root / 'report.zip'
        for old in self.variants:
            atomic_json(self.store.config, old)
            before = self.store.config.read_bytes()
            atomic_json(self.store.logs / 'last-selection.json', diagnostics.describe(old))
            for chosen in self.variants:
                bundle = self.store.bundle_for(chosen)
                with self.subTest(previous=self.store.bundle.name, visible=bundle.name):
                    diagnostics.export(self.store, target, True, selection=chosen)
                    with zipfile.ZipFile(target) as archive:
                        report = json.loads(archive.read('diagnostics/report.json'))
                        self.assertEqual(report['profile'], bundle.name)
                        self.assertEqual(report['last_started']['profile'], self.store.bundle.name)
                        self.assertEqual(json.loads(archive.read('manifest.json'))['profile'], bundle.name)
                        self.assertEqual(archive.read('guest-data/profile-tag').decode(), bundle.name)
                        self.assertEqual(archive.read('guest-data/Documents/saves4/sv_7'), self.payload[bundle.name])
                        self.assertEqual(EXTRA_ARENA in report['active_mods'], chosen['mods'][EXPANSION])
                        self.assertEqual(HARDMODE in report['active_mods'], chosen['mods'].get(ROGUELIKE, False))
                        self.assertTrue(report['fullscreen'])
                        self.assertEqual('fsr', report['output_filter'])
                    self.assertEqual(self.store.config.read_bytes(), before)
                    target.unlink()

    def test_gui_confirmation_and_zip_use_unstarted_profile_changes(self):
        import tkinter as tk
        from hunter_launcher.app import gui
        from hunter_launcher.language import message
        for variant, checkbox in ((1, 'roguelike'), (7, 'full'), (8, 'level1'), (9, 'triple')):
            with self.subTest(checkbox=checkbox):
                atomic_json(self.store.config, self.variants[5 if variant >= 5 else 0])
                previous = self.store.config.read_bytes()
                selected = self.store.bundle_for(self.variants[variant])
                target = self.root / (checkbox + '.zip')
                root = tk.Tk()
                root.withdraw()
                errors = []
                def controls(widget):
                    for child in widget.winfo_children():
                        yield child
                        yield from controls(child)
                def error(*args, **kwargs):
                    errors.append(str(args))
                    root.quit()
                def exercise():
                    widgets = {w.winfo_name(): w for w in controls(root)}
                    widgets[checkbox].invoke()
                    widgets['include_save'].invoke()
                    widgets['export'].invoke()  # cancel review
                    if picker.called or target.exists():
                        error('Cancel did not stop the export')
                        return
                    widgets['export'].invoke()
                root.report_callback_exception = error
                try:
                    with mock.patch('tkinter.Tk', return_value=root), \
                         mock.patch('tkinter.messagebox.askyesno', side_effect=[False, True]) as confirm, \
                         mock.patch('tkinter.filedialog.asksaveasfilename', return_value=str(target)) as picker, \
                         mock.patch('tkinter.messagebox.showerror', side_effect=error), \
                         mock.patch('tkinter.messagebox.showinfo', side_effect=lambda *a, **k: root.quit()):
                        root.after(0, exercise)
                        watchdog = root.after(10000, error, 'Export timed out')
                        gui(self.store, self.root)
                        root.after_cancel(watchdog)
                finally:
                    root.destroy()
                self.assertEqual(errors, [])
                self.assertEqual(2, confirm.call_count)
                for call in confirm.call_args_list:
                    self.assertIn(message('de', checkbox), call.args[1])
                    if variant >= 5:
                        self.assertIn(message('de', 'expansion'), call.args[1])
                picker.assert_called_once()
                with zipfile.ZipFile(target) as archive:
                    self.assertEqual(json.loads(archive.read('manifest.json'))['profile'], selected.name)
                    self.assertEqual(archive.read('guest-data/Documents/saves4/sv_7'), self.payload[selected.name])
                self.assertEqual(previous, self.store.config.read_bytes())

    def test_effective_flags_from_engine_do_not_change_next_export_or_expose_raw_options(self):
        previous = dict(mods={EXPANSION: True})
        applied = diagnostics.describe(previous)
        applied['active_mods'].append(HARDMODE)
        applied['active_mods'].append('--hunter-gravestone-codes')
        applied['scale'] = 2
        applied['private'] = 'unrelated-name'
        self.store.logs.mkdir()
        log = self.store.logs / 'game.log'
        log.write_text('HUNTER_LAUNCH_SETTINGS '+json.dumps(applied)+'\nApp bundle info:\n')
        last = diagnostics.last_launch(self.store, previous)
        self.assertIn(HARDMODE, last['active_mods'])
        self.assertNotIn(HARDMODE, last['selected_mods'])
        self.assertNotIn('private', last)
        cached = self.store.logs / 'last-selection.json'
        atomic_json(cached, last)
        report = self.root / 'last.zip'
        diagnostics.export(self.store, report, selection={'mods': {}})
        with zipfile.ZipFile(report) as z:
            result = json.loads(z.read('report.json'))
            self.assertNotIn(HARDMODE, result['active_mods'])
            self.assertEqual(last, result['last_started'])
        for invalid in [dict(applied, active_mods=['--bad']), dict(applied, active_mods=[]),
                        dict(applied, scale='unrelated-name'), {'invalid': [0]}]:
            log.write_text('HUNTER_LAUNCH_SETTINGS '+json.dumps(invalid))
            self.assertEqual(diagnostics.last_launch(self.store, previous), diagnostics.describe(previous))
            atomic_json(cached, invalid)
            self.assertIsNone(diagnostics._read_previous(cached))

    def test_missing_and_empty_checkpoint_fail_without_fallback(self):
        other = Store(self.root / 'unused')
        bundle = other.bundle_for(self.variants[-1])
        target = self.root / 'empty.zip'
        for kind in ('absent', 'settings', 'empty'):
            if kind == 'settings':
                bundle.mkdir(parents=True)
                (bundle / '.campaign-origin-v1').write_text('new')
            if kind == 'empty':
                (bundle / 'Documents/saves0').mkdir(parents=True)
                (bundle / 'Documents/saves0/sv_1').touch()
            with self.assertRaises(ValueError):
                diagnostics.export(other, target, True, selection=self.variants[-1])
            self.assertFalse(target.exists())
            self.assertFalse(other.config.exists())
            self.assertEqual(bundle.exists(), kind != 'absent')
        diagnostics.export(other, target, selection=self.variants[-1])
        with zipfile.ZipFile(target) as archive:
            self.assertEqual(set(archive.namelist()), {'report.json', 'panic.txt'})

    def test_checkpoint_indices_and_filename_bytes_match_android(self):
        highest = str(2**64 - 1)
        for field in ('slot', 'checkpoint'):
            for value, expected in [(highest, True), (str(2**64), False), ('0'*50 + '1', True)]:
                slot, checkpoint = (value, '3') if field == 'slot' else ('4', value)
                name = f'guest-data/Documents/saves{slot}/sv_{checkpoint}'
                self.assertEqual(save_archive.has_checkpoint({name: self.store.bundle / 'Documents/saves4/sv_7'}), expected)
        invalid = self.store.bundle / 'Documents/saves4' / ('sv_' + str(2**64))
        invalid.write_bytes(self.payload[self.store.bundle.name])
        target = self.root / 'rejected.zip'
        with self.assertRaises(ValueError):
            diagnostics.export(self.store, target, True)
        self.assertFalse(target.exists())
        with zipfile.ZipFile(self.store.backup()) as archive:
            self.assertEqual(json.loads(archive.read('manifest.json'))['kind'], 'private-profile-recovery')
        save_archive.safe_name('guest-data/' + '森'*85)
        with self.assertRaises(ValueError):
            save_archive.safe_name('guest-data/' + '森'*86)

    def test_per_profile_rotation_identical_and_damaged_archives(self):
        old = self.store.backups / 'legacy.zip'
        old.parent.mkdir()
        old.write_bytes(b'old')
        retained = self.store.backup()
        self.assertEqual(self.store.backup(), retained)
        for selection in self.variants[1:]:
            atomic_json(self.store.config, selection)
            backup = self.store.backup()
            self.assertEqual(backup.parent.name, self.store.bundle.name)
            self.assertEqual(self.store.backup(), backup)
        backup.write_bytes(b'corrupt')
        self.assertNotEqual(backup, self.store.backup())
        manual = backup.parent / '00000000T000000000000-manual01.zip'
        manual.write_bytes(b'keep')
        for i in range(24):
            (self.store.bundle / 'profile-tag').write_text(str(i))
            self.store.backup()
        self.assertEqual(len(list(backup.parent.glob('*.zip'))), 21)
        self.assertEqual(manual.read_bytes(), b'keep')
        self.assertTrue(retained.is_file())
        self.assertEqual(old.read_bytes(), b'old')

    def test_rotation_after_clock_correction_and_restart(self):
        first = self.store.backup()
        # Unnumbered backup left behind by a clock that ran ahead.
        fast = first.rename(first.with_name('20990101T000000000000-01234567.zip'))
        self.assertEqual(self.store.backup(), fast)
        history = []
        for i in range(22):
            (self.store.bundle / 'profile-tag').write_text(str(i))
            created = self.store.backup()
            history.append(created)
            self.assertEqual(Store(self.store.root).backup(), created)
        self.assertFalse(fast.exists())
        self.assertEqual(set(fast.parent.glob('*.zip')), set(history[-20:]))
        for i, path in enumerate(history[-20:], 2):
            with zipfile.ZipFile(path) as archive:
                self.assertEqual(archive.read('guest-data/profile-tag'), str(i).encode())

    def test_archive_limits_and_failed_readback_publish_nothing(self):
        target = self.root / 'failed.zip'
        for limit, value in (('MAX_ENTRIES', 4), ('MAX_FILE', 1), ('MAX_TOTAL', 1), ('MAX_MANIFEST', 16)):
            with mock.patch.object(save_archive, limit, value), self.assertRaises(ValueError):
                diagnostics.export(self.store, target, True)
            self.assertFalse(target.exists())
        with mock.patch.object(save_archive, 'verify', side_effect=OSError), self.assertRaises(OSError):
            diagnostics.export(self.store, target, True)
        self.assertFalse(target.exists())
        self.assertFalse(list(self.root.glob('*.partial')))

    def test_equal_length_and_timestamp_do_not_hide_a_different_checkpoint(self):
        backup = self.store.backup()
        with mock.patch.object(zipfile.ZipFile, 'writestr', side_effect=AssertionError):
            self.assertEqual(self.store.backup(), backup)
        path = self.store.bundle / 'Documents/saves4/sv_7'
        before = path.stat()
        data = path.read_bytes()
        path.write_bytes(bytes([data[0] ^ 1]) + data[1:])
        os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))
        after = self.store.backup()
        self.assertNotEqual(backup, after)
        with zipfile.ZipFile(backup) as z:
            self.assertEqual(z.read('guest-data/Documents/saves4/sv_7'), data)
        with zipfile.ZipFile(after) as z:
            self.assertEqual(z.read('guest-data/Documents/saves4/sv_7'), path.read_bytes())

    def test_warm_launch_checks_both_sides_and_rechecks_any_repair(self):
        source = make_ipa(self.root / 'valid.ipa')
        self.store.import_ipa(source)
        release = self.root / 'release'
        runtime = release / 'runtime'
        runtime.mkdir(parents=True)
        files = {}
        engine_name = getattr(self.store, 'runtime_name', 'touchHLE.exe')
        names = [engine_name, 'touchHLE_default_options.txt']
        if engine_name == 'touchHLE.exe':
            names.append('isolation-probe.exe')
        for name in names:
            p = runtime / name
            p.write_bytes(b'X' * (2 * 1024**2) if name == engine_name else name.encode())
            files[name] = dict(sha256=ipa.digest(p), bytes=p.stat().st_size)
        atomic_json(release / 'runtime-manifest.json', dict(files=files))
        engine = self.store.stage_runtime(release)
        game = self.store.game_path()
        local = self.store.run / 'HunterIsland.ipa'
        with mock.patch.object(ipa, 'digest', wraps=ipa.digest) as checked:
            self.assertEqual(self.store.stage_runtime(release), engine)
        self.assertCountEqual([c.args[0] for c in checked.call_args_list],
                              [game, local] + [folder / name for folder in (runtime, self.store.run) for name in files])
        engine.write_bytes(b'bad')
        local.write_bytes(b'wrong')
        with mock.patch('hunter_launcher.storage.shutil.copyfile', side_effect=lambda src, dest: dest.write_bytes(b'x')):
            with self.assertRaises(ValueError):
                self.store.stage_runtime(release)
        self.assertEqual(engine.read_bytes(), b'bad')
        self.assertFalse(list(self.store.run.rglob('*.updating')))
        self.store.stage_runtime(release)
        self.assertEqual(ipa.digest(engine), files[engine.name]['sha256'])
        self.assertEqual(ipa.digest(local), ipa.digest(game))
        (runtime / engine.name).write_bytes(b'corrupt')
        with self.assertRaises(ValueError):
            self.store.stage_runtime(release)
        self.assertEqual(ipa.digest(engine), files[engine.name]['sha256'])
        self.assertEqual((self.store.bundle / 'Documents/saves4/sv_7').read_bytes(), self.payload[ipa.BUNDLE])

    def test_repair_ipa_preserves_damaged_copy_and_checkpoints_even_on_interruption(self):
        source = make_ipa(self.root / 'clean.ipa')
        self.store.import_ipa(source)
        dest = self.store.game_path()
        pristine = dest.read_bytes()
        self.store.import_ipa(source)
        self.assertFalse(list(dest.parent.glob('*.damaged')))
        dest.write_bytes(b'broken')
        with self.assertRaises(ValueError):
            self.store.game_path()
        with mock.patch('hunter_launcher.storage.os.replace', side_effect=OSError), self.assertRaises(OSError):
            self.store.import_ipa(source)
        self.assertEqual(dest.read_bytes(), b'broken')
        self.store.import_ipa(source)
        self.assertEqual(self.store.game_path().read_bytes(), pristine)
        self.assertIn(b'broken', [p.read_bytes() for p in dest.parent.glob('*.damaged')])
        self.assertEqual((self.store.bundle / 'Documents/saves4/sv_7').read_bytes(), self.payload[ipa.BUNDLE])
        self.assertFalse(list(dest.parent.glob('*.importing')))
