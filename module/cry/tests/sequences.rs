//! With the dump: every sequence of the cries is read and written without a change, and the settings of the studio are read back.

use gen6_core::{Dump, Garc};
use gen6_cry::sequence::{Sequence, Settings};
use gen6_cry::ARCHIVE;

#[test]
fn every_sequence_of_the_game_is_read_and_changed() {
    let Ok(dir) = std::env::var("GEN6_DUMP") else { return };
    let dump = Dump::open(&dir).unwrap();
    let garc = Garc::open(&dump.archive(ARCHIVE)).unwrap();
    let wanted = Settings { volume: 50, pitch: -3, speed: 150, glide_start: 6, glide_end: -6, vibrato: 40, vibrato_speed: 90, fade: 500 };
    let mut count = 0;
    let mut largest = 0;
    for file in 0.. {
        let Some(bytes) = garc.first_file(file) else { break };
        if !bytes.starts_with(b"CSEQ") {
            break;
        }
        let sequence = Sequence::read(bytes).unwrap_or_else(|error| panic!("file {file}: {error}"));
        assert_eq!(sequence.write(), bytes, "file {file}");
        assert_eq!(Settings::default().apply(&sequence, 1.0).write(), bytes, "file {file}");
        let changed = wanted.apply(&sequence, 1.0).write();
        largest = largest.max(changed.len());
        let read = Sequence::read(&changed).unwrap_or_else(|error| panic!("file {file}: {error}"));
        assert_eq!(read.write(), changed);
        let back = Settings::read(&sequence, &read);
        assert!(back.volume.abs_diff(50) <= 2 && back.speed.abs_diff(150) <= 2 && back.fade.abs_diff(500) <= 12, "file {file}: {back:?}");
        assert_eq!((back.pitch, back.glide_start, back.glide_end, back.vibrato, back.vibrato_speed), (-3, 6, -6, 40, 90), "file {file}: {back:?}");
        count += 1;
    }
    println!("{count} sequences, the largest changed one has {largest} bytes");
    assert!(count > 3000);
}
