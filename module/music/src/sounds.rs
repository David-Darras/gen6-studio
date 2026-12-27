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

//! Finds a sound of the game by its id, as the game will play it: a music and a jingle in their file, a sound effect in the sound archive, a cry in
//! the archive of the cries. The files that the studio wrote on the SD card come before the ones of the game.

use crate::bcsar::{Archive, Kind, Place};
use crate::bcstm::{self, Music};
use crate::synth::{self, Change};
use crate::{ids, xy};
use gen6_core::{Dump, Garc, SdCard};
use gen6_cry::sequence::Sequence;
use gen6_cry::{archive, table, Sound};

/// The sounds of a dump.
pub struct Sounds {
    dump: Dump,
    sd: Option<SdCard>,
    bytes: Vec<u8>,
    archive: Archive,
}

/// What the archive says of a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facts {
    /// How loud the sound is: 1 is the loudness of its data. The sound of [`Sounds::effect`] already has it.
    pub gain: f32,
    /// The player of the sound: a player of sound effects plays one sound at a time.
    pub player: u32,
}

impl Sounds {
    pub fn open(dump: &Dump, sd: Option<&SdCard>) -> Result<Sounds, String> {
        let path = dump.root().join("sound").join(gen6_core::game::Game::sound_archive());
        let game = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let bytes = sd.and_then(|sd| std::fs::read(sd.sound_archive()).ok()).filter(|card| card.len() == game.len()).unwrap_or(game);
        Ok(Sounds { dump: dump.clone(), sd: sd.cloned(), archive: Archive::parse(&bytes)?, bytes })
    }

    /// The place of a sound in the archive.
    fn index(id: u32) -> Option<usize> {
        let streams: &[(u16, u32)] = if gen6_core::game::Game::current().is_x_y() { ids::STREAMS_X_Y } else { &ids::STREAMS };
        streams.iter().chain(crate::effects::places()).find(|(_, other)| *other == id).map(|(index, _)| usize::from(*index))
    }

    /// The id of the sound that has a label in the archive.
    pub fn named(&self, label: &str) -> Option<u32> {
        let place = self.archive.sounds.iter().position(|sound| sound.name == label)?;
        crate::effects::places().iter().find(|(index, _)| usize::from(*index) == place).map(|(_, id)| *id)
    }

    pub fn facts(&self, id: u32) -> Option<Facts> {
        let sound = self.archive.sounds.get(Self::index(id)?)?;
        Some(Facts { gain: f32::from(sound.volume) / 127.0, player: sound.player })
    }

    /// A music or a jingle.
    pub fn stream(&self, id: u32) -> Result<Music, String> {
        let sound = Self::index(id).and_then(|index| self.archive.sounds.get(index)).filter(|sound| sound.kind == Kind::Stream).ok_or_else(|| format!("The game has no music {id}."))?;
        let Place::External(name) = &sound.place else { return Err("The music has no file.".into()) };
        let path = self.dump.root().join("sound").join(name);
        let game = || std::fs::read(&path).map_err(|e| format!("{name}: {e}"));
        if name.ends_with(".aac") {
            return xy::read_music(&game()?, sound.loop_frames);
        }
        let card = self.sd.as_ref().and_then(|sd| std::fs::read(sd.bgm_folder().join(name)).ok()).and_then(|bytes| bcstm::decode(&bytes).ok());
        card.map_or_else(|| bcstm::decode(&game()?), Ok)
    }

    /// A sound effect.
    pub fn effect(&self, id: u32, change: &Change) -> Result<Music, String> {
        let sound = Self::index(id).and_then(|index| self.archive.sounds.get(index)).ok_or_else(|| format!("The game has no sound effect {id}."))?;
        synth::render(&self.bytes, &self.archive, sound, change)
    }

    /// The cry of a Pokémon.
    pub fn cry(&self, species: usize, form: usize) -> Result<Music, String> {
        let voice = table::voice(species, form, 0).ok_or("This Pokémon has no cry.")?;
        let garc = Garc::open(&self.dump.archive(gen6_cry::ARCHIVE)).map_err(|e| e.to_string())?;
        let read = |file: u32| self.sd.as_ref().and_then(|sd| sd.read(&gen6_cry::card_path(file))).or_else(|| garc.first_file(file as usize).map(|bytes| bytes.to_vec())).ok_or("The cry has no file.");
        let sound: Sound = Sequence::read(&read(voice.sequence)?)?.render(&archive::read_archive(&read(voice.wave)?)?);
        Ok(Music { rate: sound.rate, channels: vec![sound.samples], loop_start: None })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With the dump: a cry, a sound effect and a music are found by their ids.
    #[test]
    fn the_sounds_are_found() {
        let Ok(root) = std::env::var("GEN6_DUMP") else { return };
        let sounds = Sounds::open(&Dump::open(&root).unwrap(), None).unwrap();
        assert!(sounds.cry(25, 0).unwrap().frames() > 1000);
        assert!(sounds.stream(ids::GROUP_JINGLE << 16 | 5).unwrap().frames() > 1000);
        let facts = sounds.facts(1048712).unwrap();
        assert!(facts.gain > 0.0 && facts.player >= 2, "{facts:?}");
        assert!(sounds.effect(1048712, &Change { pitch: &|_| 1.0, tempo: 1.0, longest: 5.0 }).unwrap().frames() > 1000);
        let named = sounds.named("SEQ_SE_FLD_036").unwrap();
        assert!(sounds.effect(named, &Change { pitch: &|_| 1.0, tempo: 1.0, longest: 5.0 }).unwrap().frames() > 1000, "{named:#x}");
        assert!(sounds.effect(3, &Change { pitch: &|_| 1.0, tempo: 1.0, longest: 5.0 }).is_err());
    }
}
