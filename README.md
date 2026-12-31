> [!WARNING]
> **This is not a stable version. Read this before you download.**
>
> - **Back up your save first.** This version can corrupt it.
> - **The game or your console can crash.** This is normal for now: I have not finished porting, testing and debugging everything.
> - **Do not start your ROM hack yet.** For now, only experiment. I will say here when a stable version is ready.

<p align="center">
  <img src="app/assets/logo_256.png" alt="The logo of Gen6 Studio" width="128">
</p>

<h1 align="center">Gen6 Studio</h1>

<p align="center">
  An editor for <b>Pokémon X, Y, Omega Ruby and Alpha Sapphire</b>. No code needed.
</p>

<p align="center"><img src="docs/screenshots/tour.gif" alt="A tour of Gen6 Studio" width="900"></p>

## What can you edit?

- **Pokémon:** species, moves, abilities, items, types, natures, TM/HM.
- **Battle:** trainers, move animations, effects, backgrounds, weather, camera.
- **World:** 3D maps, wild Pokémon, shops, scripts, story texts, characters.
- **Look and sound:** screens, music, title screen, font.
- **Tools:** save editor, new species packs, check of your hack, package to share.

Gen6 Studio never changes the files of the game. It reads your **dump** of the game and writes your changes
on the **SD card**. The [Gen6 plugin](https://github.com/David-Darras/gen6-studio-plugin), in the game, reads them.

## Download

Get the program of your system from the [latest release](https://github.com/David-Darras/gen6-studio/releases/latest):
`gen6-studio-windows.exe` or `gen6-studio-linux` (on Linux, allow it to run: `chmod +x gen6-studio-linux`).
Put it in its own folder and start it. There is nothing else to install: press **Update** on the Home page to get the next
versions. Then go to [First start](#3-first-start).

## Build from the sources (for coders, Windows, step by step)

Use the normal Windows terminal for these steps (open the Start menu, type `PowerShell`).
**Do not** use the MSYS2 window of devkitPro.

### 1. Install the tools

1. [Git](https://git-scm.com/download/win): keep the default choices.
2. [Rust](https://rustup.rs): run `rustup-init.exe`. When it asks for the **Visual Studio C++ Build Tools**,
   accept and select **Desktop development with C++**.

Close the terminal and open a new one.

### 2. Download and start Gen6 Studio

Type these commands one by one:

```powershell
git clone https://github.com/David-Darras/gen6-studio.git
```

```powershell
cd gen6-studio
```

```powershell
cargo run --release
```

The first time takes several minutes. Then the window opens.
Next time, open a terminal, go into the folder (`cd gen6-studio`) and type `cargo run --release`.

To update to the latest version, press **Update** on the Home page: it gets the new version of Gen6 Studio and of the plugin with git, builds Gen6 Studio and starts it again. The first time, type `git pull` in the folder to get this button.

### 3. First start

The **Home** page shows a **Getting started** list. Follow it:

1. **Dump the romfs** of the base game (version 1.0), **before** you install the update.
   In Azahar: right click the game, then **Dump RomFS**.
2. **Install the update** (X and Y: 1.5, Omega Ruby and Alpha Sapphire: 1.4), then dump it the same way.
3. **SD card folder:** select the SD card (in Azahar: **File > Open Azahar Folder**, then `sdmc`;
   on a 3DS: the root of the card). Gen6 Studio makes its folder `gen6-studio` in it.
4. **Install the plugin:** see the [plugin guide](https://github.com/David-Darras/gen6-studio-plugin#install-windows-step-by-step).
   Studio does not work in the game without it.

### Optional: the Run button

The **Run** button of the Home page puts the plugin on the SD card and starts the game. It works on Windows and on Linux.
It asks for the program of Azahar and for your game file, and says what is wrong with each one. It downloads the plugin of the
game by itself: there is nothing to build and no file to edit.

**Set up everything**, next to the name of the program, does what it can by itself and lists what is left for you.

To build the plugin from its sources, tick **Build the plugin from its sources**. The card then asks for the plugin folder
(press **Download the plugin**, it needs git) and for devkitPro with 3gxtool (see the plugin guide). You do not need this button to use Studio.

## Problems

| Problem | Solution |
|---|---|
| `cargo` is not recognized | Close the terminal and open a new one. |
| `linker ... not found` or an error about `cl.exe` | Install the Visual Studio C++ Build Tools (step 1). |
| `could not determine which binary to run` | Your copy is old: type `git pull`. |
| The window does not open | Type `$env:GEN6_BACKEND = "dx12"` (or `"gl"`), then `cargo run --release`. |

## Use of AI

I did all the reverse engineering myself, with IDA Pro: how the game works, and the formats of its archives and of its files. I understood and documented them by hand.

I use an AI coding assistant (Claude, by Anthropic) a lot on this project:

- for the refactors;
- to write the visual part of the application and to make something nice with egui.

It also helped me a lot to learn the world of 3D and how to use Blender.

I do the code reviews, and I test the changes in the game. I can debug and reverse alone, and I do not need the AI for that.

## For developers

One crate for each page in `module/`, plus the shared crates `core` (file formats), `ui` (widgets),
`species_base`, `stage` and `pack`. To add a page: copy a small crate such as `module/nature`, implement
`gen6_ui::Module`, and add it to `app/src/main.rs`.

```
cargo test --workspace
```

To start a tool of a module: `cargo run -p gen6-pack --bin <name>`.
Variables: `GEN6_WORKSPACE`, `GEN6_BACKEND` (`vulkan`, `dx12`, `gl`), `GEN6_PAGE`, `GEN6_DUMP` (dump for the tests).

## Legal and license

This repository has no data of the game. You need your own copy of the game and your own dump.
Pokémon is a trademark of Nintendo, Creatures and Game Freak. Gen6 Studio is a fan project and is not linked to them.

Gen6 Studio is free software under the [GNU General Public License v3.0 or later](LICENSE).
