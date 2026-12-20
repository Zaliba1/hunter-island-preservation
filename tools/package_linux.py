# SPDX-License-Identifier: MPL-2.0
"""Package and test the exact Linux archive in a disposable profile."""
from concurrent.futures import ThreadPoolExecutor
from hashlib import file_digest
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import time
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from audit_public import audit

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'launcher'))
from hunter_launcher import VERSION


def digest(path):
    with path.open('rb') as stream:
        return file_digest(stream, 'sha256').hexdigest()


def write_json(path, data):
    path.write_text(json.dumps(data, indent=2) + '\n', encoding='utf-8')


def run(*args, **kwargs):
    return subprocess.run(args, check=True, timeout=60, **kwargs)


def synthetic_guest(path):
    # A minimal ARMv6 executable whose only instruction branches to itself.
    # The launcher ends it with the same bounded run used by other platform QA.
    entry_offset = 28 + 56 + 24
    header = struct.pack('<7I', 0xFEEDFACE, 12, 6, 2, 2, 56 + 24, 0)
    segment = struct.pack('<II16s8I', 1, 56, b'__TEXT', 0x1000, 0x1000, 0,
                          entry_offset + 4, 5, 5, 0, 0)
    entry = struct.pack('<IIQQ', 0x80000028, 24, entry_offset, 0)
    info = dict(CFBundleIdentifier='pockettrend.hunterisland',
                CFBundleExecutable='Fixture', CFBundleShortVersionString='2.02',
                CFBundleVersion='2.02', CFBundleDisplayName='Graphics Test Fixture')
    with ZipFile(path, 'x') as archive:
        archive.writestr('Payload/Fixture.app/Info.plist', plistlib.dumps(info))
        archive.writestr('Payload/Fixture.app/Fixture', header + segment + entry + struct.pack('<I', 0xEAFFFFFE))


def validate_binary(path):
    header = path.read_bytes()[:20]
    if header[:6] != b'\x7fELF\x02\x01' or struct.unpack_from('<H', header, 18)[0] != 62:
        raise ValueError(f'Expected a Linux x86-64 ELF: {path.name}')
    dependencies = run('ldd', path, capture_output=True, text=True).stdout
    if 'not found' in dependencies:
        raise RuntimeError(dependencies)
    versions = run('readelf', '--version-info', path, capture_output=True, text=True).stdout
    glibc = sorted({tuple(map(int, v.split('.'))) for v in re.findall(r'GLIBC_(\d+(?:\.\d+)+)', versions)})
    if not glibc or glibc[-1] > (2, 35):
        raise ValueError('Executable exceeds the target glibc baseline')
    return dict(sha256=digest(path), max_glibc='.'.join(map(str, glibc[-1])),
                dependencies=re.findall(r'^\s*(\S+)\s+=>', dependencies, re.M))


def test_archive(archive_path, base_name, staged_files, work):
    with TemporaryDirectory(prefix='package-qa-', dir=work) as directory:
        scratch = Path(directory)
        with tarfile.open(archive_path, 'r:gz') as archive:
            members = archive.getmembers()
            expected = {base_name + '/' + name for name in staged_files}
            actual = {member.name for member in members}
            if actual != expected or len(members) != len(expected) or not all(m.isfile() for m in members):
                raise ValueError('Unexpected packaged archive members')
            archive.extractall(scratch, filter='data')
        package = scratch / base_name
        if any(digest(package / name) != checksum for name, checksum in staged_files.items()):
            raise ValueError('Archive differs from the checked staging files')

        ipa = scratch / 'Synthetic Guest.ipa'
        synthetic_guest(ipa)
        data_home = scratch / 'XDG data'
        profile = data_home / 'hunter-island-preservation'
        start = package / 'Start-Hunter-Island.sh'
        env = os.environ.copy() | {'XDG_DATA_HOME': str(data_home)}
        run(start, '--import-ipa', ipa, env=env, cwd=scratch)
        settings = json.loads((profile/'settings.json').read_text())
        assert settings['game']['version'] == '2.02'
        saved = profile/'profiles/default/run/touchHLE_sandbox/pockettrend.hunterisland/Documents'
        saved.mkdir(parents=True)
        marker = saved/'qa-marker'
        before, after = b'Synthetic backup before launch', b'Synthetic backup after launch'
        marker.write_bytes(before)
        history = profile/'backups'/saved.parent.name
        result_path = scratch/'run.json'
        # A guest with no changes reuses the first archive. Change a fixture
        # after publication so this exercises both sides of the launch.
        with ThreadPoolExecutor(max_workers=1) as pool:
            launched = pool.submit(run, start, '--run', '--max-seconds', '8',
                                   '--result-json', result_path, env=env, cwd=scratch)
            while not launched.done() and not any(history.glob('*.zip')):
                time.sleep(0.05)
            if launched.done():
                launched.result()
                raise RuntimeError('No pre-launch backup observed for the synthetic guest')
            first, = history.glob('*.zip')
            marker.write_bytes(after)
            launched.result()
        result = json.loads(result_path.read_text())
        log = (profile/'logs/game.log').read_text(errors='replace')
        if (result.get('launch_mode') != 'linux-native' or not result.get('resumed')
                or not result.get('timed_out') or 'Creating an OpenGL ES 1.1 context' not in log
                or '=> Success!' not in log or 'panicked at' in log):
            raise RuntimeError(f'Synthetic guest did not reach stable OpenGL initialization: {result}\n{log}')
        second, = set(history.glob('*.zip')) - {first}
        assert not any(history.parent.glob('*.zip'))
        for backup, expected_marker in ((first, before), (second, after)):
            with ZipFile(backup) as archive:
                manifest = json.loads(archive.read('manifest.json'))
                assert manifest['profile'] == saved.parent.name
                assert manifest['kind'] == 'private-profile-recovery'
                assert archive.read('guest-data/Documents/qa-marker') == expected_marker
        diagnostics = scratch/'diagnostics.zip'
        run(start, '--diagnostics', diagnostics, env=env, cwd=scratch)
        with ZipFile(diagnostics) as archive:
            assert set(archive.namelist()) == {'report.json', 'panic.txt'}
            report = json.loads(archive.read('report.json'))
            assert report['os'] == 'Linux' and report['last_run']['launch_mode'] == 'linux-native'
            assert report['profile'] == report['last_started']['profile'] == saved.parent.name
            assert not report['includes_saves']
            assert report['emulator_sha256'] == staged_files['runtime/touchHLE']
        run(package/'runtime/hunter-history', '--help', capture_output=True, cwd=scratch)
    return dict(ipa_import=True, opengl_x11_software=True, synthetic_guest=True,
                profile_and_backups=True, diagnostics_export=True, history_cli=True,
                hardware_gameplay_verified=False)


def main(work):
    work = work.resolve()
    dist = ROOT/'dist/linux'
    dist.mkdir(parents=True, exist_ok=False)
    name = f'HunterIsland-Linux-x64-{VERSION}'
    package = work/name
    runtime = package/'runtime'
    runtime.mkdir(parents=True)
    binaries = {}
    for binary in ('touchHLE', 'hunter-history'):
        target = runtime/binary
        shutil.copyfile(work/'target/release'/binary, target)
        target.chmod(0o755)
        binaries[binary] = validate_binary(target)
    for resource in ('touchHLE_fonts', 'touchHLE_dylibs'):
        shutil.copytree(ROOT/'emulator'/resource, runtime/resource)
    shutil.copyfile(ROOT/'emulator/touchHLE_default_options.txt', runtime/'touchHLE_default_options.txt')
    shutil.copytree(ROOT/'launcher', package/'launcher', ignore=shutil.ignore_patterns(
        '__pycache__', '*.pyc', '*.cs', 'start.py'))
    shutil.copytree(ROOT/'licenses', package/'licenses')
    for document in ('LINUX.md', 'LICENSE', 'LICENSES.md', 'THIRD_PARTY.md', 'LICENSE_REVIEW.md',
                     'RELEASE_NOTES.md', 'MODS.md', 'ROGUELIKE.md', 'TEST_PROFILE.md', 'guest-library-provenance.json'):
        shutil.copyfile(ROOT/document, package/document)
    shutil.copyfile(ROOT/'Start-Hunter-Island.sh', package/'Start-Hunter-Island.sh').chmod(0o755)
    write_json(package/'runtime-manifest.json', dict(schema=1, version=VERSION, files={
        p.relative_to(runtime).as_posix(): dict(sha256=digest(p), bytes=p.stat().st_size)
        for p in sorted(runtime.rglob('*')) if p.is_file() and p.name != 'hunter-history'
    }))
    package_audit = audit(package, release=True)
    files = {path.relative_to(package).as_posix(): digest(path)
             for path in sorted(package.rglob('*')) if path.is_file()}
    tar_path = dist/(name + '.tar.gz')
    with tarfile.open(tar_path, 'x:gz', compresslevel=6) as archive:
        for member in files:
            archive.add(package/member, arcname=name+'/'+member, recursive=False)
    smoke = test_archive(tar_path, name, files, work)
    commit = run('git', 'rev-parse', 'HEAD', capture_output=True, text=True).stdout.strip()
    source_path = dist/f'HunterIsland-Source-{VERSION}.zip'
    run('git', 'archive', '--format=zip', '-o', source_path, commit)
    shutil.copyfile(ROOT/'LINUX.md', dist/'LINUX.md')
    launcher_log = (work/'launcher-tests.log').read_text()
    engine_log = (work/'engine-tests.log').read_text()
    write_json(dist/'linux-checks.json', dict(
        version=VERSION, source_commit=commit, package_sha256=digest(tar_path),
        source_sha256=digest(source_path), architecture='x86_64',
        launcher_tests=int(re.search(r'Ran (\d+) tests? in', launcher_log)[1]),
        launcher_tests_skipped=launcher_log.count(" ... skipped "),
        engine_tests_passed=int(re.search(r'test result: ok\. (\d+) passed', engine_log)[1]),
        binaries=binaries, package_audit=package_audit, smoke=smoke))
    (dist/'SHA256SUMS.txt').write_text(''.join(f'{digest(path)}  {path.name}\n'
                                             for path in sorted(dist.iterdir())), encoding='ascii')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
