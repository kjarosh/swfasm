//! Compiles the textual (RON) representation of a SWF file into a SWF file.

mod button;
mod color_transform;
mod font;
mod matrix;
mod place_object;
mod shape;
mod sound;
mod text;
mod video;

use crate::files::{FileProvider, NoFiles};
use crate::source::{
    Color, CsmTableHint, Data, GridFit, ImportedAsset, NamedFrame, Rect, Swf, Tag,
};
use anyhow::{Context, Result, anyhow, bail};
use half::f16;
use place_object::PlaceObjectData;
use ron::extensions::Extensions;
use std::borrow::Cow;
use std::fmt::Display;
use swf::{
    ButtonSounds, CsmTextSettings, DefineBinaryData, DefineBitsJpeg3, DefineSceneAndFrameLabelData,
    DoAbc2, DoAbc2Flag, ExportedAsset, FileAttributes, Fixed8, Fixed16, FontThickness, FrameLabel,
    FrameLabelData, Header, NameCharacter, ProductInfo, Rectangle, RemoveObject, Sound, StartSound,
    SwfStr, SymbolClassLink, TagCode, TextGridFit, Twips,
};

/// Compiles SWF files, with the settings that compiling depends on.
///
/// ```
/// use swfasm::Compiler;
/// use swfasm::source::Tag;
///
/// let compiler = Compiler::new();
/// let mut swf = compiler.parse("Swf(version: 10)")?;
/// swf.tags.extend([Tag::ShowFrame, Tag::ShowFrame, Tag::End]);
///
/// let bytes = compiler.compile(&swf)?;
/// assert_eq!(&bytes[..4], b"FWS\x0a"); // uncompressed, version 10
///
/// swf.version = 11;
/// let bytes = compiler.compile(&swf)?;
/// assert_eq!(&bytes[..4], b"FWS\x0b"); // uncompressed, version 11
///
/// // Values that parse but can't be encoded result in errors.
/// let err = compiler.compile_str("Swf(
///     version: 10,
///     tags: [SetBackgroundColor(Rgba(0, 0, 0, 0))],
/// )").unwrap_err();
/// assert!(format!("{err:#}").contains("the color has alpha, but is stored as RGB"));
/// # Ok::<(), anyhow::Error>(())
/// ```
#[derive(Clone)]
pub struct Compiler<'a> {
    files: &'a dyn FileProvider,
    #[cfg(feature = "asc")]
    asc: Option<crate::asc::AscConfig>,
}

impl Default for Compiler<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> Compiler<'a> {
    /// A compiler with the default settings.
    pub fn new() -> Self {
        Self {
            files: &NoFiles,
            #[cfg(feature = "asc")]
            asc: None,
        }
    }

    /// Reads the files that sources refer to from `files`.
    ///
    /// Without it, sources that refer to files fail to compile.
    pub fn with_files(mut self, files: &'a dyn FileProvider) -> Self {
        self.files = files;
        self
    }

    /// Compiles ActionScript 3 with asc, from the given files.
    ///
    /// Without it, sources that use asc fail to compile.
    ///
    /// Requires the `asc` feature.
    #[cfg(feature = "asc")]
    pub fn with_asc(mut self, config: crate::asc::AscConfig) -> Self {
        self.asc = Some(config);
        self
    }

    /// Parses the textual representation of a SWF file.
    ///
    /// ```
    /// let compiler = swfasm::Compiler::new();
    /// let swf = compiler.parse("Swf(
    ///     version: 10,
    ///     num_frames: 2,
    ///     tags: [ShowFrame],
    /// )")?;
    /// assert_eq!(swf.version, 10);
    /// assert_eq!(swf.num_frames, Some(2));
    /// assert_eq!((swf.stage.width, swf.stage.height), (550.0, 400.0));
    /// assert_eq!(swf.frame_rate, 24.0);
    /// assert_eq!(swf.tags.len(), 1);
    ///
    /// // Syntax errors point to the line and column.
    /// let err = compiler.parse("Swf(
    ///     version: 10
    ///     tags: [ShowFrame],
    /// )").unwrap_err();
    /// assert_eq!(format!("{err:#}"), "3:5: Expected comma");
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn parse(&self, text: &str) -> Result<Swf> {
        Ok(ron::Options::default()
            .with_default_extension(Extensions::IMPLICIT_SOME | Extensions::UNWRAP_VARIANT_NEWTYPES)
            .from_str(text)?)
    }

    /// Compiles the textual representation of a SWF file into SWF bytes.
    ///
    /// This is [`parse`](Self::parse) followed by [`compile`](Self::compile),
    /// so it fails if either of them does.
    pub fn compile_str(&self, text: &str) -> Result<Vec<u8>> {
        self.compile(&self.parse(text)?)
    }

    /// Compiles a SWF file into SWF bytes.
    pub fn compile(&self, swf: &Swf) -> Result<Vec<u8>> {
        let mut tags = Vec::new();
        write_tags(&swf.tags, swf.version, self, &mut tags)?;
        let num_frames = num_frames(swf.num_frames, &swf.tags)?;

        let header = Header {
            compression: swf::Compression::None,
            version: swf.version,
            stage_size: rectangle(&swf.stage).context("stage")?,
            frame_rate: fixed8(swf.frame_rate).context("frame rate")?,
            num_frames,
        };

        let mut output = Vec::new();
        swf::write::write_swf_raw_tags(&header, &tags, &mut output)?;
        Ok(output)
    }
}

/// Converts pixels to twips, failing if the value is not a whole number of twips.
fn twips(pixels: f64) -> Result<Twips> {
    let twips = Twips::from_pixels(pixels);
    if twips.to_pixels() != pixels {
        bail!("{pixels}px is not a whole number of twips");
    }
    Ok(twips)
}

fn add_twips(a: Twips, b: Twips) -> Result<Twips> {
    let sum = a.get().checked_add(b.get()).context("value too large")?;
    Ok(Twips::new(sum))
}

/// Converts a number to 8.8 fixed point, failing if it is not exactly representable.
fn fixed8(value: f64) -> Result<Fixed8> {
    let fixed = Fixed8::from_f64(value);
    if fixed.to_f64() != value {
        bail!("{value} is not representable as an 8.8 fixed point number");
    }
    Ok(fixed)
}

/// Converts a number to 16.16 fixed point, failing if it is not exactly representable.
fn fixed16(value: f64) -> Result<Fixed16> {
    let fixed = Fixed16::from_f64(value);
    if fixed.to_f64() != value {
        bail!("{value} is not representable as a 16.16 fixed point number");
    }
    Ok(fixed)
}

/// Converts a number to the bits of a 16-bit floating point number (`FLOAT16`),
/// failing if it is not exactly representable.
fn float16(value: f64) -> Result<u16> {
    let float = f16::from_f64(value);
    if float.to_f64() != value {
        bail!("{value} is not representable as a 16-bit floating point number");
    }
    Ok(float.to_bits())
}

/// Converts bytes to a null-terminated `SwfStr`, failing if they contain a null
/// byte.
fn null_terminated_bytes(bytes: &[u8]) -> Result<&SwfStr> {
    if let Some(offset) = bytes.iter().position(|&byte| byte == 0) {
        bail!("null byte at offset {offset}, which would end the string early");
    }
    Ok(SwfStr::from_bytes(bytes))
}

/// Converts pixels to twips, failing if the value is not a whole number of
/// twips, or does not fit in `num_bits` signed bits.
fn twips_in_bits(pixels: f64, num_bits: u32) -> Result<Twips> {
    let twips = twips(pixels)?;
    check_sbits(twips.get(), num_bits, format!("{pixels}px"))?;
    Ok(twips)
}

/// Converts a color stored as `RGB`, failing if it has alpha.
fn rgb(color: &Color) -> Result<swf::Color> {
    if color.a.is_some() {
        bail!("the color has alpha, but is stored as RGB");
    }
    Ok(swf::Color {
        r: color.r,
        g: color.g,
        b: color.b,
        a: 255,
    })
}

/// Converts a color stored as `RGBA`, failing if it has no alpha.
fn rgba(color: &Color) -> Result<swf::Color> {
    let Some(a) = color.a else {
        bail!("the color has no alpha, but is stored as RGBA");
    };
    Ok(swf::Color {
        r: color.r,
        g: color.g,
        b: color.b,
        a,
    })
}

/// Fails if `raw`, the encoding of `value`, does not fit in `num_bits` signed
/// bits.
fn check_sbits(raw: i32, num_bits: u32, value: impl Display) -> Result<()> {
    let limit = 1 << (num_bits - 1);
    if !(-limit..limit).contains(&raw) {
        bail!("{value} is out of range");
    }
    Ok(())
}

/// Converts named frames for the swf crate.
fn frame_label_data(frames: &[NamedFrame]) -> Vec<FrameLabelData<'_>> {
    frames
        .iter()
        .map(|frame| FrameLabelData {
            frame_num: frame.frame,
            label: frame.name.as_swf_str(),
        })
        .collect()
}

/// Converts imported assets for the swf crate.
// TODO Maybe add support to the swf crate? It can't write a count that doesn't
// match the assets.
fn imported_assets(assets: &[ImportedAsset]) -> Vec<ExportedAsset<'_>> {
    assets
        .iter()
        .map(|asset| ExportedAsset {
            id: asset.character,
            name: asset.name.as_swf_str(),
        })
        .collect()
}

/// Converts a rectangle in pixels into one in twips, failing if an edge is not
/// representable.
fn rectangle(rect: &Rect) -> Result<Rectangle<Twips>> {
    let x_min = twips(rect.x).context("x")?;
    let y_min = twips(rect.y).context("y")?;
    let x_max = add_twips(x_min, twips(rect.width).context("width")?).context("width")?;
    let y_max = add_twips(y_min, twips(rect.height).context("height")?).context("height")?;
    for (edge, name) in [
        (x_min, "x"),
        (x_max, "width"),
        (y_min, "y"),
        (y_max, "height"),
    ] {
        check_sbits(edge.get(), 31, format!("{}px", edge.to_pixels())).context(name)?;
    }
    Ok(Rectangle {
        x_min,
        x_max,
        y_min,
        y_max,
    })
}

/// Returns the explicit frame count, or else the number of `ShowFrame` tags.
fn num_frames(explicit: Option<u16>, tags: &[Tag]) -> Result<u16> {
    match explicit {
        Some(num_frames) => Ok(num_frames),
        None => {
            let count = tags.iter().filter(|tag| tag.is_show_frame()).count();
            u16::try_from(count).context("too many frames")
        }
    }
}

fn write_tags(
    tags: &[Tag],
    swf_version: u8,
    compiler: &Compiler,
    output: &mut Vec<u8>,
) -> Result<()> {
    for (i, tag) in tags.iter().enumerate() {
        write_tag(tag, swf_version, compiler, output).with_context(|| format!("tag #{i}"))?;
    }
    Ok(())
}

fn write_tag(tag: &Tag, swf_version: u8, compiler: &Compiler, output: &mut Vec<u8>) -> Result<()> {
    // The data of the tag, if it has any, declared here so that `swf_tag` can
    // borrow it.
    let data;
    let button_data;
    let alpha_data;
    let mut place_object_data;
    let swf_tag = match tag {
        Tag::ShowFrame => swf::Tag::ShowFrame,
        Tag::End => swf::Tag::End,
        Tag::DefineShape(shape) => {
            swf::Tag::DefineShape(Box::new(shape::convert(shape, swf_version)?))
        }
        Tag::PlaceObject { .. } | Tag::PlaceObject2(_) | Tag::PlaceObject3(_) => {
            place_object_data = PlaceObjectData::default();
            let place_object =
                place_object::convert(tag, swf_version, compiler, &mut place_object_data)?;
            swf::Tag::PlaceObject(Box::new(place_object))
        }
        Tag::FileAttributes {
            action_script_3,
            use_network,
            has_metadata,
            use_gpu,
            use_direct_blit,
        } => {
            let mut attributes = FileAttributes::empty();
            attributes.set(FileAttributes::IS_ACTION_SCRIPT_3, *action_script_3);
            attributes.set(FileAttributes::USE_NETWORK_SANDBOX, *use_network);
            attributes.set(FileAttributes::HAS_METADATA, *has_metadata);
            attributes.set(FileAttributes::USE_GPU, *use_gpu);
            attributes.set(FileAttributes::USE_DIRECT_BLIT, *use_direct_blit);
            swf::Tag::FileAttributes(attributes)
        }
        Tag::Metadata(metadata) => {
            data = read_data(metadata, swf_version, compiler)?;
            swf::Tag::Metadata(null_terminated_bytes(&data)?)
        }
        Tag::JpegTables(tables) => {
            data = read_data(tables, swf_version, compiler)?;
            swf::Tag::JpegTables(&data)
        }
        Tag::SetBackgroundColor(color) => {
            swf::Tag::SetBackgroundColor(rgb(color).context("background color")?)
        }
        Tag::DefineFont { id, glyphs } => {
            swf::Tag::DefineFont(font::convert_define_font(*id, glyphs, swf_version)?)
        }
        Tag::DefineText(text) => {
            swf::Tag::DefineText(Box::new(text::convert_define_text(text, 1)?))
        }
        Tag::RemoveObject { character, depth } => swf::Tag::RemoveObject(RemoveObject {
            depth: *depth,
            character_id: Some(*character),
        }),
        Tag::DefineBits { id, data: jpeg } => {
            data = read_data(jpeg, swf_version, compiler)?;
            swf::Tag::DefineBits {
                id: *id,
                jpeg_data: &data,
            }
        }
        Tag::DefineButton {
            id,
            records,
            actions,
        } => {
            data = read_data(actions, swf_version, compiler).context("actions")?;
            swf::Tag::DefineButton(Box::new(button::convert_define_button(
                *id, records, &data,
            )?))
        }
        Tag::DoAction(action_data) => {
            data = read_data(action_data, swf_version, compiler)?;
            swf::Tag::DoAction(&data)
        }
        Tag::DefineFontInfo(info) => {
            swf::Tag::DefineFontInfo(Box::new(font::convert_define_font_info(info, 1)?))
        }
        Tag::DefineSound {
            id,
            format,
            rate,
            size,
            r#type,
            sample_count,
            data: sound_data,
        } => {
            data = read_data(sound_data, swf_version, compiler)?;
            swf::Tag::DefineSound(Sound {
                id: *id,
                format: sound::convert_sound_format(*format, *rate, *size, *r#type),
                num_samples: *sample_count,
                data: &data,
            })
        }
        Tag::StartSound { sound, sound_info } => swf::Tag::StartSound(StartSound {
            id: *sound,
            sound_info: Box::new(sound::convert_sound_info(sound_info).context("sound_info")?),
        }),
        Tag::DefineButtonSound {
            button,
            over_up_to_idle,
            idle_to_over_up,
            over_up_to_over_down,
            over_down_to_over_up,
        } => swf::Tag::DefineButtonSound(Box::new(ButtonSounds {
            id: *button,
            over_to_up_sound: button::convert_button_sound(over_up_to_idle.as_ref())
                .context("over_up_to_idle")?,
            up_to_over_sound: button::convert_button_sound(idle_to_over_up.as_ref())
                .context("idle_to_over_up")?,
            over_to_down_sound: button::convert_button_sound(over_up_to_over_down.as_ref())
                .context("over_up_to_over_down")?,
            down_to_over_sound: button::convert_button_sound(over_down_to_over_up.as_ref())
                .context("over_down_to_over_up")?,
        })),
        Tag::SoundStreamHead(head) => {
            swf::Tag::SoundStreamHead(sound::convert_sound_stream_head(head)?)
        }
        Tag::SoundStreamBlock(sound_data) => {
            data = read_data(sound_data, swf_version, compiler)?;
            swf::Tag::SoundStreamBlock(&data)
        }
        Tag::DefineBitsJpeg2 { id, data: jpeg } => {
            data = read_data(jpeg, swf_version, compiler)?;
            swf::Tag::DefineBitsJpeg2 {
                id: *id,
                jpeg_data: &data,
            }
        }
        Tag::DefineButtonCxform {
            button,
            color_transforms,
        } => swf::Tag::DefineButtonColorTransform(button::convert_define_button_cxform(
            *button,
            color_transforms,
        )?),
        Tag::Protect { password } => swf::Tag::Protect(password.as_ref().map(|s| s.as_swf_str())),
        Tag::RemoveObject2 { depth } => swf::Tag::RemoveObject(RemoveObject {
            depth: *depth,
            character_id: None,
        }),
        Tag::DefineText2(text) => {
            swf::Tag::DefineText2(Box::new(text::convert_define_text(text, 2)?))
        }
        Tag::DefineButton2 {
            id,
            track_as_menu,
            records,
            actions,
        } => {
            button_data = actions
                .iter()
                .enumerate()
                .map(|(i, action)| {
                    read_data(&action.actions, swf_version, compiler)
                        .with_context(|| format!("actions: action #{i}"))
                })
                .collect::<Result<Vec<_>>>()?;
            swf::Tag::DefineButton2(Box::new(button::convert_define_button_2(
                *id,
                *track_as_menu,
                records,
                actions,
                &button_data,
            )?))
        }
        Tag::DefineBitsJpeg3 {
            id,
            data: image,
            alpha_data: alpha,
        } => {
            data = read_data(image, swf_version, compiler).context("data")?;
            alpha_data = alpha
                .as_ref()
                .map(|alpha| read_data(alpha, swf_version, compiler))
                .transpose()
                .context("alpha_data")?;
            swf::Tag::DefineBitsJpeg3(DefineBitsJpeg3 {
                id: *id,
                version: 3,
                // Deblocking is unused for version 3.
                deblocking: Fixed8::ZERO,
                data: &data,
                alpha_data: alpha_data.as_deref().unwrap_or_default(),
            })
        }
        Tag::DefineEditText(edit_text) => {
            swf::Tag::DefineEditText(Box::new(text::convert_define_edit_text(edit_text)?))
        }
        Tag::DefineSprite {
            id,
            num_frames: explicit_num_frames,
            tags,
        } => {
            // The nested tags are written by hand instead of with
            // `swf::Tag::DefineSprite` (which appends an `End` tag), so that
            // they are written as is, and can include raw tags with the long
            // header form.
            // TODO Maybe add support to the swf crate?
            let mut body = Vec::new();
            body.extend_from_slice(&id.to_le_bytes());
            body.extend_from_slice(&num_frames(*explicit_num_frames, tags)?.to_le_bytes());
            write_tags(tags, swf_version, compiler, &mut body)?;
            swf::write::write_tag(
                &swf::Tag::Unknown {
                    tag_code: TagCode::DefineSprite as u16,
                    data: &body,
                },
                swf_version,
                output,
            )?;
            return Ok(());
        }
        Tag::NameCharacter { character, name } => swf::Tag::NameCharacter(NameCharacter {
            id: *character,
            name: name.as_swf_str(),
        }),
        Tag::ProductInfo {
            product_id,
            edition,
            major_version,
            minor_version,
            build_number,
            compilation_date,
        } => swf::Tag::ProductInfo(ProductInfo {
            product_id: *product_id,
            edition: *edition,
            major_version: *major_version,
            minor_version: *minor_version,
            build_number: *build_number,
            compilation_date: *compilation_date,
        }),
        Tag::SoundStreamHead2(head) => {
            swf::Tag::SoundStreamHead2(sound::convert_sound_stream_head(head)?)
        }
        Tag::FrameLabel(frame_label) => {
            // TODO Maybe add support to the swf crate? It can only write the
            // anchor flag as 1.
            swf::Tag::FrameLabel(FrameLabel {
                label: frame_label.label.as_swf_str(),
                is_anchor: frame_label.anchor,
            })
        }
        Tag::DefineFont2(font) => {
            swf::Tag::DefineFont2(Box::new(font::convert_define_font_2(font, swf_version)?))
        }
        Tag::ExportAssets(assets) => {
            // TODO Maybe add support to the swf crate? It can't write a count
            // that doesn't match the assets.
            let assets = assets
                .iter()
                .map(|asset| ExportedAsset {
                    id: asset.character,
                    name: asset.name.as_swf_str(),
                })
                .collect();
            swf::Tag::ExportAssets(assets)
        }
        Tag::ImportAssets { url, assets } => swf::Tag::ImportAssets {
            url: url.as_swf_str(),
            imports: imported_assets(assets),
        },
        Tag::EnableDebugger { password } => swf::Tag::EnableDebugger(password.as_swf_str()),
        Tag::DoInitAction { sprite, actions } => {
            data = read_data(actions, swf_version, compiler)?;
            swf::Tag::DoInitAction {
                id: *sprite,
                action_data: &data,
            }
        }
        Tag::DefineVideoStream(stream) => {
            swf::Tag::DefineVideoStream(video::convert_define_video_stream(stream))
        }
        Tag::VideoFrame(frame) => {
            data = read_data(&frame.data, swf_version, compiler)?;
            swf::Tag::VideoFrame(video::convert_video_frame(frame, &data))
        }
        Tag::ScriptLimits {
            max_recursion_depth,
            timeout_seconds,
        } => swf::Tag::ScriptLimits {
            max_recursion_depth: *max_recursion_depth,
            timeout_in_seconds: *timeout_seconds,
        },
        Tag::DefineFontInfo2(info) => {
            swf::Tag::DefineFontInfo(Box::new(font::convert_define_font_info(info, 2)?))
        }
        Tag::DebugId(debug_id) => {
            data = read_data(debug_id, swf_version, compiler)?;
            let debug_id = <[u8; 16]>::try_from(&data[..])
                .map_err(|_| anyhow!("expected 16 bytes, got {}", data.len()))?;
            swf::Tag::DebugId(debug_id)
        }
        Tag::EnableDebugger2 { password } => swf::Tag::EnableDebugger2(password.as_swf_str()),
        Tag::SetTabIndex { depth, tab_index } => swf::Tag::SetTabIndex {
            depth: *depth,
            tab_index: *tab_index,
        },
        // TODO Maybe add support to the swf crate? It always writes the reserved
        // bytes as 1 and 0.
        Tag::ImportAssets2 { url, assets } => swf::Tag::ImportAssets2 {
            url: url.as_swf_str(),
            imports: imported_assets(assets),
        },
        Tag::DoAbc(abc) => {
            data = read_data(abc, swf_version, compiler)?;
            swf::Tag::DoAbc(&data)
        }
        Tag::DefineFontAlignZones {
            font,
            csm_table_hint,
            zones,
        } => swf::Tag::DefineFontAlignZones {
            id: *font,
            // TODO Maybe add support to the swf crate? It can't write 3, nor
            // the reserved bits.
            thickness: match csm_table_hint {
                CsmTableHint::Thin => FontThickness::Thin,
                CsmTableHint::Medium => FontThickness::Medium,
                CsmTableHint::Thick => FontThickness::Thick,
            },
            zones: zones
                .iter()
                .enumerate()
                .map(|(i, zone)| {
                    font::convert_zone_record(zone).with_context(|| format!("zones: zone #{i}"))
                })
                .collect::<Result<_>>()?,
        },
        Tag::CsmTextSettings {
            text,
            advanced_rendering,
            grid_fit,
            thickness,
            sharpness,
        } => swf::Tag::CsmTextSettings(CsmTextSettings {
            id: *text,
            use_advanced_rendering: *advanced_rendering,
            grid_fit: match grid_fit {
                GridFit::None => TextGridFit::None,
                GridFit::Pixel => TextGridFit::Pixel,
                GridFit::SubPixel => TextGridFit::SubPixel,
            },
            thickness: *thickness,
            sharpness: *sharpness,
        }),
        Tag::SymbolClass(links) => {
            // TODO Maybe add support to the swf crate? It can't write a count
            // that doesn't match the links.
            let links = links
                .iter()
                .map(|link| SymbolClassLink {
                    id: link.character,
                    class_name: link.name.as_swf_str(),
                })
                .collect();
            swf::Tag::SymbolClass(links)
        }
        Tag::DefineScalingGrid {
            character,
            splitter,
        } => swf::Tag::DefineScalingGrid {
            id: *character,
            splitter_rect: rectangle(splitter).context("splitter")?,
        },
        Tag::DoAbc2 {
            lazy_initialize,
            name,
            data: abc,
        } => {
            let mut flags = DoAbc2Flag::empty();
            flags.set(DoAbc2Flag::LAZY_INITIALIZE, *lazy_initialize);
            data = read_data(abc, swf_version, compiler)?;
            swf::Tag::DoAbc2(DoAbc2 {
                flags,
                name: name.as_swf_str(),
                data: &data,
            })
        }
        Tag::DefineSceneAndFrameLabelData {
            scenes,
            frame_labels,
        } => swf::Tag::DefineSceneAndFrameLabelData(DefineSceneAndFrameLabelData {
            scenes: frame_label_data(scenes),
            frame_labels: frame_label_data(frame_labels),
        }),
        Tag::DefineBinaryData {
            id,
            data: binary_data,
        } => {
            data = read_data(binary_data, swf_version, compiler)?;
            swf::Tag::DefineBinaryData(DefineBinaryData {
                id: *id,
                data: &data,
            })
        }
        Tag::DefineFontName {
            font,
            name,
            copyright,
        } => swf::Tag::DefineFontName {
            id: *font,
            name: name.as_swf_str(),
            copyright_info: copyright.as_swf_str(),
        },
        Tag::StartSound2 {
            class_name,
            sound_info,
        } => swf::Tag::StartSound2 {
            class_name: class_name.as_swf_str(),
            sound_info: Box::new(sound::convert_sound_info(sound_info).context("sound_info")?),
        },
        Tag::DefineBitsJpeg4 {
            id,
            deblock_param,
            data: image,
            alpha_data: alpha,
        } => {
            data = read_data(image, swf_version, compiler).context("data")?;
            alpha_data = alpha
                .as_ref()
                .map(|alpha| read_data(alpha, swf_version, compiler))
                .transpose()
                .context("alpha_data")?;
            swf::Tag::DefineBitsJpeg3(DefineBitsJpeg3 {
                id: *id,
                version: 4,
                deblocking: fixed8(*deblock_param).context("deblock_param")?,
                data: &data,
                alpha_data: alpha_data.as_deref().unwrap_or_default(),
            })
        }
        Tag::EnableTelemetry { password_hash } => {
            let password_hash: &[u8] = match password_hash {
                Some(password_hash) => {
                    data =
                        read_data(password_hash, swf_version, compiler).context("password_hash")?;
                    &data
                }
                None => &[],
            };
            swf::Tag::EnableTelemetry { password_hash }
        }
        Tag::Raw {
            code,
            data: body,
            force_long: false,
        } => {
            check_tag_code(*code)?;
            data = read_data(body, swf_version, compiler)?;
            swf::Tag::Unknown {
                tag_code: *code,
                data: &data,
            }
        }
        Tag::Raw {
            code,
            data: body,
            force_long: true,
        } => {
            check_tag_code(*code)?;
            data = read_data(body, swf_version, compiler)?;

            // TODO Maybe add support to the swf crate?
            let length = u32::try_from(data.len()).context("tag body too long")?;
            output.extend_from_slice(&(code << 6 | 0b111111).to_le_bytes());
            output.extend_from_slice(&length.to_le_bytes());
            output.extend_from_slice(&data);
            return Ok(());
        }
    };

    swf::write::write_tag(&swf_tag, swf_version, output)?;
    Ok(())
}

/// Returns the bytes of binary data, reading them from the files of the
/// compiler or compiling them if needed.
fn read_data<'a>(data: &'a Data, swf_version: u8, compiler: &Compiler) -> Result<Cow<'a, [u8]>> {
    match data {
        Data::InlineBytes(bytes) => Ok(Cow::Borrowed(&bytes.0)),
        Data::File(path) => compiler
            .files
            .read(path)
            .map(Cow::Owned)
            .with_context(|| format!("failed to read file \"{path}\"")),
        Data::Rascal(script) => cfg_select! {
            feature = "rascal" => {
                crate::rascal::compile(script, swf_version, compiler.files)
                    .map(Cow::Owned)
                    .context("failed to compile the ActionScript")
            }
            _ => {{
                let _ = (script, swf_version);
                bail!("Rascal is not available")
            }}
        },
        Data::Asc(script) => cfg_select! {
            feature = "asc" => {{
                let Some(config) = &compiler.asc else {
                    bail!("asc is not configured")
                };
                crate::asc::compile(script, config, compiler.files)
                    .map(Cow::Owned)
                    .context("failed to compile the ActionScript")
            }}
            _ => {{
                let _ = script;
                bail!("asc is not available")
            }}
        },
    }
}

/// Fails if the tag code does not fit in the 10 bits of a tag header.
fn check_tag_code(code: u16) -> Result<()> {
    if code >= 1 << 10 {
        bail!("tag code {code} does not fit in 10 bits");
    }
    Ok(())
}
