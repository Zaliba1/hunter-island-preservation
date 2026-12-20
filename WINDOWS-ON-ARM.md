# Hunter Island on Windows 11 ARM64

Use the dedicated Windows on Arm compatibility ZIP for Preview 31. It includes the
x64 launcher and emulator for Windows 11's built-in x64 emulation. [Microsoft's
Windows on Arm documentation](https://learn.microsoft.com/en-us/windows/arm/apps-on-arm-x86-emulation)

1. Extract the entire ZIP into a new folder.
2. Open **Start Hunter Island.exe**.
3. Use **Import your IPA…** to select your own decrypted Hunter Island 2.02 IPA.
4. Select **Play**. The launcher shows **ARM compatibility mode** when it
   detects an ARM64 Windows host.

If the game still reports an OpenGL context error, check your device's graphics
driver and the Microsoft compatibility pack. The Snapdragon X Elite report
used the pack for OpenGL on Adreno. [OpenCL, OpenGL, and Vulkan Compatibility Pack](https://apps.microsoft.com/detail/9nqpsl29bfff)

## What ARM compatibility mode changes

The emulator runs outside AppContainer with your Windows account permissions.
The launcher selects `--gles1=gles1_on_gl2` and passes
`allow_glsl_extension_directive_midshader=true` to the emulator process.
The launcher still checks the imported IPA and packaged runtime. On Intel and
AMD hosts, it uses the usual AppContainer with zero capabilities.

## Save files

Windows on Arm uses `%LOCALAPPDATA%\HunterIslandPreservation-Arm`. Its separate
profile keeps the ARM runtime away from folders previously writable by an
AppContainer. The launcher backs up the active campaign locally before and
after playing.

To bring over a save from a previous launcher, import your IPA in the new
launcher and start the same game mode once. Close both launchers and the game,
then copy the relevant `Documents` save data from the old
`profiles\default\run\touchHLE_sandbox\<campaign>` directory into the matching
campaign directory in the new profile. Keep a backup before replacing any
files. If you played with the older direct-launch workaround, the source
`touchHLE_sandbox` is relative to that launch's working directory.

## Diagnostics and verification

If Play exits early, use **Save diagnostics…**. The report indicates whether
Windows on Arm was detected and which launch mode ran. The full local game log
is at `logs\game.log` inside the profile.

The three compatibility settings came from a successful player report on a
Snapdragon X Elite. This package was checked on x64 Windows, including the ARM
launch path with a test process. A game launch with this exact ZIP on physical
ARM hardware remains to be verified.
