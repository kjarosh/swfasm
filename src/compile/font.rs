//! Converts the font tags for the swf crate.

use super::float16;
use super::shape::convert_shape_record;
use crate::source::{DefineFontInfo, Language, Shape, ZoneData, ZoneRecord};
use anyhow::{Context, Result, bail};
use swf::{FontAlignZone, FontInfo, FontInfoFlag, FontV1, SwfStr};

/// Converts a `DefineFont` tag into an `swf::FontV1`.
pub(super) fn convert_define_font(id: u16, glyphs: &[Shape], swf_version: u8) -> Result<FontV1> {
    let font = FontV1 {
        id,
        glyphs: convert_glyphs(glyphs)?,
    };
    check_offsets(&font, swf_version)?;
    Ok(font)
}

/// Converts the shapes of glyphs (`GlyphShapeTable`).
fn convert_glyphs(glyphs: &[Shape]) -> Result<Vec<Vec<swf::ShapeRecord>>> {
    glyphs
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
        .collect()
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

/// Converts a `DefineFontInfo` or `DefineFontInfo2` tag into an
/// `swf::FontInfo`.
pub(super) fn convert_define_font_info(info: &DefineFontInfo, version: u8) -> Result<FontInfo<'_>> {
    // `DefineFontInfo` has no `LanguageCode`.
    if version < 2 && info.language != Language::None {
        bail!("language: DefineFontInfo cannot encode it, DefineFontInfo2 can");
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
        version,
        name: SwfStr::from_bytes(&info.name.0),
        flags,
        language: convert_language(info.language),
        code_table: codes,
    })
}

// TODO Maybe add support to the swf crate? It can't write other values.
fn convert_language(language: Language) -> swf::Language {
    match language {
        Language::None => swf::Language::Unknown,
        Language::Latin => swf::Language::Latin,
        Language::Japanese => swf::Language::Japanese,
        Language::Korean => swf::Language::Korean,
        Language::SimplifiedChinese => swf::Language::SimplifiedChinese,
        Language::TraditionalChinese => swf::Language::TraditionalChinese,
    }
}

/// Converts a `ZONERECORD` into an `swf::FontAlignZone`.
// TODO Maybe add support to the swf crate? It takes the raw bits of `FLOAT16`s,
// and can't write another count of zone data, nor the reserved bits.
pub(super) fn convert_zone_record(zone: &ZoneRecord) -> Result<FontAlignZone> {
    let data = zone
        .data
        .iter()
        .enumerate()
        .map(|(i, data)| convert_zone_data(data).with_context(|| format!("data: zone data #{i}")))
        .collect::<Result<Vec<_>>>()?;
    let [(left, width), (bottom, height)] = data[..] else {
        bail!("data: expected 2 zone data, got {}", data.len());
    };
    Ok(FontAlignZone {
        left,
        width,
        bottom,
        height,
        has_x: zone.mask_x,
        has_y: zone.mask_y,
    })
}

/// Converts a `ZONEDATA` into the bits of its coordinate and range.
fn convert_zone_data(data: &ZoneData) -> Result<(i16, i16)> {
    Ok((
        float16(data.coordinate)
            .context("coordinate")?
            .cast_signed(),
        float16(data.range).context("range")?.cast_signed(),
    ))
}
