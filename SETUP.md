# Setup and updates

## Your game copy

The verified game version is Hunter Island **2.02**, 32-bit ARM, supplied as
an already decrypted IPA. The importer checks the archive, bundle and executable
and reports incompatible files. To repair a damaged local import, select the
intact original again. The launcher checks the replacement and keeps a separate
copy of the damaged file. Your save folders stay in place.

The following steps use the English launcher labels.

## Linux

See [LINUX.md](LINUX.md) for the required system libraries and profile location.
Extract the full archive into a fresh folder and run `./Start-Hunter-Island.sh`.

## Windows

1. Download the standalone Windows ZIP and extract it completely.
   A short path such as C:/Games/HunterIsland is suitable.
2. Open **Start Hunter Island.exe** from the extracted
   folder. Keep `_internal`, `launcher` and `runtime` beside it. Python and Tk are included.
3. Select **Import your IPA…** and choose your game file.
4. Choose the display mode, language and optional mods, then select **Play**.
5. Close the game window to return to the launcher.

Playing requires working graphics drivers and the Windows system components.
Rust and compilers are development requirements.
The standard ZIP runs the game in an AppContainer without network capabilities.
If the isolation check fails, the launcher stops and displays the error.
On Windows 11 ARM64, the dedicated [ARM compatibility package](WINDOWS-ON-ARM.md)
runs the game with your Windows account permissions.

Windows data is stored in %LOCALAPPDATA%/HunterIslandPreservation by default.
ARM compatibility mode uses %LOCALAPPDATA%/HunterIslandPreservation-Arm.
This directory contains the imported copy, settings, normal game saves and
local backups. To update, extract the new package into its own directory and
open its launcher. It uses the same local data directory.

## Android

1. Download or transfer the ARM64 APK to your phone.
2. Open the APK. If prompted, allow installation from your file/download app.
3. Open **Hunter Island · touchHLE**.
4. Select **Import your IPA…** and choose your file.
5. Choose the display mode, game language and mod switches, then select
   **Play**.

Updates signed with the same project key can be installed over the existing
app. A personal build uses your own key. Export your save before switching
signatures: Android cannot install an APK with a different signature over the
same existing app.

Android keeps the import and settings in private app storage. Saves are stored
in the app-specific external files directory. Uninstalling the app may remove
this data. **Export save…** writes a ZIP to a location
you select.

## Additional Arena Fights

In builds with Hardmode V6, enable **Additional Arena Fights (Hardmode V6)** in
the launcher's **More settings** (Windows) or **Advanced** view. Enter a Colosseum and select **Additional
Arena Fights** on the tournament screen.

## Game language

The Windows **Language** menu defaults to English and also offers Deutsch,
Français, Español, Italiano and 日本語, covering all six languages in the IPA.
The launcher updates immediately. The game uses the same selection on its next
start. **System language** uses the first supported Windows display language,
with English as a fallback. Previously saved choices are kept.
The in-game silver exchange uses the selected game language.

The Android and Mac launchers open in English. Their **Game language** menus
offer the same six languages for the game, with English as the initial choice.
The selected game language also applies to the in-game silver exchange and
additional arena fights. Text corrections for the supported 2.02 game are
applied in memory. The supplied IPA stays unchanged.

## Display modes

Windows offers landscape iPad at 1024 × 768 and iPhone at 480 × 320.
Android also offers experimental iPhone Retina at 960 × 640.
On Android, select **Integer scaling** in the launcher to use it on the next
game launch. The Mac launcher offers **Start in fullscreen** and
**Integer scaling**. The launcher remembers these choices.

The launcher opens in Easy mode. Choose your display profile and toggle **Recommended view settings** for bilinear output, local HD artwork and 2× internal resolution on Android, or Anime4K and local HD artwork on desktop. **More settings** (Windows) or **Advanced** exposes individual filters, internal resolution, integer scaling and optional mods. Windows marks **Double internal resolution (4× pixels)** as recommended when the selected profile fits twice in each screen dimension.

**Game speed**  With a keyboard connected, press **1** to slow down or **2** to speed up by 0.25x per press, from 0.25x to 10x. The current rate appears briefly in the game. Each session starts at 1x. The shortcuts are inactive while editing text. Music and sound playback stay at normal speed. Actual performance depends on the scene and hardware.

On Windows and Mac, **F11** enters fit-to-screen fullscreen with Anime4K selected and returns to a decorated window. **F9** cycles Anime4K, FSRCNNX, bilinear, FSR 1.2 and FSR + RCAS. From windowed or integer mode, F9 first selects Anime4K in fit-to-screen fullscreen. **F10** toggles integer scaling. Integer scaling takes priority over enlargement filters. FSR requires an enlargement on both axes. Anime4K requires more than 1.2× and FSRCNNX more than 1.3× on both axes. The backend must also support the selected filter.

At 1920 × 1080 the 4:3 iPad picture fills 1440 × 1080. The regular 1024 × 768 image can use either neural filter. With double internal resolution the 2048 × 1536 image is downscaled. Use F9 or F10 to see the active mode.

When enabling **Zalibas Expansion** with an existing original campaign, choose to copy that campaign or start fresh. The game creates a separate Expansion save on launch and resumes it on future starts. Cancel leaves the mod off when activating it.

Desktop players can set startup defaults with a `touchHLE_options.txt` file
in the local `profiles/default/run` directory. Use one line for the game:

```text
pockettrend.hunterisland: --fullscreen --integer-scaling
```

Set campaign, Roguelike and collection choices in the launcher or on the command line.
An options file cannot redirect a launch to another save folder. Gameplay settings
such as gravestone codes and Hardmode are resolved before game resources load.

For experimental supersampling, try `--fullscreen --scale-hack=2` on that
line. It renders twice the width and height and uses four times as many pixels
before display scaling. A smaller output can smooth edges when the frame is
downsampled. The tested iPad title screen rendered at 2048 × 1536 with this
option. Full gameplay at this setting has yet to be tested.

### Local HD artwork on Mac and Android

Select **2× internal resolution** in Display mode to double the render dimensions on each axis, for example from 1024 × 768 to 2048 × 1536 on the iPad profile. At 2×, the emulator rasterizes supported system-drawn labels at twice the density. It also refines the edges of the bitmap dialog font from your own game. Font metrics, line breaks and UI positions use the original layout. This switch can be used independently of local HD artwork.

Enable **Local HD artwork (monsters 4×, characters, scenes and rarity stars 2×)** in Display mode. A background CPU worker reads the artwork from your imported IPA. A completed texture appears on its next load and remains available after restarting.

Standalone monsters use the compact Real-ESRGAN animevideov3 model at 4×. The tavern, courtroom, stone house and all 22 battle backdrops in game version 2.02 use a 2× blend with 25% model output. The three rarity stars and the Retreat, Monsters and Skip Turn buttons use 2× clamped cubic interpolation. Town and world map tiles use the same 2× filter within each padded cell. Dialog portraits, the 24 tournament portraits, the two heroes and the individual frames of the monster portrait and hero walking sheets receive a first-use 2× replacement. Subsequent uploads can use a locally cached 50% model blend. Packed frames are processed independently. Small UIKit text labels, including battle names, use 4× vector masks with Local HD Artwork enabled. The game samples its separate outline texture with linear filtering. Larger text masks use 2×. Speaking monsters covered by the 4× monster profile retain it. Other interface artwork and scenes use their original textures.

Generated files stay in `hd-monsters-animev3-x4-v1` under the emulator data directory. Monster cache keys remain compatible with the original option. New entries include a processing version and a digest of the image and any frame rectangles. Close the game and remove this folder to reclaim space. All processing works offline.

## Saves

The game writes normal checkpoints at its intended save points. Reloading may
therefore resume in a town. Emulator savestates for an ongoing battle are
not implemented.

### Transfer a checkpoint

On Android, import your game before restoring a save. Under **Advanced**, use
**Export save…** to export the selected profile, including a test collection
if selected. **Import save…** targets the regular campaign associated with
the current Expansion and Roguelike settings. Check the source, slots and
destination in the confirmation dialog. Import replaces the entire destination.
Moving a test save keeps its testing history. Cancel if the displayed destination
or an older archive's unknown origin is unexpected.

The Android importer checks the manifest, file sizes, checksums and readable
game checkpoints before replacing any campaign. Use **Export pre-import backup…**
to copy the previous checkpoint out of the selected campaign's private backups.
Older shared backups are available under **Export older backup (unassigned)…**.
If an older interrupted import cannot be assigned automatically, select its
original campaign and use **Recover interrupted import…**. If unsure, cancel
and preserve the existing data.

On Windows and Linux, **Save diagnostics…** uses the profile currently selected on screen.
Choose **Include my save data** only when you want every slot of that profile in
the ZIP. Check the profile name in the confirmation dialog. A report without
this option contains no saves. The portable Windows launcher has no phone-save
import button.

### Backup limits

Desktop launchers keep up to 20 automatic backups per profile. Android keeps
up to 20 pre-import saves and up to 20 incomplete file sets separately for
each profile. A sequence number records the order of new backups, even if the
device clock moves backwards. Consecutive identical copies can share an archive.
Older unassigned files and unresolved recovery folders are left in place. Incomplete
file sets are private recovery data and cannot be imported as a game save.
Keep independent copies of important saves before changing devices.

A transferable ZIP needs a nonempty checkpoint under `Documents/savesN/sv_M`.
The two numbers can differ. The limits are 10,000 entries including the manifest
and diagnostics, 1 MiB for the manifest, 64 MiB per checkpoint, 128 MiB per
other file, 512 MiB of payload excluding the manifest and 512 MiB for the
finished archive. Diagnostics count toward the payload. Each slot and
checkpoint number must fit an unsigned 64-bit integer. Keep each filename
and directory component within 255 UTF-8 bytes.

## Bug reports

Include the version, operating system/device, display mode, enabled mods and
exact reproduction steps. Review diagnostic packages before sharing them.
Android exports diagnostics and saves through separate actions.
Windows can include saves only when explicitly selected.
