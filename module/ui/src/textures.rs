// Copyright (C) 2026  David Darras
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! Textures that are never destroyed while a frame may still draw them.
//!
//! The graphics layer of the program destroys a texture as soon as the last handle of it is dropped, but the frame that is being drawn
//! may still use the texture: the program then stops with "Texture has been destroyed". It happens when a page forgets its pictures in
//! the frame that drew them (the files changed while the window was in the background, for example).
//!
//! Every texture that the pages make with [`load`] gets a second handle here. [`sweep`], called once for each frame, drops that handle
//! only when no page holds the texture any more and a few frames have passed.

use eframe::egui;
use std::sync::Mutex;

/// How many frames a texture that no page holds lives on.
const FRAMES: u32 = 6;

struct Held {
    handle: egui::TextureHandle,
    /// The number of frames since a page held the texture for the last time.
    idle: u32,
}

static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

/// Makes a texture, like `Context::load_texture`, and keeps it alive for a few frames after the page that made it lets it go.
pub fn load(ctx: &egui::Context, name: impl Into<String>, image: impl Into<egui::ImageData>, options: egui::TextureOptions) -> egui::TextureHandle {
    let handle = ctx.load_texture(name, image, options);
    if let Ok(mut held) = HELD.lock() {
        held.push(Held { handle: handle.clone(), idle: 0 });
    }
    handle
}

/// How the computer draws an icon: the pixels of an icon of the game stay sharp squares, and an icon with a partial transparency
/// is drawn smooth.
pub fn icon_filter(rgba: &[u8]) -> egui::TextureOptions {
    if rgba.chunks_exact(4).any(|pixel| pixel[3] != 0 && pixel[3] != 255) {
        egui::TextureOptions::LINEAR
    } else {
        egui::TextureOptions::NEAREST
    }
}

/// Call it once for each frame: lets go of the textures that nobody holds any more since a few frames.
pub fn sweep(ctx: &egui::Context) {
    let Ok(mut held) = HELD.lock() else { return };
    // The number of holders of each texture: two are the page and this list, one is this list alone. The lock of the manager is let go
    // before a handle can be dropped: dropping a handle takes the same lock.
    let holders: Vec<usize> = {
        let manager = ctx.tex_manager();
        let manager = manager.read();
        held.iter().map(|entry| manager.meta(entry.handle.id()).map_or(0, |meta| meta.retain_count)).collect()
    };
    let mut place = 0;
    held.retain_mut(|entry| {
        if holders[place] <= 1 {
            entry.idle += 1;
        } else {
            entry.idle = 0;
        }
        place += 1;
        entry.idle < FRAMES
    });
}

#[cfg(test)]
mod test {
    use super::*;

    fn image() -> egui::ColorImage {
        egui::ColorImage::new([2, 2], egui::Color32::WHITE)
    }

    /// The list of the textures is one for the whole program, which has one context. Each test has its own context: a sweep of one
    /// test would count the frames of the textures of the other one. So the tests run one at a time.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    #[test]
    fn a_texture_that_a_page_dropped_lives_on_for_a_few_frames() {
        let _alone = alone();
        let ctx = egui::Context::default();
        let handle = load(&ctx, "test_texture", image(), egui::TextureOptions::LINEAR);
        let id = handle.id();
        sweep(&ctx);
        drop(handle);
        for _ in 0..FRAMES - 1 {
            sweep(&ctx);
            assert!(ctx.tex_manager().read().meta(id).is_some(), "the texture is still there");
        }
        // The page holds nothing since FRAMES frames: the list lets go, and the texture is freed.
        sweep(&ctx);
        sweep(&ctx);
        assert!(ctx.tex_manager().read().meta(id).is_none(), "the texture is freed");
    }

    #[test]
    fn a_texture_that_a_page_holds_is_never_dropped() {
        let _alone = alone();
        let ctx = egui::Context::default();
        let handle = load(&ctx, "held_texture", image(), egui::TextureOptions::LINEAR);
        for _ in 0..FRAMES * 3 {
            sweep(&ctx);
        }
        assert!(ctx.tex_manager().read().meta(handle.id()).is_some());
    }

    #[test]
    fn no_page_makes_a_texture_without_this_module() {
        fn scan(folder: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if entry.file_name() != "target" {
                        scan(&path, found);
                    }
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("ui/src/textures.rs") {
                    // The call on a context, which is the one that frees the picture with its last handle.
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    if text.contains(".load_texture(") {
                        found.push(path.display().to_string());
                    }
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut found = Vec::new();
        scan(&root.join("module"), &mut found);
        scan(&root.join("app/src"), &mut found);
        assert!(found.is_empty(), "use gen6_ui::textures::load in: {found:?}");
    }
}
