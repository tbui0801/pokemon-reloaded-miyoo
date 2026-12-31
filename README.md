# Pokémon Reloaded on the Miyoo Mini Plus

An unofficial port of **Pokémon Reloaded**, the Spanish fan game by F3R, to the Miyoo Mini Plus with [Onion](https://github.com/OnionUI/Onion). In English, Spanish or Portuguese.

![Choosing a starter, a trainer, a wild battle and an evolution](docs/screenshots.png)

**No game files are here.** You need your own copy (The Last Beta 1.9.3.2) from [F3R's blog](https://pokemon-reloaded.blogspot.com/).

**This is a beta.** It has run on a real Miyoo Mini Plus, but most of the game has only been tried in an emulator.
Save in the game often.

## Get it going

You need [Docker](https://www.docker.com/products/docker-desktop/) running, Git, about 5 GB of space, and a Mac or Linux.

1. Clone this repository into your home folder
2. Unzip the game into `miyoo/work/game`, so the `.exe` and `data` are directly inside
3. Run `miyoo/build.sh` (the first time takes a while)
4. Copy everything in `miyoo/work/stage` to your SD card
5. Open it from **Ports** or **Apps**

For Spanish, build with `GAME_LANG=0 miyoo/build.sh`; `2` is Portuguese.

## Buttons

| Button | On the map | In battle |
|---|---|---|
| D-pad | Move | Move |
| A / B | Talk / run | Attacks 1 and 2 |
| X / Y | Fish / bike | Attacks 3 and 4 |
| R1 | Send out Pokémon | Poké Ball |
| R2 | Bag | Bag |
| Start | Menu | |
| Menu + Start | Save | |
| Tap Menu | Game Switcher | |

There are more, such as fast forward: see [the details](docs/DETAILS.md).

## Credits

- **Game:** F3R (FER Productions)
- **Android version and engine work:** [Klisee](https://github.com/Klisee/pokemon-reloaded-android). The [original README](README-android.md) (Spanish) is kept here.
- **Engine:** the [OpenGMK](https://github.com/OpenGMK/OpenGMK) project

The code is under the [GPL-2.0](LICENSE). Pokémon belongs to Nintendo, Creatures Inc. and GAME FREAK inc. This project is not affiliated with them.
