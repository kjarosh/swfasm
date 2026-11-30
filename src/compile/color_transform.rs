//! Converts color transforms for the swf crate.
//!
//! The values are checked here, so that errors point to the invalid field.

use super::{check_sbits, fixed8};
use crate::source::ColorTransform;
use anyhow::{Context, Result};
use swf::Fixed8;

pub(super) fn convert_color_transform(
    color_transform: &ColorTransform,
) -> Result<swf::ColorTransform> {
    // Values are stored in at most 15 bits, as their bit count is stored in 4
    // bits.
    let mult = |value: f64| -> Result<Fixed8> {
        let fixed = fixed8(value)?;
        check_sbits(fixed.get().into(), 15, value)?;
        Ok(fixed)
    };
    let add = |value: i16| -> Result<i16> {
        check_sbits(value.into(), 15, value)?;
        Ok(value)
    };
    Ok(swf::ColorTransform {
        r_multiply: mult(color_transform.red_mult).context("red_mult")?,
        g_multiply: mult(color_transform.green_mult).context("green_mult")?,
        b_multiply: mult(color_transform.blue_mult).context("blue_mult")?,
        a_multiply: mult(color_transform.alpha_mult).context("alpha_mult")?,
        r_add: add(color_transform.red_add).context("red_add")?,
        g_add: add(color_transform.green_add).context("green_add")?,
        b_add: add(color_transform.blue_add).context("blue_add")?,
        a_add: add(color_transform.alpha_add).context("alpha_add")?,
    })
}
