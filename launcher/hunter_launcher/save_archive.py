# SPDX-License-Identifier: MPL-2.0
"""Portable, bounded Hunter Island saves. Never import or unpack a guest file here."""
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import uuid
import zipfile
import zlib

from . import VERSION, ipa
from .language import LauncherInputError, LauncherRuntimeError

MAX_ENTRIES = 10_000        # includes manifest and diagnostics
MAX_FILE = 128 * 1024**2
MAX_TOTAL = 512 * 1024**2  # ZIP itself and uncompressed payload excluding manifest
MAX_MANIFEST = 1024**2
CHECKPOINT = re.compile(r'guest-data/Documents/saves([0-9]+)/sv_([0-9]+)')
SCHEMA = 'hunter-game-save-debug-v1'


def safe_name(name):
    path = ipa.safe_name(name)
    if name.lower().endswith('.ipa') or not name.startswith(('guest-data/', 'diagnostics/')):
        raise LauncherInputError('unsafe_archive')
    for part in path.parts:
        stem = part.split('.', 1)[0].upper()
        if (len(part.encode('utf-8')) > 255 or part.endswith((' ', '.'))
                or re.fullmatch(r'CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]', stem)
                or re.search(r'[\x00-\x1f<>"|?*]', part)):
            raise LauncherInputError('unsafe_archive')
    return name


def snapshot(bundle):
    from .storage import clean_tree
    clean_tree(bundle)
    files = {}
    seen = set()
    for path in sorted(bundle.rglob('*')):
        if path.is_dir():
            continue
        name = safe_name('guest-data/' + path.relative_to(bundle).as_posix())
        if not path.is_file() or name.lower() in seen:
            raise LauncherInputError('unsafe_archive')
        seen.add(name.lower())
        files[name] = path
        if len(files) >= MAX_ENTRIES:
            raise LauncherInputError('export_size')
    return files


def has_checkpoint(files):
    found = False
    for name, path in files.items():
        match = CHECKPOINT.fullmatch(name)
        if not match:
            continue
        # The slot and checkpoint are independent unsigned 64-bit indices in
        # the native reader. Keep damaged profiles available for private recovery.
        if (any(int(index) >= 1 << 64 for index in match.groups())
                or not 0 < path.stat().st_size <= 64 * 1024**2):
            return False
        found = True
    return found


def require_checkpoint(bundle):
    if not has_checkpoint(snapshot(bundle)):
        raise LauncherInputError('missing_checkpoint')


def verify(path, profile, expected=None, *, current=None):
    """Read back the manifest and stream every entry through ZIP CRC and SHA-256."""
    if path.stat().st_size > MAX_TOTAL:
        raise LauncherInputError('export_size')
    with zipfile.ZipFile(path) as archive:
        if len(archive.infolist()) > MAX_ENTRIES or archive.getinfo('manifest.json').file_size > MAX_MANIFEST:
            raise LauncherInputError('export_size')
        meta = json.loads(archive.read('manifest.json'))
        records = meta['files']
        if (meta['schema'] != SCHEMA or meta['bundle'] != ipa.BUNDLE
                or meta['profile'] != profile or meta['emulator_savestate'] is not False
                or (expected is not None and records != expected)
                or len(records) + 1 != len(archive.infolist())
                or set(records) | {'manifest.json'} != set(archive.namelist())
                or set(meta['save_files']) != {n for n in records if n.startswith('guest-data/')}):
            raise LauncherRuntimeError('save_changed')
        total = 0
        if current is not None and set(records) != set(current):
            return None
        for name, record in records.items():
            n = archive.getinfo(safe_name(name)).file_size
            total += n
            if n > MAX_FILE or total > MAX_TOTAL or n != record['bytes']:
                raise LauncherInputError('export_size')
            if current is not None:
                before = current[name].stat()
                if (before.st_size, before.st_mtime_ns) != (n, record['mtime_ns']):
                    return None
                if ipa.digest(current[name]) != record['sha256']:
                    return None
                after = current[name].stat()
                if (after.st_size, after.st_mtime_ns) != (n, record['mtime_ns']):
                    return None
            with archive.open(name) as stream:
                sha = hashlib.sha256()
                for chunk in iter(lambda: stream.read(1024 * 1024), b''):
                    sha.update(chunk)
            if sha.hexdigest() != record['sha256']:
                raise LauncherRuntimeError('save_changed')
        return records


def write(target, bundle, diagnostics=None, *, private=False, previous=None):
    """Publish only a fully verified archive. Incomplete private recovery copies stay local."""
    files = snapshot(bundle)
    if private and not files:
        return None
    playable = has_checkpoint(files)
    if not playable and not private:
        raise LauncherInputError('missing_checkpoint')
    diagnostics = diagnostics or {}
    if len(files) + len(diagnostics) + 1 > MAX_ENTRIES:
        raise LauncherInputError('export_size')
    if private and not diagnostics and previous is not None:
        try:
            # Compare the live bytes with a fully verified archive before spending
            # time recompressing an identical profile. Timestamps alone cannot prove this.
            if verify(previous, bundle.name, current=files) is not None:
                return previous
        except (OSError, KeyError, TypeError, ValueError, RuntimeError, EOFError,
                AttributeError, zipfile.BadZipFile, zlib.error):
            pass  # A damaged or legacy archive cannot replace this new backup.
    temp = target.with_name('.' + uuid.uuid4().hex + '.partial')
    records = {}
    total = 0
    try:
        with zipfile.ZipFile(temp, 'x', zipfile.ZIP_DEFLATED) as archive:
            for name, data in diagnostics.items():
                total += len(data)
                if len(data) > MAX_FILE or total > MAX_TOTAL:
                    raise LauncherInputError('export_size')
                archive.writestr(safe_name(name), data)
                records[name] = dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
            for name, path in files.items():
                before = path.stat()
                if (before.st_size > MAX_FILE or total + before.st_size > MAX_TOTAL
                        or not 0 <= before.st_mtime_ns <= 2**63 - 1):
                    raise LauncherInputError('export_size')
                size, sha = 0, hashlib.sha256()
                with path.open('rb') as source, archive.open(name, 'w') as dest:
                    for chunk in iter(lambda: source.read(1024 * 1024), b''):
                        size += len(chunk)
                        if size > before.st_size:
                            raise LauncherRuntimeError('save_changed')
                        sha.update(chunk)
                        dest.write(chunk)
                after = path.stat()
                if size != before.st_size or (size, before.st_mtime_ns) != (after.st_size, after.st_mtime_ns):
                    raise LauncherRuntimeError('save_changed')
                total += size
                records[name] = dict(bytes=size, sha256=sha.hexdigest(), mtime_ns=after.st_mtime_ns)
            manifest = dict(schema=SCHEMA, bundle=ipa.BUNDLE, profile=bundle.name,
                            kind='game-save-and-diagnostics' if playable else 'private-profile-recovery',
                            emulator_savestate=False, producer='Hunter Island Desktop ' + VERSION,
                            created_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                            files=records, save_files=list(files))
            raw = json.dumps(manifest, separators=(',', ':'), ensure_ascii=False).encode('utf-8')
            if len(raw) > MAX_MANIFEST:
                raise LauncherInputError('export_size')
            archive.writestr('manifest.json', raw)
        verify(temp, bundle.name, records)
        publish(temp, target)
        return target
    finally:
        temp.unlink(missing_ok=True)


def publish(temp, target):
    try:
        if os.name == 'nt':
            temp.rename(target)  # Windows rename fails if the destination appeared.
        else:
            os.link(temp, target)
    except FileExistsError as error:
        raise LauncherInputError('choose_new_export') from error
