# 0.2.0-preview.31 — Campaign saves and recovery

- Android checks that an archive contains readable game checkpoints. Before replacing a campaign, it shows the source, slots and destination. Interrupted imports recover within the original profile, even after a campaign switch.
- Windows and Linux diagnostics attach saves only with your consent and use the profile currently selected. The last session is listed separately.
- Each desktop profile keeps up to 20 automatic backups. Android keeps up to 20 pre-import backups and a separate history of incomplete sets per profile. New backups keep their order when the system clock moves backwards. Reimporting a damaged local IPA preserves the damaged copy for recovery.
- Text corrections cover English, German, French, Spanish, Italian and Japanese. The tournament rewards list fits its window, and the Cryowyrm achievement now accounts for living reserves and appears after rewards.
- Game timers handle resume and speed changes more consistently. Integer scaling takes priority across both rendering paths. Mod settings are applied before selecting a save profile.
- Repeat launches, backup checks, visited map tiles, graphics and battle AI state transfer do less repeated work.
- Windows x64, Windows 11 on Arm, Linux x64, Android ARM64 and Apple Silicon macOS now share one source archive. See [Windows on Arm](WINDOWS-ON-ARM.md) for the compatibility package's separate profile and permissions.

# 0.2.0-preview.30 — Gravestone ranks and game speed

- With Gravestone codes enabled, enter `123s` or `123S` in Orlen for Monsterpedia entry 123 at S rank. Entries 1–353 accept E, D, C, B, A or S. Plain numbers, spirit totems (354–360) and the original riddle still work as before.
- Use **1** to slow down or **2** to speed up by 0.25× per press. Each session starts at 1× and allows 0.25× to 10×. The shortcuts pause during text entry. Android requires a connected keyboard for speed control.
- Sound plays at normal speed. The selected rate is a target. Performance depends on your device and the scene.

# 0.2.0-preview.29 — World map and Roguelike recovery

- Zalibas Expansion once again shows the original shaded world map and compass. Changed terrain, coastlines and active story events stay visible.
- In Roguelike, the lower right of the overview and fast travel maps shows the minimum level of a new capture in all six game languages. “Catch Lv. 72+” means a level 1 catch joins at 72 and a level 74 catch keeps its level.
- The minimum capture level rises to 68 at Deucalion, 70 at Weidman on the Ark and 72 at the Tiamat intro.
- Tap your character on an ordinary overworld tile to train. A win grants half battle XP up to five levels below the story reference (75 at Tiamat), with or without Exp. Share. A win can take each monster as far as its next level. Training grants no battle silver. Random encounters and capture trails still give no battle XP.
- Losing to one of seven story bosses unlocks up to ten successful emergency captures per boss. Below 150 silver the basic card is free for ordinary overworld monsters of up to six stars once your own cards run out. Failed attempts preserve the allowance. Reloading or losing again does not refill it.
- Back up your saves before updating. Import your own compatible decrypted Hunter Island 2.02 IPA. Game files and saves are excluded.

# 0.2.0-preview.28 — Hardmode V6, Expedition balance and launcher updates

- Hardmode uses V6 for Hunters, story battles, regular arenas and other scripted opponents. Ordinary wild battles keep the original AI outside Roguelike. Existing V2 preferences carry over to V6.
- Classic Expansion quest XP now adjusts per monster. Each level below the story target restores one eighth of the missing percentage. Exp. Share splits the pool before this adjustment. Roguelike keeps its own XP rules.
- Eight Expansion encounters have revised enemy lineups. Their original XP budgets are preserved. In Roguelike these eight fights get at most three extra regional levels. See the [lineup and XP table](MODS.md#battle-xp-and-optional-exp-share).
- Campaign, Roguelike, Hardmode and Exp. Share are on the main launcher screen. Test saves and gravestone codes are grouped near the bottom of the extra settings.
- Back up your saves before updating. Import your own compatible decrypted Hunter Island 2.02 IPA. Game files and saves are excluded.

# 0.2.0-preview.27 — Adventure XP and optional Exp. Share

- In Roguelike, very high boss levels no longer inflate catch-up XP beyond the current story milestone. A monster can earn up to 250% of its adventure share. Starting four levels above the milestone, each extra level removes 7.5 percentage points down to 25%. A stronger original level penalty still applies on its own. This works with or without the Expansion and Exp. Share.
- Expansion quest battles give 50% before completing the Vulcarex quest, 15% until the Tiamat quest is complete and 100% afterward. In classic mode a party below the story target retains the full rate. Roguelike uses individual catch-up bonuses. Silver rewards are unchanged.
- Under **Advanced**, enable **Exp. Share** to distribute up to one quarter of battle XP among healthy unused reserves. Participants retain at least three quarters of the pool before personal adjustments. The switch defaults to off and keeps your current campaign. See [the full rules](MODS.md#battle-xp-and-optional-exp-share).
- Keep your own decrypted Hunter Island 2.02 IPA. Back up your saves before trying a preview. This release contains no game copy or saves.

# 0.2.0-preview.26 — Faster battles, towns and dialogue

- Towns and dialogue windows spend less time waiting for images. The emulator reuses verified HD textures and replaces temporary images when the finished artwork becomes available. The additional pixel cache is limited to 16 MiB on Android and 40 MiB on desktop.
- Loading saves avoids repeated copies of field names. The verified Hunter Island 2.02 array search can skip more redundant comparisons on Windows, Android and Apple Silicon.
- Roguelike and Additional Arena Fights prepare the V6 AI in the background as the encounter opens. Enemy turns reuse matching damage forecasts within each decision. Search depth, move validation and save formats are unchanged.
- Long loads and some complex turns can still pause. See [validation](VALIDATION.md) for Windows measurements and platform coverage.

# 0.2.0-preview.25 — Expansion world map and Roguelike dungeon chests

- The world map in Zalibas Expansion uses the active terrain, including the new areas and story overlays from the current save.
- Guarded dungeon chests in Roguelike display their silver after the guard is defeated. Collecting the silver saves the balance and the claim together. Older saves register guarded chests the next time the floor is generated.

# 0.2.0-preview.24 — Expansion Ocarina HP fix

- Battle entry now keeps the current HP of monsters with an elemental Ocarina in Zalibas Expansion. The HP cap uses the final maximum after Ocarina modifiers, which keeps full monsters full and preserves existing damage.

# 0.2.0-preview.23 — Smoother Roguelike capture levels

- The capture floor follows 47 main-story milestones. Its reference follows ordinary encounters in each region and rises by up to four levels between consecutive milestones. New catches can reach twelve levels below that reference. A catch with a higher native level keeps that level.
- The capture floor is level 22 at the first Dahag encounter, 29 at the Takran finale, 38 at the Aurandal finale and 54 at Esapid.
- Existing slots derive the capture reference from saved story dialogue and completed main quests.

# 0.2.0-preview.22 — Faster battle decisions

- Roguelike V6 asks the game to validate its best last attack before running the full search when a knockout is guaranteed on the opponent's next turn. It ranks fallback moves when the preferred moves are unavailable.
- Battle forecasts supply their existing reserve-entry and revenge rolls directly, so the search can simulate each forecast once.
- In Windows comparisons of eight captured battle positions, both builds proposed the same moves in the same order. The largest Tower battles can still pause while V6 searches.

# 0.2.0-preview.21 — Roguelike catch-up

- Roguelike halves XP after the encounter's existing reward multiplier. Each level below a defeated opponent adds 7.5% to that opponent's reduced XP contribution. A level 40 monster facing a level 50 opponent receives 87.5% of the usual XP in a fight with the standard reward multiplier.
- Newly captured monsters reach at least the average opponent level of the latest main-story battle, rounded up, minus 12. A main-story battle averaging level 50 sets the floor at level 38.
- Existing Roguelike slots continue in the same profile. For older saves, the game estimates the capture floor from recorded story scenes until the next main-story battle supplies the actual enemy levels.

# 0.2.0-preview.20 — Roguelike V6 and Expansion rewards

- Every Roguelike opponent uses Hardmode V6. If the next player monster has a guaranteed knockout and the opponent has one attack left, V6 prioritizes the highest expected damage. It uses live combat stats, including Ocarina effects.
- Positive Roguelike silver and XP credits are reduced by 20% and rounded down after the encounter multiplier. Positive spirit XP has a minimum of one point.
- Fang is catchable at full health in the opening Roguelike tutorial. Positive elemental Ocarina bonuses are capped at 20%.
- Rare monsters have at least a 5% chance per monster draw on their first regular Roguelike overworld encounter field.
- Ranked Additional Arena Fights require distinct monster forms, including reserves. Selecting the opponent again after the duplicate warning opens a practice fight without rewards, defeat counts or achievement progress.
- Zalibas Expansion includes achievements, battle records, challenge and arena rewards, and campaign statistics. Existing Roguelike campaigns retain their save directories and slot format.
- Zalibas Expansion saves confirmed purchases, gold-card catches, egg rewards, arena claims, fusion, and quest progress at the matching checkpoints. It restores saved XP within a level and applies the listed elemental Ocarina penalties in combat. This update also corrects the capture, healing and status displays and associated localized text.

# 0.2.0-preview.19 — Android pause and monster origins

- Home, Recents and app switching pause the Android game and audio. Returning to the live process resumes the session.
- The save inspector reports persistent monster IDs and the recorded source of each specimen. Evolution preserves its ID. Fusion records a new ID, the IDs of its ingredients and their inherited origins.
- The First Journey checks the recorded fusion of seven Orbling. In Finam, Greenmane appears in the upper pasture and Copperhorn at the edge under the appropriate conditions. The guard points toward the pasture in all six languages.
- Additional Arena Fights run Hardmode V6 in the emulator on Windows, Android and Apple Silicon Mac. V6 can use the original Delay action. Other Roguelike fights use Hardmode V3.
- Additional Arena Fights set the teams to level 75 and rarity S when Roguelike is enabled.
- Zalibas Expansion capture trails give zero XP and silver in Roguelike, including encounters with the target monster. Quest battles still award double XP and silver.
- Roguelike remembers the silver amounts on a dungeon floor from the first visit. Later visits only offer unopened silver amounts from that floor.
- Every Hunter Island 2.02 campaign records completed losses separately for adventure, rank trials, regular Colosseum and additional arena fights. Counts use optional properties in the existing game-save format.

# 0.2.0-preview.18 — Roguelike mode

Enable **Roguelike** in the launcher to start a separate Hunter Island 2.02 campaign. Zalibas Expansion and the Colosseum cooldown skip work with it.

- Wild battles give no XP or silver. Story and side-quest battles double both rewards.
- Scripted opponents gain +1, +3, +5, +7, +9, +11 or +13 levels by region, up to the game's level cap.
- Hardmode V3 handles enemy decisions in wild, story and arena battles.
- Gold eggs award one of the three prizes visible on the right when the wheel stops.
- Every fusion recipe in the selected campaign is available from the start.

Roguelike disables silver exchange, gravestone codes, the rare starter dragon boost and the three testing collections. Starting a run uses a dedicated save folder for either the base game or Zalibas Expansion.

# 0.2.0-preview.10 — Zalibas Expansion and graphics filters

Select **Zalibas Expansion** in the launcher to play the optional campaign
using your original Hunter Island 2.02 IPA. Turn it off to return to your
base campaign. The mod has separate saves, including separate testing
collections. Quest dialogue and directions follow the selected game language
in English, German, French, Spanish, Italian and Japanese.

The expansion adds 39 quest chains, 51 habitats and 34 fusion recipes.
The seven Orbling milestones lead to Kamiwyrm at the end of the collection.
Existing Windows Expedition 14 saves can be copied manually with the game
closed into the new expansion profile. Keep a backup of the old folder.

Windows x64 and Apple Silicon Mac use F9 to cycle Bilinear, FSR, FSR with
RCAS, Anime4K CNN x2 S and FSRCNNX x2. On Android arm64 the launcher saves
the chosen output filter. Neural filters engage when the displayed image is
large enough and the GPU supports the intermediate textures. Local HD artwork
and 2× internal resolution have independent switches on all three platforms.
The distribution includes the emulator and mod instructions. Players supply
their own game locally.

# 0.2.0-preview.9-fsr.1 — Windows FSR

- Optional AMD FidelityFX Super Resolution 1.2 with edge-adaptive upscaling
  and optional light RCAS sharpening.
- F9 enters fit-to-screen fullscreen with FSR from windowed or integer mode.
  Further presses compare FSR, FSR with RCAS, and bilinear filtering. The
  active filter appears briefly on screen.
- F10 switches between fit-to-screen and integer scaling in fullscreen. F11
  switches between windowed and fullscreen display.

Windows x64 is the tested package for this update. See the release validation
and correspondence checks for its build and testing details.

# 0.2.0-preview.9

Add an optional fresh campaign with exactly three independent copies of each
of the 353 regular monster forms: 1,059 monsters at level 99 and S rarity. The
original tutorial starter counts toward its form's three copies. No extra
money, tickets, summons, items, recipes or story progress is granted.

New full testing copies and fresh level-one campaigns also give their initial
monsters S rarity. Existing normal and testing campaigns keep their current
rarities, levels and progress. These are initial grants only: loading does not
refill collections, reset levels or force later captures and eggs to S.

The three collection controls are mutually exclusive in the Windows, Android
and Apple Silicon Mac launchers. Each collection has its own save directory
and persistent local history mode, and can be combined with the three ordinary
gameplay mods. All collection boxes off selects normal saves. See TEST_PROFILE.md.

Android version code is 19 and keeps the project's existing update signature.
Matching sources, dependency sources, licenses and checksums accompany the
packages. No IPA, private saves, game catalogs or signing keys are included.
Windows game checks cover creation, save/load and unchanged other profiles;
Android host/package and native Mac checks are reported separately. The new
collection has not been tested on a physical Android device or in Mac gameplay.

# Previous changes: 0.2.0-preview.8

Fix the crash after confirming **Erase Game?** for an occupied save slot.
The shared Foundation adapter now removes nonempty save directories, including
old checkpoints, and returns an NSError on failures instead of panicking.
Removal is scoped to the selected writable guest subtree; protected entries,
linked directories and unrelated host mappings are rejected. POSIX unlink
retains its existing nonrecursive behavior.

The fix applies to Windows, Android and Apple Silicon Mac. Original game
rules and the optional collection settings are unchanged. No IPA or player
saves are included. See VALIDATION.md and the release's DELETE_SAVE_CHECKS.json
for the actual game checks and remaining platform limits.

# Previous changes: 0.2.0-preview.7

Add an optional fresh campaign with all 353 regular monster forms initially
at level 1. This collection is created only when starting a new in-game slot;
monsters level normally afterwards. It grants no extra money, tickets, items,
recipes, ocarinas or summons. Original tutorial rewards still apply.

Normal campaigns, full level-50 test copies and fresh level-one campaigns use
three separate save directories. The two collection controls are mutually
exclusive; either can be combined with the other three gameplay mods. The local
save history preserves which testing mode was used, including early tutorial
checkpoints that do not yet contain quest flags.

The controls are available in the Windows, Android and Apple Silicon Mac
launchers. See TEST_PROFILE.md for usage, save transfer behavior and metadata
limits. Matching sources, dependency sources and licenses accompany the builds.
Native and game checks are described in VALIDATION.md and release-checks.json.
Actual Hunter Island gameplay on Mac and the physical Android collection flow
remain unverified.

# Previous changes: 0.2.0-preview.6

Add an optional **Create / use separate test save** launcher checkbox on
Windows, Android and Apple Silicon Mac. Create and save a normal game first.
The first test start copies its checkpoints into a separate directory; later
starts resume that testing collection without refilling resources. Unticking
the option returns to normal saves, independently of the other three mods.

The Hunter Island 2.02 collection includes 353 regular monster forms, 360
monsterpedia records, seven summons, all 57 ocarinas and other unique equipment,
58 fusion recipes, 9,999,999 silver, a 9,999,999 gold allowance and 9,999 tickets.
Newly added monsters are level 50. Existing party members, equipped items,
quest progress and random-generator state are retained. Summon bosses use
their original summon system rather than joining the regular monster bench.

The test save has its own profile identifier and a persistent local testing
marker. Artificial grants do not count as captures or currency exchanges.
See TEST_PROFILE.md for paths, save transfer behavior and metadata limits.

Windows gameplay verified creation, party selection, equipment ownership,
spending, save/reload, switching to normal saves with other mods and returning
to the same testing collection. Android is build/package-tested; the new flow
has not been exercised on a physical device. Mac native test evidence is
attached separately; actual Hunter Island Mac gameplay remains unverified.

Android version code is 16 and retains the existing project update signature.
The Mac app is experimental and ad-hoc signed, not notarized. Matching sources,
dependency sources, notices and checksums accompany the packages. No IPA,
game catalogs, player saves or private signing keys are included.

## Previous changes: 0.2.0-preview.5

Fix the crash when opening the gravestone question in Orlen. The original
game's text-entry and reward logic now runs through the emulator's UIKit
implementation, without patching the game or granting a replacement reward.

- Implement CALayer border properties and rectangular border drawing.
- Support editable UITextView responders, desktop/Android keyboard events,
  delegate validation, Return, backspace and pasted text.
- Handle the game's reentrant close callback without recursion or stale view
  access. Optional mods are not required for this fix.
- Publish Windows, Android ARM64 and experimental Apple Silicon Mac packages
  with matching sources, dependency sources, notices and checksums.

On Windows the Orlen dialog, wrong answer, cancellation and `dragon island`
reward path were exercised using an isolated private save copy. The original
game awarded Penguini. Android is build/package-tested; the current APK has
not been tested on a connected physical device. The Mac build runs native
framework, launcher, isolation and graphics tests; actual Hunter Island Mac
gameplay remains unverified. See VALIDATION.md and the release's checks.

Windows users can replace their extracted program directory while keeping
their existing profile. Android version code is 15 and uses the existing
project update signature. The Mac app is ad-hoc signed, not notarized.
No IPA, game assets, player saves or private signing keys are distributed.

## Previous changes: 0.2.0-preview.3

Add a saved **Spiel-Sprache / Game language** dropdown to the Windows and
Android launchers. English is the default, including for older profiles with
no explicit language choice. Available choices are English, Deutsch, Français,
Español, Italiano, 日本語, and the device's preferred system languages.

Changes are saved immediately and apply on the next game start. Users do not
need to enter launch arguments. This setting affects the original game;
launcher and custom mod labels remain in German.

The emulator binaries are unchanged from preview.2. Android's application
version code increases to 13 and retains the project update signature.
See VALIDATION.md for the checks performed for this local build.

## Previous changes: 0.2.0-preview.2

Fix the crash when opening **Rewards / Belohnungen** from the arena overview
in Hunter Island 2.02.

- Add modal view-controller presentation and dismissal with ownership and
  completion callbacks.
- Load directory-based NIB runtime archives and decode their font metadata.
- Add basic legacy table views, row index paths and custom-cell layout.
- Support padded RGB images without alpha and UIKit bitmap image contexts,
  including scale, orientation and nested-context restoration.
- Respect noninteractive decorative NIB views so the reward list can scroll.
- Decode button image/background properties and preserve state ownership.
- Build Android from a tracked, neutral options template, without requiring a
  local runtime settings file.

The three optional mods remain opt-in. Install the APK over the previous
project-signed version, or extract the new Windows package into a separate
program directory. Keep your existing local save/profile directory.

Matching sources, dependency sources, license inventories and SHA-256 checksums
accompany both platforms. See VALIDATION.md for actual checks and remaining
limits, especially the scope of Android device testing.

Known visual limits: the Rewards close control may still display "Button";
table clipping and modal-background composition remain incomplete.
The verified Windows Rewards interaction path completes without a panic.
The current APK is build/package-tested; physical-device execution is unverified.
