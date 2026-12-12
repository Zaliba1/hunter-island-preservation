# Hunter Island Preview 28 for Linux x64

This test build targets 64-bit Intel and AMD Linux PCs. It contains the native
touchHLE emulator and the launcher. Use your own decrypted Hunter Island 2.02
IPA, then select **Import your IPA…** and **Play**.

Extract the entire archive and open a terminal in the extracted folder.
Start the launcher with:

```sh
./Start-Hunter-Island.sh
```

The launcher needs Python 3.10 or newer with Tk. The emulator needs a working
desktop session and OpenGL drivers. The build targets the Ubuntu 22.04 system
library baseline. On Ubuntu, install any missing runtime prerequisites with:

```sh
sudo apt install python3 python3-tk libgl1 libgl1-mesa-dri libsndio7.0
```

The launcher uses `$XDG_DATA_HOME/hunter-island-preservation` or
`~/.local/share/hunter-island-preservation` for the import, saves, settings
and local backups. Select **Save diagnostics…** in the launcher if the game
exits early. The full local game log is in `logs/game.log` inside that folder.
The emulator runs with your Linux user permissions.

## Verification

`linux-checks.json` records the Linux CI build, the launcher tests and the
extracted archive's synthetic guest test on X11 with Mesa software rendering.
Gameplay with the original IPA, native Wayland, hardware graphics, physical audio
output and the Steam Deck's Gaming Mode await hardware testing.

## Source and build

The matching project source archive is attached to the release. Its pinned
native and Rust dependencies are the
[Preview 25 SourceDependencies archive](https://github.com/Zaliba1/hunter-island-preservation/releases/download/v0.2.0-preview.25/HunterIsland-SourceDependencies-0.2.0-preview.25.zip).
The Linux workflow lists the build dependencies and verifies the dependency
archive checksum. Prepare it with `tools/prepare_offline_sources.py`, use
Rust 1.90.0, then run `bash tools/build-linux.sh` from the source checkout.
