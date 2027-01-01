//! The textual (RON) representation of a SWF file.
//!
//! These types are designed to be written by hand, so most fields have defaults
//! and values use convenient units (e.g. pixels instead of twips).
//!
//! They are lowered into `swf` crate types by [`Compiler`](crate::Compiler).

use ron::extensions::Extensions;
use serde::de::{self, Error, Visitor};
use serde::ser::SerializeStructVariant;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::fmt;
use swf::{Encoding, SwfStr, TagCode};

/// the RON extentions used for parsing and serializing swfasm source
pub fn ron_extentions() -> Extensions {
    Extensions::IMPLICIT_SOME | Extensions::UNWRAP_VARIANT_NEWTYPES
}

/// A SWF file: its header and tags.
///
/// This is the root of a `.swfasm` source, written as `Swf(...)`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Swf {
    /// The SWF version.
    pub version: u8,

    /// The stage rectangle.
    ///
    /// Defaults to 550x400 pixels at the origin.
    #[serde(default = "default_stage")]
    pub stage: Rect,

    /// Frame rate in frames per second.
    ///
    /// It is stored as an 8.8 fixed point number, so it must be a multiple of
    /// 1/256: e.g. `29.97` is not representable, but `29.96875` is. Values that
    /// are not representable are an error.
    ///
    /// Defaults to 24.
    #[serde(default = "default_frame_rate")]
    pub frame_rate: f64,

    /// The frame count stored in the header.
    ///
    /// Defaults to the number of tags with the `ShowFrame` code on the main
    /// timeline.
    #[serde(default)]
    pub num_frames: Option<u16>,

    /// The tags of the main timeline, in order.
    ///
    /// The list is written as is: an `End` tag is not appended automatically.
    #[serde(default)]
    pub tags: Vec<Tag>,
}

fn default_frame_rate() -> f64 {
    24.0
}

fn default_stage() -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width: 550.0,
        height: 400.0,
    }
}

/// A tag of a SWF file.
///
/// Variants are named after the SWF tags they write, except for `Raw`, which
/// writes a tag with an arbitrary code and body.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub enum Tag {
    /// Marks the end of the tag list (code 0).
    End,

    /// Finishes the current frame and starts the next one (code 1).
    ShowFrame,

    /// Defines a shape (code 2).
    DefineShape(DefineShape),

    /// Places a character on the display list (code 4).
    PlaceObject {
        /// The ID of the character to place.
        character: u16,

        /// The depth to place the character at.
        depth: u16,

        /// The transformation matrix.
        ///
        /// Defaults to the identity matrix. The tag always contains a matrix.
        #[serde(default)]
        matrix: Matrix,

        /// The color transform, written only when set.
        ///
        /// The tag stores no alpha terms, so `alpha_mult` must be 1 and
        /// `alpha_add` must be 0.
        #[serde(default)]
        color_transform: Option<ColorTransform>,
    },

    /// Removes a character from the display list (code 5).
    RemoveObject {
        /// The ID of the character to remove.
        character: u16,

        /// The depth of the character to remove.
        depth: u16,
    },

    /// Defines a character with a JPEG image whose encoding tables are in a
    /// `JpegTables` tag (code 6).
    DefineBits {
        /// The character ID.
        id: u16,

        /// The JPEG image, without its encoding tables.
        data: Data,
    },

    /// Defines a button (code 7).
    DefineButton {
        /// The character ID.
        id: u16,

        /// The records of the button.
        ///
        /// The list is terminated automatically by the end flag (a 0 byte).
        records: Vec<ButtonRecord>,

        /// The AVM1 bytecode, written as is: no End action is appended.
        actions: Data,
    },

    /// The JPEG encoding tables shared by the images of the `DefineBits`
    /// characters (code 8).
    JpegTables(Data),

    /// Sets the background color of the stage (code 9).
    ///
    /// The color is stored as `RGB`.
    SetBackgroundColor(Color),

    /// Defines a font with the shapes of its glyphs (code 10).
    ///
    /// ```ron
    /// DefineFont(id: 1, glyphs: [
    ///     (records: [
    ///         StyleChange(move_to: (x: 0, y: -10), fill_style_1: 1),
    ///         StraightEdge(dx: 10),
    ///         StraightEdge(dy: 10),
    ///         StraightEdge(dx: -10),
    ///         StraightEdge(dy: -10),
    ///     ]),
    ///     (),
    /// ]),
    /// ```
    DefineFont {
        /// The character ID.
        id: u16,

        /// The shapes of the glyphs (`GlyphShapeTable`).
        ///
        /// Each glyph is written with 1 bit of fill style indices and no bits
        /// of line style indices, so fill style indices must be at most 1, and
        /// line style indices must be 0. Larger ones are an error.
        ///
        /// The `OffsetTable` is written from the glyphs. Offsets count bytes
        /// from the start of the table and are stored in 16 bits, so glyphs
        /// that start more than 65535 bytes into it are an error.
        glyphs: Vec<Shape>,
    },

    /// Defines a text made of glyphs of fonts (code 11).
    DefineText(DefineText),

    /// AVM1 actions run in the current frame (code 12).
    ///
    /// The data is AVM1 bytecode.
    DoAction(Data),

    /// Gives a font character its name, flags and the codes of its glyphs
    /// (code 13).
    DefineFontInfo(DefineFontInfo),

    /// Defines a sound (code 14).
    DefineSound {
        /// The character ID (`SoundId`).
        id: u16,

        /// The format of the data (`SoundFormat`).
        format: SoundFormat,

        /// The sampling rate (`SoundRate`).
        rate: SoundRate,

        /// `SoundSize`.
        size: SoundSize,

        /// `SoundType`.
        r#type: SoundType,

        /// `SoundSampleCount`.
        sample_count: u32,

        /// The sound data (`SoundData`).
        data: Data,
    },

    /// Starts a sound (code 15).
    StartSound {
        /// The character ID of the sound (`SoundId`).
        sound: u16,

        /// `SoundInfo`.
        ///
        /// Defaults to no flags and no optional fields.
        #[serde(default)]
        sound_info: SoundInfo,
    },

    /// Sounds of the state transitions of a button (code 17).
    ///
    /// A transition without a sound is written as a 0 sound ID, without
    /// `SOUNDINFO`.
    DefineButtonSound {
        /// The character ID of the button (`ButtonId`).
        button: u16,

        /// `ButtonSoundChar0` and `ButtonSoundInfo0`.
        #[serde(default)]
        over_up_to_idle: Option<ButtonSound>,

        /// `ButtonSoundChar1` and `ButtonSoundInfo1`.
        #[serde(default)]
        idle_to_over_up: Option<ButtonSound>,

        /// `ButtonSoundChar2` and `ButtonSoundInfo2`.
        #[serde(default)]
        over_up_to_over_down: Option<ButtonSound>,

        /// `ButtonSoundChar3` and `ButtonSoundInfo3`.
        #[serde(default)]
        over_down_to_over_up: Option<ButtonSound>,
    },

    /// The format of the sound data of a stream (code 18).
    SoundStreamHead(SoundStreamHead),

    /// A block of the sound data of a stream (code 19).
    ///
    /// The data is written as is (`StreamSoundData`).
    SoundStreamBlock(Data),

    /// Defines a character with a JPEG image that carries its own encoding
    /// tables (code 21).
    DefineBitsJpeg2 {
        /// The character ID.
        id: u16,

        /// The JPEG image, with its encoding tables.
        data: Data,
    },

    /// Color transforms of a button (code 23).
    DefineButtonCxform {
        /// The character ID of the button (`ButtonId`).
        button: u16,

        /// The color transforms (`ButtonColorTransform`), stored as `CXFORM`,
        /// one after another.
        ///
        /// `CXFORM` stores no alpha terms, so `alpha_mult` must be 1 and
        /// `alpha_add` must be 0.
        color_transforms: Vec<ColorTransform>,
    },

    /// Marks the SWF as protected (code 24).
    Protect {
        /// The password, written after two zero bytes.
        ///
        /// Without it, the tag has an empty body.
        #[serde(default)]
        password: Option<NullTerminatedSwfString>,
    },

    /// Places a character on the display list, or modifies one placed earlier
    /// (code 26).
    PlaceObject2(PlaceObject),

    /// Removes the character at a depth from the display list (code 28).
    RemoveObject2 {
        /// The depth of the character to remove.
        depth: u16,
    },

    /// Defines a text made of glyphs of fonts, with colors stored as `RGBA`
    /// (code 33).
    DefineText2(DefineText),

    /// Defines a button (code 34).
    DefineButton2 {
        /// The character ID.
        id: u16,

        /// `TrackAsMenu`.
        ///
        /// Defaults to false.
        #[serde(default)]
        track_as_menu: bool,

        /// The records of the button.
        ///
        /// The list is terminated automatically by the end flag (a 0 byte).
        records: Vec<ButtonRecord>,

        /// The actions of the button, with their conditions.
        ///
        /// `ActionOffset` is written as 0 without actions, and as the offset
        /// of the first action otherwise. It counts bytes from the start of
        /// `ActionOffset` and is stored in 16 bits, so actions that start more
        /// than 65535 bytes into it are an error.
        #[serde(default)]
        actions: Vec<ButtonCondAction>,
    },

    /// Defines a character with an image and its alpha data (code 35).
    DefineBitsJpeg3 {
        /// The character ID.
        id: u16,

        /// The image (`ImageData`).
        data: Data,

        /// The alpha data (`BitmapAlphaData`), written as is after the image.
        #[serde(default)]
        alpha_data: Option<Data>,
    },

    /// Defines a text field (code 37).
    DefineEditText(DefineEditText),

    /// Defines a sprite (movie clip) with its own timeline (code 39).
    DefineSprite {
        /// The character ID.
        id: u16,

        /// The frame count of the sprite.
        ///
        /// Defaults to the number of tags with the `ShowFrame` code on the
        /// sprite's timeline.
        #[serde(default)]
        num_frames: Option<u16>,

        /// The tags of the sprite's timeline, in order.
        ///
        /// Like on the main timeline, the list is written as is: an `End` tag
        /// is not appended automatically.
        tags: Vec<Tag>,
    },

    /// Gives a character a name (code 40).
    ///
    /// SWF19 doesn't document the tag.
    NameCharacter {
        /// The ID of the character to name.
        character: u16,

        /// The name.
        name: NullTerminatedSwfString,
    },

    /// Describes the tool that wrote the SWF (code 41).
    ///
    /// SWF19 doesn't document the tag.
    ProductInfo {
        /// `ProductID`.
        product_id: u32,

        /// `Edition`.
        edition: u32,

        /// `MajorVersion`.
        major_version: u8,

        /// `MinorVersion`.
        minor_version: u8,

        /// `BuildNumber`.
        build_number: u64,

        /// `CompilationDate`.
        compilation_date: u64,
    },

    /// Gives the current frame a label (code 43).
    FrameLabel(FrameLabel),

    /// The format of the sound data of a stream (code 45).
    SoundStreamHead2(SoundStreamHead),

    /// Defines a font with the shapes and codes of its glyphs, and optionally
    /// its layout (code 48).
    DefineFont2(DefineFont2),

    /// Exports characters under names, for other SWFs to import (code 56).
    ///
    /// The count of assets is stored in 16 bits, so more than 65535 assets are
    /// an error.
    ///
    /// ```ron
    /// ExportAssets([
    ///     (character: 1, name: "clip"),
    ///     (character: 2, name: "data"),
    /// ]),
    /// ```
    ExportAssets(Vec<ExportedAsset>),

    /// Imports characters exported by another SWF (code 57).
    ///
    /// The count of assets is stored in 16 bits, so more than 65535 assets are
    /// an error.
    ///
    /// ```ron
    /// ImportAssets(
    ///     url: "assets.swf",
    ///     assets: [
    ///         (character: 1, name: "clip"),
    ///         (character: 2, name: "data"),
    ///     ],
    /// ),
    /// ```
    ImportAssets {
        /// The URL of the other SWF (`URL`).
        url: NullTerminatedSwfString,

        /// The imported characters.
        assets: Vec<ImportedAsset>,
    },

    /// Enables debugging (code 58).
    EnableDebugger {
        /// The password (`Password`).
        password: NullTerminatedSwfString,
    },

    /// AVM1 actions that initialize a sprite (code 59).
    DoInitAction {
        /// The character ID of the sprite.
        sprite: u16,

        /// The AVM1 bytecode.
        actions: Data,
    },

    /// Defines a character that plays a video stream (code 60).
    ///
    /// The tag defines only the stream: its frames are written in `VideoFrame`
    /// tags.
    DefineVideoStream(DefineVideoStream),

    /// A frame of a video stream (code 61).
    VideoFrame(VideoFrame),

    /// Overrides the default limits of ActionScript (code 65).
    ScriptLimits {
        /// The maximum depth of nested function calls (`MaxRecursionDepth`).
        max_recursion_depth: u16,

        /// The timeout in seconds for ActionScript execution
        /// (`ScriptTimeoutSeconds`).
        timeout_seconds: u16,
    },

    /// Gives a font a name, codes of its glyphs and a language (code 62).
    DefineFontInfo2(DefineFontInfo),

    /// Identifies the SWF for a debugger (code 63).
    ///
    /// SWF19 doesn't document the tag. The data must be exactly 16 bytes.
    DebugId(Data),

    /// Enables debugging (code 64).
    EnableDebugger2 {
        /// The password (`Password`), written after two reserved zero bytes.
        password: NullTerminatedSwfString,
    },

    /// Sets the tab order of the character at a depth (code 66).
    SetTabIndex {
        /// The depth of the character.
        depth: u16,

        /// The position of the character in the tab order (`TabIndex`).
        tab_index: u16,
    },

    /// Flags that describe the SWF (code 69).
    ///
    /// All flags default to false.
    FileAttributes {
        /// The SWF uses AVM2 (ActionScript 3) instead of AVM1.
        #[serde(default)]
        action_script_3: bool,

        /// When run locally, the SWF gets network access instead of local file
        /// access.
        #[serde(default)]
        use_network: bool,

        /// The SWF contains a `Metadata` tag.
        #[serde(default)]
        has_metadata: bool,

        /// Requests GPU compositing.
        #[serde(default)]
        use_gpu: bool,

        /// Requests hardware acceleration.
        #[serde(default)]
        use_direct_blit: bool,
    },

    /// `PlaceObject2` with more optional fields (code 70).
    PlaceObject3(PlaceObject),

    /// Imports characters exported by another SWF (code 71).
    ///
    /// It's written like `ImportAssets`, with two reserved bytes, 1 and 0,
    /// after the URL.
    ImportAssets2 {
        /// The URL of the other SWF (`URL`).
        url: NullTerminatedSwfString,

        /// The imported characters.
        assets: Vec<ImportedAsset>,
    },

    /// An ABC file (code 72).
    ///
    /// SWF19 doesn't document the tag.
    DoAbc(Data),

    /// Alignment zones of the glyphs of a font (code 73).
    DefineFontAlignZones {
        /// The character ID of the font.
        font: u16,

        /// `CSMTableHint`.
        csm_table_hint: CsmTableHint,

        /// The alignment zones (`ZoneTable`).
        ///
        /// Their count is not stored: the table takes the rest of the tag.
        #[serde(default)]
        zones: Vec<ZoneRecord>,
    },

    /// Applies CSM settings to text (code 74).
    CsmTextSettings {
        /// The character ID of the text.
        text: u16,

        /// Whether to use the advanced text rendering engine (`UseFlashType`).
        ///
        /// Defaults to false.
        #[serde(default)]
        advanced_rendering: bool,

        /// How the glyphs should be fit to the pixel grid (`GridFit`).
        ///
        /// Defaults to `None`.
        #[serde(default)]
        grid_fit: GridFit,

        /// `Thickness`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        thickness: f32,

        /// `Sharpness`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        sharpness: f32,
    },

    /// Character IDs with the names of classes (code 76).
    ///
    /// The count of links is stored in 16 bits, so more than 65535 links are an
    /// error.
    ///
    /// ```ron
    /// SymbolClass([
    ///     (character: 0, name: "Main"),
    ///     (character: 1, name: "com.example.Clip"),
    /// ]),
    /// ```
    SymbolClass(Vec<SymbolClassLink>),

    /// Describes the SWF with XML metadata, usually RDF (code 77).
    ///
    /// The metadata is followed by a null terminator, so it must not contain
    /// null bytes.
    Metadata(Data),

    /// Sets the scaling grid that a character is sliced into (code 78).
    DefineScalingGrid {
        /// The character ID.
        character: u16,

        /// The center of the scaling grid.
        splitter: Rect,
    },

    /// An ABC file with a name and flags (code 82).
    ///
    /// SWF19 calls the tag `DoABC`.
    DoAbc2 {
        /// The `kDoAbcLazyInitializeFlag` flag (bit 0).
        ///
        /// Defaults to false.
        #[serde(default)]
        lazy_initialize: bool,

        /// The name.
        ///
        /// Defaults to an empty name.
        #[serde(default)]
        name: NullTerminatedSwfString,

        /// The ABC file.
        data: Data,
    },

    /// Names the scenes and the labeled frames of the main timeline
    /// (code 86).
    ///
    /// Both lists default to empty, and their counts are written as encoded
    /// 32-bit numbers.
    DefineSceneAndFrameLabelData {
        /// The scenes, each starting at its frame.
        #[serde(default)]
        scenes: Vec<NamedFrame>,

        /// The labeled frames.
        #[serde(default)]
        frame_labels: Vec<NamedFrame>,
    },

    /// Defines a character holding arbitrary binary data (code 87).
    DefineBinaryData {
        /// The character ID.
        id: u16,

        /// The data, written after 4 reserved zero bytes.
        data: Data,
    },

    /// Gives a font character its name and copyright notice (code 88).
    DefineFontName {
        /// The character ID of the font.
        font: u16,

        /// The name of the font.
        name: NullTerminatedSwfString,

        /// The copyright notice.
        ///
        /// Defaults to an empty notice.
        #[serde(default)]
        copyright: NullTerminatedSwfString,
    },

    /// Starts a sound by the name of its class (code 89).
    StartSound2 {
        /// The name of the class of the sound (`SoundClassName`).
        class_name: NullTerminatedSwfString,

        /// `SoundInfo`.
        ///
        /// Defaults to no flags and no optional fields.
        #[serde(default)]
        sound_info: SoundInfo,
    },

    /// Defines a character with an image, its alpha data and a deblocking
    /// parameter (code 90).
    DefineBitsJpeg4 {
        /// The character ID.
        id: u16,

        /// The deblocking parameter (`DeblockParam`).
        ///
        /// It is stored as an 8.8 fixed point number, so it must be a multiple
        /// of 1/256 between -128 and 127.99609375. Values that are not
        /// representable are an error.
        ///
        /// Defaults to 0.
        #[serde(default)]
        deblock_param: f64,

        /// The image (`ImageData`).
        data: Data,

        /// The alpha data (`BitmapAlphaData`), written as is after the image.
        #[serde(default)]
        alpha_data: Option<Data>,
    },

    /// Enables telemetry (code 93).
    EnableTelemetry {
        /// The password hash (`PasswordHash`), written after two reserved
        /// zero bytes.
        ///
        /// Without it, the tag has only the reserved bytes.
        #[serde(default)]
        password_hash: Option<Data>,
    },

    /// A tag with an arbitrary code and body.
    ///
    /// The body is written as is, with the short (2 byte) header form when it
    /// is shorter than 63 bytes, and the long (6 byte) one otherwise.
    Raw {
        /// The tag code.
        ///
        /// It is stored in 10 bits, so it must be at most 1023. Larger values
        /// are an error.
        code: u16,

        /// The tag body, without the header.
        data: Data,

        /// Whether to use the long (6 byte) header form even when the body is
        /// short enough for the short one.
        #[serde(default)]
        force_long: bool,
    },
}

impl Tag {
    /// Whether this tag is written with the `ShowFrame` tag code.
    pub fn is_show_frame(&self) -> bool {
        match self {
            Self::ShowFrame => true,
            Self::Raw { code, .. } => *code == TagCode::ShowFrame as u16,
            _ => false,
        }
    }
}

/// A rectangle, in pixels.
///
/// It is stored in twips (1/20 of a pixel), so all values must be multiples of
/// 0.05: e.g. `10.05` is representable, but `10.01` is not. The edges of the
/// rectangle (`x`, `x + width`, `y` and `y + height`) are stored as 31-bit
/// signed numbers of twips, so they must be between -53687091.2 and
/// 53687091.15. Values that are not representable are an error.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    /// The left edge.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub x: f64,

    /// The top edge.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub y: f64,

    /// The width, which is added to `x` to get the right edge.
    pub width: f64,

    /// The height, which is added to `y` to get the bottom edge.
    pub height: f64,
}

/// A shape, from a `DefineShape` tag.
///
/// ```ron
/// DefineShape(
///     id: 1,
///     bounds: (x: 9, y: 9, width: 102, height: 102),
///     shape: (
///         fill_styles: [Solid("#FF0000")],
///         line_styles: [(width: 2, color: "#000000")],
///         records: [
///             StyleChange(move_to: (x: 10, y: 10), fill_style_1: 1, line_style: 1),
///             StraightEdge(dx: 100),
///             StraightEdge(dy: 100),
///             StraightEdge(dx: -100),
///             StraightEdge(dy: -100),
///         ],
///     ),
/// )
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefineShape {
    /// The character ID.
    pub id: u16,

    /// The bounds of the shape (`ShapeBounds`).
    pub bounds: Rect,

    /// The shape with its styles (`Shapes`).
    ///
    /// Defaults to a shape without styles and records.
    #[serde(default)]
    pub shape: ShapeWithStyle,

    /// Whether counts of styles from 255 are written as 0xFF followed by the
    /// count in 16 bits (`FillStyleCountExtended`).
    ///
    /// If false, counts are stored in a byte, so more than 255 fill or line
    /// styles are an error. 255 are an error too, as the swf crate can't write
    /// that count in a byte.
    ///
    /// Defaults to false.
    #[serde(default)]
    pub extended_style_counts: bool,
}

/// A shape without styles (`SHAPE`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// The shape records.
    ///
    /// They are followed by the end record, which is appended automatically.
    #[serde(default)]
    pub records: Vec<ShapeRecord>,
}

/// A shape with its fill and line styles (`SHAPEWITHSTYLE`).
#[derive(Debug, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeWithStyle {
    /// The fill styles.
    ///
    /// There can be at most 32767 of them. More are an error, as the swf crate
    /// can't write them.
    #[serde(default)]
    pub fill_styles: Vec<FillStyle>,

    /// The line styles.
    ///
    /// There can be at most 32767 of them. More are an error, as the swf crate
    /// can't write them.
    #[serde(default)]
    pub line_styles: Vec<LineStyle>,

    /// The shape records.
    ///
    /// They are followed by the end record, which is appended automatically.
    #[serde(default)]
    pub records: Vec<ShapeRecord>,
}

/// A fill style (`FILLSTYLE`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub enum FillStyle {
    /// A solid fill (type 0x00).
    ///
    /// The color is stored as `RGB`.
    Solid(Color),

    /// A linear gradient fill (type 0x10).
    LinearGradient(Gradient),

    /// A radial gradient fill (type 0x12).
    RadialGradient(Gradient),

    /// A focal radial gradient fill (type 0x13).
    FocalGradient {
        /// The gradient.
        gradient: Gradient,

        /// `FocalPoint`.
        ///
        /// It is stored as an 8.8 fixed point number, so it must be a multiple
        /// of 1/256 between -128 and 127.99609375. Values that are not
        /// representable are an error.
        focal_point: f64,
    },

    /// A bitmap fill (types 0x40 to 0x43).
    Bitmap {
        /// The ID of the bitmap character (`BitmapId`).
        character: u16,

        /// `BitmapMatrix`.
        ///
        /// Defaults to the identity matrix.
        #[serde(default)]
        matrix: Matrix,

        /// Whether the type is 0x40 or 0x42 (true), or 0x41 or 0x43 (false).
        ///
        /// Defaults to true.
        #[serde(default = "default_true")]
        repeating: bool,

        /// Whether the type is 0x40 or 0x41 (true), or 0x42 or 0x43 (false).
        ///
        /// False is an error before SWF 8, as the swf crate writes 0x40 and
        /// 0x41 instead.
        ///
        /// Defaults to true.
        #[serde(default = "default_true")]
        smoothed: bool,
    },
}

fn default_true() -> bool {
    true
}

/// A gradient (`GRADIENT`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    /// `GradientMatrix`.
    ///
    /// Defaults to the identity matrix.
    #[serde(default)]
    pub matrix: Matrix,

    /// `SpreadMode`.
    ///
    /// Defaults to `Pad`.
    #[serde(default)]
    pub spread: GradientSpread,

    /// `InterpolationMode`.
    ///
    /// Defaults to `Rgb`.
    #[serde(default)]
    pub interpolation: GradientInterpolation,

    /// The gradient records.
    ///
    /// Their count is stored in 4 bits, so there can be at most 15 of them.
    /// More are an error.
    pub records: Vec<GradientRecord>,
}

/// A `SpreadMode` of a gradient, with its value.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum GradientSpread {
    #[default]
    Pad = 0,
    Reflect = 1,
    Repeat = 2,
}

/// An `InterpolationMode` of a gradient, with its value.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum GradientInterpolation {
    #[default]
    Rgb = 0,
    LinearRgb = 1,
}

/// A gradient record (`GRADRECORD`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GradientRecord {
    /// `Ratio`.
    pub ratio: u8,

    /// The color, stored as `RGB`.
    pub color: Color,
}

/// A line style (`LINESTYLE`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LineStyle {
    /// The width, in pixels.
    ///
    /// It is stored in twips as a 16-bit unsigned number, so it must be a
    /// multiple of 0.05 between 0 and 3276.75. Values that are not
    /// representable are an error.
    pub width: f64,

    /// The color, stored as `RGB`.
    pub color: Color,
}

/// A shape record (`SHAPERECORD`).
///
/// The deltas of edges are in pixels, stored in twips in at most 17 bits, so
/// they must be multiples of 0.05 between -3276.8 and 3276.75. Values that are
/// not representable are an error.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub enum ShapeRecord {
    /// A style change record (`STYLECHANGERECORD`).
    ///
    /// Only the fields that are set are written, along with the flags saying
    /// that they are present. At least one field must be set: without flags,
    /// the record would be the same bits as the end record. A style change
    /// without fields is an error.
    ///
    /// Style indices are stored in as many bits as needed for the number of
    /// styles, so they must fit in them: e.g. with 2 fill styles, fill style
    /// indices are stored in 2 bits, so they must be at most 3. Larger ones are
    /// an error.
    StyleChange {
        /// `MoveDeltaX` and `MoveDeltaY`.
        ///
        /// Values are stored in twips in at most 31 bits, so they must be
        /// multiples of 0.05 between -53687091.2 and 53687091.15. Values that
        /// are not representable are an error.
        #[serde(default)]
        move_to: Option<Point>,

        /// `FillStyle0`.
        #[serde(default)]
        fill_style_0: Option<u16>,

        /// `FillStyle1`.
        #[serde(default)]
        fill_style_1: Option<u16>,

        /// `LineStyle`.
        #[serde(default)]
        line_style: Option<u16>,
    },

    /// A straight edge record (`STRAIGHTEDGERECORD`).
    ///
    /// The swf crate writes it without the `GeneralLineFlag` when one of the
    /// deltas is 0.
    StraightEdge {
        /// `DeltaX`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        dx: f64,

        /// `DeltaY`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        dy: f64,
    },

    /// A curved edge record (`CURVEDEDGERECORD`).
    CurvedEdge {
        /// `ControlDeltaX`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        control_dx: f64,

        /// `ControlDeltaY`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        control_dy: f64,

        /// `AnchorDeltaX`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        anchor_dx: f64,

        /// `AnchorDeltaY`.
        ///
        /// Defaults to 0.
        #[serde(default)]
        anchor_dy: f64,
    },
}

/// A point, in pixels.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// The fields of a `PlaceObject2` or `PlaceObject3` tag.
///
/// `PlaceObject2` has no fields marked as `PlaceObject3` only, so setting them is
/// an error there.
///
/// ```ron
/// PlaceObject2(depth: 1, character: 2, name: "clip")
/// PlaceObject3(depth: 1, character: 2, blend_mode: Multiply)
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceObject {
    /// The depth of the character.
    pub depth: u16,

    /// Whether to modify the character at the depth (the `PlaceFlagMove`
    /// flag).
    #[serde(default)]
    pub r#move: bool,

    /// The ID of the character to place.
    #[serde(default)]
    pub character: Option<u16>,

    /// The transformation matrix.
    #[serde(default)]
    pub matrix: Option<Matrix>,

    /// The color transform.
    #[serde(default)]
    pub color_transform: Option<ColorTransform>,

    /// The morph ratio, from 0 (the start shape) to 65535 (the end shape).
    #[serde(default)]
    pub ratio: Option<u16>,

    /// The instance name.
    #[serde(default)]
    pub name: Option<NullTerminatedSwfString>,

    /// Makes the character a clipping mask for the characters up to this
    /// depth.
    #[serde(default)]
    pub clip_depth: Option<u16>,

    /// Event handlers of a sprite, in AVM1.
    #[serde(default)]
    pub clip_actions: Option<Vec<ClipAction>>,

    /// The events of all the clip actions (`AllEventFlags`).
    ///
    /// Defaults to the events of the clip actions combined.
    #[serde(default)]
    pub all_clip_events: Option<Vec<ClipEvent>>,

    /// The class name (`PlaceObject3` only).
    #[serde(default)]
    pub class_name: Option<NullTerminatedSwfString>,

    /// `PlaceFlagHasImage` (`PlaceObject3` only).
    #[serde(default)]
    pub has_image: bool,

    /// `BlendMode` (`PlaceObject3` only).
    #[serde(default)]
    pub blend_mode: Option<BlendMode>,

    /// `BitmapCache` (`PlaceObject3` only).
    ///
    /// Values other than 0 and 1 are an error.
    #[serde(default)]
    pub bitmap_cache: Option<u8>,

    /// `Visible` (`PlaceObject3` only).
    ///
    /// Values other than 0 and 1 are an error.
    #[serde(default)]
    pub visible: Option<u8>,

    /// `BackgroundColor`, stored as `RGBA` (`PlaceObject3` only).
    ///
    /// Its flag is `PlaceFlagOpaqueBackground`.
    #[serde(default)]
    pub background_color: Option<Color>,
}

/// A `BlendMode`, with its value, in `PlaceObject3`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum BlendMode {
    Normal = 0,
    Layer = 2,
    Multiply = 3,
    Screen = 4,
    Lighten = 5,
    Darken = 6,
    Difference = 7,
    Add = 8,
    Subtract = 9,
    Invert = 10,
    Alpha = 11,
    Erase = 12,
    Overlay = 13,
    HardLight = 14,
}

/// A transformation matrix (`MATRIX`), which transforms a point `(x, y)` into
/// `(x * scale_x + y * rotate_skew1 + translate_x, x * rotate_skew0 + y *
/// scale_y + translate_y)`.
///
/// Scale and rotate/skew values are stored as 16.16 fixed point numbers in at
/// most 31 bits, so they must be multiples of 1/65536 between -16384 and
/// 16383.9999847412109375. Translation is stored in twips in at most 31 bits,
/// so it must be a multiple of 0.05 between -53687091.2 and 53687091.15. Values
/// that are not representable are an error.
///
/// Scale and rotate/skew values are written only when they differ from the
/// identity matrix.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    /// The horizontal scale.
    ///
    /// Defaults to 1.
    #[serde(default = "one")]
    pub scale_x: f64,

    /// The vertical scale.
    ///
    /// Defaults to 1.
    #[serde(default = "one")]
    pub scale_y: f64,

    /// The first rotate/skew value, which adds `x * rotate_skew0` to `y`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub rotate_skew0: f64,

    /// The second rotate/skew value, which adds `y * rotate_skew1` to `x`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub rotate_skew1: f64,

    /// The horizontal translation, in pixels.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub translate_x: f64,

    /// The vertical translation, in pixels.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub translate_y: f64,
}

impl Default for Matrix {
    fn default() -> Self {
        Self {
            scale_x: 1.0,
            scale_y: 1.0,
            rotate_skew0: 0.0,
            rotate_skew1: 0.0,
            translate_x: 0.0,
            translate_y: 0.0,
        }
    }
}

/// A color, with or without alpha.
///
/// Fields store colors as `RGB` (red, green and blue bytes) or `RGBA` (red,
/// green, blue and alpha bytes). A color with alpha in an `RGB` field is an
/// error, and so is a color without alpha in an `RGBA` field.
///
/// ```ron
/// // Without alpha.
/// Rgb(0x33, 0x66, 0x99),
/// "#336699",
///
/// // With alpha.
/// Rgba(0x33, 0x66, 0x99, 0x80),
/// "#33669980",
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: Option<u8>,
}

impl Color {
    /// Parses a hex string, `"#RRGGBB"` or `"#RRGGBBAA"`.
    fn parse_hex(hex: &str) -> Result<Color, String> {
        let invalid = || format!("invalid color \"{hex}\", expected \"#RRGGBB\" or \"#RRGGBBAA\"");
        let digits = hex.strip_prefix('#').ok_or_else(invalid)?;
        if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).unwrap();
        Ok(Color {
            r: byte(0),
            g: byte(2),
            b: byte(4),
            a: (digits.len() == 8).then(|| byte(6)),
        })
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// A color written as an enum variant, named like the outer type for
        /// the errors.
        #[derive(Deserialize)]
        enum Color {
            Rgb(u8, u8, u8),
            Rgba(u8, u8, u8, u8),
        }

        // RON doesn't pass variant names to `deserialize_any`, and enums can't
        // be strings, so the value is parsed again as either of them.
        let raw = Box::<ron::value::RawValue>::deserialize(deserializer)?;
        if let Ok(hex) = raw.into_rust::<String>() {
            return Self::parse_hex(&hex).map_err(de::Error::custom);
        }
        if !raw
            .trim()
            .get_ron()
            .starts_with(|c: char| c.is_ascii_alphabetic())
        {
            return Err(de::Error::custom(
                "expected a color: Rgb(r, g, b), Rgba(r, g, b, a), \"#RRGGBB\" or \"#RRGGBBAA\"",
            ));
        }
        // The position is in the value, so only the error itself is kept.
        let color = raw
            .into_rust::<Color>()
            .map_err(|err| de::Error::custom(err.code))?;
        Ok(match color {
            Color::Rgb(r, g, b) => Self { r, g, b, a: None },
            Color::Rgba(r, g, b, a) => Self {
                r,
                g,
                b,
                a: Some(a),
            },
        })
    }
}

impl Serialize for Color {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        /// A color written as an enum variant, named like the outer type for
        /// the errors.
        #[derive(Serialize)]
        enum Color {
            Rgb(u8, u8, u8),
            Rgba(u8, u8, u8, u8),
        }
        if let Some(a) = self.a {
            return Color::Rgba(self.r, self.g, self.b, a).serialize(serializer);
        } else {
            return Color::Rgb(self.r, self.g, self.b).serialize(serializer);
        }
    }
}

/// A color transform (`CXFORM` or `CXFORMWITHALPHA`): each color component is
/// multiplied by its `_mult` term, and then its `_add` term is added to it.
///
/// Values are stored in at most 15 bits. Multiplication terms are stored as
/// 8.8 fixed point numbers, so they must be multiples of 1/256 between -64 and
/// 63.99609375. Addition terms must be between -16384 and 16383. Values that
/// are not representable are an error.
///
/// Multiplication terms are written only when one of them is not 1, and
/// addition terms only when one of them is not 0.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ColorTransform {
    /// Defaults to 1.
    #[serde(default = "one")]
    pub red_mult: f64,

    /// Defaults to 1.
    #[serde(default = "one")]
    pub green_mult: f64,

    /// Defaults to 1.
    #[serde(default = "one")]
    pub blue_mult: f64,

    /// Defaults to 1.
    #[serde(default = "one")]
    pub alpha_mult: f64,

    /// Defaults to 0.
    #[serde(default)]
    pub red_add: i16,

    /// Defaults to 0.
    #[serde(default)]
    pub green_add: i16,

    /// Defaults to 0.
    #[serde(default)]
    pub blue_add: i16,

    /// Defaults to 0.
    #[serde(default)]
    pub alpha_add: i16,
}

fn one() -> f64 {
    1.0
}

/// An event handler of a sprite (`CLIPACTIONRECORD`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClipAction {
    /// The events that run the actions.
    ///
    /// Before SWF 6, event flags are stored in 16 bits, so `DragOut`,
    /// `KeyPress` and `Construct` are an error.
    pub events: Vec<ClipEvent>,

    /// The key code (`KeyCode`), written before the actions when set,
    /// regardless of the events.
    #[serde(default)]
    pub key_code: Option<u8>,

    /// The AVM1 bytecode.
    pub actions: Data,
}

/// An event of a sprite, with the value of its flag in `CLIPEVENTFLAGS`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum ClipEvent {
    Load = 1 << 0,
    EnterFrame = 1 << 1,
    Unload = 1 << 2,
    MouseMove = 1 << 3,
    MouseDown = 1 << 4,
    MouseUp = 1 << 5,
    KeyDown = 1 << 6,
    KeyUp = 1 << 7,
    Data = 1 << 8,
    Initialize = 1 << 9,
    Press = 1 << 10,
    Release = 1 << 11,
    ReleaseOutside = 1 << 12,
    RollOver = 1 << 13,
    RollOut = 1 << 14,
    DragOver = 1 << 15,
    DragOut = 1 << 16,
    KeyPress = 1 << 17,
    Construct = 1 << 18,
}

/// A record of a button (`BUTTONRECORD`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonRecord {
    /// The states of the record, written as its flags.
    pub states: Vec<ButtonState>,

    /// The ID of the character.
    pub character: u16,

    /// The depth.
    pub depth: u16,

    /// The transformation matrix.
    ///
    /// Defaults to the identity matrix. The record always contains a matrix.
    #[serde(default)]
    pub matrix: Matrix,

    /// The color transform (`DefineButton2` only), stored as
    /// `CXFORMWITHALPHA`.
    ///
    /// Records of `DefineButton2` always contain a color transform, so it
    /// defaults to the identity color transform there.
    #[serde(default)]
    pub color_transform: Option<ColorTransform>,
}

/// A state of a button, with the value of its flag in `BUTTONRECORD`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum ButtonState {
    /// `ButtonStateUp`.
    Up = 1 << 0,

    /// `ButtonStateOver`.
    Over = 1 << 1,

    /// `ButtonStateDown`.
    Down = 1 << 2,

    /// `ButtonStateHitTest`.
    HitTest = 1 << 3,
}

/// A text, from a `DefineText` or `DefineText2` tag.
///
/// ```ron
/// DefineText(
///     id: 2,
///     bounds: (y: -10, width: 30, height: 10),
///     records: [
///         (font: 1, color: "#0000FF", height: 10, glyphs: [
///             (index: 0, advance: 15),
///             (index: 1, advance: 15),
///         ]),
///     ],
/// )
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefineText {
    /// The character ID.
    pub id: u16,

    /// The bounds of the text (`TextBounds`).
    pub bounds: Rect,

    /// The transformation matrix (`TextMatrix`).
    ///
    /// Defaults to the identity matrix.
    #[serde(default)]
    pub matrix: Matrix,

    /// The text records (`TextRecords`).
    ///
    /// They are followed by the end of the records, which is appended
    /// automatically. `GlyphBits` and `AdvanceBits` are written as the fewest
    /// bits that fit all glyph indices and advances of the records.
    #[serde(default)]
    pub records: Vec<TextRecord>,
}

/// A text record (`TEXTRECORD`), in `DefineText` or `DefineText2`.
///
/// The optional fields are written only when set, along with the flags saying
/// that they are present.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TextRecord {
    /// The character ID of the font (`FontID`).
    ///
    /// It shares its flag (`StyleFlagsHasFont`) with `height`, so setting only
    /// one of them is an error.
    #[serde(default)]
    pub font: Option<u16>,

    /// The color (`TextColor`), stored as `RGB` in `DefineText`, and as
    /// `RGBA` in `DefineText2`.
    #[serde(default)]
    pub color: Option<Color>,

    /// `XOffset`, in pixels.
    ///
    /// It is stored in twips as a 16-bit signed number, so it must be a
    /// multiple of 0.05 between -1638.4 and 1638.35. Values that are not
    /// representable are an error.
    #[serde(default)]
    pub x_offset: Option<f64>,

    /// `YOffset`, in pixels.
    ///
    /// It is stored like `x_offset`.
    #[serde(default)]
    pub y_offset: Option<f64>,

    /// `TextHeight`, in pixels.
    ///
    /// It is stored in twips as a 16-bit unsigned number, so it must be a
    /// multiple of 0.05 between 0 and 3276.75. Values that are not
    /// representable are an error.
    ///
    /// It shares its flag (`StyleFlagsHasFont`) with `font`, so setting only
    /// one of them is an error.
    #[serde(default)]
    pub height: Option<f64>,

    /// The glyphs (`GlyphEntries`).
    ///
    /// Their count (`GlyphCount`) is stored in a byte, so more than 255 glyphs
    /// are an error.
    #[serde(default)]
    pub glyphs: Vec<GlyphEntry>,
}

/// A glyph (`GLYPHENTRY`), in a text record.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GlyphEntry {
    /// The index of the glyph in the font (`GlyphIndex`).
    pub index: u32,

    /// `GlyphAdvance`, in pixels.
    ///
    /// It is stored in twips, so it must be a multiple of 0.05. Values that
    /// are not representable are an error.
    pub advance: f64,
}

/// A text field, from a `DefineEditText` tag.
///
/// The optional fields are written only when set, along with the flags saying
/// that they are present.
///
/// ```ron
/// DefineEditText(
///     id: 1,
///     bounds: (width: 200, height: 30),
///     border: true,
///     color: "#0000FFFF",
///     layout: (align: Center),
///     variable_name: "text",
///     initial_text: "Hello!",
/// )
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefineEditText {
    /// The character ID.
    pub id: u16,

    /// The bounds of the text field (`Bounds`).
    pub bounds: Rect,

    /// `WordWrap`.
    #[serde(default)]
    pub word_wrap: bool,

    /// `Multiline`.
    #[serde(default)]
    pub multiline: bool,

    /// `Password`.
    #[serde(default)]
    pub password: bool,

    /// `ReadOnly`.
    #[serde(default)]
    pub read_only: bool,

    /// `AutoSize`.
    #[serde(default)]
    pub auto_size: bool,

    /// `NoSelect`.
    #[serde(default)]
    pub no_select: bool,

    /// `Border`.
    #[serde(default)]
    pub border: bool,

    /// `WasStatic`.
    #[serde(default)]
    pub was_static: bool,

    /// `HTML`.
    #[serde(default)]
    pub html: bool,

    /// `UseOutlines`.
    #[serde(default)]
    pub use_outlines: bool,

    /// The character ID of the font (`FontID`).
    ///
    /// Setting it along with `font_class` is an error.
    #[serde(default)]
    pub font: Option<u16>,

    /// The name of the class of the font (`FontClass`).
    ///
    /// Setting it along with `font` is an error.
    #[serde(default)]
    pub font_class: Option<NullTerminatedSwfString>,

    /// `FontHeight`, in pixels.
    ///
    /// It is stored in twips as a 16-bit unsigned number, so it must be a
    /// multiple of 0.05 between 0 and 3276.75. Values that are not
    /// representable are an error.
    ///
    /// It has no flag, and is present along with `font` or `font_class`. So it
    /// is an error to set it without them, or to set them without it.
    #[serde(default)]
    pub font_height: Option<f64>,

    /// The color (`TextColor`), stored as `RGBA`.
    #[serde(default)]
    pub color: Option<Color>,

    /// `MaxLength`.
    #[serde(default)]
    pub max_length: Option<u16>,

    /// The layout (`Align`, `LeftMargin`, `RightMargin`, `Indent` and
    /// `Leading`).
    #[serde(default)]
    pub layout: Option<EditTextLayout>,

    /// `VariableName`.
    ///
    /// It has no flag, and is always written.
    ///
    /// Defaults to an empty name.
    #[serde(default)]
    pub variable_name: NullTerminatedSwfString,

    /// `InitialText`.
    #[serde(default)]
    pub initial_text: Option<NullTerminatedSwfString>,
}

/// The layout of a text field, in `DefineEditText`.
///
/// Margins are in pixels, stored in twips as 16-bit unsigned numbers, so they
/// must be multiples of 0.05 between 0 and 3276.75. The indent and leading are
/// in pixels, stored in twips as 16-bit signed numbers, so they must be
/// multiples of 0.05 between -1638.4 and 1638.35. Values that are not
/// representable are an error.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EditTextLayout {
    /// `Align`.
    ///
    /// Defaults to `Left`.
    #[serde(default)]
    pub align: TextAlign,

    /// `LeftMargin`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub left_margin: f64,

    /// `RightMargin`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub right_margin: f64,

    /// `Indent`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub indent: f64,

    /// `Leading`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub leading: f64,
}

/// An `Align` of a text field, with its value.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum TextAlign {
    #[default]
    Left = 0,
    Right = 1,
    Center = 2,
    Justify = 3,
}

/// Information about a font, from a `DefineFontInfo` or `DefineFontInfo2` tag.
///
/// `FontFlagsANSI` and `FontFlagsShiftJIS` are written as 0.
///
/// ```ron
/// DefineFontInfo(font: 1, name: "_sans", bold: true, codes: [65, 66])
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefineFontInfo {
    /// The character ID of the font.
    pub font: u16,

    /// The name of the font (`FontName`).
    ///
    /// Its length is stored in a byte, so names longer than 255 bytes are an
    /// error.
    ///
    /// Defaults to an empty name.
    #[serde(default)]
    pub name: SwfString,

    /// `FontFlagsSmallText`.
    #[serde(default)]
    pub small_text: bool,

    /// `FontFlagsItalic`.
    #[serde(default)]
    pub italic: bool,

    /// `FontFlagsBold`.
    #[serde(default)]
    pub bold: bool,

    /// Whether codes are stored in 16 bits instead of 8
    /// (`FontFlagsWideCodes`).
    ///
    /// In 8 bits, codes larger than 255 are an error.
    ///
    /// Defaults to true.
    #[serde(default = "default_true")]
    pub wide_codes: bool,

    /// `LanguageCode` (`DefineFontInfo2` only).
    ///
    /// `DefineFontInfo` has no `LanguageCode`, so languages other than `None`
    /// are an error there.
    ///
    /// Defaults to `None`.
    #[serde(default)]
    pub language: Language,

    /// The codes of the glyphs (`CodeTable`).
    ///
    /// Their count is not stored: the table takes the rest of the tag.
    #[serde(default)]
    pub codes: Vec<u16>,
}

/// A language of a font, with its value in `LanguageCode`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum Language {
    #[default]
    None = 0,
    Latin = 1,
    Japanese = 2,
    Korean = 3,
    SimplifiedChinese = 4,
    TraditionalChinese = 5,
}

/// A format of sound data, with its value in `SoundFormat`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum SoundFormat {
    /// Uncompressed, native-endian.
    UncompressedNativeEndian = 0,

    /// ADPCM.
    Adpcm = 1,

    /// MP3.
    Mp3 = 2,

    /// Uncompressed, little-endian.
    UncompressedLittleEndian = 3,

    /// Nellymoser 16 kHz.
    Nellymoser16Khz = 4,

    /// Nellymoser 8 kHz.
    Nellymoser8Khz = 5,

    /// Nellymoser.
    Nellymoser = 6,

    /// G.711 A-law.
    G711ALaw = 7,

    /// G.711 μ-law.
    G711MuLaw = 8,

    /// AAC.
    Aac = 10,

    /// Speex.
    Speex = 11,
}

/// A sampling rate of sound, with its value in `SoundRate`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum SoundRate {
    /// 5.5 kHz.
    Khz5_5 = 0,

    /// 11 kHz.
    Khz11 = 1,

    /// 22 kHz.
    Khz22 = 2,

    /// 44 kHz.
    Khz44 = 3,
}

/// A size of sound samples, with its value in `SoundSize`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum SoundSize {
    /// `snd8Bit`.
    Bits8 = 0,

    /// `snd16Bit`.
    Bits16 = 1,
}

/// A number of sound channels, with its value in `SoundType`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum SoundType {
    /// `sndMono`.
    Mono = 0,

    /// `sndStereo`.
    Stereo = 1,
}

/// The format of the sound data of a stream, from a `SoundStreamHead` or
/// `SoundStreamHead2` tag.
///
/// The reserved bits before `PlaybackSoundRate` are written as 0.
///
/// ```ron
/// SoundStreamHead(
///     playback_rate: Khz11,
///     playback_size: Bits16,
///     playback_type: Mono,
///     stream_compression: Mp3,
///     stream_rate: Khz11,
///     stream_size: Bits16,
///     stream_type: Mono,
///     sample_count: 441,
///     latency_seek: 0,
/// )
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoundStreamHead {
    /// `PlaybackSoundRate`.
    pub playback_rate: SoundRate,

    /// `PlaybackSoundSize`.
    pub playback_size: SoundSize,

    /// `PlaybackSoundType`.
    pub playback_type: SoundType,

    /// `StreamSoundCompression`.
    pub stream_compression: SoundFormat,

    /// `StreamSoundRate`.
    pub stream_rate: SoundRate,

    /// `StreamSoundSize`.
    pub stream_size: SoundSize,

    /// `StreamSoundType`.
    pub stream_type: SoundType,

    /// `StreamSoundSampleCount`.
    pub sample_count: u16,

    /// `LatencySeek`, written only when set.
    #[serde(default)]
    pub latency_seek: Option<i16>,
}

/// How a sound is played (`SOUNDINFO`).
///
/// The optional fields are written only when set, along with the flags saying
/// that they are present.
#[derive(Debug, PartialEq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoundInfo {
    /// `SyncStop`.
    #[serde(default)]
    pub sync_stop: bool,

    /// `SyncNoMultiple`.
    #[serde(default)]
    pub sync_no_multiple: bool,

    /// `InPoint`.
    #[serde(default)]
    pub in_point: Option<u32>,

    /// `OutPoint`.
    #[serde(default)]
    pub out_point: Option<u32>,

    /// `LoopCount`.
    #[serde(default)]
    pub loop_count: Option<u16>,

    /// The points of the envelope (`EnvelopeRecords`).
    ///
    /// Their count (`EnvPoints`) is stored in a byte, so more than 255 points
    /// are an error.
    #[serde(default)]
    pub envelope: Option<Vec<SoundEnvelope>>,
}

/// A point of a sound envelope (`SOUNDENVELOPE`).
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SoundEnvelope {
    /// `Pos44`.
    pub pos44: u32,

    /// `LeftLevel`.
    pub left_level: u16,

    /// `RightLevel`.
    pub right_level: u16,
}

/// An action of a button with its conditions (`BUTTONCONDACTION`), in
/// `DefineButton2`.
///
/// `CondActionSize` is written as the size of the record, or 0 for the last
/// one. It is stored in 16 bits, so records other than the last one that are
/// larger than 65535 bytes (with more than 65531 bytes of actions) are an
/// error.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonCondAction {
    /// The conditions of the action, written as their flags.
    pub conditions: Vec<ButtonCondition>,

    /// `CondKeyPress`.
    ///
    /// It is stored in 7 bits, so values larger than 127 are an error.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub key_press: u8,

    /// The AVM1 bytecode, written as is: no End action is appended.
    pub actions: Data,
}

/// A condition of a button action, with the value of its flag in the
/// conditions of `BUTTONCONDACTION`, read as a little-endian `UI16`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum ButtonCondition {
    /// `CondIdleToOverUp`.
    IdleToOverUp = 1 << 0,

    /// `CondOverUpToIdle`.
    OverUpToIdle = 1 << 1,

    /// `CondOverUpToOverDown`.
    OverUpToOverDown = 1 << 2,

    /// `CondOverDownToOverUp`.
    OverDownToOverUp = 1 << 3,

    /// `CondOverDownToOutDown`.
    OverDownToOutDown = 1 << 4,

    /// `CondOutDownToOverDown`.
    OutDownToOverDown = 1 << 5,

    /// `CondOutDownToIdle`.
    OutDownToIdle = 1 << 6,

    /// `CondIdleToOverDown`.
    IdleToOverDown = 1 << 7,

    /// `CondOverDownToIdle`.
    OverDownToIdle = 1 << 8,
}

/// The sound of a state transition of a button, in `DefineButtonSound`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonSound {
    /// The character ID of the sound (`ButtonSoundChar`).
    ///
    /// 0 is written for transitions without a sound, so it's an error.
    pub sound: u16,

    /// `ButtonSoundInfo`.
    ///
    /// Defaults to no flags and no optional fields.
    #[serde(default)]
    pub sound_info: SoundInfo,
}

/// A video stream, from a `DefineVideoStream` tag.
///
/// ```ron
/// DefineVideoStream(
///     id: 1,
///     num_frames: 2,
///     width: 16,
///     height: 16,
///     codec: ScreenVideo,
/// ),
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefineVideoStream {
    /// The character ID.
    pub id: u16,

    /// The number of video frames (`NumFrames`).
    pub num_frames: u16,

    /// The width of the video, in pixels.
    pub width: u16,

    /// The height of the video, in pixels.
    pub height: u16,

    /// Whether the video is smoothed (`VideoFlagsSmoothing`).
    ///
    /// Defaults to false.
    #[serde(default)]
    pub smoothing: bool,

    /// The deblocking filter that is applied to the video
    /// (`VideoFlagsDeblocking`).
    ///
    /// Defaults to `UseVideoPacketValue`.
    #[serde(default)]
    pub deblocking: VideoDeblocking,

    /// The codec of the video frames (`CodecID`).
    pub codec: VideoCodec,
}

/// A frame of a video stream, from a `VideoFrame` tag.
///
/// ```ron
/// VideoFrame(stream: 1, frame: 0, data: File("frame0.bin")),
/// ```
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VideoFrame {
    /// The character ID of the video stream (`StreamID`).
    pub stream: u16,

    /// The number of the frame in the stream (`FrameNum`), counted from 0.
    pub frame: u16,

    /// The frame, encoded in the codec of the stream.
    pub data: Data,
}

/// The deblocking filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
pub enum VideoDeblocking {
    /// Use the filter of the video packets (0).
    #[default]
    UseVideoPacketValue,

    /// No filter (1).
    Off,

    /// Level 1 (2).
    Level1,

    /// Level 2 (3).
    Level2,

    /// Level 3 (4).
    Level3,

    /// Level 4 (5).
    Level4,
}

/// The codec of the frames of a video stream, from `CodecID` in
/// `DefineVideoStream`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum VideoCodec {
    /// No codec (0), which SWF19 doesn't define.
    None,

    /// Sorenson H.263 (2).
    H263,

    /// Screen video (3).
    ScreenVideo,

    /// On2 VP6 (4).
    Vp6,

    /// On2 VP6 with an alpha channel (5).
    Vp6WithAlpha,

    /// Screen video version 2 (6).
    ScreenVideoV2,

    /// H.264, also known as AVC (7), which SWF19 doesn't define.
    H264,
}

/// The label of a frame, from a `FrameLabel` tag.
///
/// ```ron
/// // The label itself, as a string literal.
/// FrameLabel("start"),
///
/// // The same, written as a struct, which takes any string.
/// FrameLabel(label: "start"),
///
/// // A named anchor.
/// FrameLabel(label: "start", anchor: true),
/// ```
#[derive(Debug, PartialEq, Serialize)]
pub struct FrameLabel {
    /// The label.
    pub label: NullTerminatedSwfString,

    /// Whether the label is a named anchor.
    ///
    /// It is written as a byte of 1 after the label.
    ///
    /// Defaults to false, in which case the byte is not written.
    pub anchor: bool,
}

impl<'de> Deserialize<'de> for FrameLabel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FrameLabelVisitor;

        impl<'de> Visitor<'de> for FrameLabelVisitor {
            type Value = FrameLabel;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a label or a struct")
            }

            fn visit_str<E: de::Error>(self, label: &str) -> Result<FrameLabel, E> {
                Ok(FrameLabel {
                    label: NullTerminatedSwfString::new(SwfString(label.as_bytes().to_vec()))
                        .map_err(E::custom)?,
                    anchor: false,
                })
            }

            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<FrameLabel, A::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Fields {
                    label: NullTerminatedSwfString,
                    #[serde(default)]
                    anchor: bool,
                }

                let fields = Fields::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(FrameLabel {
                    label: fields.label,
                    anchor: fields.anchor,
                })
            }
        }

        deserializer.deserialize_any(FrameLabelVisitor)
    }
}

/// A font, from a `DefineFont2` tag.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefineFont2 {
    /// The character ID.
    pub id: u16,

    /// `FontFlagsShiftJIS`.
    #[serde(default)]
    pub shift_jis: bool,

    /// `FontFlagsSmallText`.
    #[serde(default)]
    pub small_text: bool,

    /// `FontFlagsANSI`.
    #[serde(default)]
    pub ansi: bool,

    /// Whether the `OffsetTable` and the `CodeTableOffset` are stored in 32
    /// bits instead of 16 (`FontFlagsWideOffsets`).
    ///
    /// Offsets that don't fit in 16 bits are an error when it's false.
    ///
    /// Defaults to false.
    #[serde(default)]
    pub wide_offsets: bool,

    /// Whether codes are stored in 16 bits instead of 8
    /// (`FontFlagsWideCodes`).
    ///
    /// In 8 bits, codes larger than 255 are an error, also in kerning records.
    ///
    /// Defaults to true.
    #[serde(default = "default_true")]
    pub wide_codes: bool,

    /// `FontFlagsItalic`.
    #[serde(default)]
    pub italic: bool,

    /// `FontFlagsBold`.
    #[serde(default)]
    pub bold: bool,

    /// `LanguageCode`.
    ///
    /// Defaults to `None`.
    #[serde(default)]
    pub language: Language,

    /// The name of the font (`FontName`).
    ///
    /// Its length is stored in a byte, so names longer than 255 bytes are an
    /// error.
    ///
    /// Defaults to an empty name.
    #[serde(default)]
    pub name: SwfString,

    /// The shapes of the glyphs (`GlyphShapeTable`).
    ///
    /// Each glyph is written with 1 bit of fill style indices and no bits of
    /// line style indices, so fill style indices must be at most 1, and line
    /// style indices must be 0. Larger ones are an error.
    ///
    /// Their count (`NumGlyphs`) is stored in 16 bits, so more than 65535
    /// glyphs are an error. The `OffsetTable` and the `CodeTableOffset` are
    /// written from the glyphs. A font without glyphs and without a layout is an
    /// error.
    #[serde(default)]
    pub glyphs: Vec<Shape>,

    /// The codes of the glyphs (`CodeTable`), one per glyph, in the same
    /// order.
    ///
    /// A count other than the count of glyphs is an error.
    #[serde(default)]
    pub codes: Vec<u16>,

    /// The layout of the font (`FontFlagsHasLayout`).
    #[serde(default)]
    pub layout: Option<FontLayout>,
}

/// The layout of a font, in `DefineFont2`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FontLayout {
    /// `FontAscent`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub ascent: u16,

    /// `FontDescent`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub descent: u16,

    /// `FontLeading`.
    ///
    /// Defaults to 0.
    #[serde(default)]
    pub leading: i16,

    /// The advances of the glyphs (`FontAdvanceTable`), one per glyph, in the
    /// same order.
    ///
    /// A count other than the count of glyphs is an error, and so are advances
    /// larger than 32767.
    #[serde(default)]
    pub advances: Vec<u16>,

    /// The bounds of the glyphs (`FontBoundsTable`), one per glyph, in the
    /// same order.
    ///
    /// A count other than the count of glyphs is an error.
    #[serde(default)]
    pub bounds: Vec<Rect>,

    /// The kerning records (`FontKerningTable`).
    ///
    /// Their count (`KerningCount`) is stored in 16 bits, so more than 65535
    /// records are an error.
    #[serde(default)]
    pub kerning: Vec<KerningRecord>,
}

/// A kerning record (`KERNINGRECORD`), in a font layout.
///
/// The codes are stored like the codes of the glyphs of the font.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KerningRecord {
    /// `FontKerningCode1`.
    pub left_code: u16,

    /// `FontKerningCode2`.
    pub right_code: u16,

    /// `FontKerningAdjustment`.
    pub adjustment: i16,
}

/// A character exported under a name, in `ExportAssets`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportedAsset {
    /// The ID of the character to export.
    pub character: u16,

    /// The name to export the character under.
    pub name: NullTerminatedSwfString,
}

/// A character imported by a name, in `ImportAssets` and `ImportAssets2`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImportedAsset {
    /// The ID to give to the character.
    pub character: u16,

    /// The name that the character is exported under.
    pub name: NullTerminatedSwfString,
}

/// How the glyphs should be fit to the pixel grid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
pub enum GridFit {
    /// No fitting (0).
    #[default]
    None,

    /// Fit to whole pixels (1).
    Pixel,

    /// Fit to sub-pixels (2).
    SubPixel,
}

/// A `CSMTableHint` of a font, in `DefineFontAlignZones`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub enum CsmTableHint {
    /// Thin (0).
    Thin,

    /// Medium (1).
    Medium,

    /// Thick (2).
    Thick,
}

/// The alignment zones of a glyph (`ZONERECORD`), in `DefineFontAlignZones`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneRecord {
    /// The alignment zones (`ZoneData`).
    ///
    /// Their count (`NumZoneData`) is written from them. A count other than 2
    /// is an error.
    pub data: Vec<ZoneData>,

    /// `ZoneMaskX`.
    #[serde(default)]
    pub mask_x: bool,

    /// `ZoneMaskY`.
    #[serde(default)]
    pub mask_y: bool,
}

/// An alignment zone (`ZONEDATA`).
///
/// The values are stored as 16-bit floating point numbers (`FLOAT16`), so they
/// must be exactly representable as them: e.g. `0.1` is not representable, but
/// `0.125` is. Values that are not representable are an error.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneData {
    /// `AlignmentCoordinate`.
    pub coordinate: f64,

    /// `Range`.
    pub range: f64,
}

/// A named frame, in `DefineSceneAndFrameLabelData`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NamedFrame {
    /// The number of the frame, counted from 0.
    pub frame: u32,

    /// The name.
    pub name: NullTerminatedSwfString,
}

/// A character with the name of a class, in `SymbolClass`.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolClassLink {
    /// The ID of the character.
    pub character: u16,

    /// The name of the class.
    pub name: NullTerminatedSwfString,
}

/// A string stored in a SWF file, as bytes.
///
/// Strings are written as given, regardless of the SWF version.
///
/// ```ron
/// // UTF-8.
/// name: "żółw",
///
/// // In an encoding, given by its label from the WHATWG Encoding Standard.
/// name: Encoded(encoding: "shift_jis", string: "日本語"),
///
/// // Bytes, which don't have to be valid in any encoding.
/// name: Bytes("82 a0 ff"),
/// ```
///
/// All characters of an encoded string must be in the encoding. Encodings
/// that can't be encoded into (UTF-16 and replacement) can't be used. As in
/// the standard, `"latin1"` and `"iso-8859-1"` are labels of Windows-1252.
///
/// The bytes are written like [`Bytes`].
#[derive(Debug, Default, PartialEq)]
pub struct SwfString(pub Vec<u8>);

impl SwfString {
    /// Encodes a string in the encoding with the given WHATWG label.
    fn encode(label: &str, string: &str) -> Result<Vec<u8>, String> {
        let encoding = Encoding::for_label(label.as_bytes())
            .ok_or_else(|| format!("unknown encoding \"{label}\""))?;
        // `encode` writes UTF-8 instead of the encodings that can't be
        // encoded into.
        if encoding.output_encoding() != encoding {
            return Err(format!("strings can't be encoded as {}", encoding.name()));
        }
        let (bytes, _, had_errors) = encoding.encode(string);
        if had_errors {
            // `encode` doesn't say which character is not in the encoding.
            let c = string
                .chars()
                .find(|c| encoding.encode(c.encode_utf8(&mut [0; 4])).2)
                .expect("a character is not in the encoding");
            return Err(format!(
                "{c:?} (U+{:04X}) is not in {}",
                c as u32,
                encoding.name()
            ));
        }
        Ok(bytes.into_owned())
    }
}

impl<'de> Deserialize<'de> for SwfString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// A string written as an enum variant, named like the outer type for
        /// the errors.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        enum SwfString {
            Encoded { encoding: String, string: String },
            Bytes(Bytes),
        }

        // RON doesn't pass variant names to `deserialize_any`, and enums can't
        // be strings, so the value is parsed again as either of them.
        let raw = Box::<ron::value::RawValue>::deserialize(deserializer)?;
        if let Ok(string) = raw.into_rust::<String>() {
            return Ok(Self(string.into_bytes()));
        }
        if !raw
            .trim()
            .get_ron()
            .starts_with(|c: char| c.is_ascii_alphabetic())
        {
            return Err(de::Error::custom("expected a string"));
        }
        // The position is in the value, so only the error itself is kept.
        let string = raw
            .into_rust::<SwfString>()
            .map_err(|err| de::Error::custom(err.code))?;
        let bytes = match string {
            SwfString::Encoded { encoding, string } => Self::encode(&encoding, &string),
            SwfString::Bytes(bytes) => Ok(bytes.0),
        };
        bytes.map(Self).map_err(de::Error::custom)
    }
}

/// An error indicating that an interior nul byte was found.
impl Serialize for SwfString {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        /// A string written as an enum variant, named like the outer type for
        /// the errors.
        #[derive(Serialize)]
        #[serde(deny_unknown_fields)]
        enum SwfString {
            Bytes(Bytes),
        }
        if let Ok(string) = str::from_utf8(&self.0) {
            return serializer.serialize_str(string);
        } else {
            let encoded = SwfString::Bytes(Bytes(self.0.to_owned()));
            return encoded.serialize(serializer);
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct NulError;

impl fmt::Display for NulError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("null-terminated strings must not contain null bytes")
    }
}

/// A null-terminated string (`STRING`), written as a [`SwfString`].
///
/// It must not contain null bytes, as the first one would end it early.
#[derive(Debug, Default, PartialEq)]
pub struct NullTerminatedSwfString(SwfString);

impl NullTerminatedSwfString {
    /// Wraps a string, failing if it contains a null byte.
    pub fn new(string: SwfString) -> Result<Self, NulError> {
        if string.0.contains(&0) {
            return Err(NulError);
        }
        Ok(Self(string))
    }

    /// Returns the string as a `SwfStr`, without the null terminator.
    pub fn as_swf_str(&self) -> &SwfStr {
        SwfStr::from_bytes(&self.0.0)
    }
}

impl<'de> Deserialize<'de> for NullTerminatedSwfString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(SwfString::deserialize(deserializer)?).map_err(<D as Deserializer>::Error::custom)
    }
}

impl Serialize for NullTerminatedSwfString {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        return self.0.serialize(serializer);
    }
}

/// Binary data.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub enum Data {
    /// Inline bytes.
    InlineBytes(Bytes),

    /// The contents of a file, written as `File("data.bin")`.
    ///
    /// Files are relative to the swfasm source.
    File(String),

    /// AVM1 bytecode compiled by Rascal from an ActionScript 2 script.
    ///
    /// Requires the `rascal` feature: without it, sources that use it fail to
    /// compile.
    Rascal(Rascal),

    /// An ABC file compiled by asc from ActionScript 3 scripts.
    ///
    /// Requires the `asc` feature: without it, sources that use it fail to
    /// compile.
    Asc(Asc),
}

/// Binary data, written as a hex string with optional whitespace (`"01 02 ff"`),
/// or a list of such strings, which are concatenated.
///
/// The list form allows commenting individual parts of the data:
///
/// ```ron
/// data: InlineBytes([
///     "0a 00", // frame count
///     "ff ff", // flags
/// ]),
/// ```
#[derive(Debug, Default, PartialEq)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    fn parse_hex(hex: &str) -> Result<Vec<u8>, String> {
        let digits = hex
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .map(|c| {
                c.to_digit(16)
                    .map(|d| d as u8)
                    .ok_or_else(|| format!("invalid hex digit '{c}'"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !digits.len().is_multiple_of(2) {
            return Err(format!("hex string \"{hex}\" has an odd number of digits"));
        }
        Ok(digits
            .chunks(2)
            .map(|pair| pair[0] << 4 | pair[1])
            .collect())
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BytesVisitor;

        impl<'de> Visitor<'de> for BytesVisitor {
            type Value = Bytes;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a hex string or a list of hex strings")
            }

            fn visit_str<E: de::Error>(self, hex: &str) -> Result<Bytes, E> {
                Bytes::parse_hex(hex).map(Bytes).map_err(E::custom)
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Bytes, A::Error> {
                /// A string borrowed from the input when possible. Strings with
                /// escapes can't be, so they are owned.
                ///
                /// `Cow<str>` alone is always owned: it borrows only with
                /// `#[serde(borrow)]`.
                #[derive(Deserialize)]
                #[serde(transparent)]
                struct Hex<'a>(#[serde(borrow)] Cow<'a, str>);

                let mut bytes = Vec::new();
                while let Some(Hex(hex)) = seq.next_element()? {
                    bytes.extend(Bytes::parse_hex(&hex).map_err(de::Error::custom)?);
                }
                Ok(Bytes(bytes))
            }
        }

        deserializer.deserialize_any(BytesVisitor)
    }
}

impl Serialize for Bytes {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        return serializer.collect_seq(self.0.iter().copied().map(|byte| format!("{:02X}", byte)));
    }
}

/// An ActionScript 2 script, compiled by Rascal.
///
/// ```ron
/// // The script itself.
/// data: Rascal(r#"trace("hello");"#),
///
/// // The same, written as a struct.
/// data: Rascal(source: r#"trace("hello");"#),
///
/// // A file with the script, relative to the swfasm source.
/// data: Rascal(file: "script.as"),
///
/// // Compiled for SWF 6, instead of the version of the file.
/// data: Rascal(file: "script.as", swf_version: 6),
/// ```
///
/// - The script is loose code, like a frame script. Classes and interfaces are
///   not supported.
/// - It is compiled for the SWF version of the file, unless `swf_version` says
///   otherwise.
/// - Files included with `#include` are relative to the swfasm source too.
/// - Pcode can be written in `@PCode { ... }` blocks.
#[derive(Debug, PartialEq)]
pub struct Rascal {
    /// The script.
    pub source: ScriptSource,

    /// The SWF version to compile the script for, instead of the version of
    /// the SWF file.
    pub swf_version: Option<u8>,

    /// Whether constant expressions are evaluated at compile time, e.g.
    /// `trace(1 + 2)` pushes `3` instead of adding `1` and `2`.
    ///
    /// Defaults to true.
    pub fold_constants: bool,

    /// Whether local variables of functions are stored in registers instead of
    /// by name. It has an effect only from SWF 7, which has registers.
    ///
    /// Defaults to true.
    pub promote_variables_to_registers: bool,
}

/// Where the script of [`Rascal`] or [`Asc`] comes from.
#[derive(Debug, PartialEq)]
pub enum ScriptSource {
    /// The text of the script, from `source`.
    Inline(String),

    /// The path of a file with the script, from `file`.
    File(String),
}

impl ScriptSource {
    /// Returns the source from the `source` and `file` fields, of which
    /// exactly one must be given.
    fn from_fields<E: de::Error>(source: Option<String>, file: Option<String>) -> Result<Self, E> {
        match (source, file) {
            (Some(source), None) => Ok(Self::Inline(source)),
            (None, Some(path)) => Ok(Self::File(path)),
            (None, None) => Err(E::custom("expected `source` or `file`")),
            (Some(_), Some(_)) => Err(E::custom("expected `source` or `file`, but found both")),
        }
    }
}

impl<'de> Deserialize<'de> for Rascal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RascalVisitor;

        impl<'de> Visitor<'de> for RascalVisitor {
            type Value = Rascal;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a script or a struct")
            }

            fn visit_str<E: de::Error>(self, source: &str) -> Result<Rascal, E> {
                Ok(Rascal {
                    source: ScriptSource::Inline(source.to_owned()),
                    swf_version: None,
                    fold_constants: true,
                    promote_variables_to_registers: true,
                })
            }

            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Rascal, A::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Fields {
                    source: Option<String>,
                    file: Option<String>,
                    swf_version: Option<u8>,
                    fold_constants: Option<bool>,
                    promote_variables_to_registers: Option<bool>,
                }

                let fields = Fields::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(Rascal {
                    source: ScriptSource::from_fields(fields.source, fields.file)?,
                    swf_version: fields.swf_version,
                    fold_constants: fields.fold_constants.unwrap_or(true),
                    promote_variables_to_registers: fields
                        .promote_variables_to_registers
                        .unwrap_or(true),
                })
            }
        }

        deserializer.deserialize_any(RascalVisitor)
    }
}

impl Serialize for Rascal {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut variant = serializer.serialize_struct_variant("Rascal", 0, "Rascal", 4)?;
        match self.source {
            ScriptSource::File(ref name) => variant.serialize_field("file", name)?,
            ScriptSource::Inline(ref content) => variant.serialize_field("source", content)?,
        }
        if let Some(version) = self.swf_version {
            variant.serialize_field("swf_version", &version)?
        } else {
            variant.skip_field("swf_version")?;
        }
        variant.serialize_field("fold_constants", &self.fold_constants)?;
        variant.serialize_field(
            "promote_variables_to_registers",
            &self.promote_variables_to_registers,
        )?;
        return variant.end();
    }
}

/// ActionScript 3 scripts, compiled by asc into a single ABC file.
///
/// ```ron
/// // The script itself.
/// data: Asc(r#"trace("hello");"#),
///
/// // The same, written as a struct.
/// data: Asc(source: r#"trace("hello");"#),
///
/// // A file with the script, relative to the swfasm source, with another file
/// // compiled along with it.
/// data: Asc(file: "Main.as", scripts: ["pkg/Other.as"]),
///
/// // Compiled without optimizations, with debug info.
/// data: Asc(file: "Main.as", optimize: false, debug: true),
/// ```
///
/// Paths must be relative and must not contain `..`.
#[derive(Debug, PartialEq)]
pub struct Asc {
    /// The main script, which gives the ABC file its name in asc.
    pub source: ScriptSource,

    /// Paths of other files compiled along with the main script, with `-in`.
    ///
    /// asc compiles only the files it is given, so files with the classes
    /// that the main script uses have to be listed here.
    pub scripts: Vec<String>,

    /// Whether asc optimizes the bytecode, with `-optimize`.
    ///
    /// Defaults to true.
    pub optimize: bool,

    /// Whether asc emits debug info into the bytecode, with `-d`.
    ///
    /// Defaults to false.
    pub debug: bool,
}

impl<'de> Deserialize<'de> for Asc {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct AscVisitor;

        impl<'de> Visitor<'de> for AscVisitor {
            type Value = Asc;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a script or a struct")
            }

            fn visit_str<E: de::Error>(self, source: &str) -> Result<Asc, E> {
                Ok(Asc {
                    source: ScriptSource::Inline(source.to_owned()),
                    scripts: Vec::new(),
                    optimize: true,
                    debug: false,
                })
            }

            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Asc, A::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Fields {
                    source: Option<String>,
                    file: Option<String>,
                    #[serde(default)]
                    scripts: Vec<String>,
                    optimize: Option<bool>,
                    debug: Option<bool>,
                }

                let fields = Fields::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(Asc {
                    source: ScriptSource::from_fields(fields.source, fields.file)?,
                    scripts: fields.scripts,
                    optimize: fields.optimize.unwrap_or(true),
                    debug: fields.debug.unwrap_or(false),
                })
            }
        }

        deserializer.deserialize_any(AscVisitor)
    }
}

impl Serialize for Asc {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut variant = serializer.serialize_struct_variant("Asc", 0, "Asc", 4)?;
        match self.source {
            ScriptSource::File(ref name) => variant.serialize_field("file", name)?,
            ScriptSource::Inline(ref content) => variant.serialize_field("source", content)?,
        }
        variant.serialize_field("scripts", &self.scripts)?;
        variant.serialize_field("optimize", &self.optimize)?;
        variant.serialize_field("debug", &self.debug)?;
        return variant.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;

    fn parse_bytes(text: &str) -> Result<Vec<u8>, String> {
        ron::from_str::<Bytes>(text)
            .map(|bytes| bytes.0)
            .map_err(|e| e.to_string())
    }

    #[test]
    fn deserialize_bytes_from_string() {
        assert_eq!(parse_bytes(r#""""#), Ok(vec![]));
        assert_eq!(parse_bytes(r#""01 02 ff""#), Ok(vec![0x01, 0x02, 0xff]));
        assert_eq!(parse_bytes(r#""0102ff""#), Ok(vec![0x01, 0x02, 0xff]));
        assert_eq!(parse_bytes(r#""AbCd""#), Ok(vec![0xab, 0xcd]));
        assert_eq!(
            parse_bytes("\" 0 1\t02\n\r f f \""),
            Ok(vec![0x01, 0x02, 0xff])
        );
    }

    #[test]
    fn deserialize_bytes_from_list() {
        assert_eq!(parse_bytes("[]"), Ok(vec![]));
        assert_eq!(parse_bytes(r#"["01"]"#), Ok(vec![0x01]));
        assert_eq!(
            parse_bytes(r#"["01 02", "", "ff",]"#),
            Ok(vec![0x01, 0x02, 0xff])
        );
        assert_eq!(
            parse_bytes("[\n    \"01\", // one\n    \"02\", /* two */\n]"),
            Ok(vec![0x01, 0x02])
        );
        assert_eq!(
            parse_bytes(r#"["01\t02", "\u{66}f"]"#),
            Ok(vec![0x01, 0x02, 0xff])
        );
    }

    #[test]
    fn deserialize_bytes_errors() {
        let parse_err = |text| parse_bytes(text).unwrap_err();
        assert!(parse_err(r#""0""#).contains("odd number of digits"));
        assert!(parse_err(r#""01 2""#).contains("odd number of digits"));
        assert!(parse_err(r#"["0", "1"]"#).contains("odd number of digits"));
        assert!(parse_err(r#""0g""#).contains("invalid hex digit 'g'"));
        assert!(parse_err(r#""0x01""#).contains("invalid hex digit 'x'"));
        assert!(parse_err(r#"["01", "zz"]"#).contains("invalid hex digit 'z'"));
        assert!(parse_err("1").contains("a hex string or a list of hex strings"));
        assert!(parse_bytes("[1]").is_err());
    }

    fn assert_round_trip<T>(value: T)
    where
        T: Serialize + DeserializeOwned + std::fmt::Debug + std::cmp::PartialEq,
    {
        let string = ron::Options::default()
            .with_default_extension(ron_extentions())
            .to_string(&value)
            .expect("serialized");
        let new_value = ron::Options::default()
            .with_default_extension(ron_extentions())
            .from_str::<T>(&string)
            .expect(&format!("'{}' deserialized", string));
        assert_eq!(value, new_value);
    }

    #[test]
    fn serialize_deserialize_round_trip() {
        assert_round_trip(Color {
            r: 255,
            g: 255,
            b: 255,
            a: None,
        });
        assert_round_trip(Color {
            r: 255,
            g: 255,
            b: 255,
            a: Some(255),
        });
        assert_round_trip(SwfString(b"string".to_vec()));
        assert_round_trip(SwfString(b"string\xFF".to_vec()));
        assert_round_trip(NullTerminatedSwfString(SwfString(b"string".to_vec())));
        assert_round_trip(NullTerminatedSwfString(SwfString(b"string\xFF".to_vec())));
        assert_round_trip(Bytes(b"string\xFF".to_vec()));
        assert_round_trip(Rascal {
            source: ScriptSource::File("script.as".to_string()),
            swf_version: Some(9),
            fold_constants: true,
            promote_variables_to_registers: true,
        });
        assert_round_trip(Rascal {
            source: ScriptSource::File("script.as".to_string()),
            swf_version: None,
            fold_constants: true,
            promote_variables_to_registers: true,
        });
        assert_round_trip(Rascal {
            source: ScriptSource::Inline(
                r#"
                    function greet(name) {
                        trace("hello from " + name);
                    }
                    greet("SWF 6");"#
                    .to_string(),
            ),
            swf_version: Some(9),
            fold_constants: true,
            promote_variables_to_registers: true,
        });
        assert_round_trip(Asc {
            source: ScriptSource::File("script.as".to_string()),
            scripts: vec!["obj1.as".to_string(), "obj2.as".to_string()],
            optimize: true,
            debug: false,
        });
        assert_round_trip(Asc {
            source: ScriptSource::Inline(
                r#"
                    function greet(name) {
                        trace("hello from " + name);
                    }
                    greet("SWF 6");"#
                    .to_string(),
            ),
            scripts: vec![],
            optimize: true,
            debug: false,
        });
    }
}
