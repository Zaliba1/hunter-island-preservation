// SPDX-License-Identifier: MPL-2.0
//! Hunter Island 2.02 requests a missing sound as the three save rows slide in.
//! Generate a quiet, original transition only for the absent resource. The guest
//! requests a fixed filename. AudioFile recognizes the PCM container by its header.

use super::{BTreeMap, Cursor, Result};
use hound::{SampleFormat, WavSpec, WavWriter};
use std::collections::btree_map::Entry;

const NAME: &str = "woosh.m4a";
const RATE: u32 = 22_050;
const SAMPLES: u32 = RATE * 160 / 1000;

pub(super) fn supply(overlay: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let Entry::Vacant(slot) = overlay.entry(NAME.into()) else {
        return Ok(());
    };
    let mut buffer = Cursor::new(Vec::new());
    let mut writer = WavWriter::new(
        &mut buffer,
        WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        },
    )?;
    let mut noise = 1u32;
    let (mut fast, mut slow) = (0.0, 0.0);
    for i in 0..SAMPLES {
        // Sweep filtered noise downwards with a smooth attack and release.
        let t = i as f32 / (SAMPLES - 1) as f32;
        let envelope = 4.0 * t * (1.0 - t);
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let sample = (noise >> 16) as f32 / 32768.0 - 1.0;
        fast += (0.52 - 0.34 * t) * (sample - fast);
        slow += 0.055 * (sample - slow);
        writer.write_sample(((fast - slow) * envelope * envelope * 3400.0) as i16)?;
    }
    writer.finalize()?;
    slot.insert(buffer.into_inner());
    Ok(())
}

#[test]
fn menu_swipe_is_short_quiet_decodable_and_never_replaces_existing_audio() {
    let mut overlay = BTreeMap::new();
    overlay.insert(NAME.into(), vec![42]);
    supply(&mut overlay).unwrap();
    assert_eq!(overlay.remove(NAME).unwrap(), [42]);
    supply(&mut overlay).unwrap();
    let data = overlay.remove(NAME).unwrap();
    let audio = crate::audio::AudioFile::read_from_vec(data.clone()).unwrap();
    assert_eq!(audio.audio_description().channels_per_frame, 1);
    assert_eq!(audio.byte_count(), u64::from(SAMPLES) * 2);
    let samples: Vec<_> = hound::WavReader::new(Cursor::new(data)).unwrap()
        .into_samples::<i16>().map(|v| v.unwrap()).collect();
    assert_eq!(samples[0], 0);
    assert_eq!(samples[SAMPLES as usize - 1], 0);
    let peak = samples.iter().map(|x| x.unsigned_abs()).max().unwrap();
    assert!((800..4000).contains(&peak));
}
