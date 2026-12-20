# SPDX-License-Identifier: MPL-2.0
import os
from pathlib import Path
import sys

from hunter_launcher.app import main

def launch_args(argv):
    """Local test bundles have their own default profile for both Windows starters."""
    marker = Path(__file__).with_name('local-test.txt')
    if not marker.is_file() or any(v == '--data-root' or v.startswith('--data-root=') for v in argv):
        return argv
    names = {'windows': 'HunterIslandPreservation-Test31', 'windows-arm': 'HunterIslandPreservation-Arm-Test31'}
    target = names[marker.read_text(encoding='ascii').strip()]
    return ['--data-root', str(Path(os.environ['LOCALAPPDATA']) / target), *argv]

if __name__ == '__main__':
    try:
        main(launch_args(sys.argv[1:]))
    except Exception as error:
        if sys.stderr is None:
            from tkinter import messagebox
            messagebox.showerror('Hunter Island',str(error))
            raise SystemExit(1) from error
        else:
            raise
