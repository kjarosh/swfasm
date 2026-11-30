//! Converts sound records for the swf crate.
//!
//! The values are checked here, so that errors point to the invalid field.

use crate::source::{SoundFormat, SoundInfo, SoundRate, SoundSize, SoundType};
use anyhow::{Result, bail};
use swf::{AudioCompression, SoundEnvelopePoint, SoundEvent};

/// Converts the format, the sampling rate, the size and the type of sound data
/// into an `swf::SoundFormat`.
pub(super) fn convert_sound_format(
    format: SoundFormat,
    rate: SoundRate,
    size: SoundSize,
    r#type: SoundType,
) -> swf::SoundFormat {
    swf::SoundFormat {
        // TODO Maybe add support to the swf crate? It can't write the formats
        // 9 and 12 to 15.
        compression: match format {
            SoundFormat::UncompressedNativeEndian => AudioCompression::UncompressedUnknownEndian,
            SoundFormat::Adpcm => AudioCompression::Adpcm,
            SoundFormat::Mp3 => AudioCompression::Mp3,
            SoundFormat::UncompressedLittleEndian => AudioCompression::Uncompressed,
            SoundFormat::Nellymoser16Khz => AudioCompression::Nellymoser16Khz,
            SoundFormat::Nellymoser8Khz => AudioCompression::Nellymoser8Khz,
            SoundFormat::Nellymoser => AudioCompression::Nellymoser,
            SoundFormat::G711ALaw => AudioCompression::G711ALawPCM,
            SoundFormat::G711MuLaw => AudioCompression::G711MuLawPCM,
            SoundFormat::Aac => AudioCompression::Aac,
            SoundFormat::Speex => AudioCompression::Speex,
        },
        // The swf crate takes the rate in Hz.
        sample_rate: match rate {
            SoundRate::Khz5_5 => 5512,
            SoundRate::Khz11 => 11025,
            SoundRate::Khz22 => 22050,
            SoundRate::Khz44 => 44100,
        },
        is_16_bit: size == SoundSize::Bits16,
        is_stereo: r#type == SoundType::Stereo,
    }
}

/// Converts a `SOUNDINFO` record into an `swf::SoundInfo`.
pub(super) fn convert_sound_info(sound_info: &SoundInfo) -> Result<swf::SoundInfo> {
    // TODO Maybe add support to the swf crate? It writes `SyncStop` and
    // `SyncNoMultiple` as one value, `HasLoops` only when the loop count is
    // larger than 1, and silently truncates the count of envelope points.
    let event = match (sound_info.sync_stop, sound_info.sync_no_multiple) {
        (false, false) => SoundEvent::Event,
        (false, true) => SoundEvent::Start,
        (true, false) => SoundEvent::Stop,
        (true, true) => bail!("sync_stop: can't be set along with sync_no_multiple"),
    };
    let num_loops = match sound_info.loop_count {
        Some(count @ (0 | 1)) => bail!("loop_count: {count} has to be larger than 1"),
        Some(count) => count,
        // Not written when it's 1.
        None => 1,
    };
    let envelope = sound_info
        .envelope
        .as_ref()
        .map(|envelope| {
            if u8::try_from(envelope.len()).is_err() {
                bail!("envelope: too many points: {}, at most 255", envelope.len());
            }
            Ok(envelope
                .iter()
                .map(|point| SoundEnvelopePoint {
                    sample: point.pos44,
                    // The swf crate writes the levels multiplied by 32768,
                    // which gives back the exact value.
                    left_volume: f32::from(point.left_level) / 32768.0,
                    right_volume: f32::from(point.right_level) / 32768.0,
                })
                .collect())
        })
        .transpose()?;
    Ok(swf::SoundInfo {
        event,
        in_sample: sound_info.in_point,
        out_sample: sound_info.out_point,
        num_loops,
        envelope,
    })
}
