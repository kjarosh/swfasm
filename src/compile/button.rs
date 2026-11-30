//! Converts the `DefineButton`, `DefineButton2`, `DefineButtonCxform` and
//! `DefineButtonSound` tags for the swf crate.
//!
//! The values are checked here, so that errors point to the invalid field.

use super::color_transform::convert_color_transform;
use super::matrix::convert_matrix;
use super::sound::convert_sound_info;
use crate::source::{ButtonCondAction, ButtonRecord, ButtonSound, ColorTransform};
use anyhow::{Context, Result, bail};
use std::borrow::Cow;
use swf::{
    BlendMode, Button, ButtonAction, ButtonActionCondition, ButtonColorTransform, ButtonState,
};

/// Converts a `DefineButton` tag into an `swf::Button`, given the data of its
/// actions.
pub(super) fn convert_define_button<'a>(
    id: u16,
    records: &[ButtonRecord],
    actions: &'a [u8],
) -> Result<Button<'a>> {
    Ok(Button {
        id,
        // Not written in `DefineButton`.
        is_track_as_menu: false,
        records: convert_records(records, 1)?,
        // In `DefineButton`, the swf crate writes only the data of the first
        // action.
        actions: vec![ButtonAction {
            conditions: ButtonActionCondition::empty(),
            action_data: actions,
        }],
    })
}

/// Converts a `DefineButton2` tag into an `swf::Button`, given the data of
/// each of its actions.
pub(super) fn convert_define_button_2<'a>(
    id: u16,
    track_as_menu: bool,
    records: &[ButtonRecord],
    actions: &[ButtonCondAction],
    data: &'a [Cow<'a, [u8]>],
    swf_version: u8,
) -> Result<Button<'a>> {
    let button = Button {
        id,
        is_track_as_menu: track_as_menu,
        records: convert_records(records, 2)?,
        actions: actions
            .iter()
            .zip(data)
            .enumerate()
            .map(|(i, (action, data))| {
                convert_action(action, data).with_context(|| format!("actions: action #{i}"))
            })
            .collect::<Result<_>>()?,
    };
    check_action_offsets(&button, swf_version)?;
    Ok(button)
}

/// Converts the sound of a state transition of a `DefineButtonSound` tag.
pub(super) fn convert_button_sound(sound: &ButtonSound) -> Result<Option<swf::ButtonSound>> {
    // TODO Maybe add support to the swf crate? It writes `ButtonSoundInfo`
    // whenever the sound is not 0.
    match &sound.sound_info {
        Some(sound_info) => Ok(Some((
            sound.sound,
            convert_sound_info(sound_info).context("sound_info")?,
        ))),
        // Written as a 0 sound ID.
        None if sound.sound == 0 => Ok(None),
        None => bail!("sound_info: required when sound is not 0"),
    }
}

/// Converts a `DefineButtonCxform` tag into an `swf::ButtonColorTransform`.
pub(super) fn convert_define_button_cxform(
    button: u16,
    color_transforms: &[ColorTransform],
) -> Result<ButtonColorTransform> {
    Ok(ButtonColorTransform {
        id: button,
        color_transforms: color_transforms
            .iter()
            .enumerate()
            .map(|(i, color_transform)| {
                convert_cxform(color_transform)
                    .with_context(|| format!("color_transforms: color transform #{i}"))
            })
            .collect::<Result<_>>()?,
    })
}

/// Converts a color transform stored as `CXFORM`, failing if it has
/// non-default alpha terms.
fn convert_cxform(color_transform: &ColorTransform) -> Result<swf::ColorTransform> {
    if color_transform.alpha_mult != 1.0 || color_transform.alpha_add != 0 {
        bail!("DefineButtonCxform cannot encode non-default alpha terms");
    }
    convert_color_transform(color_transform)
}

fn convert_records(records: &[ButtonRecord], tag_version: u8) -> Result<Vec<swf::ButtonRecord>> {
    records
        .iter()
        .enumerate()
        .map(|(i, record)| {
            convert_record(record, tag_version).with_context(|| format!("records: record #{i}"))
        })
        .collect()
}

fn convert_record(record: &ButtonRecord, tag_version: u8) -> Result<swf::ButtonRecord> {
    if tag_version < 2 && record.color_transform.is_some() {
        bail!("color_transform: DefineButton cannot encode it, DefineButton2 can");
    }
    let flags = record
        .states
        .iter()
        .fold(0, |flags, &state| flags | state as u8);
    Ok(swf::ButtonRecord {
        states: ButtonState::from_bits_retain(flags),
        id: record.character,
        depth: record.depth,
        matrix: convert_matrix(&record.matrix).context("matrix")?,
        // Not written in `DefineButton`.
        color_transform: record
            .color_transform
            .as_ref()
            .map(convert_color_transform)
            .transpose()
            .context("color_transform")?
            .unwrap_or(swf::ColorTransform::IDENTITY),
        // TODO Add filters and blend modes.
        filters: Vec::new(),
        blend_mode: BlendMode::Normal,
    })
}

fn convert_action<'a>(action: &ButtonCondAction, data: &'a [u8]) -> Result<ButtonAction<'a>> {
    if action.key_press >= 1 << 7 {
        bail!("key_press: {} does not fit in 7 bits", action.key_press);
    }
    let flags = action
        .conditions
        .iter()
        .fold(0, |flags, &condition| flags | condition as u16);
    Ok(ButtonAction {
        conditions: ButtonActionCondition::from_bits_retain(
            flags | u16::from(action.key_press) << 9,
        ),
        action_data: data,
    })
}

/// Fails if `ActionOffset` or the `CondActionSize` of an action of a
/// `DefineButton2` tag does not fit in 16 bits.
// TODO Maybe add support to the swf crate? It silently truncates them.
fn check_action_offsets(button: &Button, swf_version: u8) -> Result<()> {
    // Without actions, `ActionOffset` is 0, and the last action has no size.
    let Some((_, actions)) = button.actions.split_last() else {
        return Ok(());
    };
    // The size of the records, from a button without actions, whose body is
    // the ID, the flags, `ActionOffset` and the records.
    let without_actions = Button {
        id: button.id,
        is_track_as_menu: button.is_track_as_menu,
        records: button.records.clone(),
        actions: Vec::new(),
    };
    let mut tag = Vec::new();
    swf::write::write_tag(
        &swf::Tag::DefineButton2(Box::new(without_actions)),
        swf_version,
        &mut tag,
    )?;
    let (_, length) = swf::read::Reader::new(&tag, swf_version).read_tag_code_and_length()?;
    // `ActionOffset` counts bytes from its own start, so it is the size of
    // itself and the records.
    let offset = length - 3;
    if offset > 0xFFFF {
        bail!("actions: the actions start at offset {offset}, which does not fit in 16 bits");
    }
    for (i, action) in actions.iter().enumerate() {
        // The size, the conditions and the actions.
        let size = 4 + action.action_data.len();
        if size > 0xFFFF {
            bail!(
                "actions: action #{i}: the record is {size} bytes, which does not fit in 16 bits"
            );
        }
    }
    Ok(())
}
