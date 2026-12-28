# Pokémon Reloaded for the Miyoo Mini Plus

An unofficial port of **Pokémon Reloaded**, the Spanish fan game by F3R (FER Productions), to the Miyoo Mini Plus with [Onion OS](https://github.com/OnionUI/Onion).

It runs the original GameMaker 8 game (The Last Beta 1.9.3.2) on a native engine. It is built on [Klisee's Android version](https://github.com/Klisee/pokemon-reloaded-android), which uses [OpenGMK](https://github.com/OpenGMK/OpenGMK).

> [!NOTE]
> **No game files are in this repository.** You need your own copy from [F3R's blog](https://pokemon-reloaded.blogspot.com/). Please don't report problems with this port to F3R or Klisee.

## Status

**Tested only in an emulator so far, not on a real Miyoo.** Speed on the device is unknown.

- Worked in the emulator: new game, typing a name, walking, team and bag screens, saving and loading, a wild battle, music and sound, quitting
- Not tested yet: choosing a starter, catching Pokémon, trainer battles, evolution, multiplayer
- The build sets the game to English, using the translation that comes with the game. For Spanish, run `GAME_LANG=0 miyoo/build.sh` (`2` is Portuguese). On the card, the setting is the number in `App/PokemonReloaded/data/text/config.ini`. Saves keep the language they were made in

## Install

There is no download yet, so you need to build it. You need [Docker](https://www.docker.com/products/docker-desktop/) (running), Git and about 5 GB free, on a Mac or Linux.

1. Clone this repository somewhere in your home folder. (Some Docker setups, such as Colima, cannot see other folders.)
2. Download the game and unzip it into `miyoo/work/game`, so that the `.exe` and the `data` folder are directly inside.
3. Run `miyoo/build.sh`. The first build takes a while.
4. Copy the contents of `miyoo/work/stage` to the root of the SD card.

The game appears in Apps and in Ports. If it is missing from Ports, delete `Roms/PORTS/Shortcuts/Shortcuts_cache6.db` from the card.

## Controls

| Button | Map | Battle |
|---|---|---|
| D-pad | Move | Move |
| A | Talk, accept | Attack 1, accept |
| B | Run, cancel | Attack 2, cancel |
| X | Fish | Attack 3 |
| Y | Bike | Attack 4 |
| L1 | | Switch Pokémon |
| R1 | Send out Pokémon | Poké Ball |
| L2 | Map | Mega evolution |
| R2 | Bag | Bag |
| START | Main menu | |
| SELECT | Team | |

| Hold MENU and press | Action |
|---|---|
| START | Save |
| R2 | Fast forward on or off (3x) |
| L2 | Full screen on or off |
| SELECT | Field abilities (key 8) |
| Up, right, down, left | Keys 1 to 4 (field moves, or team in battle) |
| L1, R1 | Keys 5 and 6 |
| A | Registered item |
| B | Escape |
| X | Skip the villains' meeting in the intro |
| Y | Run from battle |

| Hold SELECT and press | Action |
|---|---|
| X | Search in the bag and Pokédex, or Poké Flute in battle |
| L1, R1 | In battle: show your attacks or team, with their buttons |
| START, L2 | Pokédex, Pokémon of the area |
| R2 | Trainer card, or chance to catch in battle |
| Y, A | Missions, say something |
| Down, right | Phone, xPod Star |
| Up, left | Dive, mega evolution on the map |
| B | Help: a page with all the buttons |

SELECT on its own opens the team when you let go of it.

**Tap MENU to open Game Switcher.** The game keeps your place and goes on from there the next time it starts. If you leave during a conversation or cutscene, it goes on from just before that began. This works when the game was started from Ports or Game Switcher, not from Apps. Your place is also kept when the device goes to sleep or turns off.

Keeping your place is not a save, and an update of the game can make it unusable, so still save in the game.

**Hold MENU alone for 1.5 seconds to quit without saving or keeping your place.**

Fast forward gains less in battles, where the game's own scripts take most of the time. Full screen stretches the 16:9 picture to the 4:3 screen; without it there are black bars above and below.

Prompts in the game name the device's buttons instead of keyboard keys, and the camera stays on the room instead of showing the empty space around small ones.

When the game asks for text, a keyboard opens: A types, B deletes, X is space, Y is shift and START accepts.

Saves are in `App/PokemonReloaded/data/partidas`. The log of the last run is `log.txt` in the app folder.

## How it works

The changes to the engine are in `src/OpenGMK/gm8emulator/src`:

- `render/soft.rs`: a software renderer, because the Miyoo has no 3D graphics chip
- `miyoo.rs`: screen, buttons, sound and the on-screen keyboard, through the device's SDL 1.2
- `resume.rs`: keeps your place when you leave the game
- `pack.rs` and `media.rs`: the game is converted on your computer into two archives, so that rooms, scripts and pictures load when needed and memory stays low

The build and test scripts are in `miyoo/`. `miyoo/test/play.sh` plays the result under qemu.

## Credits

- **Game:** F3R (FER Productions)
- **Android version and engine work:** [Klisee](https://github.com/Klisee/pokemon-reloaded-android). The [original README](README-android.md) (Spanish) is kept here.
- **Engine:** the [OpenGMK](https://github.com/OpenGMK/OpenGMK) project

The code is under the [GPL-2.0](LICENSE). Pokémon belongs to Nintendo, Creatures Inc. and GAME FREAK inc. This project is not affiliated with them.
