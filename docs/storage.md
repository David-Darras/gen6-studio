# Where the files are

Gen6 Studio keeps all its files in a folder of the computer, the workspace: `%APPDATA%\Gen6Studio\workspace` (the variable `GEN6_WORKSPACE` chooses another folder). The folder `gen6-studio` of the SD card only gets the files that the plugin reads, and the studio copies them there each time that it writes them. The two folders have the same layout.

Each folder is named for what it holds. The files that replace a file of the game are named by the number of the file in the game archive (`98.bin`) and a folder also has `index.bin`, the list of its files for the plugin.

| Folder | Content | SD card |
| --- | --- | --- |
| `species/table.bin` | The species, the forms and the model places of the packs. | yes |
| `species/registry.json`, `species/packs/` | The numbers of the species of the packs, and the packs themselves (some hundreds of megabytes). | no |
| `species/data/<species>_<form>.bin` | The data of the species and of the forms that you changed. | yes |
| `species/pokedex_data.bin` | The Pokédex data (shapes and chains of forms). | yes |
| `species/icon/<file>.bin` | The icons of the species that you changed (archive 91). | yes |
| `species/cry/<file>.bin` | The wave archives of the cries that you replaced (archive 100). | yes |
| `species/level_up_moves/<file>.bin` | The level-up moves (archive 191): `<file>` is the place of the form in the archive. | yes |
| `species/egg_moves/<species>.bin` | The egg moves (archive 190). | yes |
| `species/evolution/<file>.bin` | The evolutions (archive 192): `<file>` is the place of the form in the archive. | yes |
| `trainer/data/<n>.bin`, `trainer/pokemon/<n>.bin`, `trainer/class/<n>.bin` | The data, the teams and the classes of the trainers that you changed (archives 36, 38 and 37). | yes |
| `leveling_rate/<rate>.bin` | The experience tables (archive 194). | yes |
| `game_text/<language>/<file>.bin` | The texts that you changed (archives 71 to 78): `ja`, `ja_kanji`, `en`, `fr`, `it`, `de`, `es`, `ko`. | yes |
| `ability/`, `move/data/`, `move/custom/`, `item/data/`, `item/custom/`, `type/` | The new and the changed abilities, moves, items and types. | yes |
| `item/icon/<file>.bin` | The item icons that you changed or that a pack replaces (archive 92): the files of the archive, compressed, and the list `index.bin`. | yes |
| `item/icon_state.json` | The item icon files that the packs wrote: Studio erases them when no pack asks for them. | no |
| `choreography/` | The choreographies of the moves (the steps of the camera, the effects, the sounds and the poses): the files `<n>.bin` of the archive of the move choreographies, compressed, and the list `index.bin`. | yes |
| `effect/` | The particle effects of the battles: the files `<n>.bin` of the archive of the effects, compressed, and the list `index.bin`. | yes |
| `script/field/`, `script/ai/`, `script/amie/` | The scripts that the user changed: the files `<n>.bin` of the archive of the field scripts, of the AI of the trainers and of Pokémon-Amie, compressed, and the list `index.bin` of each folder. | yes |
| `dexnav/` | The screen of the DexNav (pictures and places of the Pokémon): the file `0.bin` of the archive 248, compressed, and the list `index.bin`. | yes |
| `species/model/` | The 3D models of the packs: the list `0.raw`, `index.bin` and the files `<n>.pc` (8 for each model). Made again from the packs. | yes, and only there |
| `formula/` | The formulas of the statistics and the shiny chance: `formulas.txt` (the text of the formulas that the user changed, for the studio) and `formulas.bin` (the programs, for the plugin). | yes |
| `nature/` | The effect of each nature on the five statistics, in percent, and the new natures: `natures.csv`. | yes |
| `font/` | The fonts that the user replaced: the file `<n>.bin` of the archive 167 (the bytes of a `.bcfnt` file, not compressed), and the list `index.bin`. | yes |
| `overworld/model/` | The packs of the models of the characters that the user changed or swapped: the file `<pack>.bin` of the archive 21 (not compressed), and the list `index.bin`. | yes |
| `code/`, `move/code/` | The code of the Code page. | no |
| `overworld/land`, `overworld/area`, `overworld/matrix`, `overworld/zone`, `overworld/model` | The blocks, the tilesets, the matrices, the zones (the events, and the wild Pokémon of the Encounter page) and the models of the characters that the Overworld page writes. | yes, on the SD card only |
| `reload.bin` | The counter that tells the plugin that a file changed. | yes |

All that the studio writes is in the folder `gen6-studio`, the 3D models too (they are only on the SD card, not on the computer). The older models in `sango/pokemodel` move in at the next opening.

The Overworld page keeps its own settings (the last block, the stars of the catalogue) in `overworld/` of the workspace. The scripts and the text files of the maps (`scripts.txt`, the events) stay in the folder `gen6` of the SD card, because the editors of the plugin write them too.

When the studio opens the SD card, the maps that the older editor wrote in `gen6` (`land`, `area`, `matrix`, `zone`, `overworld_model`) come to `overworld/`, and the files that older versions wrote there come to the workspace and get their new place (`pokemon/data` is now `species/data`, `pokemon/experience` is `leveling_rate`, `text` is `game_text`, the files by species and form of the moves and of the evolutions get the number of their file), and the SD card keeps only the files of the list above.
