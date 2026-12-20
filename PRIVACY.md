# Local data and diagnostics

The launchers import an IPA selected by the user locally.
The original filename and import path are not stored as diagnostic fields.
Windows defaults to %LOCALAPPDATA%/HunterIslandPreservation. The dedicated
Arm package uses %LOCALAPPDATA%/HunterIslandPreservation-Arm on ARM64.
Linux uses `$XDG_DATA_HOME/hunter-island-preservation` or the corresponding
folder under `~/.local/share`. The game runs with your Linux user permissions.
Android uses private app storage and its app-specific files directory.

Android requests neither Internet access nor broad storage access.
The standard Windows package starts the game in an AppContainer without
network capabilities. ARM compatibility mode runs the emulator with the current
Windows user's permissions. See [Windows on Arm](WINDOWS-ON-ARM.md).
Data is not sent automatically. Export destinations are selected through
file dialogs.

Desktop diagnostic exports list the selected profile, the current options
and, when available, the last started profile and effective options. They
include technical details and selected, sanitized error locations. Only an
explicit request attaches files from the currently selected save profile.
Android diagnostics and save exports are separate actions. Import review
stages a private copy and identifies the destination before any replacement.
Each profile has its own recovery directory. Desktop launchers keep up to
20 automatic backups per profile. Android keeps up to 20 pre-import saves
and a separate history of up to 20 incomplete file sets per profile. Files
whose recovery is unresolved are preserved. Older backups made before this separation
stay in their original locations. Reimporting a damaged app copy may retain
the damaged file locally for recovery.
Save files may contain personal gameplay progress.
New saves also retain local mod-use history and counters, including provenance
through recipe fusion. This stays in the save and is not uploaded automatically.

The repository and downloads contain software, license texts, provenance and
tests using synthetic data. The project owner selected the GitHub repository
address for publication.
Personal local paths, imported game copies, private saves and the private APK
signing key are excluded from the project.
SHA256SUMS.txt lists checksums for the published artifacts.
