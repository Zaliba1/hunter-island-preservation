# SPDX-License-Identifier: MPL-2.0
"""Compatibility launch for the x64 runtime on an ARM64 Windows host."""
import ctypes
from ctypes import wintypes
from functools import cache
import os
from pathlib import Path
import subprocess

from . import VERSION
from .storage import atomic_json


ARM_PACKAGE = VERSION.endswith('-arm-compat.1')
ARM64_MACHINE = 0xAA64
GLES_FLAG = '--gles1=gles1_on_gl2'
MESA_SHADER_OPTION = 'allow_glsl_extension_directive_midshader'


def enabled():
    """Only the dedicated Arm distribution may opt out of AppContainer."""
    return ARM_PACKAGE and is_arm_windows()


@cache
def is_arm_windows():
    if os.name != 'nt':
        return False
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    try:
        query = kernel.IsWow64Process2
    except AttributeError:
        return False
    kernel.GetCurrentProcess.restype = wintypes.HANDLE
    query.argtypes = (wintypes.HANDLE, ctypes.POINTER(wintypes.USHORT),
                      ctypes.POINTER(wintypes.USHORT))
    query.restype = wintypes.BOOL
    process = wintypes.USHORT()
    native = wintypes.USHORT()
    return bool(query(kernel.GetCurrentProcess(), ctypes.byref(process),
                      ctypes.byref(native)) and native.value == ARM64_MACHINE)


def launch(store, executable, args, timeout=None):
    executable = Path(executable).resolve()
    if executable != store.run / 'touchHLE.exe':
        raise ValueError('Only the staged game runtime may start')

    # Keep the real Windows user profile visible to the graphics driver.
    # Pass the Mesa override to this child only, with a single spelling.
    env = {key: value for key, value in os.environ.items()
           if key.lower() != MESA_SHADER_OPTION}
    env[MESA_SHADER_OPTION] = 'true'
    env['PATH'] = str(Path(env['SYSTEMROOT']) / 'System32')
    env['RUST_BACKTRACE'] = '1'

    store.logs.mkdir(exist_ok=True)
    result = dict(launch_mode='windows-arm-compatibility', is_appcontainer=False,
                  capabilities=None, sid_verified=False, resumed=False,
                  gles1='gles1_on_gl2')
    try:
        with (store.logs / 'game.log').open('wb') as log:
            with subprocess.Popen([str(executable), *args, GLES_FLAG],
                                  cwd=store.run, env=env, stdin=subprocess.DEVNULL,
                                  stdout=log, stderr=subprocess.STDOUT,
                                  creationflags=subprocess.CREATE_NO_WINDOW) as child:
                result['resumed'] = True
                try:
                    result.update(exit_code=child.wait(timeout), timed_out=False)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    result.update(exit_code=124, timed_out=True)
        return result
    finally:
        atomic_json(store.logs / 'game-isolation.json', result)
