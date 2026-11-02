//! Converts the `PlaceObject` tags for the swf crate.
//!
//! The values are checked here, so that errors point to the invalid field.

use super::color_transform::convert_color_transform;
use super::matrix::convert_matrix;
use super::{Compiler, read_data, rgba};
use crate::source::{BlendMode, ClipAction, ClipEvent, PlaceObject, Tag};
use anyhow::{Context, Result, bail};
use std::borrow::Cow;
use swf::{ClipEventFlag, PlaceObjectAction};

/// Data read for a `PlaceObject` tag, which the converted tag borrows.
#[derive(Default)]
pub(super) struct PlaceObjectData<'a> {
    clip_actions: Vec<Cow<'a, [u8]>>,
}

/// Converts a `PlaceObject` tag of any version into an `swf::PlaceObject`.
///
/// The data that the `swf::PlaceObject` refers to, is read into `data`.
pub(super) fn convert<'a>(
    tag: &'a Tag,
    swf_version: u8,
    compiler: &Compiler,
    data: &'a mut PlaceObjectData<'a>,
) -> Result<swf::PlaceObject<'a>> {
    if let Tag::PlaceObject2(place_object) | Tag::PlaceObject3(place_object) = tag
        && let Some(clip_actions) = &place_object.clip_actions
    {
        data.clip_actions = clip_actions
            .iter()
            .enumerate()
            .map(|(i, clip_action)| {
                read_data(&clip_action.actions, swf_version, compiler)
                    .with_context(|| format!("clip_actions: clip action #{i}"))
            })
            .collect::<Result<_>>()?;
    }
    let data: &'a PlaceObjectData = data;

    Ok(match tag {
        Tag::PlaceObject {
            character,
            depth,
            matrix,
            color_transform,
        } => {
            if let Some(color_transform) = color_transform
                && (color_transform.alpha_mult != 1.0 || color_transform.alpha_add != 0)
            {
                bail!("color_transform: PlaceObject cannot encode non-default alpha terms");
            }
            swf::PlaceObject {
                version: 1,
                action: PlaceObjectAction::Place(*character),
                depth: *depth,
                matrix: Some(convert_matrix(matrix).context("matrix")?),
                color_transform: color_transform
                    .as_ref()
                    .map(convert_color_transform)
                    .transpose()
                    .context("color_transform")?,
                ratio: None,
                name: None,
                clip_depth: None,
                class_name: None,
                filters: None,
                background_color: None,
                blend_mode: None,
                clip_actions: None,
                has_image: false,
                is_bitmap_cached: None,
                is_visible: None,
                amf_data: None,
            }
        }
        Tag::PlaceObject2(place_object) => {
            convert_place_object(place_object, 2, &data.clip_actions, swf_version)?
        }
        Tag::PlaceObject3(place_object) => {
            convert_place_object(place_object, 3, &data.clip_actions, swf_version)?
        }
        _ => panic!("not a PlaceObject tag: {tag:?}"),
    })
}

/// Converts a `PlaceObject2` or `PlaceObject3` tag, given the data of its clip
/// actions.
// TODO Add `SurfaceFilterList`.
// TODO Maybe add support to the swf crate? It can't write the reserved bit of
// the flags.
fn convert_place_object<'a>(
    place_object: &'a PlaceObject,
    version: u8,
    clip_action_data: &'a [Cow<'a, [u8]>],
    swf_version: u8,
) -> Result<swf::PlaceObject<'a>> {
    let PlaceObject {
        depth,
        r#move,
        character,
        matrix,
        color_transform,
        ratio,
        name,
        clip_depth,
        clip_actions,
        all_clip_events,
        class_name,
        has_image,
        blend_mode,
        bitmap_cache,
        visible,
        background_color,
    } = place_object;
    if version < 3 {
        let place_object_3_fields = [
            ("class_name", class_name.is_some()),
            ("has_image", *has_image),
            ("blend_mode", blend_mode.is_some()),
            ("bitmap_cache", bitmap_cache.is_some()),
            ("visible", visible.is_some()),
            ("background_color", background_color.is_some()),
        ];
        if let Some((field, _)) = place_object_3_fields.iter().find(|(_, is_set)| *is_set) {
            bail!("{field}: PlaceObject2 cannot encode it, PlaceObject3 can");
        }
    }
    Ok(swf::PlaceObject {
        version,
        action: match (r#move, character) {
            (false, Some(character)) => PlaceObjectAction::Place(*character),
            (true, None) => PlaceObjectAction::Modify,
            (true, Some(character)) => PlaceObjectAction::Replace(*character),
            (false, None) => PlaceObjectAction::None,
        },
        depth: *depth,
        matrix: matrix
            .as_ref()
            .map(convert_matrix)
            .transpose()
            .context("matrix")?,
        color_transform: color_transform
            .as_ref()
            .map(convert_color_transform)
            .transpose()
            .context("color_transform")?,
        ratio: *ratio,
        name: name.as_ref().map(|s| s.as_swf_str()),
        clip_depth: *clip_depth,
        class_name: class_name.as_ref().map(|s| s.as_swf_str()),
        filters: None,
        background_color: background_color
            .as_ref()
            .map(rgba)
            .transpose()
            .context("background_color")?,
        blend_mode: blend_mode.map(convert_blend_mode),
        clip_actions: convert_clip_actions(
            clip_actions.as_deref(),
            all_clip_events.as_deref(),
            clip_action_data,
            swf_version,
        )?,
        has_image: *has_image,
        is_bitmap_cached: bitmap_cache
            .map(byte_bool)
            .transpose()
            .context("bitmap_cache")?,
        is_visible: visible.map(byte_bool).transpose().context("visible")?,
        amf_data: None,
    })
}

/// Converts a byte of 0 or 1 into a bool.
// TODO Maybe add support to the swf crate? It takes these bytes as bools, so it
// can't write other values.
fn byte_bool(value: u8) -> Result<bool> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => bail!("{value} can't be written, only 0 and 1 can"),
    }
}

// TODO Maybe add support to the swf crate? It can't write other values.
fn convert_blend_mode(blend_mode: BlendMode) -> swf::BlendMode {
    match blend_mode {
        BlendMode::Normal => swf::BlendMode::Normal,
        BlendMode::Layer => swf::BlendMode::Layer,
        BlendMode::Multiply => swf::BlendMode::Multiply,
        BlendMode::Screen => swf::BlendMode::Screen,
        BlendMode::Lighten => swf::BlendMode::Lighten,
        BlendMode::Darken => swf::BlendMode::Darken,
        BlendMode::Difference => swf::BlendMode::Difference,
        BlendMode::Add => swf::BlendMode::Add,
        BlendMode::Subtract => swf::BlendMode::Subtract,
        BlendMode::Invert => swf::BlendMode::Invert,
        BlendMode::Alpha => swf::BlendMode::Alpha,
        BlendMode::Erase => swf::BlendMode::Erase,
        BlendMode::Overlay => swf::BlendMode::Overlay,
        BlendMode::HardLight => swf::BlendMode::HardLight,
    }
}

/// Converts the clip actions of a tag, given the data of each of them, with
/// the events that override `AllEventFlags`.
fn convert_clip_actions<'a>(
    clip_actions: Option<&[ClipAction]>,
    all_clip_events: Option<&[ClipEvent]>,
    data: &'a [Cow<'a, [u8]>],
    swf_version: u8,
) -> Result<Option<swf::ClipActions<'a>>> {
    let clip_actions = match (clip_actions, all_clip_events) {
        (Some(clip_actions), _) => clip_actions,
        // `AllEventFlags` is a part of clip actions, so they are written
        // without any.
        (None, Some(_)) => &[],
        (None, None) => return Ok(None),
    };
    let records = clip_actions
        .iter()
        .zip(data)
        .enumerate()
        .map(|(i, (clip_action, data))| {
            convert_clip_action(clip_action, data, swf_version)
                .with_context(|| format!("clip_actions: clip action #{i}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let all_event_flags = match all_clip_events {
        Some(events) => clip_event_flags(events, swf_version).context("all_clip_events")?,
        None => records
            .iter()
            .fold(ClipEventFlag::empty(), |flags, record| {
                flags | record.events
            }),
    };
    Ok(Some(swf::ClipActions {
        all_event_flags,
        records,
    }))
}

fn convert_clip_action<'a>(
    clip_action: &ClipAction,
    data: &'a [u8],
    swf_version: u8,
) -> Result<swf::ClipAction<'a>> {
    Ok(swf::ClipAction {
        events: clip_event_flags(&clip_action.events, swf_version)?,
        key_code: clip_action.key_code,
        action_data: data,
    })
}

/// Converts events to their flags, failing for events that are not supported
/// in the SWF version.
fn clip_event_flags(events: &[ClipEvent], swf_version: u8) -> Result<ClipEventFlag> {
    let mut flags = ClipEventFlag::empty();
    for &event in events {
        let flag = event as u32;
        if swf_version < 6 && flag > 0xFFFF {
            bail!("{event:?} events are not supported before SWF 6");
        }
        flags |= ClipEventFlag::from_bits_retain(flag);
    }
    Ok(flags)
}
