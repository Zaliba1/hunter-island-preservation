"""Explicit local export. Default report contains no saves, IPA, or raw game log."""
from pathlib import Path
import datetime
import uuid
import json
import os
import platform
import re
import zipfile
from .language import LauncherInputError, LauncherRuntimeError
from . import VERSION, ipa
from . import save_archive
from .profiles import selected_test_directory
from .save_archive import require_checkpoint

def redact(text, roots=()):
    for root in sorted((str(p) for p in roots if str(p)), key=len, reverse=True):
        text = re.sub(re.escape(root), '<LOCAL-PATH>', text, flags=re.I)
        text = re.sub(re.escape(root.replace('\\', '\\\\')), '<LOCAL-PATH>', text, flags=re.I)
    text = re.sub(r'(?i)[a-z]:[\\/][^\r\n\"<>]*', '<LOCAL-PATH>', text)
    text = re.sub(r'(?i)(?:/home/|/Users/)[^/\s]+', '<USER-HOME>', text)
    text = re.sub(r'[\w.+-]+@[\w.-]+\.[A-Za-z]{2,}', '<EMAIL>', text)
    text = re.sub(r'\bS-1-(?:\d+-)+\d+\b', '<SID>', text)
    return text

def describe(selection):
    from .app import EXPANSION, EXTRA_ARENA, FILTERS, HARDMODE, ROGUELIKE, graphic_settings, mod_arguments
    from .language import selected_language
    explicit = mod_arguments(selection)
    active = explicit.copy()
    output, hd = graphic_settings(selection)
    for enabled, flag in ((EXPANSION in active, EXTRA_ARENA), (ROGUELIKE in active, HARDMODE),
                          (hd, '--hunter-hd-textures')):
        if enabled and flag not in active:
            active.append(flag)
    integer = bool(selection.get('integer_scaling'))
    return dict(profile=selected_test_directory(selection) or ipa.BUNDLE,
                device=selection.get('device', 'ipad'), language=selected_language(selection),
                selected_mods=explicit, active_mods=active, integer_scaling=integer,
                fullscreen=bool(selection.get('fullscreen')), output_filter=output if output in FILTERS.values() else 'bilinear',
                scale=2 if '--scale-hack=2' in active else 1)


def _applied(selection, fields):
    """Keep only recognized values. A log or damaged cache cannot change the attachment."""
    from .app import FILTERS, MOD_OPTIONS
    flags = fields['active_mods']
    if not isinstance(flags, list) or not set(flags).issubset(dict(MOD_OPTIONS)):
        raise ValueError('Unknown launch flags')
    if len(set(flags)) != len(flags):
        raise ValueError('Duplicate launch flags')
    profile = selected_test_directory({'mods': dict.fromkeys(flags, True)}) or ipa.BUNDLE
    if profile != selection['profile'] or fields['output_filter'] not in FILTERS.values():
        raise ValueError('Unexpected profile or display mode')
    if (type(fields['scale']) is not int or not 1 <= fields['scale'] <= 2**32-1
            or type(fields['fullscreen']) is not bool or type(fields['integer_scaling']) is not bool):
        raise ValueError('Invalid launch settings')
    return {**selection, **{k: fields[k] for k in ('active_mods', 'output_filter', 'scale',
                                                    'fullscreen', 'integer_scaling')}}


def last_launch(store, settings):
    """The launcher knows its selection. The engine also knows options-file overrides."""
    view = describe(settings)
    prefix = b'HUNTER_LAUNCH_SETTINGS '
    try:
        with (store.logs / 'game.log').open('rb') as log:
            for line in log.read(65536).splitlines():
                if line.startswith(prefix) and len(line) < 2048:
                    return _applied(view, json.loads(line[len(prefix):]))
                if line.startswith(b'App bundle info:'):
                    break
    except (OSError, ValueError, TypeError, KeyError, RecursionError):
        pass
    return view


def _read_previous(path):
    from .app import MOD_OPTIONS
    from .language import LANGUAGE_CODES
    try:
        with path.open('rb') as src:
            raw = src.read(8193)
        if len(raw) > 8192:
            return None
        data = json.loads(raw)
        flags = data['selected_mods']
        if (not isinstance(flags, list) or not set(flags).issubset(dict(MOD_OPTIONS))
                or data['device'] not in ('ipad', 'iphone') or data['language'] not in LANGUAGE_CODES):
            return None
        view = describe(dict(mods=dict.fromkeys(flags, True), device=data['device'], language=data['language']))
        if view['profile'] != data['profile']:
            return None
        return _applied(view, data)
    except (OSError, TypeError, ValueError, KeyError, RecursionError):
        return None


def export(store, target, with_saves=False, *, selection=None):
    target = Path(target)
    if target.exists():
        raise LauncherInputError('choose_new_export')
    roots = [store.root, Path.home(), os.environ.get('USERNAME', '')]
    with store.lock():
        config = store.settings()
        current = config if selection is None else selection
        bundle = store.bundle_for(current)
        report = dict(schema='hunter-tester-report-v1', launcher=VERSION,
            created_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
            os=platform.system(), os_release=platform.release(), os_version=platform.version(), architecture=platform.machine(),
            game=config.get('game'), **describe(current), includes_saves=with_saves,
            raw_logs_included=False, emulator_savestate=False)
        last = store.logs / 'last-selection.json'
        previous = _read_previous(last)
        if previous is not None:
            report['last_started'] = previous
        if os.name == 'nt':
            from .windows_arm import is_arm_windows
            report['windows'] = platform.release()
            report['windows_on_arm'] = is_arm_windows()
        executable=store.run/store.runtime_name
        report['emulator_sha256']=ipa.digest(executable) if executable.is_file() else None
        isolation = store.logs / 'game-isolation.json'
        if isolation.exists():
            data = json.loads(isolation.read_text())
            fields = ('launch_mode','is_appcontainer','capabilities','sid_verified','resumed','exit_code','timed_out','gles1')
            report['last_run'] = {key:data.get(key) for key in fields}
        game_log = store.logs / 'game.log'
        panic_lines = []
        if game_log.exists():
            # Extract only panic location/assertion and symbolic frames. Arbitrary
            # guest messages can contain player-entered text or game resources.
            with game_log.open(encoding='utf-8',errors='replace') as stream:
                for line in stream:
                    if len(line) <= 4096 and (re.match(r"^thread '(?:main|<unnamed>)' panicked at ",line) or re.match(r'^\s*\d+:\s+(?:touchHLE|std::|core::)',line)):
                        panic_lines.append(redact(line, roots))
                        panic_lines = panic_lines[-100:]
        prefix = 'diagnostics/' if with_saves else ''
        diagnostics = {
            prefix+'report.json': json.dumps(report,indent=2,ensure_ascii=False).encode('utf-8'),
            prefix+'panic.txt': (''.join(panic_lines) or 'No captured panic location or symbolic frames.\n').encode('utf-8'),
        }
        if with_saves:
            return save_archive.write(target, bundle, diagnostics)
        temp = target.with_name('.' + uuid.uuid4().hex + '.partial')
        try:
            with zipfile.ZipFile(temp,'x',zipfile.ZIP_DEFLATED) as archive:
                for name, data in diagnostics.items():
                    archive.writestr(name,data)
            save_archive.publish(temp, target)
        finally:
            temp.unlink(missing_ok=True)
    return target
