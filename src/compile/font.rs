//! Converts the `DefineFont` and `DefineFontInfo` tags for the swf crate.

use super::shape::convert_shape_record;
use crate::source::{DefineFontInfo, Shape};
use anyhow::{Context, Result, bail};
use swf::{FontInfo, FontInfoFlag, FontV1, SwfStr};

/// Converts a `DefineFont` tag into an `swf::FontV1`.
pub(super) fn convert_define_font(id: u16, glyphs: &[Shape], swf_version: u8) -> Result<FontV1> {
    let glyphs = glyphs
        .iter()
        .enumerate()
        .map(|(i, glyph)| {
            glyph
                .records
                .iter()
                .enumerate()
                .map(|(j, record)| {
                    // Glyphs are written with 1 bit of fill style indices and
                    // no bits of line style indices.
                    // TODO Maybe add support to the swf crate? It always
                    // writes these numbers of bits, though `SHAPE` stores them.
                    convert_shape_record(record, 1, 0)
                        .with_context(|| format!("records: record #{j}"))
                })
                .collect::<Result<Vec<_>>>()
                .with_context(|| format!("glyphs: glyph #{i}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let font = FontV1 { id, glyphs };
    check_offsets(&font, swf_version)?;
    Ok(font)
}

/// Fails if the offset of a glyph does not fit in the 16 bits of the offset
/// table.
// TODO Maybe add support to the swf crate? It silently truncates the offsets.
fn check_offsets(font: &FontV1, swf_version: u8) -> Result<()> {
    // Offsets count bytes from the start of the offset table, which has 2
    // bytes per glyph and is followed by the glyphs.
    let mut offset = 2 * font.glyphs.len();
    for (i, glyph) in font.glyphs.iter().enumerate() {
        if offset > 0xFFFF {
            bail!("glyphs: glyph #{i} starts at offset {offset}, which does not fit in 16 bits");
        }
        // The size of the glyph, from a font with only that glyph, whose body
        // is the ID, one offset and the glyph.
        let single = FontV1 {
            id: font.id,
            glyphs: vec![glyph.clone()],
        };
        let mut tag = Vec::new();
        swf::write::write_tag(&swf::Tag::DefineFont(single), swf_version, &mut tag)?;
        let (_, length) = swf::read::Reader::new(&tag, swf_version).read_tag_code_and_length()?;
        offset += length - 4;
    }
    Ok(())
}

/// Converts a `DefineFontInfo` tag into an `swf::FontInfo`.
pub(super) fn convert_define_font_info(
    info: &DefineFontInfo,
    swf_version: u8,
) -> Result<FontInfo<'_>> {
    // TODO Maybe add support to the swf crate? It silently truncates the
    // length of the name.
    if u8::try_from(info.name.0.len()).is_err() {
        bail!("name: too long: {} bytes, at most 255", info.name.0.len());
    }

    // TODO Maybe add support to the swf crate? It always stores codes in 16
    // bits from SWF 6, setting `FontFlagsWideCodes`, and silently truncates
    // codes stored in 8 bits.
    if !info.wide_codes && swf_version >= 6 {
        bail!("wide_codes: codes can't be stored in 8 bits from SWF 6");
    }
    let codes = info
        .codes
        .iter()
        .enumerate()
        .map(|(i, &code)| {
            if !info.wide_codes && code > 0xFF {
                bail!("codes: code #{i}: {code} does not fit in 8 bits");
            }
            Ok(code)
        })
        .collect::<Result<Vec<_>>>()?;

    // TODO Add `FontFlagsANSI` and `FontFlagsShiftJIS`. The swf crate has their
    // bits the other way around than SWF19, and it's unknown which is right.
    let mut flags = FontInfoFlag::empty();
    flags.set(FontInfoFlag::IS_SMALL_TEXT, info.small_text);
    flags.set(FontInfoFlag::IS_ITALIC, info.italic);
    flags.set(FontInfoFlag::IS_BOLD, info.bold);
    flags.set(FontInfoFlag::HAS_WIDE_CODES, info.wide_codes);
    Ok(FontInfo {
        id: info.font,
        version: 1,
        name: SwfStr::from_bytes(&info.name.0),
        flags,
        language: swf::Language::Unknown,
        code_table: codes,
    })
}
