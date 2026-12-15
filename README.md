<p align="center">
  <img src="app/assets/logo_256.png" alt="The logo of Sango Studio" width="128">
</p>

<h1 align="center">Sango Studio</h1>

<p align="center">
  An editor for <b>Pokémon Alpha Sapphire 1.4</b>: the species, the moves, the items, the trainers, the maps, the music, and more.<br>
  You change the game on your computer. The game reads your changes while it runs.
</p>

<p align="center"><img src="docs/screenshots/tour.gif" alt="A tour of Sango Studio, from the Species page to the last page" width="900"></p>

---

## Use of AI

I did all the reverse engineering myself, with IDA Pro: how the game works, and the formats of its archives and of its files. I understood and documented them by hand.

I use an AI coding assistant (Claude, by Anthropic) a lot on this project:

- for the refactors;
- to write the visual part of the application and to make something nice with egui.

I do the code reviews, and I test the changes in the game. I can debug and reverse alone, and I do not need the AI for that.

---

## How it works

Sango Studio never changes the files of the game. It works with two folders:

| Folder | What it is |
| --- | --- |
| **The dump** | A copy of the romfs of Alpha Sapphire 1.4. Studio only reads it. |
| **The SD card** | The folder `sdmc/sango-studio`. Studio writes your changes there. |

The Sango plugin, in the game, reads the files of the SD card instead of the files of the game. Many changes show at once, while the
game runs. Some changes need a restart of the game: the page tells you.

Studio keeps its own files (packs, exports, settings) in `%APPDATA%\SangoStudio`. The SD card only gets the files that the plugin
reads. See [Where the files are](docs/storage.md).

## Find anything fast

Press **Ctrl+K** anywhere. Type a part of a name: the list shows the pages, the Pokémon, the moves, the items and the abilities.
Enter opens the page on the right entry. **Alt+Left** and **Alt+Right** go back and forward in the pages you saw.

<p align="center"><img src="docs/screenshots/go-to.png" alt="The list Go to: the moves and the item that have thunder in their name" width="440"></p>

## The pages

### Tools

| Page | What you can do |
| --- | --- |
| **Save** | Read and change a save file: money, badges, bag, team, boxes, events. Check a Pokémon with the Legal and Showdown tools. |
| **Features** | Turn on the changes of the plugin one by one. Everything is off by default: the game stays the vanilla game until you choose. |
| **Menu** | Write the name, the version and the credits of your ROM for the splash screen. Hide entries of the in-game menu, or turn the whole menu off. |
| **Changes** | Lists the files that your hack changes. Make one package to share. |
| **Check** | Looks for problems before you play: missing cries, missing choreographies, wrong trainer teams, broken scripts. |
| **Packs** | Add new species (number 724 and more) with their models, icons and cries. Turn on or off each part of a pack. |
| **Archive** | Look inside any archive of the game: its files, its languages, the bytes. |

<p align="center"><img src="docs/screenshots/features.png" alt="The Features page: the settings of the plugin by tab" width="600"></p>
<p align="center"><img src="docs/screenshots/changes.png" alt="The Changes page: the files of your hack and the button that makes the package" width="800"></p>
<p align="center"><img src="docs/screenshots/archive.png" alt="The Archive page: the tree of a GARC archive, its files and a hex view" width="800"></p>

### Pokémon

| Page | What you can do |
| --- | --- |
| **Species** | Base stats, types, abilities, items, growth, Pokédex data, learnsets, evolutions, Mega Evolutions, texts, icons, cries and 3D models. Export and import CSV. |
| **Move** | Power, accuracy, type, category, flags, effects, texts. Add new moves. |
| **Ability** | Names and texts. Write new abilities with *When / If / Then* rules. |
| **Item** | Prices, effects, pockets, icons, texts. Add new items. |
| **Type** | The type chart and the type icons. Add new types. |
| **TM/HM** | Choose the move of each TM and HM, and see which Pokémon learn it. |
| **Status Condition** | The icon and the numbers of each status condition. Add new ones. |
| **Leveling Rate** | Edit the experience curves with draggable points. |
| **Formula** · **Nature** | Change how the game calculates the stats and the shiny chance. Change the effect of each nature, add new natures. |

<p align="center"><img src="docs/screenshots/species.png" alt="The Species page: the base stats, the abilities and the characteristics of a Pokémon" width="800"></p>
<p align="center"><img src="docs/screenshots/species-model.png" alt="The Model tab: the 3D model of Charmander with its motion, its pictures and its colors" width="800"></p>
<table><tr>
<td><img src="docs/screenshots/type.png" alt="The Type page: the type chart"></td>
<td><img src="docs/screenshots/ability.png" alt="The Ability page: the text and the reaction of an ability"></td>
</tr></table>
<table><tr>
<td><img src="docs/screenshots/move.png" alt="The Move page: the numbers, the flags and the reaction of a move"></td>
<td><img src="docs/screenshots/item.png" alt="The Item page: the icon, the effects and the texts of an item"></td>
</tr></table>
<table><tr>
<td><img src="docs/screenshots/machine.png" alt="The TM/HM page: the Pokémon that learn a move"></td>
<td><img src="docs/screenshots/status.png" alt="The Status Condition page: the icon and the numbers of paralysis"></td>
</tr></table>
<table><tr>
<td><img src="docs/screenshots/nature.png" alt="The Nature page: the effect of each nature"></td>
<td><img src="docs/screenshots/leveling-rate.png" alt="The Leveling Rate page: the experience curves"></td>
</tr></table>

### Battle

| Page | What you can do |
| --- | --- |
| **Trainer** | The 949 trainers and their teams, the 280 classes, their models. |
| **Choreography** | The steps of a move animation on a timeline: camera, effects, sounds, poses. A preview plays the move as a battle, with the two Pokémon of your choice, the camera and the effects. |
| **Effect** | The particle effects of the battles, with a live preview. |
| **Environment** | The battle backgrounds: ground, plate or 3D model. |
| **Weather** | The weather of the battles. |
| **Camera** | The place of the camera and of what it looks at, for each size of Pokémon, with a live preview. |

<table><tr>
<td><img src="docs/screenshots/trainer.png" alt="The Trainer page: the class, the team and the messages of a trainer"></td>
<td><img src="docs/screenshots/choreography.png" alt="The Choreography page: the timeline of a move and the battle preview"></td>
</tr></table>
<p align="center"><img src="docs/screenshots/effect.png" alt="The Effect page: the preview of the particles of Thunderbolt and the settings of a layer" width="800"></p>
<p align="center"><img src="docs/screenshots/camera.png" alt="The Camera page: the places of the camera seen from above and from the side, with a preview" width="700"></p>

### Overworld

| Page | What you can do |
| --- | --- |
| **World** | The maps in 3D: paint the tiles, move the warps, the signs and the characters, edit the zones. |
| **Encounter** | The wild Pokémon of each map and the DexNav. |
| **Map Properties** | The settings of each map: name, music, weather, rules, start position, camera, files. |
| **Script** | Read and write the field scripts, with a built-in assembler. |
| **Static Pokémon** | The gifts, the starters and the legendary Pokémon that you meet once. |
| **Shop** | The items of each shop, with their prices. |
| **Story Text** | The texts of the story, with a preview. |
| **Character** · **Player** | Export and import the 3D models of the characters. The pictures and models of the player. |
| **Weather** | The weather of the overworld. |

<p align="center"><img src="docs/screenshots/encounter.png" alt="The Encounter page: the wild Pokémon of a route" width="800"></p>
<table><tr>
<td><img src="docs/screenshots/map-properties.png" alt="The Map Properties page: the settings of a map"></td>
<td><img src="docs/screenshots/script.png" alt="The Script page: the field scripts with the assembler"></td>
</tr></table>
<table><tr>
<td><img src="docs/screenshots/shop.png" alt="The Shop page: the items of a shop, with their prices"></td>
<td><img src="docs/screenshots/static-pokemon.png" alt="The Static Pokémon page: the first starter"></td>
</tr></table>
<table><tr>
<td><img src="docs/screenshots/story-text.png" alt="The Story Text page: the lines of a text file"></td>
<td><img src="docs/screenshots/character.png" alt="The Character page: the 3D model of a character"></td>
</tr></table>

### Look and sound

| Page | What you can do |
| --- | --- |
| **Layout** | The screens and menus of the game, as pictures you can replace. |
| **Music** | Listen to the musics, the jingles and the sound effects. Export them as WAV or MP3. Replace them with your own files. |
| **Title Screen** | The logo, the Pokémon, the 3D scenes and the options of the title screen, with a preview. |
| **Font** | See the fonts of the game. Draw over the sheet of glyphs, or make the glyphs from a font of your computer. |

<table><tr>
<td><img src="docs/screenshots/title.png" alt="The Title Screen page: the logo and the preview of the title screen"></td>
<td><img src="docs/screenshots/player.png" alt="The Player page: the pictures and the models of the player"></td>
</tr></table>
<p align="center"><img src="docs/screenshots/font.png" alt="The Font page: the glyphs of the system font" width="800"></p>

## Build and run

You need the [Rust toolchain](https://rustup.rs) (stable). The **Run** button of the Home page builds the plugin: it also needs [devkitPro](https://devkitpro.org) with
devkitARM.

```
cargo run --release
```

The first build takes a few minutes. After that, a change compiles again in a few seconds.

| Variable | Effect |
| --- | --- |
| `SANGO_WORKSPACE` | Use another folder than `%APPDATA%\SangoStudio\workspace`. |
| `SANGO_BACKEND` | `vulkan` (default), `dx12` or `gl`. Try another one if the window does not open. |
| `SANGO_PAGE` | Open a page at start, by its place in the side bar (`2` is Species). |
| `SANGO_DUMP` | The dump that the tests use. Without it, the tests that need the game are skipped. |

```
cargo test --workspace
```

## For developers

The code is one crate per page in `module/`, plus a few shared crates:

| Crate | Role |
| --- | --- |
| `core` | The file formats of the game (archives, textures, models, texts) and the SD card. No interface. |
| `ui` | The theme, the widgets and the keyboard navigation that all the pages share. |
| `species_base` | The names, the data and the icons of the species, and the menus of types, for the other pages. |
| `stage` | The preview of the Choreography page: the steps played as a battle, drawn on the processor. |
| `pack` | The format of the packs and the library of installed packs. |

To add a page: copy a small crate (for example `module/nature`), implement `sango_ui::Module`, and add it to the list in
`app/src/main.rs`. The rules of the interface are in [ux-rules.md](docs/ux-rules.md).

More documents: [species packs](docs/species-packs.md) · [trainers](docs/trainers.md) · [encounters](docs/encounter.md) ·
[characters](docs/character.md) · [music](docs/music.md) · [cries](docs/cries.md) · [fonts](docs/font.md) ·
[formulas](docs/formula.md) · [script API](docs/script-api.md).

## Legal

This repository has no data of the game. You need your own copy of Alpha Sapphire and your own dump. Pokémon is a trademark of
Nintendo, Creatures and Game Freak. Sango Studio is a fan project and is not linked to them.

## License

Sango Studio is free software under the [GNU General Public License v3.0 or later](LICENSE).
