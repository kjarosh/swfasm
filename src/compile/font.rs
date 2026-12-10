//! Converts the font tags for the swf crate.

use super::shape::convert_shape_record;
use super::{float16, rectangle};
use crate::source::{
    DefineFont2, DefineFontInfo, FontLayout, Language, Shape, ZoneData, ZoneRecord,
};
use anyhow::{Context, Result, bail};
use swf::{Font, FontAlignZone, FontFlag, FontInfo, FontInfoFlag, FontV1, Glyph, SwfStr, Twips};

/// Converts a `DefineFont` tag into an `swf::FontV1`.
pub(super) fn convert_define_font(id: u16, glyphs: &[Shape], swf_version: u8) -> Result<FontV1> {
    let font = FontV1 {
        id,
        glyphs: convert_glyphs(glyphs)?,
    };
    check_offsets(&font, swf_version)?;
    Ok(font)
}

/// Converts a `DefineFont2` tag into an `swf::Font`.
pub(super) fn convert_define_font_2(font: &DefineFont2, swf_version: u8) -> Result<Font<'_>> {
    // TODO Maybe add support to the swf crate? It silently truncates the count
    // of glyphs.
    if u16::try_from(font.glyphs.len()).is_err() {
        bail!(
            "glyphs: too many glyphs: {}, at most 65535",
            font.glyphs.len()
        );
    }
    check_count(font.codes.len(), font.glyphs.len()).context("codes")?;
    // TODO Maybe add support to the swf crate? It writes such a font without
    // the `CodeTableOffset`, and can't write it with one, like in SWF19.
    if font.glyphs.is_empty() && font.layout.is_none() {
        bail!("layout: required in a font without glyphs");
    }

    let code = |code: u16| {
        if !font.wide_codes && code > 0xFF {
            bail!("{code} does not fit in 8 bits");
        }
        Ok(code)
    };

    let codes = font
        .codes
        .iter()
        .enumerate()
        .map(|(i, &c)| code(c).with_context(|| format!("codes: code #{i}")))
        .collect::<Result<Vec<_>>>()?;
    let mut glyphs: Vec<_> = convert_glyphs(&font.glyphs)?
        .into_iter()
        .zip(codes)
        .map(|(shape_records, code)| Glyph {
            shape_records,
            code,
            advance: 0,
            bounds: None,
        })
        .collect();
    let layout = font
        .layout
        .as_ref()
        .map(|layout| convert_font_layout(layout, &mut glyphs, code))
        .transpose()
        .context("layout")?;

    let mut flags = FontFlag::empty();
    flags.set(FontFlag::HAS_LAYOUT, layout.is_some());
    flags.set(FontFlag::IS_SHIFT_JIS, font.shift_jis);
    flags.set(FontFlag::IS_SMALL_TEXT, font.small_text);
    flags.set(FontFlag::IS_ANSI, font.ansi);
    flags.set(FontFlag::HAS_WIDE_OFFSETS, font.wide_offsets);
    flags.set(FontFlag::HAS_WIDE_CODES, font.wide_codes);
    flags.set(FontFlag::IS_ITALIC, font.italic);
    flags.set(FontFlag::IS_BOLD, font.bold);
    let font = Font {
        version: 2,
        id: font.id,
        name: SwfStr::from_bytes(&font.name.0),
        language: convert_language(font.language),
        layout,
        glyphs,
        flags,
    };
    check_wide_offsets(&font, swf_version)?;
    Ok(font)
}

/// Fails if the offsets of a font without `FontFlagsWideOffsets` do not fit in
/// 16 bits.
// TODO Maybe add support to the swf crate? It silently sets the flag and writes
// wide offsets.
fn check_wide_offsets(font: &Font, swf_version: u8) -> Result<()> {
    if font.flags.contains(FontFlag::HAS_WIDE_OFFSETS) {
        return Ok(());
    }
    let mut tag = Vec::new();
    swf::write::write_tag(
        &swf::Tag::DefineFont2(Box::new(font.clone())),
        swf_version,
        &mut tag,
    )?;
    let (_, length) = swf::read::Reader::new(&tag, swf_version).read_tag_code_and_length()?;
    // The flags follow the ID.
    let flags = FontFlag::from_bits_truncate(tag[tag.len() - length + 2]);
    if flags.contains(FontFlag::HAS_WIDE_OFFSETS) {
        bail!("wide_offsets: must be true, as the offsets do not fit in 16 bits");
    }
    Ok(())
}

/// Converts the layout of a font, setting the advances and bounds of its
/// glyphs, whose codes are converted with `code`.
fn convert_font_layout(
    layout: &FontLayout,
    glyphs: &mut [Glyph],
    code: impl Fn(u16) -> Result<u16>,
) -> Result<swf::FontLayout> {
    check_count(layout.advances.len(), glyphs.len()).context("advances")?;
    check_count(layout.bounds.len(), glyphs.len()).context("bounds")?;
    for (i, (glyph, (advance, bounds))) in glyphs
        .iter_mut()
        .zip(layout.advances.iter().zip(&layout.bounds))
        .enumerate()
    {
        // TODO Allow other values. They are `SI16` in SWF19, but unsigned in the
        // swf crate, and it's unknown which is right.
        if i16::try_from(*advance).is_err() {
            bail!("advances: advance #{i}: {advance} is too large, at most 32767");
        }
        glyph.advance = *advance;
        glyph.bounds = Some(rectangle(bounds).with_context(|| format!("bounds: rectangle #{i}"))?);
    }

    // TODO Maybe add support to the swf crate? It silently truncates the
    // count.
    if u16::try_from(layout.kerning.len()).is_err() {
        bail!(
            "kerning: too many records: {}, at most 65535",
            layout.kerning.len()
        );
    }
    let kerning = layout
        .kerning
        .iter()
        .enumerate()
        .map(|(i, record)| {
            let context = || format!("kerning: record #{i}");
            Ok(swf::KerningRecord {
                left_code: code(record.left_code)
                    .context("left_code")
                    .with_context(context)?,
                right_code: code(record.right_code)
                    .context("right_code")
                    .with_context(context)?,
                adjustment: Twips::new(record.adjustment.into()),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(swf::FontLayout {
        ascent: layout.ascent,
        descent: layout.descent,
        leading: layout.leading,
        kerning,
    })
}

/// Fails if a table of a font does not have one entry per glyph.
fn check_count(count: usize, num_glyphs: usize) -> Result<()> {
    if count != num_glyphs {
        bail!("expected one per glyph ({num_glyphs}), got {count}");
    }
    Ok(())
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
