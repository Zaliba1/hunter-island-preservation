# SPDX-License-Identifier: MPL-2.0
"""Run the staged Linux emulator with the user's desktop session."""
from pathlib import Path
import os
import subprocess

from .storage import atomic_json


def launch(store, executable, args, timeout=None):
    executable = Path(executable).resolve()
    if executable != store.run / store.runtime_name:
        raise ValueError('Only the staged game runtime may start')
    store.logs.mkdir(exist_ok=True)
    result = dict(launch_mode='linux-native', is_appcontainer=False, resumed=False)
    try:
        with (store.logs / 'game.log').open('wb') as log:
            with subprocess.Popen([executable, *args], cwd=store.run,
                                  env=os.environ.copy() | {'RUST_BACKTRACE': '1'},
                                  stdin=subprocess.DEVNULL, stdout=log,
                                  stderr=subprocess.STDOUT) as child:
                result['resumed'] = True
                try:
                    result.update(exit_code=child.wait(timeout), timed_out=False)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    result.update(exit_code=124, timed_out=True)
                except BaseException:
                    child.terminate()
                    try:
                        child.wait(3)
                    except subprocess.TimeoutExpired:
                        child.kill()
                        child.wait()
                    raise
        return result
    finally:
        atomic_json(store.logs / 'game-isolation.json', result)
