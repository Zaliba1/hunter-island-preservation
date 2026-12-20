# Optional gameplay rules

All gameplay mods and the test-profile option are disabled on first launch. Windows and Android remember your
choices. Changes take effect the next time you start the game.
The modifications target Hunter Island 2.02.

| Option | Effect |
| --- | --- |
| More frequent starter dragons | 5% chance per ordinary wild encounter on the four original encounter tiles |
| Exp. Share | Distribute up to 25% of battle XP to eligible reserves in any campaign |
| Roguelike | New campaign with Hardmode V6, tougher scripted enemies and rebalanced rewards |
| Gravestone codes in Orlen | Enter a Monsterpedia number (1–360) at the gravestone in Orlen to receive that entry |
| Exchange silver for gold | Shop action exchanging 50 silver for 1 gold |
| No 12-hour colosseum cooldown | The next local arena battle can start immediately |
| Additional Arena Fights (Hardmode V6) | Ten historical PvP lineups in the native Colosseum menu |
| Hardmode V6 | Trained enemy AI for Hunters, story battles, arena and other scripted NPC encounters |
| Create / use separate test save | Copies normal progress once, then uses its own expanded monster/equipment collection and resources |

See [TEST_PROFILE.md](TEST_PROFILE.md) for contents, separate directories,
switching back to normal saves and the persistent testing marker.

## Zalibas Expansion records

Select **Stats** at the top of the map to view party defeats, wild overworld
battles, the most farmed tile and exploration progress for the current save.
Open **Achievements** next to it and select any achievement to read its
condition. The strongest single
hit measures how many HP one hit actually removed from one enemy. The
record counts player-team hits from completed local battles, and **Heavy Hit**
unlocks at 500 HP. **Triple Knockout** counts distinct enemies defeated with
one ability. It can be earned in repeatable fights. Newly earned achievements
appear briefly with a star icon.

**Cartographer** counts distinct overworld tiles actually visited, including
both islands and Expansion paths. Stats shows the total and the number
visited. **Unscathed** requires winning a bonus Colosseum fight without
losing an Arkadion. **Win Streak** requires beating three different bonus
teams in a row. **Safe Passage** requires winning the barque escort at full
hull. The escort can be replayed in Darandal after Tiamat or after completing
the original escort quest. The bonus teams remain available after the local
Colosseum tournament. Once Class S is finished, choosing the arena in town
opens the list of additional teams.

The second achievements page covers Tiamat, the final rounds of regular
Arena classes E, C and S, and entering the Infinite Dungeon and reaching
floors 50 and 100. Existing saves use their recorded quest, tournament and
dungeon progress. **Questmaster** counts the 140 local quests from the
original game and the final step of each of the 39 Expansion questlines.
Alternative routes within an Expansion questline count towards the same
ending. **Completionist** combines the other 19 achievements, all four of
Casper’s training challenges and the 353 non-summon forms with documented
local acquisition routes. The Monsterpedia’s ownership history counts forms
that have since evolved, been fused or been released.

**Last Stand** is a battle notice for defeating Tiamat or Cryowyrm with
just one surviving Arkadion below full HP, including the reserve in the
survivor count.

The monster register quest remains available through its NPC. The desktop
save inspector also shows the hit record and the full per-tile breakdown.

## Expansion rewards

Open **Rewards** from Achievements, Orlen or the additional Colosseum menu.
Prizes and the win ledger belong to the current save. First Encounter grants
150 silver and First Victory grants 250 in the classic Expansion. With
Roguelike the same rewards grant 120 and 200 silver. Cartographer grants a Wish Egg
voucher, and Master of the Void grants a Rank S Egg voucher. Saved achievements
count when you first load a compatible save.

The first victory over each historical team gives 3 arena marks and reveals
its lineup. Three consecutive rematch wins against different teams give 1
more mark. A loss ends the series. Collector’s Gold Eggs arrive after 3, 6
and 10 distinct first wins. Each egg checks your Monsterpedia when opened and
hatches a randomly selected, available Rank A species you have never owned.
Routes include available wild encounters, quest habitats, the nursery and
the regular Gold Egg pool. Fusion-exclusive and unique Orbling quest forms
stay tied to their acquisition rules. Once every eligible species is recorded,
a Collector’s Gold Egg can hatch any registered form in the unlocked egg pool
at Rank S. The Rank S Egg uses that same selection.

Once the Orlen nursery unlocks, exchange 6 marks for a Wish Egg with one of
15 species at Rank A or 12 marks for an eligible species already recorded in
your Monsterpedia at Rank S. Achievement vouchers can be used as soon as
earned and are used before marks. Hatchlings join the bench.

Completionist unlocks the three-round **Endurance Tournament**. Continue the
run from the additional Colosseum menu after each victory. Surviving Arkadions
carry their remaining HP into the next fight and knocked-out Arkadions rest
for the rest of the run. Your starting Ocarina stays equipped. All three
opponents bring a Gold Ocarina. A defeat, a regular
bonus fight or closing the game ends the run. A tournament victory grants
3 marks and the first victory also grants a Rank S Egg voucher.

Older versions kept only the current arena streak. Any team IDs still
recorded in that streak count toward first-win prizes on upgrade.

## Battle XP and optional Exp. Share

Enable Exp. Share under Campaign and difficulty or pass `--hunter-xp-share`. This is off by default and uses the selected save. With A participants (including fallen allies) and R healthy unused reserves, the reserves share min(25%, R / (2A + R)) of the pool. Each group splits its portion equally before personal level adjustments. Summons, spirits and stored monsters do not participate in reserve sharing. The popup totals credited whole points.

Expansion quest battles award 50% before completing the Vulcarex quest, 15% until the Tiamat quest is complete and 100% thereafter. In classic mode, including standalone Hardmode V6, each recipient recovers one eighth of the missing percentage per level below the current story target. Eight levels below target gives the full share. For example, with a 15% base, a monster four levels behind receives 57.5% of its share. Low-level reserves never raise another monster's rate. The game's overlevel penalty still applies. Roguelike keeps its own per-monster catch-up rule. Silver rewards are unchanged.

The following Expedition battles use the first opponents of each authored lineup, in order. Shorter fights keep their original pre-split XP budget. The Roguelike column uses the original regional XP budget even though the enemy level bonus in these eight fights is capped at +3. All other regional bonuses are unchanged.

| Expedition step | Original | Classic | V6 or Roguelike | Classic XP pool | Roguelike XP pool |
| --- | ---: | ---: | ---: | ---: | ---: |
| Schmelze 2 | 18 | 8 | 8 | 6480 | 7452 |
| Feuerwege 3 | 15 | 8 | 8 | 4590 | 5400 |
| Waage 2 | 14 | 14 | 8 | 4165 | 4921 |
| Geleit 2 | 14 | 6 | 4 | 4429 | 5215 |
| Esse 1 | 14 | 4 | 4 | 4368 | 5159 |
| Blitz 3 | 13 | 10 | 8 | 4824 | 5700 |
| Schicht 2 | 10 | 5 | 3 | 4496 | 5327 |
| Waechter 1 | 24 | 16 | 12 | 8080 | 8792 |

## Roguelike

Choose **Roguelike** under **Campaign and difficulty** and start a new game. The base campaign
and Zalibas Expansion each have a dedicated Roguelike save folder.
Zalibas Expansion, skipping the arena wait and Additional Arena Fights can be enabled
alongside it. The launcher disables silver exchange, gravestone codes, more
frequent starter dragons and the three testing collections while Roguelike is on.

- Random wild battles and Expansion capture trails award zero experience and silver and retain their authored enemy levels. Captures and other loot follow the encounter's rules.
- The overview retains the original shaded map and compass while showing Expansion terrain changes and story overlays. Roguelike shows the current minimum capture level in the lower right, for example “Catch Lv. 72+”. Higher wild levels are preserved.
- Tap the player character on an ordinary overworld tile to train. A win grants half the normal battle XP to monsters below story reference minus five (75 at Tiamat). The normal level penalty and optional party split apply. Training grants at most the missing XP to the next level and no battle silver.
- A defeat against Zephys, Arborus, the second Dahag, Vulcarex, Esapid, Deucalion or Tiamat unlocks up to ten successful emergency captures per boss. Below 150 silver the basic card costs zero for ordinary overworld targets up to six stars. Existing cards are used first. Failed rolls are free and original capture restrictions apply. The allowance persists across reloads, pauses at 150 silver and expires on victory or further story progress. Repeated losses do not refill it.
- Roguelike keeps 80% of silver after encounter multipliers. Original scripted encounters give 100% battle XP. Each positive level deficit weighted by enemy XP adds 10% per level, capped by both the distance to the current story reference and 15 levels. Above reference + 3, deduct 7.5 percentage points per extra level down to 25%. Apply the smaller of this factor and the original level factor. This applies with or without Expansion and sharing. After Tiamat the story limits end and adventure catch-up returns to 7.5% per level with a 250% ceiling. Arena fights keep half XP and the original Roguelike 7.5% catch-up rule. The capture floor is 12 levels below the reached main-story milestone until Deucalion, then eight levels below it (68, 70 and 72). Each milestone uses the pace of nearby ordinary battles, including at solo bosses.
- Scripted enemy levels increase by **+1, +3, +5, +7, +9, +11, +13** across the seven regions, up to the game's level cap. Towns and dungeon entrances follow nearby overworld areas. Additional Arena Fights retain level 75 on both sides.
- The enemy AI uses Hardmode V6 in all Roguelike battles. A projected lethal hit can make it prioritize immediate damage. When the search cannot model a turn, the Roguelike adapter uses a legal native attack or Delay.
- The first capture tutorial guarantees the catch. Elemental Ocarina boosts are capped at 20%. Rare wild species have at least 5% per monster draw at their first regular overworld location.
- Additional Arena Fights with duplicate species require confirmation and run as practice without rewards, achievements or records.
- Golden egg spins land on one of the rare rewards shown on the right. The game generates those rewards for each spin.
- All authored fusion recipes in the selected campaign are available from the beginning. Ingredients are still consumed by the native fusion system.

## Starter dragons

| Original map tile | Catchable base form | Later final form |
| --- | --- | --- |
| over-28x92 | Leafy | Gaiawyrm |
| over-30x91 | Ashie | Pyrowyrm |
| over-31x89 | Bluey | Hydrowyrm |
| over-32x87 | Galey | Ventowyrm |

Only at the four locations above, for the first slot of the matching ordinary
wild encounter group, the mod selects
the corresponding dragon with a 5% probability. Remaining group slots are
filled from the three normal companions. The probability applies per wild
encounter, including encounters with different group sizes.

## Gravestone codes in Orlen

Enable **Gravestone codes in Orlen** in the launcher, start your campaign and
tap the gravestone in the southwest corner of Orlen. Enter the number shown
in the Monsterpedia, press Return and collect the reward. For example, both
`1` and `001` give Spark. Each redemption from 1 to 353 grants one level-one
monster. To choose its rank, append E, D, C, B, A or S directly to its
number. For example, `123s` and `123S` both give Monsterpedia entry 123 at
rank S. `001a` gives Spark at rank A. Numbers alone work as before.

Codes 354 to 360 use the game's spirit totems and take no rank suffix.
A first totem unlocks
the summon and further totems give it experience.

The original riddle still gives its own one-time reward. Its gravestone
continues to accept numbers once solved. The option works in both the
original campaign and Zalibas Expansion. Turning it off disables new codes.
Previously granted monsters and their individual save-history tags persist.

## Silver exchange

In the shop, select **Exchange silver**. The button and dialog use the game
language. Depending on your balance, the dialog offers 1, 10 or 100 gold for
50, 500 or 5,000 silver. Selecting an offer performs the displayed exchange.
**Cancel** closes the dialog.

Both the debit and credit are committed together through a normal game save.
Completed exchanges and captured monsters remain in the save after you
disable the mod.

## Colosseum

This option bypasses the 12-hour check between local tournament rounds.
The game's existing routines handle results, progression and rewards.
When you disable the option, the game again uses its recorded time of the
last arena victory.

## Additional Arena Fights

Enable **Additional Arena Fights (Hardmode V6)** in the launcher and enter a Colosseum in
Hunter Island. Select **Additional Arena Fights** on the tournament screen.
The ten teams are ordered by their level-75, rank-S results in a V3 round robin.
Each fight uses a battle-only copy of your current party. Both sides fight
at level 75 and rank S. Your party uses the Ocarina in your first license
slot. The opposing team always uses the Gold Ocarina sold in Reijin. The CPU
uses Hardmode V6 for these fights, including the original game's Delay action.
The roster includes the historical Arkwin team. The menu and team names follow the game's
English, German, French, Spanish, Italian or Japanese language selection.

The command-line flag is `--hunter-additional-arena-fights`.

## Hardmode V6

Enable **Hardmode V6** in the Windows, macOS or Android launcher, or start the
emulator with `--hunter-hardmode-v6`. Older launcher preferences and the
`--hunter-hardmode-v2` command-line alias also select V6. The trained weights and tactical search
run offline inside the emulator. Hunter Island supplies the current state
from your 2.02 IPA and executes the selected action using its normal combat
rules. Ordinary wild encounters keep their original AI. NPC turns that the
policy cannot model use the original AI. The mod works with existing saves.

## Separate collections

The full testing collection, fresh level-one campaign and fresh triple
level-99 campaign are optional, mutually exclusive profiles. Each can be
combined with the Expansion. Disable Roguelike to use a collection.
The fresh campaign grants all regular forms at level 1 only when creating
a new slot. Loading or restarting never resets levels. It grants no additional
resources or summon unlocks. The triple level-99 campaign starts with exactly
three copies of each of the 353 regular forms, all level 99 and S, without extra
resources. This totals 1,059 monsters. Summon-only bosses are excluded.
New full and level-one collections also start at S; existing saves are not
upgraded. Each collection has separate saves with and without the Expansion. See TEST_PROFILE.md for profile paths and the
persistent local testing marker.
