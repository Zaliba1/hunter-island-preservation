"""User data is outside the program. Nothing discovers or imports existing saves."""
from contextlib import contextmanager
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import datetime
import json
import os
import re
import shutil
import stat
import sys
import uuid
from . import ipa
from .language import LauncherInputError, LauncherRuntimeError
from .profiles import selected_test_directory

def atomic_json(path, value):
    temp = path.with_name(path.name + '.' + uuid.uuid4().hex + '.tmp')
    try:
        temp.write_text(json.dumps(value, indent=2, ensure_ascii=False), encoding='utf-8')
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)

def clean_tree(root):
    root = Path(root)
    if not root.exists():
        return
    for p in [root, *root.rglob('*')]:
        if p.is_symlink() or getattr(p.lstat(), 'st_file_attributes', 0) & 0x400:
            raise ValueError('Links and junctions are not supported in profiles')

def _stage_checked(worker, source, target, expected, error_key):
    """Hash both copies, overlapping large reads. Recheck a repair before publishing it."""
    if not source.is_file():
        raise LauncherInputError(error_key)
    exists = target.is_file()
    check = None
    if exists and source.stat().st_size >= 2 * 1024**2:
        check = worker.submit(ipa.digest, target)
    if ipa.digest(source) != expected:
        raise LauncherInputError(error_key)
    if exists and (check.result() if check else ipa.digest(target)) == expected:
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    temp = target.with_name('.' + uuid.uuid4().hex + '.updating')
    try:
        shutil.copyfile(source, temp)
        if ipa.digest(temp) != expected:
            raise LauncherInputError(error_key)
        os.replace(temp, target)
    finally:
        temp.unlink(missing_ok=True)


class Store:
    def __init__(self, data_root=None):
        self.runtime_name = 'touchHLE' if sys.platform == 'linux' else 'touchHLE.exe'
        if data_root is None:
            if sys.platform == 'linux':
                data_home = Path(os.environ.get('XDG_DATA_HOME', ''))
                if not data_home.is_absolute():
                    data_home = Path.home() / '.local/share'
                data_root = data_home / 'hunter-island-preservation'
            elif os.name == 'nt' and os.environ.get('LOCALAPPDATA'):
                data_root = Path(os.environ['LOCALAPPDATA']) / 'HunterIslandPreservation'
            else:
                raise RuntimeError('Windows with a local user profile is required')
        self.root = Path(data_root).resolve()
        self.run = self.root / 'profiles/default/run'
        self.logs = self.root / 'logs'
        self.backups = self.root / 'backups'
        self.config = self.root / 'settings.json'
        self.root.mkdir(mode=0o700, parents=True, exist_ok=True)

    @contextmanager
    def lock(self):
        if sys.platform == 'linux':
            import fcntl
            with (self.root / 'session.lock').open('a+b') as stream:
                try:
                    fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError as error:
                    raise LauncherRuntimeError('profile_busy') from error
                yield  # Closing the descriptor releases the lock, including on exceptions.
            return
        import msvcrt
        with (self.root / 'session.lock').open('a+b') as stream:
            if stream.seek(0, 2) == 0:
                stream.write(b'0'); stream.flush()
            stream.seek(0)
            try:
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
            except OSError as error:
                raise LauncherRuntimeError('profile_busy') from error
            try:
                yield
            finally:
                stream.seek(0)
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)

    @property
    def bundle(self):
        return self.bundle_for(self.settings())

    def bundle_for(self, selection):
        name = selected_test_directory(selection) or ipa.BUNDLE
        return self.run / 'touchHLE_sandbox' / name

    def needs_expansion_choice(self, config):
        if config.get('expansion_origin') in ('copy', 'new'):
            return False
        parent = self.run / 'touchHLE_sandbox'
        expansion = parent / (ipa.BUNDLE + '-expansion')
        def saved(folder):
            return any(p.is_file() and p.parent.name[5:].isdigit() and p.name[3:].isdigit()
                       for p in (folder / 'Documents').glob('saves*/sv_*'))
        return not (expansion / '.campaign-origin-v1').exists() and not saved(expansion) and saved(parent / ipa.BUNDLE)

    def require_testing_seed(self):
        selected = selected_test_directory(self.settings())
        if not selected or selected.removesuffix("-expansion") != "pockettrend.hunterisland-test-v1":
            return
        if (self.bundle / 'test-profile.json').is_file():
            return
        suffix = '-expansion' if selected.endswith('-expansion') else ''
        normal = self.run / 'touchHLE_sandbox' / (ipa.BUNDLE + suffix) / 'Documents'
        if suffix and self.settings().get('expansion_origin') == 'copy' and not any(normal.glob('saves*/sv_*')):
            normal = self.run / 'touchHLE_sandbox' / ipa.BUNDLE / 'Documents'
        if not any(p.is_file() and p.name[3:].isdigit() for p in normal.glob('saves*/sv_*')):
            raise LauncherInputError('seed_required')

    def settings(self):
        if not self.config.exists():
            return dict(device='ipad')
        value = json.loads(self.config.read_text(encoding='utf-8'))
        if value.get('device', 'ipad') not in ('ipad', 'iphone'):
            raise ValueError('Invalid display mode')
        return value

    def import_ipa(self, source):
        with self.lock():
            games = self.root / 'games'
            games.mkdir(exist_ok=True)
            clean_tree(games)
            temp = games / (uuid.uuid4().hex + '.importing')
            try:
                if Path(source).stat().st_size > ipa.MAX_ARCHIVE:
                    raise LauncherInputError('ipa_size')
                total=0
                with Path(source).open('rb') as incoming, temp.open('xb') as outgoing:
                    for chunk in iter(lambda:incoming.read(1024*1024),b''):
                        total+=len(chunk)
                        if total>ipa.MAX_ARCHIVE:
                            raise LauncherInputError('ipa_size')
                        outgoing.write(chunk)
                info = ipa.inspect(temp)
                dest = games / (info['sha256'] + '.ipa')
                if dest.exists():
                    old_hash = ipa.digest(dest)
                    if old_hash != info['sha256']:
                        # Keep the original in place until the verified replacement
                        # and a reversible copy of the damaged file are both ready.
                        damaged = games / (dest.name + '.' + uuid.uuid4().hex + '.damaged')
                        shutil.copyfile(dest, damaged)
                        if ipa.digest(damaged) != old_hash:
                            raise LauncherInputError('reimport')
                        os.replace(temp, dest)
                else:
                    os.replace(temp, dest)
                config = self.settings()
                config['game'] = info
                atomic_json(self.config, config)
                return info
            finally:
                temp.unlink(missing_ok=True)

    def _game_source(self):
        info = self.settings().get('game')
        if not info or len(info.get('sha256', '')) != 64 or any(c not in '0123456789abcdef' for c in info['sha256']):
            raise LauncherInputError('need_ipa')
        path = self.root / 'games' / (info['sha256'] + '.ipa')
        return path, info['sha256']

    def game_path(self):
        path, expected = self._game_source()
        if not path.is_file() or ipa.digest(path) != expected:
            raise LauncherInputError('reimport')
        return path

    def stage_runtime(self, release):
        release = Path(release)
        manifest = json.loads((release / 'runtime-manifest.json').read_text())
        self.run.mkdir(parents=True, exist_ok=True)
        clean_tree(self.run)
        required = {self.runtime_name, 'touchHLE_default_options.txt'}
        if sys.platform != 'linux':
            required.add('isolation-probe.exe')
        if not required.issubset(manifest['files']):
            raise LauncherInputError('package_error')
        # Only this explicit release manifest is copied. Never a profile/tree sync.
        runtime = (release / 'runtime').resolve()
        entries = []
        for name, record in manifest['files'].items():
            p = ipa.safe_name(name)
            if p.parts[0] not in required | {'touchHLE_fonts', 'touchHLE_dylibs'}:
                raise LauncherInputError('package_error')
            source = release / 'runtime' / name
            if source.is_symlink() or not source.resolve().is_relative_to(runtime):
                raise LauncherInputError('package_error')
            entries.append((source, self.run.joinpath(*p.parts), record['sha256']))
        with ThreadPoolExecutor(max_workers=1) as worker:
            for source, target, expected in entries:
                _stage_checked(worker, source, target, expected, 'package_error')
                if sys.platform == 'linux' and target.name == self.runtime_name:
                    target.chmod(0o700)
            source, expected = self._game_source()
            _stage_checked(worker, source, self.run / 'HunterIsland.ipa', expected, 'reimport')
        for name in ('temp', 'profile'):
            (self.run / name).mkdir(exist_ok=True)
        return self.run / self.runtime_name

    def backup(self):
        from . import save_archive
        bundle = self.bundle
        if not bundle.is_dir():
            return None
        # Older flat backups have no reliable profile ID. Leave them in place.
        backups = self.backups / bundle.name
        backups.mkdir(parents=True, exist_ok=True)
        clean_tree(backups)
        stamp = datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%f')
        # Retain the real UTC timestamp for display. Only the per-profile sequence
        # determines order, even after clock corrections and launcher restarts.
        history = []
        for item in backups.iterdir():
            match = re.fullmatch(r'[0-9]{8}T[0-9]{12}-(?:s([1-9][0-9]*)-)?[0-9a-f]{8}\.zip', item.name)
            if match and item.is_file():
                # Unnumbered archives retain their prior filename order.
                history.append((int(match[1] or 0), item))
        history.sort()
        number, previous = history[-1] if history else (0, None)
        path = backups / f'{stamp}-s{number + 1}-{uuid.uuid4().hex[:8]}.zip'
        saved = save_archive.write(path, bundle, private=True, previous=previous)
        if saved == path:
            for _, old in history[:-19]:
                old.unlink()
        return saved
