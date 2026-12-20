# Hunter Island Preservation

An unofficial project for preserving Hunter Island 2.02 offline on Windows,
Linux, Android and Apple Silicon Mac, based on [touchHLE v0.3.0](https://github.com/touchHLE/touchHLE).
Import your own compatible, already decrypted 32-bit IPA locally.

The shared source tree also contains an experimental native **Apple Silicon Mac**
app for macOS 13 or later. See [MACOS.md](MACOS.md) for test-build downloads,
installation, data locations and the remaining gameplay checks.

## Current release

**0.2.0-preview.31** protects saves when switching campaigns, recovering
interrupted imports and exporting diagnostics. It also corrects six languages,
fixes tournament and achievement displays and speeds up repeat launches.
See the [release notes](RELEASE_NOTES.md) for details.

## Previous releases

**0.2.0-preview.30** lets you choose a rank with [Orlen gravestone codes](MODS.md#gravestone-codes-in-orlen).
Enter `123s` for monster 123 at S rank. Use **1** and **2** on a keyboard
to adjust game speed from 0.25× to 10× in steps of 0.25×.

**0.2.0-preview.29** restores the shaded map and compass in
Zalibas Expansion. Roguelike shows the current minimum capture level on the
map and adds training and emergency captures after boss defeats.
See the [release notes](RELEASE_NOTES.md) and [Roguelike rules](MODS.md).

**0.2.0-preview.28** brings V6 to standalone Hardmode, adjusts eight
Expansion battles, awards catch-up XP per monster and groups launcher
settings by purpose. See the [release notes](RELEASE_NOTES.md) and
[encounter table](MODS.md#battle-xp-and-optional-exp-share).

**0.2.0-preview.27** adjusts Roguelike boss and catch-up XP, tunes Expansion
quest rewards and offers optional Exp. Share for reserves. See the
[release notes](RELEASE_NOTES.md) and [battle XP rules](MODS.md#battle-xp-and-optional-exp-share).

**0.2.0-preview.26** reduces pauses when entering towns, reopening dialogue
windows and waiting for enemy turns. Windows, Android and Apple Silicon share
these improvements. See the [release notes](RELEASE_NOTES.md) and
[performance measurements](VALIDATION.md).

**0.2.0-preview.25** redraws the Zalibas Expansion world map from the active
terrain and story overlays. Guarded dungeon chests in Roguelike award their
silver after the guard is defeated. See [release notes](RELEASE_NOTES.md).

**0.2.0-preview.24** fixes battle-entry HP with elemental Ocarinas in
Zalibas Expansion. Fully healed monsters keep their full HP and injured monsters keep
their current HP. See [release notes](RELEASE_NOTES.md).

**0.2.0-preview.23** smooths the Roguelike capture level floor across the main story.
New catches can reach twelve levels below the reached story milestone's
reference. The reference rises by up to four levels per consecutive milestone,
including at high-level solo bosses. Existing slots recover their reference
from their saved story progress. See [Roguelike](ROGUELIKE.md) and
[release notes](RELEASE_NOTES.md).

**0.2.0-preview.22** reduces pauses during Roguelike enemy turns. Hardmode V6
checks a guaranteed last attack before running the full search, and battle
forecasts avoid repeated simulation of reserve entries and revenge effects.
See [release notes](RELEASE_NOTES.md).

**0.2.0-preview.21** halves Roguelike XP and adds a catch-up bonus based on the
level of each defeated opponent. Captured monsters gain a minimum level based
on the latest main-story battle. See [Roguelike](ROGUELIKE.md) and
[release notes](RELEASE_NOTES.md).

**0.2.0-preview.20** brings Hardmode V6 to every Roguelike battle, adjusts
Roguelike rewards and rare encounters, and adds achievements and statistics
for Zalibas Expansion. The Expansion also saves confirmed rewards and quest
progress at more checkpoints. See [release notes](RELEASE_NOTES.md) and
[Roguelike](ROGUELIKE.md).

**0.2.0-preview.19** adds Android background pause, persistent monster and
fusion origins, corrections to Zalibas Expansion, and Hardmode V6 in
**Additional Arena Fights**. See [monster history](MOD_HISTORY.md).

**0.2.0-preview.18** adds the optional **Roguelike** campaign with zero wild XP
and silver, boosted scripted enemies and Hardmode V3. Roguelike keeps a
separate save for each campaign. See [Roguelike](ROGUELIKE.md).

**0.2.0-preview.10** combines the optional **Zalibas Expansion** campaign and
graphics filters on Windows x64, Android arm64 and Apple Silicon Mac. Import
your own original Hunter Island 2.02 IPA. Enable the campaign in the launcher
to enter its separate saves. The expansion uses the selected game language.
On desktop, press F9 to cycle the output filters. On Android choose the output
filter in the launcher. Local HD artwork and 2× internal resolution can be
selected separately. See [release notes](RELEASE_NOTES.md).

**0.2.0-preview.9-fsr.1** adds optional FSR 1.2 upscaling to the Windows build. In-game,
**F9** enters fit-to-screen fullscreen and selects FSR. Press it again to
compare FSR with light RCAS sharpening and bilinear filtering. The active
filter appears briefly in the game.

**0.2.0-preview.9** adds an optional fresh campaign with three copies of each
regular monster form, all at level 99 and S rarity. It uses its own save folder
and grants no extra resources. Newly created full and level-one collections
also receive S rarity; existing campaigns keep their monsters and levels.
See [TEST_PROFILE.md](TEST_PROFILE.md).
It also includes the Orlen gravestone fix,
the optional mods, local save history, fusion lineage and saved game-language
selector, with English as the default.
The release includes matching sources, dependency sources and license
inventories. See VALIDATION.md for the checks performed and remaining limits.

## Play

The [preview.31 release](https://github.com/Zaliba1/hunter-island-preservation/releases/tag/v0.2.0-preview.31)
includes its source archives, checksums and test results.

| Platform | Download | Requirements |
| --- | --- | --- |
| Windows PC | [Standalone Windows ZIP](https://github.com/Zaliba1/hunter-island-preservation/releases/download/v0.2.0-preview.31/HunterIsland-Windows-x64-0.2.0-preview.31-standalone.zip) | Windows 10/11 x64 with OpenGL drivers. Python and Tk are bundled. |
| Android | [Android ARM64 release APK](https://github.com/Zaliba1/hunter-island-preservation/releases/download/v0.2.0-preview.31/HunterIsland-Android-arm64-0.2.0-preview.31.apk) | Android 8+, ARM64, OpenGL ES 3.0 |
| Apple Silicon Mac | [Apple Silicon Mac ZIP](https://github.com/Zaliba1/hunter-island-preservation/releases/download/v0.2.0-preview.31/HunterIsland-macOS-arm64-0.2.0-preview.31.zip) | macOS 13+, ARM64. Experimental, ad-hoc signed. |
| Linux | [Linux x64 archive](https://github.com/Zaliba1/hunter-island-preservation/releases/download/v0.2.0-preview.31/HunterIsland-Linux-x64-0.2.0-preview.31.tar.gz) | Experimental. See the included LINUX.md for system packages. |
| Windows on Arm | [ARM compatibility ZIP](https://github.com/Zaliba1/hunter-island-preservation/releases/download/v0.2.0-preview.31/HunterIsland-Windows-0.2.0-preview.31-arm-compat.1-standalone.zip) | Experimental x64 emulation. Runs outside AppContainer on Arm. See WINDOWS-ON-ARM.md before use. |

### Windows

Extract the entire standalone ZIP, open **Start Hunter Island.exe**, select
**Import your IPA…**, then select **Play**.
New profiles start in English. Changing **Language** updates the launcher
immediately and applies to the game when you next start it.

### Linux

Extract the full archive and run `./Start-Hunter-Island.sh`. See
[LINUX.md](LINUX.md) for system libraries and the data directory.

### Android

Install the APK, open the app, import your IPA and start the game.
Android may ask you to allow APK installation from your download or file app.

### Mac

Extract the ZIP, move **Hunter Island.app** to Applications, and open it.
Select **Import your IPA…**, then select **Play**. See [MACOS.md](MACOS.md).

The [setup guide](SETUP.md) covers installation, updates, display modes,
save transfer and bug reports. The launchers remember your choices.
The [optional mods and testing collections](MODS.md) are disabled initially.

## Develop

The shared emulator source is in emulator/, the Windows and Linux launcher in launcher/,
and the Android launcher in emulator/android/app/.
[BUILD.md](BUILD.md) explains rebuilding from a fresh source copy, the required
tools and the matching dependency source archive.

Matching source archives accompany the binaries.
[LICENSES.md](LICENSES.md) maps the licenses;
[LICENSE_REVIEW.md](LICENSE_REVIEW.md) records the review and its limits.
[VALIDATION.md](VALIDATION.md) lists the checks actually performed.

This project is independent of touchHLE, Apple and the game's developer.
Project documentation, release notes and commit messages are maintained in
English. Game and launcher interface languages are separate from the
documentation language.
