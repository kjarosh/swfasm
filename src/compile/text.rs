//! Converts the `DefineText` and `DefineText2` tags for the swf crate.
//!
//! The values are checked here, so that errors point to the invalid field.

use super::matrix::convert_matrix;
use super::{rectangle, rgb, rgba, twips, twips_in_bits};
use crate::source::{DefineText, TextRecord};
use anyhow::{Context, Result, bail};
use swf::{GlyphEntry, Text};

/// Converts a `DefineText` or `DefineText2` tag into an `swf::Text`.
pub(super) fn convert_define_text(text: &DefineText, version: u8) -> Result<Text> {
    Ok(Text {
        id: text.id,
        bounds: rectangle(&text.bounds).context("bounds")?,
        matrix: convert_matrix(&text.matrix).context("matrix")?,
        records: text
            .records
            .iter()
            .enumerate()
            .map(|(i, record)| {
                convert_record(record, version).with_context(|| format!("records: record #{i}"))
            })
            .collect::<Result<_>>()?,
    })
}

fn convert_record(record: &TextRecord, version: u8) -> Result<swf::TextRecord> {
    // The swf crate writes the flag of the font from `font_id`, and the height
    // whenever it's set.
    match (record.font, record.height) {
        (Some(_), None) => bail!("height: required when font is set"),
        (None, Some(_)) => bail!("font: required when height is set"),
        _ => {}
    }
    // TODO Maybe add support to the swf crate? It silently truncates the
    // offsets, the height and the count of glyphs.
    let height = record
        .height
        .map(|height| {
            let twips = twips(height)?;
            if !(0..=0xFFFF).contains(&twips.get()) {
                bail!("{height}px is out of range");
            }
            Ok(twips)
        })
        .transpose()
        .context("height")?;
    if u8::try_from(record.glyphs.len()).is_err() {
        bail!(
            "glyphs: too many glyphs: {}, at most 255",
            record.glyphs.len()
        );
    }
    Ok(swf::TextRecord {
        font_id: record.font,
        color: record
            .color
            .as_ref()
            .map(if version == 1 { rgb } else { rgba })
            .transpose()
            .context("color")?,
        x_offset: record
            .x_offset
            .map(|x| twips_in_bits(x, 16))
            .transpose()
            .context("x_offset")?,
        y_offset: record
            .y_offset
            .map(|y| twips_in_bits(y, 16))
            .transpose()
            .context("y_offset")?,
        height,
        glyphs: record
            .glyphs
            .iter()
            .enumerate()
            .map(|(i, glyph)| {
                Ok(GlyphEntry {
                    index: glyph.index,
                    advance: twips(glyph.advance)
                        .context("advance")
                        .with_context(|| format!("glyphs: glyph #{i}"))?
                        .get(),
                })
            })
            .collect::<Result<_>>()?,
    })
}
