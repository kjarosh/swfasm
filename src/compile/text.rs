//! Converts the text tags for the swf crate.
//!
//! The values are checked here, so that errors point to the invalid field.

use super::matrix::convert_matrix;
use super::{rectangle, rgb, rgba, twips, twips_in_bits};
use crate::source::{DefineEditText, DefineText, EditTextLayout, TextAlign, TextRecord};
use anyhow::{Context, Result, bail};
use swf::{EditText, GlyphEntry, Text, TextLayout, Twips};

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
    // offsets and the height.
    let height = record
        .height
        .map(unsigned_twips)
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

/// Converts a `DefineEditText` tag into an `swf::EditText`.
pub(super) fn convert_define_edit_text(edit_text: &DefineEditText) -> Result<EditText<'_>> {
    let swf_edit_text = EditText::new()
        .with_id(edit_text.id)
        .with_bounds(rectangle(&edit_text.bounds).context("bounds")?)
        .with_is_word_wrap(edit_text.word_wrap)
        .with_is_multiline(edit_text.multiline)
        .with_is_password(edit_text.password)
        .with_is_read_only(edit_text.read_only)
        .with_is_auto_size(edit_text.auto_size)
        .with_is_selectable(!edit_text.no_select)
        .with_has_border(edit_text.border)
        .with_was_static(edit_text.was_static)
        .with_is_html(edit_text.html)
        .with_use_outlines(edit_text.use_outlines)
        .with_color(
            edit_text
                .color
                .as_ref()
                .map(rgba)
                .transpose()
                .context("color")?,
        )
        .with_max_length(edit_text.max_length)
        .with_layout(
            edit_text
                .layout
                .as_ref()
                .map(convert_edit_text_layout)
                .transpose()
                .context("layout")?,
        )
        .with_variable_name(edit_text.variable_name.as_swf_str())
        .with_initial_text(
            edit_text
                .initial_text
                .as_ref()
                .map(|text| text.as_swf_str()),
        );

    let font_height = edit_text
        .font_height
        .map(unsigned_twips)
        .transpose()
        .context("font_height")?;
    Ok(match (edit_text.font, &edit_text.font_class, font_height) {
        (None, None, None) => swf_edit_text,
        (Some(font), None, Some(height)) => swf_edit_text.with_font_id(font, height),
        (None, Some(font_class), Some(height)) => {
            swf_edit_text.with_font_class(font_class.as_swf_str(), height)
        }
        // TODO Maybe add support to the swf crate? `EditText` can't have
        // both a font and a font class.
        (Some(_), Some(_), _) => bail!("font_class: can't be written along with font"),
        (None, None, Some(_)) => {
            bail!("font_height: can only be set along with font or font_class")
        }
        (_, _, None) => bail!("font_height: required when font or font_class is set"),
    })
}

fn convert_edit_text_layout(layout: &EditTextLayout) -> Result<TextLayout> {
    Ok(TextLayout {
        align: match layout.align {
            TextAlign::Left => swf::TextAlign::Left,
            TextAlign::Right => swf::TextAlign::Right,
            TextAlign::Center => swf::TextAlign::Center,
            TextAlign::Justify => swf::TextAlign::Justify,
        },
        left_margin: unsigned_twips(layout.left_margin).context("left_margin")?,
        right_margin: unsigned_twips(layout.right_margin).context("right_margin")?,
        indent: twips_in_bits(layout.indent, 16).context("indent")?,
        leading: twips_in_bits(layout.leading, 16).context("leading")?,
    })
}

/// Converts pixels to twips, failing if the value is not a whole number of
/// twips, or does not fit in 16 unsigned bits.
fn unsigned_twips(pixels: f64) -> Result<Twips> {
    let twips = twips(pixels)?;
    if !(0..=0xFFFF).contains(&twips.get()) {
        bail!("{pixels}px is out of range");
    }
    Ok(twips)
}
