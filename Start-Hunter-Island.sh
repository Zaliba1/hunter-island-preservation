#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if ! command -v python3 >/dev/null 2>&1 || ! python3 -c 'import sys; assert sys.version_info >= (3, 10)' 2>/dev/null; then
    printf '%s\n' 'Hunter Island requires Python 3.10 or later. See LINUX.md.' >&2
    exit 1
fi
if [ "$#" -eq 0 ] && ! python3 -c 'import tkinter' 2>/dev/null; then
    printf '%s\n' 'Install Python Tk (python3-tk on Ubuntu) and start again. See LINUX.md.' >&2
    exit 1
fi
exec python3 -B "$root/launcher/launch.py" "$@"
