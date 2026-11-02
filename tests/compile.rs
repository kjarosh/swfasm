use swf::{
    ClipEventFlag, ColorTransform, Compression, Fixed8, Fixed16, Matrix, PlaceObject,
    PlaceObjectAction, Rectangle, SwfStr, Twips,
};
use swfasm::Compiler;
#[cfg(feature = "asc")]
use swfasm::asc::{AscConfig, AscFile};
use swfasm::files::{FileProvider, NoFiles};
use swfasm::source::{Asc, ClipEvent, Data, Rascal, ScriptSource, Tag};

/// Compiles the given source with files from the given provider, and with asc
/// from `vendor/asc`.
fn compile_str(text: &str, files: &dyn FileProvider) -> anyhow::Result<Vec<u8>> {
    let compiler = Compiler::new().with_files(files);
    #[cfg(feature = "asc")]
    let compiler = compiler.with_asc(vendored_asc());
    compiler.compile_str(text)
}

/// The files in `vendor/asc`, by their paths.
#[cfg(feature = "asc")]
fn vendored_asc() -> AscConfig {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/asc");
    AscConfig {
        jar: AscFile::Path(dir.join("asc.jar")),
        playerglobal: AscFile::Path(dir.join("playerglobal.abc")),
    }
}

// These are macros instead of functions, so that failures point to the test.

/// Compiles the given tags and returns the serialized tag stream.
///
/// Files are read from the given provider, or are not available without one.
/// The SWF version is 10 unless given.
macro_rules! compile_tags {
    ($tags:expr) => {
        compile_tags!($tags, &NoFiles)
    };
    ($tags:expr, version: $version:expr) => {
        compile_tags!($tags, &NoFiles, version: $version)
    };
    ($tags:expr, $files:expr) => {
        compile_tags!($tags, $files, version: 10)
    };
    ($tags:expr, $files:expr, version: $version:expr) => {{
        let compile = |tags: &str| {
            compile_str(
                &format!(
                    "Swf(version: {}, num_frames: 0, tags: [{tags}])",
                    $version
                ),
                $files,
            )
        };
        let header_len = compile("").unwrap().len();
        compile(&$tags).unwrap()[header_len..].to_vec()
    }};
}

/// Compiles the given `PlaceObject` tag of any version, and reads it back with
/// the swf crate.
macro_rules! read_place_object {
    ($tag:expr) => {{
        let swf = compile_str(
            &format!("Swf(version: 10, tags: [{}, End])", $tag),
            &NoFiles,
        )
        .unwrap();
        // Leaked, so that the tag can borrow from it.
        let swf_buf = Box::leak(Box::new(swf::decompress_swf(&swf[..]).unwrap()));
        // The End tag is not included in the tags.
        match <[swf::Tag; 1]>::try_from(swf::parse_swf(swf_buf).unwrap().tags) {
            Ok([swf::Tag::PlaceObject(place_object)]) => place_object,
            tags => panic!("expected a single PlaceObject tag, got {tags:?}"),
        }
    }};
}

/// Returns a `PlaceObject` with only the version, the action and the depth set,
/// for tests to set the other fields with `..`.
fn bare_place_object(version: u8, action: PlaceObjectAction, depth: u16) -> PlaceObject<'static> {
    PlaceObject {
        version,
        action,
        depth,
        matrix: None,
        color_transform: None,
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

/// Compiles the given source, which must fail, and returns the error message.
///
/// Files are read from the given provider, or are not available without one.
macro_rules! compile_err {
    ($source:expr) => {
        compile_err!($source, &NoFiles)
    };
    ($source:expr, $files:expr) => {
        format!("{:#}", compile_str(&$source, $files).unwrap_err())
    };
}

/// Compiles the given tags, which must fail, and returns the error message.
///
/// The tags follow a `ShowFrame` tag, so that errors of the first one point to
/// `tag #1`. The SWF version is 10 unless given.
macro_rules! tag_err {
    ($tags:expr) => {
        tag_err!($tags, version: 10)
    };
    ($tags:expr, version: $version:expr) => {
        compile_err!(format!(
            "Swf(version: {}, tags: [ShowFrame, {}])",
            $version, $tags
        ))
    };
}

/// Asserts that the given error message contains the expected text, and shows
/// the message if it doesn't.
macro_rules! assert_err {
    ($err:expr, $expected:expr) => {{
        let err: String = $err;
        let expected: &str = &$expected;
        assert!(
            err.contains(expected),
            "expected an error containing {expected:?}, got {err:?}"
        );
    }};
}

/// Provides files whose contents are their paths, so that tests can check which
/// path is read.
struct PathAsContents;

impl FileProvider for PathAsContents {
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        Ok(path.as_bytes().to_vec())
    }
}

/// Provides no files, with an error that names the path.
struct Failing;

impl FileProvider for Failing {
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("no file named {path}")
    }
}

#[test]
fn header() {
    let swf = compile_str(
        "Swf(
            version: 8,
            stage: (x: 10, y: 1.5, width: 100, height: 0.05),
            frame_rate: 12.5,
            tags: [ShowFrame, ShowFrame, ShowFrame],
        )",
        &NoFiles,
    )
    .unwrap();
    let swf_buf = swf::decompress_swf(&swf[..]).unwrap();
    let header = &swf_buf.header;
    assert_eq!(header.compression(), Compression::None);
    assert_eq!(header.version(), 8);
    assert_eq!(
        header.stage_size(),
        &Rectangle {
            x_min: Twips::new(200),
            x_max: Twips::new(2200),
            y_min: Twips::new(30),
            y_max: Twips::new(31),
        }
    );
    assert_eq!(header.frame_rate(), Fixed8::from_f64(12.5));
    assert_eq!(header.num_frames(), 3);
}

#[test]
fn stage_edges_are_added_in_twips() {
    let swf = compile_str(
        "Swf(version: 10, stage: (x: 0.05, y: 0.05, width: 0.1, height: 0.1))",
        &NoFiles,
    )
    .unwrap();
    let swf_buf = swf::decompress_swf(&swf[..]).unwrap();
    assert_eq!(
        swf_buf.header.stage_size(),
        &Rectangle {
            x_min: Twips::new(1),
            x_max: Twips::new(3),
            y_min: Twips::new(1),
            y_max: Twips::new(3),
        }
    );
}

#[test]
fn default_num_frames() {
    let num_frames = |tags: &str| {
        let swf = compile_str(&format!("Swf(version: 10, tags: [{tags}])"), &NoFiles).unwrap();
        swf::decompress_swf(&swf[..]).unwrap().header.num_frames()
    };
    assert_eq!(num_frames(""), 0);
    assert_eq!(num_frames("ShowFrame, ShowFrame"), 2);
    assert_eq!(num_frames("FileAttributes(), ShowFrame, End"), 1);
    assert_eq!(num_frames(r#"Raw(code: 1, data: InlineBytes(""))"#), 1);
    assert_eq!(
        num_frames(r#"Raw(code: 1, force_long: true, data: InlineBytes(""))"#),
        1
    );
    assert_eq!(num_frames(r#"Raw(code: 2, data: InlineBytes(""))"#), 0);
    assert_eq!(
        num_frames(r#"ShowFrame, Raw(code: 1, data: InlineBytes(""))"#),
        2
    );
    assert_eq!(num_frames(&"ShowFrame,".repeat(65535)), 65535);
    assert_err!(
        compile_err!(format!(
            "Swf(version: 10, tags: [{}])",
            "ShowFrame,".repeat(65536)
        )),
        "too many frames"
    );
}

#[test]
fn explicit_num_frames() {
    let num_frames = |num_frames: u16, tags: &str| {
        let swf = compile_str(
            &format!("Swf(version: 10, num_frames: {num_frames}, tags: [{tags}])"),
            &NoFiles,
        )
        .unwrap();
        swf::decompress_swf(&swf[..]).unwrap().header.num_frames()
    };
    assert_eq!(num_frames(0, "ShowFrame"), 0);
    assert_eq!(num_frames(5, "ShowFrame"), 5);
    assert_eq!(num_frames(65535, ""), 65535);
}

#[test]
fn file_attributes_flags() {
    // The tag header is followed by a 32-bit flags field, with the bits from
    // SWF19.
    for (field, flags) in [
        ("", 0x00),
        ("use_network: true", 0x01),
        ("action_script_3: true", 0x08),
        ("has_metadata: true", 0x10),
        ("use_gpu: true", 0x20),
        ("use_direct_blit: true", 0x40),
        ("use_network: false, use_gpu: false", 0x00),
        (
            "action_script_3: true,
            use_network: true,
            has_metadata: true,
            use_gpu: true,
            use_direct_blit: true",
            0x79,
        ),
    ] {
        assert_eq!(
            compile_tags!(format!("FileAttributes({field})")),
            [0x44, 0x11, flags, 0x00, 0x00, 0x00],
            "{field}"
        );
    }
}

#[test]
fn raw_tag() {
    assert_eq!(
        compile_tags!(
            r#"Raw(code: 1023, data: InlineBytes("01 02 aB")), Raw(code: 2, data: InlineBytes("0304"))"#
        ),
        [0xC3, 0xFF, 0x01, 0x02, 0xAB, 0x82, 0x00, 0x03, 0x04]
    );
    assert_eq!(
        compile_tags!(
            r#"Raw(code: 2, data: InlineBytes([
                "05 06", // comment
                "",
                " 07 ",
            ]))"#
        ),
        [0x83, 0x00, 0x05, 0x06, 0x07]
    );
    assert_eq!(
        compile_tags!(r#"Raw(code: 2, data: InlineBytes([]))"#),
        [0x80, 0x00]
    );
    assert_eq!(
        compile_tags!(r#"Raw(code: 2, force_long: true, data: InlineBytes("aa"))"#),
        [0xBF, 0x00, 0x01, 0x00, 0x00, 0x00, 0xAA]
    );
    // The longest body that fits in the short header form, and the shortest
    // that does not. Headers of all tags are written the same way.
    assert_eq!(
        compile_tags!(&format!(
            r#"Raw(code: 2, data: InlineBytes("{}"))"#,
            "00".repeat(62)
        )),
        [[0xBE, 0x00].as_slice(), &[0; 62]].concat()
    );
    assert_eq!(
        compile_tags!(&format!(
            r#"Raw(code: 2, data: InlineBytes("{}"))"#,
            "00".repeat(63)
        )),
        [[0xBF, 0x00, 63, 0x00, 0x00, 0x00].as_slice(), &[0; 63]].concat()
    );
    assert_eq!(
        compile_tags!(&format!(
            r#"Raw(code: 2, data: InlineBytes("{}"))"#,
            "00".repeat(0x1234)
        )),
        [
            [0xBF, 0x00, 0x34, 0x12, 0x00, 0x00].as_slice(),
            &[0; 0x1234]
        ]
        .concat()
    );
}

#[test]
fn tag_code_errors() {
    assert_err!(
        tag_err!(r#"Raw(code: 1100, data: InlineBytes(""))"#),
        "tag code 1100 does not fit in 10 bits"
    );
}

/// Each struct of the source, in the smallest tag that has it, with `{}` where
/// a field can be added.
const STRUCTS: &[&str] = &[
    r#"Raw(code: 2, data: InlineBytes(""){})"#,
    "DefineShape(id: 1, bounds: (width: 0, height: 0){})",
    "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (records: []{}))",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (fill_styles: [LinearGradient(records: []{})]),
    )",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (
            fill_styles: [LinearGradient(records: [(ratio: 0, color: Rgb(0, 0, 0){})])],
        ),
    )",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (
            fill_styles: [FocalGradient(gradient: (records: []), focal_point: 0{})],
        ),
    )",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (fill_styles: [Bitmap(character: 1{})]),
    )",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (
            line_styles: [(width: 0, color: Rgb(0, 0, 0){})],
        ),
    )",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (
            records: [StyleChange(move_to: (x: 0, y: 0){})],
        ),
    )",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (
            records: [StyleChange(move_to: (x: 0, y: 0{}))],
        ),
    )",
    "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (records: [StraightEdge(dx: 0{})]))",
    "DefineShape(
        id: 1,
        bounds: (width: 0, height: 0),
        shape: (records: [CurvedEdge(control_dx: 0{})]),
    )",
    "PlaceObject(character: 1, depth: 1{})",
    "PlaceObject(character: 1, depth: 1, matrix: (scale_x: 1{}))",
    "PlaceObject(character: 1, depth: 1, color_transform: (red_add: 0{}))",
    "RemoveObject(character: 1, depth: 1{})",
    r#"DefineBits(id: 1, data: InlineBytes(""){})"#,
    r#"DefineButton(id: 1, records: [], actions: InlineBytes(""){})"#,
    r#"DefineButton(
        id: 1,
        records: [(states: [], character: 1, depth: 1{})],
        actions: InlineBytes(""),
    )"#,
    "DefineFont(id: 1, glyphs: []{})",
    "DefineFont(id: 1, glyphs: [(records: []{})])",
    "DefineText(id: 1, bounds: (width: 0, height: 0){})",
    "DefineText(id: 1, bounds: (width: 0, height: 0), records: [(glyphs: []{})])",
    "DefineText(
        id: 1,
        bounds: (width: 0, height: 0),
        records: [(glyphs: [(index: 0, advance: 0{})])],
    )",
    "DefineFontInfo(font: 1{})",
    r#"DefineSound(
        id: 1,
        format: Mp3,
        rate: Khz5_5,
        size: Bits8,
        type: Mono,
        sample_count: 0,
        data: InlineBytes(""){}
    )"#,
    "StartSound(sound: 1{})",
    "DefineButtonSound(button: 1{})",
    "DefineButtonSound(button: 1, over_up_to_idle: (sound: 1{}))",
    "SoundStreamHead(
        playback_rate: Khz5_5,
        playback_size: Bits8,
        playback_type: Mono,
        stream_compression: Adpcm,
        stream_rate: Khz5_5,
        stream_size: Bits8,
        stream_type: Mono,
        sample_count: 0{}
    )",
    "SoundStreamHead2(
        playback_rate: Khz5_5,
        playback_size: Bits8,
        playback_type: Mono,
        stream_compression: Adpcm,
        stream_rate: Khz5_5,
        stream_size: Bits8,
        stream_type: Mono,
        sample_count: 0{}
    )",
    "StartSound(sound: 1, sound_info: (in_point: 0{}))",
    "StartSound(sound: 1, sound_info: (envelope: [(pos44: 0, left_level: 0, right_level: 0{})]))",
    r#"DefineBitsJpeg2(id: 1, data: InlineBytes(""){})"#,
    "DefineButtonCxform(button: 1, color_transforms: []{})",
    r#"Protect(password: "a"{})"#,
    "PlaceObject2(depth: 1{})",
    r#"PlaceObject2(depth: 1, clip_actions: [(events: [], actions: InlineBytes(""){})])"#,
    "RemoveObject2(depth: 1{})",
    "DefineText2(id: 1, bounds: (width: 0, height: 0){})",
    "DefineButton2(id: 1, records: []{})",
    r#"DefineButton2(id: 1, records: [], actions: [(conditions: [], actions: InlineBytes(""){})])"#,
    r#"DefineBitsJpeg3(id: 1, data: InlineBytes(""){})"#,
    "DefineEditText(id: 1, bounds: (width: 0, height: 0){})",
    "DefineEditText(id: 1, bounds: (width: 0, height: 0), layout: (align: Left{}))",
    "DefineSprite(id: 1, tags: []{})",
    r#"NameCharacter(character: 1, name: "a"{})"#,
    "ProductInfo(
        product_id: 0,
        edition: 0,
        major_version: 0,
        minor_version: 0,
        build_number: 0,
        compilation_date: 0{}
    )",
    r#"FrameLabel(label: "a"{})"#,
    "DefineFont2(id: 1, layout: (){})",
    "DefineFont2(id: 1, layout: (ascent: 0{}))",
    "DefineFont2(id: 1, layout: (kerning: [(left_code: 0, right_code: 0, adjustment: 0{})]))",
    r#"ExportAssets([(character: 1, name: "a"{})])"#,
    r#"ImportAssets(url: "a", assets: []{})"#,
    r#"ImportAssets(url: "a", assets: [(character: 1, name: "a"{})])"#,
    r#"EnableDebugger(password: "a"{})"#,
    r#"DoInitAction(sprite: 1, actions: InlineBytes(""){})"#,
    "DefineVideoStream(id: 1, num_frames: 0, width: 0, height: 0, codec: H263{})",
    r#"VideoFrame(stream: 1, frame: 0, data: InlineBytes(""){})"#,
    "ScriptLimits(max_recursion_depth: 0, timeout_seconds: 0{})",
    "DefineFontInfo2(font: 1{})",
    r#"EnableDebugger2(password: "a"{})"#,
    "SetTabIndex(depth: 1, tab_index: 0{})",
    "FileAttributes(action_script_3: false{})",
    "PlaceObject3(depth: 1{})",
    r#"ImportAssets2(url: "a", assets: []{})"#,
    "DefineFontAlignZones(font: 1, csm_table_hint: Thin, zones: []{})",
    "DefineFontAlignZones(
        font: 1,
        csm_table_hint: Thin,
        zones: [(data: [(coordinate: 0, range: 0), (coordinate: 0, range: 0)]{})],
    )",
    "DefineFontAlignZones(
        font: 1,
        csm_table_hint: Thin,
        zones: [(data: [(coordinate: 0, range: 0{}), (coordinate: 0, range: 0)])],
    )",
    "CsmTextSettings(text: 1{})",
    r#"SymbolClass([(character: 1, name: "a"{})])"#,
    "DefineScalingGrid(character: 1, splitter: (width: 1, height: 1){})",
    "DefineScalingGrid(character: 1, splitter: (width: 1, height: 1{}))",
    r#"DoAbc2(data: InlineBytes(""){})"#,
    "DefineSceneAndFrameLabelData(scenes: []{})",
    r#"DefineSceneAndFrameLabelData(scenes: [(frame: 0, name: "a"{})])"#,
    r#"DefineBinaryData(id: 1, data: InlineBytes(""){})"#,
    r#"DefineFontName(font: 1, name: "a"{})"#,
    r#"StartSound2(class_name: "a"{})"#,
    r#"DefineBitsJpeg4(id: 1, data: InlineBytes(""){})"#,
    "EnableTelemetry(password_hash: None{})",
];

/// Like [`STRUCTS`], for structs that need a feature to compile, with whether
/// it is enabled.
const FEATURE_DEPENDENT_STRUCTS: &[(bool, &str)] = &[
    (
        cfg!(feature = "rascal"),
        r#"DoAction(Rascal(source: ""{}))"#,
    ),
    (cfg!(feature = "asc"), r#"DoAbc(Asc(source: ""{}))"#),
];

#[test]
fn minimal_structs() {
    // Only the fields in the table are required.
    for tag in STRUCTS {
        compile_tags!(tag.replace("{}", ""));
    }
    for (enabled, tag) in FEATURE_DEPENDENT_STRUCTS {
        if *enabled {
            compile_tags!(tag.replace("{}", ""));
        }
    }
}

#[test]
fn unknown_fields() {
    // Structs are parsed even if the feature they need is not enabled.
    let feature_dependent_structs = FEATURE_DEPENDENT_STRUCTS.iter().map(|(_, tag)| tag);
    for tag in STRUCTS.iter().chain(feature_dependent_structs) {
        assert_err!(
            tag_err!(tag.replace("{}", ", zzz: 1")),
            "Unexpected field named `zzz`"
        );
    }
    assert_err!(
        compile_err!("Swf(version: 10, zzz: 1)"),
        "Unexpected field named `zzz` in `Swf`"
    );
    assert_err!(
        compile_err!("Swf(version: 10, stage: (width: 1, height: 1, zzz: 1))"),
        "Unexpected field named `zzz` in `Rect`"
    );
}

#[test]
fn ron_errors() {
    // The messages are compared whole, as they are a part of the interface.
    let err = |tags: &str| compile_err!(format!("Swf(version: 10, tags: [{tags}])"));
    assert_eq!(
        err(r#"DefineBits(data: InlineBytes(""))"#),
        "1:57: Unexpected missing field named `id` in `DefineBits`"
    );
    assert_eq!(
        err(r#"ExportAssets([(name: "a")])"#),
        "1:49: Unexpected missing field named `character` in `ExportedAsset`"
    );
    assert_eq!(
        err("RemoveObject2(depth: 1, zzz: 1)"),
        "1:49-1:52: Unexpected field named `zzz` in `RemoveObject2`, expected `depth` instead"
    );
    assert_eq!(
        err("CsmTextSettings(text: 1, grid_fit: Grid)"),
        "1:60-1:64: Unexpected variant named `Grid` in enum `GridFit`, expected one of `None`, \
         `Pixel`, or `SubPixel` instead"
    );
    assert_eq!(
        err("RemoveObject2(depth: 65536)"),
        "1:46-1:51: Integer is out of bounds"
    );
    assert_eq!(
        err("RemoveObject2(depth: -1)"),
        "1:47-1:48: Integer is out of bounds"
    );
    assert_eq!(
        err("NameCharacter(character: 1, name: 1)"),
        "1:60: expected a string"
    );
    assert_eq!(err(r#"DoAction("00")"#), "1:34: Expected identifier");
    assert_eq!(
        compile_err!(r#"Swf(version: 10, frame_rate: "a")"#),
        "1:29-1:30: Expected float"
    );
    // Positions count lines and columns of the whole source.
    assert_eq!(
        compile_err!("Swf(\n    version: 10,\n    tags: [ShowFrame ShowFrame],\n)"),
        "3:22: Expected comma"
    );
}

/// Each field of a tag that takes data, with `{}` in place of the data.
const DATA_FIELDS: &[&str] = &[
    "Raw(code: 2, data: {})",
    "Raw(code: 2, force_long: true, data: {})",
    "PlaceObject2(depth: 1, clip_actions: [(events: [Load], actions: {})])",
    "DefineBits(id: 1, data: {})",
    "DefineButton(id: 1, records: [], actions: {})",
    "JpegTables({})",
    "DoAction({})",
    "DefineSound(
        id: 1,
        format: Mp3,
        rate: Khz5_5,
        size: Bits8,
        type: Mono,
        sample_count: 0,
        data: {},
    )",
    "SoundStreamBlock({})",
    "DefineBitsJpeg2(id: 1, data: {})",
    "DefineButton2(id: 1, records: [], actions: [(conditions: [], actions: {})])",
    "DefineBitsJpeg3(id: 1, data: {})",
    r#"DefineBitsJpeg3(id: 1, data: InlineBytes(""), alpha_data: {})"#,
    "DoInitAction(sprite: 1, actions: {})",
    "VideoFrame(stream: 1, frame: 0, data: {})",
    "DebugId({})",
    "DoAbc({})",
    "Metadata({})",
    "DoAbc2(data: {})",
    "DefineBinaryData(id: 1, data: {})",
    "DefineBitsJpeg4(id: 1, data: {})",
    r#"DefineBitsJpeg4(id: 1, data: InlineBytes(""), alpha_data: {})"#,
    "EnableTelemetry(password_hash: {})",
];

#[test]
fn data_from_file() {
    // Data from a file is written like the same data inline. The path is 16
    // bytes long, as `DebugId` takes exactly 16 bytes.
    for field in DATA_FIELDS {
        let path = "0123456789abcdef";
        let hex: String = path.bytes().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            compile_tags!(
                field.replace("{}", &format!("File({path:?})")),
                &PathAsContents
            ),
            compile_tags!(field.replace("{}", &format!("InlineBytes({hex:?})"))),
            "{field}"
        );
    }
    // The path is passed to the provider exactly as it is written, with
    // escapes resolved.
    assert_eq!(
        compile_tags!(r#"DoAction(File("./a/../\u{62}"))"#, &PathAsContents),
        compile_tags!(r#"DoAction(InlineBytes("2e 2f 61 2f 2e 2e 2f 62"))"#)
    );
    assert_eq!(
        compile_tags!(r#"DoAction(File(""))"#, &PathAsContents),
        compile_tags!(r#"DoAction(InlineBytes(""))"#)
    );
    // Files are read in nested tags too.
    assert_eq!(
        compile_tags!(
            r#"DefineSprite(id: 1, num_frames: 0, tags: [DoAction(File("ab"))])"#,
            &PathAsContents
        ),
        compile_tags!(
            r#"DefineSprite(id: 1, num_frames: 0, tags: [DoAction(InlineBytes("61 62"))])"#
        )
    );
}

#[test]
fn data_file_errors() {
    for field in DATA_FIELDS {
        assert_err!(
            tag_err!(field.replace("{}", r#"File("a.bin")"#)),
            r#"failed to read file "a.bin": files are not available"#
        );
    }
    // Errors of the provider are kept, and point to the nested tag.
    assert_err!(
        compile_err!(
            r#"Swf(version: 10, tags: [DefineSprite(id: 1, tags: [DoAction(File("a.bin"))])])"#,
            &Failing
        ),
        r#"tag #0: tag #0: failed to read file "a.bin": no file named a.bin"#
    );
}

#[test]
fn data_errors() {
    let err = |data: &str| tag_err!(format!("DoAction({data})"));
    assert_err!(err(r#""07 00""#), "Expected identifier");
    assert_err!(
        err(r#"Hex("07 00")"#),
        "Unexpected variant named `Hex` in enum `Data`"
    );
    assert_err!(err("File(1)"), "Expected string");
    assert_err!(
        err(r#"InlineBytes("070")"#),
        r#"hex string "070" has an odd number of digits"#
    );
    assert_err!(
        err(r#"InlineBytes(["00", "0"])"#),
        r#"hex string "0" has an odd number of digits"#
    );
    assert_err!(err(r#"InlineBytes("0g")"#), "invalid hex digit 'g'");
    assert_err!(err("InlineBytes([1, 2])"), "Expected string");
}

/// Each string field of a tag, with `{}` in place of the string.
const STRING_FIELDS: &[&str] = &[
    "Protect(password: {})",
    "PlaceObject2(depth: 1, name: {})",
    "PlaceObject3(depth: 1, class_name: {})",
    "NameCharacter(character: 1, name: {})",
    "FrameLabel({})",
    "FrameLabel(label: {})",
    "ExportAssets([(character: 1, name: {})])",
    "ImportAssets(url: {}, assets: [])",
    r#"ImportAssets(url: "", assets: [(character: 1, name: {})])"#,
    "EnableDebugger(password: {})",
    "EnableDebugger2(password: {})",
    "ImportAssets2(url: {}, assets: [])",
    r#"ImportAssets2(url: "", assets: [(character: 1, name: {})])"#,
    "SymbolClass([(character: 1, name: {})])",
    r#"DoAbc2(name: {}, data: InlineBytes(""))"#,
    "DefineSceneAndFrameLabelData(scenes: [(frame: 0, name: {})])",
    "DefineSceneAndFrameLabelData(frame_labels: [(frame: 0, name: {})])",
    "DefineFontName(font: 1, name: {})",
    r#"DefineFontName(font: 1, name: "", copyright: {})"#,
    "StartSound2(class_name: {})",
];

#[test]
fn strings_as_utf8() {
    // Strings are written as UTF-8 in all SWF versions: like an ASCII string of
    // the same length, with its bytes replaced.
    let utf8 = "żółw";
    let ascii = "a".repeat(utf8.len());
    for field in STRING_FIELDS {
        for version in [5, 10] {
            let mut expected = compile_tags!(
                field.replace("{}", &format!("{ascii:?}")),
                version: version
            );
            let offset = expected
                .windows(ascii.len())
                .position(|window| window == ascii.as_bytes())
                .unwrap();
            expected.splice(offset..offset + ascii.len(), utf8.bytes());
            assert_eq!(
                compile_tags!(field.replace("{}", &format!("{utf8:?}")), version: version),
                expected,
                "{field}, version {version}"
            );
        }
    }
}

#[test]
fn string_errors() {
    // Strings are null-terminated, so they can't contain null bytes.
    for field in STRING_FIELDS {
        assert_err!(
            tag_err!(field.replace("{}", r#""a\0b""#)),
            "null-terminated strings must not contain null bytes"
        );
    }
}

#[test]
fn define_sound() {
    assert_eq!(
        compile_tags!(
            r#"DefineSound(
                id: 0x1234,
                format: Mp3,
                rate: Khz44,
                size: Bits16,
                type: Stereo,
                sample_count: 0x01020304,
                data: InlineBytes("ff fb"),
            )"#
        ),
        [
            0x89, 0x03, // header: code 14, length 9
            0x34, 0x12, // ID
            0x2F, // format 2, rate 3, 16 bits, stereo
            0x04, 0x03, 0x02, 0x01, // sample count
            0xFF, 0xFB, // data
        ]
    );
}

#[test]
fn define_sound_formats_and_rates() {
    let sound = |format: &str, rate: &str| {
        compile_tags!(format!(
            r#"DefineSound(
                id: 1,
                format: {format},
                rate: {rate},
                size: Bits8,
                type: Mono,
                sample_count: 0,
                data: InlineBytes(""),
            )"#
        ))
    };
    let expected = |flags: u8| {
        [
            0x87, 0x03, // header: code 14, length 7
            0x01, 0x00,  // ID
            flags, // format, rate, 8 bits, mono
            0x00, 0x00, 0x00, 0x00, // sample count
        ]
    };
    for (format, value) in [
        ("UncompressedNativeEndian", 0),
        ("Adpcm", 1),
        ("Mp3", 2),
        ("UncompressedLittleEndian", 3),
        ("Nellymoser16Khz", 4),
        ("Nellymoser8Khz", 5),
        ("Nellymoser", 6),
        ("G711ALaw", 7),
        ("G711MuLaw", 8),
        ("Aac", 10),
        ("Speex", 11),
    ] {
        assert_eq!(sound(format, "Khz5_5"), expected(value << 4), "{format}");
    }
    for (rate, value) in [("Khz5_5", 0), ("Khz11", 1), ("Khz22", 2), ("Khz44", 3)] {
        assert_eq!(
            sound("UncompressedNativeEndian", rate),
            expected(value << 2),
            "{rate}"
        );
    }
}

#[test]
fn start_sound() {
    assert_eq!(
        compile_tags!(
            "StartSound(sound: 0x1234, sound_info: (
                sync_no_multiple: true,
                in_point: 0x01020304,
                out_point: 0x05060708,
                loop_count: 2,
                envelope: [(pos44: 0x0A0B0C0D, left_level: 0x8000, right_level: 0xFFFF)],
            ))"
        ),
        [
            0xD6, 0x03, // header: code 15, length 22
            0x34, 0x12, // sound ID
            0x1F, // flags: no multiple, envelope, loops, out point, in point
            0x04, 0x03, 0x02, 0x01, // in point
            0x08, 0x07, 0x06, 0x05, // out point
            0x02, 0x00, // loop count
            0x01, // count of envelope points
            0x0D, 0x0C, 0x0B, 0x0A, 0x00, 0x80, 0xFF, 0xFF, // envelope point
        ]
    );
    assert_eq!(
        compile_tags!("StartSound(sound: 1)"),
        [
            0xC3, 0x03, // header: code 15, length 3
            0x01, 0x00, // sound ID
            0x00, // flags
        ]
    );
    assert_eq!(
        compile_tags!("StartSound(sound: 1, sound_info: (sync_stop: true))"),
        [0xC3, 0x03, 0x01, 0x00, 0x20]
    );
    // An envelope without points.
    assert_eq!(
        compile_tags!("StartSound(sound: 1, sound_info: (envelope: []))"),
        [0xC4, 0x03, 0x01, 0x00, 0x08, 0x00]
    );
}

#[test]
fn start_sound_levels() {
    // Levels are written exactly as given.
    assert_eq!(
        compile_tags!(
            "StartSound(sound: 1, sound_info: (envelope: [
                (pos44: 0, left_level: 0, right_level: 1),
                (pos44: 0xFFFFFFFF, left_level: 0x7FFF, right_level: 0x8001),
            ]))"
        ),
        [
            0xD4, 0x03, // header: code 15, length 20
            0x01, 0x00, // sound ID
            0x08, // flags: envelope
            0x02, // count of envelope points
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, // envelope point
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 0x01, 0x80, // envelope point
        ]
    );
}

#[test]
fn start_sound_errors() {
    let err =
        |sound_info: &str| tag_err!(format!("StartSound(sound: 1, sound_info: ({sound_info}))"));
    assert_err!(
        err("sync_stop: true, sync_no_multiple: true"),
        "tag #1: sound_info: sync_stop: can't be set along with sync_no_multiple"
    );
    assert_err!(
        err("loop_count: 0"),
        "tag #1: sound_info: loop_count: 0 has to be larger than 1"
    );
    assert_err!(
        err("loop_count: 1"),
        "tag #1: sound_info: loop_count: 1 has to be larger than 1"
    );
    let point = "(pos44: 0, left_level: 0, right_level: 0),";
    let mut expected = vec![0xFF, 0x03, 0xFC, 0x07, 0x00, 0x00]; // long header: length 2044
    expected.extend([0x01, 0x00, 0x08, 0xFF]); // sound ID, flags, count of envelope points
    expected.extend([0x00; 8].repeat(255));
    assert_eq!(
        compile_tags!(format!(
            "StartSound(sound: 1, sound_info: (envelope: [{}]))",
            point.repeat(255)
        )),
        expected
    );
    assert_err!(
        err(&format!("envelope: [{}]", point.repeat(256))),
        "tag #1: sound_info: envelope: too many points: 256, at most 255"
    );
}

#[test]
fn define_button_sound() {
    assert_eq!(
        compile_tags!(
            "DefineButtonSound(
                button: 0x1234,
                over_up_to_idle: (sound: 0x0102, sound_info: (in_point: 0x01020304)),
                over_up_to_over_down: (sound: 2, sound_info: (sync_stop: true)),
                over_down_to_over_up: (sound: 3),
            )"
        ),
        [
            0x51, 0x04, // header: code 17, length 17
            0x34, 0x12, // button ID
            0x02, 0x01, // over up to idle: sound ID
            0x01, 0x04, 0x03, 0x02, 0x01, // sound info: in point
            0x00, 0x00, // idle to over up: no sound
            0x02, 0x00, // over up to over down: sound ID
            0x20, // sound info: sync stop
            0x03, 0x00, // over down to over up: sound ID
            0x00, // sound info: no flags
        ]
    );
    assert_eq!(
        compile_tags!("DefineButtonSound(button: 1)"),
        [
            0x4A, 0x04, // header: code 17, length 10
            0x01, 0x00, // button ID
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // no sounds
        ]
    );
}

#[test]
fn define_button_sound_errors() {
    assert_err!(
        tag_err!("DefineButtonSound(button: 1, over_down_to_over_up: (sound: 0))"),
        "tag #1: over_down_to_over_up: sound: cannot be 0, leave out the transition instead"
    );
    assert_err!(
        tag_err!(
            "DefineButtonSound(button: 1, idle_to_over_up: (sound: 1, sound_info: (loop_count: 0)))"
        ),
        "tag #1: idle_to_over_up: sound_info: loop_count: 0 has to be larger than 1"
    );
}

#[test]
fn sound_stream_head() {
    assert_eq!(
        compile_tags!(
            "SoundStreamHead(
                playback_rate: Khz44,
                playback_size: Bits16,
                playback_type: Stereo,
                stream_compression: Mp3,
                stream_rate: Khz11,
                stream_size: Bits8,
                stream_type: Mono,
                sample_count: 0x0102,
                latency_seek: -2,
            )"
        ),
        [
            0x86, 0x04, // header: code 18, length 6
            0x0F, // playback: 44 kHz, 16 bits, stereo
            0x24, // stream: MP3, 11 kHz, 8 bits, mono
            0x02, 0x01, // sample count
            0xFE, 0xFF, // latency seek
        ]
    );
    // Without MP3, there is no latency seek.
    assert_eq!(
        compile_tags!(
            "SoundStreamHead(
                playback_rate: Khz5_5,
                playback_size: Bits8,
                playback_type: Mono,
                stream_compression: Adpcm,
                stream_rate: Khz22,
                stream_size: Bits16,
                stream_type: Stereo,
                sample_count: 0,
            )"
        ),
        [
            0x84, 0x04, // header: code 18, length 4
            0x00, // playback: 5.5 kHz, 8 bits, mono
            0x1B, // stream: ADPCM, 22 kHz, 16 bits, stereo
            0x00, 0x00, // sample count
        ]
    );
}

#[test]
fn sound_stream_head_2() {
    assert_eq!(
        compile_tags!(
            "SoundStreamHead2(
                playback_rate: Khz44,
                playback_size: Bits16,
                playback_type: Stereo,
                stream_compression: Mp3,
                stream_rate: Khz11,
                stream_size: Bits8,
                stream_type: Mono,
                sample_count: 0x0102,
                latency_seek: -2,
            )"
        ),
        [
            0x46, 0x0B, // header: code 45, length 6
            0x0F, // playback: 44 kHz, 16 bits, stereo
            0x24, // stream: MP3, 11 kHz, 8 bits, mono
            0x02, 0x01, // sample count
            0xFE, 0xFF, // latency seek
        ]
    );
}

#[test]
fn sound_stream_head_errors() {
    assert_err!(
        tag_err!(
            "SoundStreamHead(
                playback_rate: Khz5_5,
                playback_size: Bits8,
                playback_type: Mono,
                stream_compression: Adpcm,
                stream_rate: Khz5_5,
                stream_size: Bits8,
                stream_type: Mono,
                sample_count: 0,
                latency_seek: 0,
            )"
        ),
        "tag #1: latency_seek: can only be set when stream_compression is Mp3"
    );
    assert_err!(
        tag_err!(
            "SoundStreamHead(
                playback_rate: Khz5_5,
                playback_size: Bits8,
                playback_type: Mono,
                stream_compression: Mp3,
                stream_rate: Khz5_5,
                stream_size: Bits8,
                stream_type: Mono,
                sample_count: 0,
            )"
        ),
        "tag #1: latency_seek: required when stream_compression is Mp3"
    );
}

#[test]
fn sound_stream_block() {
    assert_eq!(
        compile_tags!(r#"SoundStreamBlock(InlineBytes("01 02 03"))"#),
        [
            0xC3, 0x04, // header: code 19, length 3
            0x01, 0x02, 0x03, // sound data
        ]
    );
    assert_eq!(
        compile_tags!(r#"SoundStreamBlock(InlineBytes(""))"#),
        [0xC0, 0x04]
    );
}

#[test]
fn do_action_bytes() {
    assert_eq!(
        compile_tags!(r#"DoAction(InlineBytes("07 00"))"#),
        [0x02, 0x03, 0x07, 0x00]
    );
    assert_eq!(compile_tags!(r#"DoAction(InlineBytes(""))"#), [0x00, 0x03]);
    // Bytes are written as is: no End action is appended, and the bytecode is
    // not validated.
    assert_eq!(
        compile_tags!(r#"DoAction(InlineBytes("07"))"#),
        [0x01, 0x03, 0x07]
    );
    assert_eq!(
        compile_tags!(r#"DoAction(InlineBytes("ff ff"))"#),
        [0x02, 0x03, 0xFF, 0xFF]
    );
}

#[test]
fn invalid_values() {
    assert_err!(
        compile_err!("Swf(version: 10, stage: (width: 0.01, height: 1))"),
        "stage: width: 0.01px is not a whole number of twips"
    );
    assert_err!(
        compile_err!("Swf(version: 10, stage: (x: 53687091, width: 0.2, height: 1))"),
        "stage: width: 53687091.2px is out of range"
    );
    assert_err!(
        compile_err!("Swf(version: 10, frame_rate: 0.001)"),
        "frame rate: 0.001 is not representable as an 8.8 fixed point number"
    );
    assert_err!(
        tag_err!("SetBackgroundColor(Rgba(0, 0, 0, 0))"),
        "background color: the color has alpha, but is stored as RGB"
    );
}

#[test]
fn set_background_color() {
    assert_eq!(
        compile_tags!("SetBackgroundColor(Rgb(0x33, 0x66, 0x99))"),
        [
            0x43, 0x02, // header: code 9, length 3
            0x33, 0x66, 0x99, // red, green and blue
        ]
    );
    // The hex string is the same color.
    assert_eq!(
        compile_tags!(r##"SetBackgroundColor("#336699")"##),
        compile_tags!("SetBackgroundColor(Rgb(0x33, 0x66, 0x99))")
    );
    assert_eq!(
        compile_tags!(r##"SetBackgroundColor(r"#aBcDeF")"##),
        compile_tags!("SetBackgroundColor(Rgb(0xAB, 0xCD, 0xEF))")
    );
}

#[test]
fn color_errors() {
    // The messages are compared whole, as they are a part of the interface.
    let err = |color: &str| {
        compile_err!(format!(
            "Swf(version: 10, tags: [SetBackgroundColor({color})])"
        ))
    };
    let expected = "expected a color: Rgb(r, g, b), Rgba(r, g, b, a), \"#RRGGBB\" or \"#RRGGBBAA\"";
    assert_eq!(err("0x336699"), format!("1:52: {expected}"));
    assert_eq!(err("(1, 2, 3)"), format!("1:53: {expected}"));
    assert_eq!(
        err("Rgba(1, 2, 3)"),
        "1:57: Expected tuple variant Color::Rgba with 4 elements but found 3 elements instead"
    );
    assert_eq!(err("Rgb(1, 2, 256)"), "1:58: Integer is out of bounds");
    assert_eq!(
        err("Hsv(1, 2, 3)"),
        "1:56: Unexpected variant named `Hsv` in enum `Color`, expected either `Rgb` or `Rgba` \
         instead"
    );
    for hex in ["336699", "#33669", "#3366990", "#33669g", "#336699 "] {
        assert_eq!(
            err(&format!("{hex:?}")),
            format!(
                "1:{}: invalid color {hex:?}, expected \"#RRGGBB\" or \"#RRGGBBAA\"",
                46 + hex.len()
            )
        );
    }
    // A hex string with alpha has alpha too.
    assert_err!(
        tag_err!(r##"SetBackgroundColor("#33669980")"##),
        "tag #1: background color: the color has alpha, but is stored as RGB"
    );
}

#[test]
fn define_sprite() {
    // The body is the character ID, the frame count and the nested tags.
    assert_eq!(
        compile_tags!("DefineSprite(id: 0x1234, tags: [ShowFrame, End])"),
        [0xC8, 0x09, 0x34, 0x12, 0x01, 0x00, 0x40, 0x00, 0x00, 0x00]
    );
    // No End tag is appended.
    assert_eq!(
        compile_tags!("DefineSprite(id: 1, tags: [])"),
        [0xC4, 0x09, 0x01, 0x00, 0x00, 0x00]
    );
    // Tags after an End tag are written too.
    assert_eq!(
        compile_tags!("DefineSprite(id: 1, num_frames: 0, tags: [End, ShowFrame, End])"),
        [
            0xCA, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00
        ]
    );
    assert_eq!(
        compile_tags!("DefineSprite(id: 1, num_frames: 0x0203, tags: [ShowFrame])"),
        [0xC6, 0x09, 0x01, 0x00, 0x03, 0x02, 0x40, 0x00]
    );
    // Nested tags keep their header form.
    assert_eq!(
        compile_tags!(
            r#"DefineSprite(id: 1, tags: [Raw(code: 1, force_long: true, data: InlineBytes(""))])"#
        ),
        [
            0xCA, 0x09, 0x01, 0x00, 0x01, 0x00, 0x7F, 0x00, 0x00, 0x00, 0x00, 0x00
        ]
    );
}

#[test]
fn define_sprite_num_frames() {
    let num_frames = |tags: &str| {
        let swf = compile_str(&format!("Swf(version: 10, tags: [{tags}])"), &NoFiles).unwrap();
        swf::decompress_swf(&swf[..]).unwrap().header.num_frames()
    };
    // Frames of sprites do not count towards the main timeline.
    assert_eq!(num_frames("DefineSprite(id: 1, tags: [ShowFrame])"), 0);
    assert_eq!(
        num_frames("DefineSprite(id: 1, tags: [ShowFrame]), ShowFrame"),
        1
    );
    assert_err!(
        compile_err!(format!(
            "Swf(version: 10, tags: [DefineSprite(id: 1, tags: [{}])])",
            "ShowFrame,".repeat(65536)
        )),
        "tag #0: too many frames"
    );
}

#[test]
fn define_sprite_errors() {
    // Errors in nested tags point to both the sprite and the nested tag.
    assert_err!(
        compile_err!(
            "Swf(version: 10, tags: [
                ShowFrame,
                DefineSprite(id: 1, tags: [ShowFrame, SetBackgroundColor(Rgba(0, 0, 0, 0))]),
            ])"
        ),
        "tag #1: tag #1: background color: the color has alpha, but is stored as RGB"
    );
}

#[test]
fn remove_object() {
    // The body is the character ID and the depth.
    assert_eq!(
        compile_tags!("RemoveObject(character: 0x1234, depth: 0x5678)"),
        [0x44, 0x01, 0x34, 0x12, 0x78, 0x56]
    );
    // The body is just the depth.
    assert_eq!(
        compile_tags!("RemoveObject2(depth: 0x1234)"),
        [0x02, 0x07, 0x34, 0x12]
    );
}

#[test]
fn define_shape() {
    assert_eq!(
        compile_tags!("DefineShape(id: 0x1234, bounds: (width: 0, height: 0))"),
        [
            0x87, 0x00, 0x34, 0x12, // header, ID
            0x00, // bounds: no bits
            0x00, 0x00, // no fill styles, no line styles
            0x00, // no bits of style indices
            0x00, // end
        ]
    );
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (x: 0.5, y: -8.5, width: 13, height: 11),
                shape: (
                    fill_styles: [Solid(Rgb(0x11, 0x22, 0x33))],
                    line_styles: [(width: 1, color: Rgb(0x44, 0x55, 0x66))],
                    records: [
                        StyleChange(move_to: (x: 1, y: 2), fill_style_1: 1, line_style: 1),
                        StraightEdge(dx: 10),
                        StraightEdge(dy: -10),
                        StraightEdge(dx: 1, dy: 1),
                        CurvedEdge(control_dx: 1, anchor_dy: 1),
                    ],
                ),
            )"
        ),
        [
            0xA3, 0x00, 0x01, 0x00, // header, ID
            // Bounds: 10, 270, -170, 50 twips in 10 bits.
            0x50, 0x14, 0x87, 0x6A, 0xC1, 0x90, //
            0x01, 0x00, 0x11, 0x22, 0x33, // a solid fill style
            0x01, 0x14, 0x00, 0x44, 0x55, 0x66, // a line style, 20 twips wide
            0x11, // 1 bit of fill style indices, 1 bit of line style indices
            // Style change: move to 20, 40 twips in 7 bits, fill style 1 and
            // line style 1, and the first bits of the straight edge.
            0x34, 0xE5, 0x14, 0x7B, //
            // Horizontal edge: 200 twips in 9 bits.
            0x8C, 0x8D, //
            // Vertical edge: -200 twips in 9 bits.
            0xD9, 0xC6, //
            // General edge: 20, 20 twips in 6 bits.
            0x95, 0x14, //
            // Curved edge: 20, 0, 0, 20 twips in 6 bits, and the end.
            0x91, 0x40, 0x00, 0x50, 0x00,
        ]
    );
}

#[test]
fn define_shape_fill_styles() {
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (
                    fill_styles: [Solid(Rgb(0xFF, 0x80, 0x00))],
                ),
            )"
        ),
        [
            0x8B, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x01, 0x00, 0xFF, 0x80, 0x00, // a solid fill style
            0x00, // no line styles
            0x10, // 1 bit of fill style indices, no bits of line style indices
            0x00, // end
        ]
    );
    assert_eq!(
        compile_tags!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (fill_styles: [
                LinearGradient(records: [
                    (ratio: 0, color: Rgb(0xFF, 0x00, 0x00)),
                    (ratio: 255, color: Rgb(0x00, 0x00, 0xFF)),
                ]),
            ]))"
        ),
        [
            0x92, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x01, 0x10, // a linear gradient
            0x00, // identity matrix
            0x02, // pad, RGB, 2 records
            0x00, 0xFF, 0x00, 0x00, // ratio, color
            0xFF, 0x00, 0x00, 0xFF, // ratio, color
            0x00, 0x10, 0x00, // no line styles, bits of style indices, end
        ]
    );
    // The spread and interpolation modes are written in all versions.
    assert_eq!(
        compile_tags!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (fill_styles: [RadialGradient(
                matrix: (scale_x: 0.5, scale_y: 0.5, translate_x: 10, translate_y: 10),
                spread: Reflect,
                interpolation: LinearRgb,
                records: [(ratio: 0x80, color: Rgb(0x12, 0x34, 0x56))],
            )]))"
        ),
        [
            0x95, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x01, 0x12, // a radial gradient
            // Matrix: scale 0.5 in 17 bits, translate 200 twips in 9 bits.
            0xC5, 0x00, 0x00, 0x80, 0x00, 0x25, 0x90, 0xC8, //
            0x51, // reflect, linear RGB, 1 record
            0x80, 0x12, 0x34, 0x56, // ratio, color
            0x00, 0x10, 0x00, // no line styles, bits of style indices, end
        ]
    );
    // Gradients without records are written as is.
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (fill_styles: [RadialGradient(spread: Repeat, records: [])]),
            )"
        ),
        [
            0x8A, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x01, 0x12, 0x00, // a radial gradient, identity matrix
            0x80, // repeat, RGB, no records
            0x00, 0x10, 0x00, // no line styles, bits of style indices, end
        ]
    );
    // Focal gradients are written even though DefineShape does not have them.
    assert_eq!(
        compile_tags!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (fill_styles: [FocalGradient(
                gradient: (records: [(ratio: 1, color: Rgb(0x01, 0x02, 0x03))]),
                focal_point: -0.5,
            )]))"
        ),
        [
            0x90, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x01, 0x13, 0x00, // a focal gradient, identity matrix
            0x01, // pad, RGB, 1 record
            0x01, 0x01, 0x02, 0x03, // ratio, color
            0x80, 0xFF, // focal point
            0x00, 0x10, 0x00, // no line styles, bits of style indices, end
        ]
    );
}

#[test]
fn define_shape_bitmap_fill_styles() {
    // The type says whether the bitmap is repeating and smoothed.
    assert_eq!(
        compile_tags!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (fill_styles: [
                Bitmap(character: 0x1234),
                Bitmap(character: 2, repeating: false),
                Bitmap(character: 3, smoothed: false),
                Bitmap(character: 4, repeating: false, smoothed: false, matrix: (translate_x: 1)),
            ]))",
            version: 8
        ),
        [
            0x99, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x04, // 4 fill styles
            0x40, 0x34, 0x12, 0x00, // repeating, smoothed, character, identity matrix
            0x41, 0x02, 0x00, 0x00, // clipped, smoothed, character, identity matrix
            0x42, 0x03, 0x00, 0x00, // repeating, not smoothed, character, identity matrix
            0x43, 0x04, 0x00, // clipped, not smoothed, character
            0x0C, 0xA0, 0x00, // matrix: translate 20 twips in 6 bits
            0x00, 0x30, 0x00, // no line styles, bits of style indices, end
        ]
    );
    // Before SWF 8, smoothed bitmap fills are written the same.
    assert_eq!(
        compile_tags!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (fill_styles: [
                Bitmap(character: 0x1234),
                Bitmap(character: 2, repeating: false),
            ]))",
            version: 7
        ),
        [
            0x8F, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x02, // 2 fill styles
            0x40, 0x34, 0x12, 0x00, // repeating, smoothed, character, identity matrix
            0x41, 0x02, 0x00, 0x00, // clipped, smoothed, character, identity matrix
            0x00, 0x20, 0x00, // no line styles, bits of style indices, end
        ]
    );
}

#[test]
fn define_shape_line_styles() {
    // The extremes of the width.
    assert_eq!(
        compile_tags!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (line_styles: [
                (width: 0, color: Rgb(0xFF, 0xFF, 0xFF)),
                (width: 3276.75, color: Rgb(0x00, 0x00, 0x01)),
            ]))"
        ),
        [
            0x91, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x00, // no fill styles
            0x02, // 2 line styles
            0x00, 0x00, 0xFF, 0xFF, 0xFF, // width, color
            0xFF, 0xFF, 0x00, 0x00, 0x01, // width, color
            0x02, // no bits of fill style indices, 2 bits of line style indices
            0x00, // end
        ]
    );
}

#[test]
fn define_shape_style_counts() {
    let solid = "Solid(Rgb(0, 0, 0)),".repeat(254);
    let mut expected = vec![0xBF, 0x00, 0xFF, 0x03, 0x00, 0x00, 0x01, 0x00, 0x00, 0xFE];
    expected.extend([0x00; 254 * 4]); // fill styles
    expected.extend([0x00, 0x80, 0x00]); // no line styles, bits of style indices, end
    assert_eq!(
        compile_tags!(format!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (fill_styles: [{solid}]))"
        )),
        expected
    );
    let line = "(width: 0, color: Rgb(0, 0, 0)),".repeat(254);
    let mut expected = vec![
        0xBF, 0x00, 0xFD, 0x04, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xFE,
    ];
    expected.extend([0x00; 254 * 5]); // line styles
    expected.extend([0x08, 0x00]); // bits of style indices, end
    assert_eq!(
        compile_tags!(format!(
            "DefineShape(id: 1, bounds: (width: 0, height: 0), shape: (line_styles: [{line}]))"
        )),
        expected
    );
    // Larger counts are extended.
    let solid = "Solid(Rgb(0, 0, 0)),".repeat(32767);
    let mut expected = vec![
        0xBF, 0x00, 0x05, 0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xFF, 0x7F,
    ];
    expected.extend([0x00; 32767 * 4]); // fill styles
    expected.extend([0x00, 0xF0, 0x00]); // no line styles, bits of style indices, end
    assert_eq!(
        compile_tags!(format!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (fill_styles: [{solid}]),
                extended_style_counts: true,
            )"
        )),
        expected
    );
    let line = "(width: 0, color: Rgb(0, 0, 0)),".repeat(32767);
    let mut expected = vec![
        0xBF, 0x00, 0x04, 0x80, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0x7F,
    ];
    expected.extend([0x00; 32767 * 5]); // line styles
    expected.extend([0x0F, 0x00]); // bits of style indices, end
    assert_eq!(
        compile_tags!(format!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (line_styles: [{line}]),
                extended_style_counts: true,
            )"
        )),
        expected
    );
}

#[test]
fn define_shape_style_change() {
    // Only the fields that are set are written, and style indices are written
    // as long as they fit in their bits, even if they do not refer to a style.
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (
                    fill_styles: [Solid(Rgb(0, 0, 0)), Solid(Rgb(0, 0, 0))],
                    line_styles: [(width: 0, color: Rgb(0, 0, 0))],
                    records: [
                        StyleChange(move_to: (x: -1, y: 0.05)),
                        StyleChange(fill_style_0: 3),
                        StyleChange(fill_style_1: 0),
                        StyleChange(line_style: 1),
                        StyleChange(fill_style_0: 1, fill_style_1: 2, line_style: 0),
                    ],
                ),
            )"
        ),
        [
            0x9B, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 2 fill styles
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, // 1 line style
            0x21, // 2 bits of fill style indices, 1 bit of line style indices
            // Move to -20, 1 twips in 6 bits (23 bits), fill style 0 (8 bits),
            // fill style 1 (8 bits), line style (7 bits), all three (11 bits),
            // and the end (6 bits).
            0x04, 0xD6, 0x02, 0x16, 0x20, 0x44, 0xE6, 0x00,
        ]
    );
    // The extremes of the range of moves, which use all 31 bits.
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (
                    records: [StyleChange(move_to: (x: -53687091.2, y: 53687091.15))],
                ),
            )"
        ),
        [
            0x90, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x00, 0x00, 0x00, // no styles
            // Move to -2^30, 2^30 - 1 twips in 31 bits, and the end.
            0x07, 0xF0, 0x00, 0x00, 0x00, 0x1F, 0xFF, 0xFF, 0xFF, 0x80,
        ]
    );
}

#[test]
fn define_shape_edges() {
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (
                    records: [
                        StraightEdge(),
                        StraightEdge(dx: 0.05),
                        StraightEdge(dy: -0.05),
                        StraightEdge(dx: -3276.8, dy: 3276.75),
                    ],
                ),
            )"
        ),
        [
            0x90, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x00, 0x00, 0x00, // no styles
            // Vertical edge: 0 in 2 bits (10 bits), horizontal edge: 1 twip in
            // 2 bits (10 bits), vertical edge: -1 twip in 2 bits (10 bits),
            // general edge: -2^16, 2^16 - 1 twips in 17 bits (41 bits), and
            // the end (6 bits).
            0xC1, 0x30, 0x1C, 0x1F, 0xFC, 0x00, 0x01, 0xFF, 0xFE, 0x00,
        ]
    );
    assert_eq!(
        compile_tags!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (
                    records: [
                        CurvedEdge(),
                        CurvedEdge(
                            control_dx: 3276.75,
                            control_dy: -3276.8,
                            anchor_dx: 0.05,
                            anchor_dy: -0.05,
                        ),
                    ],
                ),
            )"
        ),
        [
            0x92, 0x00, 0x01, 0x00, 0x00, // header, ID, bounds
            0x00, 0x00, 0x00, // no styles
            // Curved edge: 0, 0, 0, 0 in 2 bits (14 bits), curved edge:
            // 2^16 - 1, -2^16, 1, -1 twips in 17 bits (74 bits), and the end
            // (6 bits).
            0x80, 0x02, 0xF7, 0xFF, 0xFC, 0x00, 0x00, 0x00, 0x03, 0xFF, 0xFF, 0x00,
        ]
    );
}

#[test]
fn define_shape_errors() {
    let shape = |fields: &str| {
        format!("DefineShape(id: 1, bounds: (width: 0, height: 0), shape: ({fields}))")
    };
    let extended_shape = |fields: &str| {
        format!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: ({fields}),
                extended_style_counts: true,
            )"
        )
    };
    assert_err!(
        tag_err!(shape(&format!(
            "fill_styles: [{}]",
            "Solid(Rgb(0, 0, 0)),".repeat(255)
        ))),
        "tag #1: shape: fill_styles: more than 254 fill styles require extended_style_counts"
    );
    assert_err!(
        tag_err!(shape(&format!(
            "line_styles: [{}]",
            "(width: 0, color: Rgb(0, 0, 0)),".repeat(255)
        ))),
        "tag #1: shape: line_styles: more than 254 line styles require extended_style_counts"
    );
    assert_err!(
        tag_err!(extended_shape(&format!(
            "fill_styles: [{}]",
            "Solid(Rgb(0, 0, 0)),".repeat(32768)
        ))),
        "tag #1: shape: fill_styles: there can be at most 32767 fill styles"
    );
    assert_err!(
        tag_err!(extended_shape(&format!(
            "line_styles: [{}]",
            "(width: 0, color: Rgb(0, 0, 0)),".repeat(32768)
        ))),
        "tag #1: shape: line_styles: there can be at most 32767 line styles"
    );
    assert_err!(
        tag_err!(shape(&format!(
            "fill_styles: [LinearGradient(records: [{}])]",
            "(ratio: 0, color: Rgb(0, 0, 0)),".repeat(16)
        ))),
        "tag #1: shape: fill_styles: fill style #0: records: there can be at most 15 gradient \
         records"
    );
    assert_err!(
        tag_err!(
            shape("fill_styles: [Solid(Rgb(0, 0, 0)), Bitmap(character: 1, smoothed: false)]"),
            version: 7
        ),
        "tag #1: shape: fill_styles: fill style #1: smoothed: non-smoothed bitmap fills cannot be \
         written before SWF 8"
    );
}

#[test]
fn define_shape_invalid_values() {
    let fill_err = |fill_style: &str| {
        tag_err!(format!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (fill_styles: [Solid(Rgb(0, 0, 0)), {fill_style}]),
            )"
        ))
    };
    assert_err!(
        fill_err("Solid(Rgba(0, 0, 0, 0))"),
        "tag #1: shape: fill_styles: fill style #1: the color has alpha, but is stored as RGB"
    );
    assert_err!(
        fill_err(
            "LinearGradient(records: [
                (ratio: 0, color: Rgb(0, 0, 0)),
                (ratio: 1, color: Rgba(0, 0, 0, 0)),
            ])"
        ),
        "tag #1: shape: fill_styles: fill style #1: records: record #1: color: the color has \
         alpha, but is stored as RGB"
    );
    assert_err!(
        fill_err("RadialGradient(matrix: (scale_x: 0.1), records: [])"),
        "tag #1: shape: fill_styles: fill style #1: matrix: scale_x: 0.1 is not representable as a \
         16.16 fixed point number"
    );
    assert_err!(
        fill_err("FocalGradient(gradient: (records: []), focal_point: 0.001)"),
        "tag #1: shape: fill_styles: fill style #1: focal_point: 0.001 is not representable as an \
         8.8 fixed point number"
    );
    assert_err!(
        fill_err("FocalGradient(gradient: (records: []), focal_point: 128)"),
        "tag #1: shape: fill_styles: fill style #1: focal_point: 128 is not representable as an \
         8.8 fixed point number"
    );
    assert_err!(
        fill_err(
            "FocalGradient(gradient: (matrix: (translate_x: 0.01), records: []), focal_point: 0)"
        ),
        "tag #1: shape: fill_styles: fill style #1: gradient: matrix: translate_x: 0.01px is not a \
         whole number of twips"
    );
    assert_err!(
        fill_err("Bitmap(character: 1, matrix: (translate_y: 53687091.2))"),
        "tag #1: shape: fill_styles: fill style #1: matrix: translate_y: 53687091.2px is out of \
         range"
    );

    let line_err = |line_style: &str| {
        tag_err!(format!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (line_styles: [{line_style}]),
            )"
        ))
    };
    assert_err!(
        line_err("(width: 0.01, color: Rgb(0, 0, 0))"),
        "tag #1: shape: line_styles: line style #0: width: 0.01px is not a whole number of twips"
    );
    assert_err!(
        line_err("(width: 3276.8, color: Rgb(0, 0, 0))"),
        "tag #1: shape: line_styles: line style #0: width: 3276.8px is out of range"
    );
    assert_err!(
        line_err("(width: -0.05, color: Rgb(0, 0, 0))"),
        "tag #1: shape: line_styles: line style #0: width: -0.05px is out of range"
    );
    assert_err!(
        line_err("(width: 0, color: Rgba(0, 0, 0, 0))"),
        "tag #1: shape: line_styles: line style #0: color: the color has alpha, but is stored as \
         RGB"
    );

    let record_err = |record: &str| {
        tag_err!(format!(
            "DefineShape(
                id: 1,
                bounds: (width: 0, height: 0),
                shape: (
                    fill_styles: [Solid(Rgb(0, 0, 0)), Solid(Rgb(0, 0, 0))],
                    line_styles: [(width: 0, color: Rgb(0, 0, 0))],
                    records: [StraightEdge(), {record}],
                ),
            )"
        ))
    };
    assert_err!(
        record_err("StyleChange()"),
        "tag #1: shape: records: record #1: a style change without fields would be written as the \
         end record"
    );
    assert_err!(
        record_err("StyleChange(move_to: (x: 0.01, y: 0))"),
        "tag #1: shape: records: record #1: move_to: x: 0.01px is not a whole number of twips"
    );
    assert_err!(
        record_err("StyleChange(move_to: (x: 0, y: 53687091.2))"),
        "tag #1: shape: records: record #1: move_to: y: 53687091.2px is out of range"
    );
    assert_err!(
        record_err("StyleChange(fill_style_0: 4)"),
        "tag #1: shape: records: record #1: fill_style_0: 4 does not fit in the 2 bits of fill \
         style indices"
    );
    assert_err!(
        record_err("StyleChange(fill_style_1: 4)"),
        "tag #1: shape: records: record #1: fill_style_1: 4 does not fit in the 2 bits of fill \
         style indices"
    );
    assert_err!(
        record_err("StyleChange(line_style: 2)"),
        "tag #1: shape: records: record #1: line_style: 2 does not fit in the 1 bits of line style \
         indices"
    );
    assert_err!(
        record_err("StraightEdge(dx: 3276.8)"),
        "tag #1: shape: records: record #1: dx: 3276.8px is out of range"
    );
    assert_err!(
        record_err("StraightEdge(dy: -3276.85)"),
        "tag #1: shape: records: record #1: dy: -3276.85px is out of range"
    );
    assert_err!(
        record_err("CurvedEdge(control_dx: 0.01)"),
        "tag #1: shape: records: record #1: control_dx: 0.01px is not a whole number of twips"
    );
    assert_err!(
        record_err("CurvedEdge(control_dy: 3276.8)"),
        "tag #1: shape: records: record #1: control_dy: 3276.8px is out of range"
    );
    assert_err!(
        record_err("CurvedEdge(anchor_dx: -3276.85)"),
        "tag #1: shape: records: record #1: anchor_dx: -3276.85px is out of range"
    );
    assert_err!(
        record_err("CurvedEdge(anchor_dy: 0.01)"),
        "tag #1: shape: records: record #1: anchor_dy: 0.01px is not a whole number of twips"
    );
}

#[test]
fn place_object() {
    // The body is the character ID, the depth and the matrix, which is the
    // identity matrix by default.
    assert_eq!(
        compile_tags!("PlaceObject(character: 0x1234, depth: 0x5678)"),
        [0x05, 0x01, 0x34, 0x12, 0x78, 0x56, 0x00]
    );
    assert_eq!(
        compile_tags!(
            "PlaceObject(character: 1, depth: 2, matrix: (translate_x: 1, translate_y: -1))"
        ),
        [0x07, 0x01, 0x01, 0x00, 0x02, 0x00, 0x0C, 0xA5, 0x80]
    );
    // The color transform has no alpha terms.
    assert_eq!(
        compile_tags!("PlaceObject(character: 1, depth: 2, color_transform: (red_add: 255))"),
        [
            0x0A, 0x01, 0x01, 0x00, 0x02, 0x00, 0x00, 0xA5, 0xFE, 0x00, 0x00, 0x00
        ]
    );
    assert_eq!(
        compile_tags!("PlaceObject(character: 1, depth: 2, color_transform: ())"),
        [0x06, 0x01, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00]
    );

    assert_eq!(
        *read_place_object!(
            "PlaceObject(
                character: 1,
                depth: 2,
                matrix: (scale_x: 2),
                color_transform: (red_mult: 0.5, green_add: -10, blue_add: 255),
            )"
        ),
        PlaceObject {
            matrix: Some(Matrix::scale(Fixed16::from_f64(2.0), Fixed16::ONE)),
            color_transform: Some(ColorTransform {
                r_multiply: Fixed8::from_f64(0.5),
                g_add: -10,
                b_add: 255,
                ..Default::default()
            }),
            ..bare_place_object(1, PlaceObjectAction::Place(1), 2)
        }
    );
}

#[test]
fn place_object_matrix() {
    let matrix = "matrix: (
        scale_x: 2,
        scale_y: -0.5,
        rotate_skew0: 0.25,
        rotate_skew1: -1,
        translate_x: 10.5,
        translate_y: -3,
    )";
    assert_eq!(
        compile_tags!(format!("PlaceObject(character: 1, depth: 2, {matrix})")),
        [
            0x12, 0x01, 0x01, 0x00, 0x02, 0x00, 0xCD, 0x00, 0x00, 0x78, 0x00, 0x0C, 0x48, 0x00,
            0x10, 0x00, 0x04, 0xB4, 0xB8, 0x80
        ]
    );
    assert_eq!(
        *read_place_object!(format!("PlaceObject(character: 2, depth: 1, {matrix})")),
        PlaceObject {
            matrix: Some(Matrix {
                a: Fixed16::from_f64(2.0),
                b: Fixed16::from_f64(0.25),
                c: Fixed16::from_f64(-1.0),
                d: Fixed16::from_f64(-0.5),
                tx: Twips::new(210),
                ty: Twips::new(-60),
            }),
            ..bare_place_object(1, PlaceObjectAction::Place(2), 1)
        }
    );

    // The extremes of the ranges, which use all 31 bits.
    assert_eq!(
        *read_place_object!(
            "PlaceObject(character: 2, depth: 1, matrix: (
                scale_x: -16384,
                scale_y: 16383.9999847412109375,
                rotate_skew0: 16383.9999847412109375,
                rotate_skew1: -16384,
                translate_x: -53687091.2,
                translate_y: 53687091.15,
            ))"
        ),
        PlaceObject {
            matrix: Some(Matrix {
                a: Fixed16::from_bits(-1 << 30),
                b: Fixed16::from_bits((1 << 30) - 1),
                c: Fixed16::from_bits(-1 << 30),
                d: Fixed16::from_bits((1 << 30) - 1),
                tx: Twips::new(-1 << 30),
                ty: Twips::new((1 << 30) - 1),
            }),
            ..bare_place_object(1, PlaceObjectAction::Place(2), 1)
        }
    );
}

#[test]
fn place_object_errors() {
    assert_err!(
        tag_err!("PlaceObject(character: 1, depth: 1, color_transform: (alpha_mult: 0.5))"),
        "tag #1: color_transform: PlaceObject cannot encode non-default alpha terms"
    );
    assert_err!(
        tag_err!("PlaceObject(character: 1, depth: 1, color_transform: (alpha_add: 1))"),
        "tag #1: color_transform: PlaceObject cannot encode non-default alpha terms"
    );
}

#[test]
fn place_object_invalid_values() {
    let matrix_err = |matrix: &str| {
        tag_err!(&format!(
            "PlaceObject(character: 1, depth: 1, matrix: ({matrix}))"
        ))
    };
    assert_err!(
        matrix_err("scale_x: 0.1"),
        "matrix: scale_x: 0.1 is not representable as a 16.16 fixed point number"
    );
    assert_err!(
        matrix_err("scale_y: 16384"),
        "matrix: scale_y: 16384 is out of range"
    );
    assert_err!(
        matrix_err("rotate_skew0: -16384.0000152587890625"),
        "matrix: rotate_skew0: -16384.00001525879 is out of range"
    );
    assert_err!(
        matrix_err("rotate_skew1: 1e10"),
        "matrix: rotate_skew1: 10000000000 is not representable"
    );
    assert_err!(
        matrix_err("translate_x: 0.01"),
        "matrix: translate_x: 0.01px is not a whole number of twips"
    );
    assert_err!(
        matrix_err("translate_y: 53687091.2"),
        "matrix: translate_y: 53687091.2px is out of range"
    );
    assert_err!(
        tag_err!("PlaceObject(character: 1, depth: 1, matrix: (translate_x: -53687091.25))"),
        "matrix: translate_x: -53687091.25px is out of range"
    );

    let color_err = |color_transform: &str| {
        tag_err!(&format!(
            "PlaceObject(character: 1, depth: 1, color_transform: ({color_transform}))"
        ))
    };
    assert_err!(
        color_err("red_mult: 0.001"),
        "color_transform: red_mult: 0.001 is not representable as an 8.8 fixed point number"
    );
    assert_err!(
        color_err("green_mult: 64"),
        "color_transform: green_mult: 64 is out of range"
    );
    assert_err!(
        color_err("blue_add: 16384"),
        "color_transform: blue_add: 16384 is out of range"
    );
}

#[test]
fn place_object_2() {
    // The body is the flags, the depth, and the fields that are set.
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 0x1234, character: 0x5678)"),
        [0x85, 0x06, 0x02, 0x34, 0x12, 0x78, 0x56]
    );
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 0x1234, move: true)"),
        [0x83, 0x06, 0x01, 0x34, 0x12]
    );
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 0x1234, move: true, character: 0x5678)"),
        [0x85, 0x06, 0x03, 0x34, 0x12, 0x78, 0x56]
    );
    // Neither a character nor the move flag is written as is.
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 0x1234)"),
        [0x83, 0x06, 0x00, 0x34, 0x12]
    );
    assert_eq!(
        compile_tags!(
            r#"PlaceObject2(
                depth: 1,
                move: true,
                character: 2,
                matrix: (),
                color_transform: (),
                ratio: 0x0304,
                name: "ab",
                clip_depth: 5,
                clip_actions: [],
            )"#
        ),
        [
            0x98, 0x06, 0xFF, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x04, 0x03, 0x61, 0x62, 0x00,
            0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00
        ]
    );

    assert_eq!(
        *read_place_object!(
            r#"PlaceObject2(
                depth: 1,
                move: true,
                character: 2,
                matrix: (translate_x: 1),
                color_transform: (alpha_mult: 0.5),
                ratio: 3,
                name: "instance",
                clip_depth: 4,
            )"#
        ),
        PlaceObject {
            matrix: Some(Matrix::translate(Twips::new(20), Twips::ZERO)),
            color_transform: Some(ColorTransform {
                a_multiply: Fixed8::from_f64(0.5),
                ..Default::default()
            }),
            ratio: Some(3),
            name: Some(SwfStr::from_utf8_str("instance")),
            clip_depth: Some(4),
            ..bare_place_object(2, PlaceObjectAction::Replace(2), 1)
        }
    );
}

#[test]
fn place_object_2_color_transform() {
    // Unlike in PlaceObject, the color transform has alpha terms.
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 1, color_transform: (alpha_mult: 0.5))"),
        [
            0x89, 0x06, 0x08, 0x01, 0x00, 0x69, 0x00, 0x40, 0x10, 0x02, 0x00
        ]
    );
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 1, color_transform: (red_mult: 0.5, blue_add: -1))"),
        [
            0x8E, 0x06, 0x08, 0x01, 0x00, 0xE8, 0x80, 0x40, 0x10, 0x04, 0x00, 0x00, 0x00, 0x3F,
            0xF0, 0x00
        ]
    );

    // The extremes of the ranges, which use all 15 bits.
    assert_eq!(
        *read_place_object!(
            "PlaceObject2(depth: 1, character: 2, color_transform: (
                red_mult: -64,
                green_mult: 63.99609375,
                blue_mult: 0,
                alpha_mult: -0.00390625,
                red_add: 16383,
                green_add: -16384,
                blue_add: 1,
                alpha_add: -1,
            ))"
        ),
        PlaceObject {
            color_transform: Some(ColorTransform {
                r_multiply: Fixed8::from_bits(-1 << 14),
                g_multiply: Fixed8::from_bits((1 << 14) - 1),
                b_multiply: Fixed8::ZERO,
                a_multiply: Fixed8::from_bits(-1),
                r_add: (1 << 14) - 1,
                g_add: -1 << 14,
                b_add: 1,
                a_add: -1,
            }),
            ..bare_place_object(2, PlaceObjectAction::Place(2), 1)
        }
    );
}

#[test]
fn place_object_2_clip_actions() {
    let tag = r#"PlaceObject2(depth: 1, clip_actions: [
        (events: [Load, EnterFrame], actions: InlineBytes("00")),
        (events: [KeyPress, Data], key_code: 0x41, actions: InlineBytes("07 00")),
    ])"#;
    // Since SWF 6, event flags have 32 bits.
    assert_eq!(
        compile_tags!(tag),
        [
            0xA1, 0x06, 0x80, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x03, 0x01, 0x02, 0x00, // all events
            0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // Load, EnterFrame, size
            0x00, // actions
            0x00, 0x01, 0x02, 0x00, 0x03, 0x00, 0x00, 0x00, // KeyPress, Data, size
            0x41, 0x07, 0x00, // key code, actions
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
    // Before SWF 6, event flags have 16 bits.
    assert_eq!(
        compile_tags!(
            r#"PlaceObject2(depth: 1, clip_actions: [
                (events: [KeyUp, Data], actions: InlineBytes("00")),
            ])"#,
            version: 5
        ),
        [
            0x90, 0x06, 0x80, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x80, 0x01, // all events
            0x80, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, // KeyUp, Data
            0x00, 0x00, // end
        ]
    );
    // Actions are written as is, and clip actions can be empty.
    assert_eq!(
        compile_tags!(
            r#"PlaceObject2(depth: 1, clip_actions: [(events: [], actions: InlineBytes(""))])"#
        ),
        [
            0x95, 0x06, 0x80, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x00, 0x00, 0x00, 0x00, // all events
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // no events
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
    // The key code is written when it is set, even if it doesn't match the
    // KeyPress event.
    assert_eq!(
        compile_tags!(
            r#"PlaceObject2(depth: 1, clip_actions: [(events: [KeyPress], actions: InlineBytes("00"))])"#
        ),
        [
            0x96, 0x06, 0x80, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x00, 0x00, 0x02, 0x00, // all events
            0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, // KeyPress, size
            0x00, // actions
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
    assert_eq!(
        compile_tags!(
            r#"PlaceObject2(depth: 1, clip_actions: [(events: [Load], key_code: 0x41, actions: InlineBytes("00"))])"#
        ),
        [
            0x97, 0x06, 0x80, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x01, 0x00, 0x00, 0x00, // all events
            0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, // Load, size
            0x41, // key code
            0x00, // actions
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
}

#[test]
fn clip_event_flags() {
    for (event, flag) in [
        (ClipEvent::Load, ClipEventFlag::LOAD),
        (ClipEvent::EnterFrame, ClipEventFlag::ENTER_FRAME),
        (ClipEvent::Unload, ClipEventFlag::UNLOAD),
        (ClipEvent::MouseMove, ClipEventFlag::MOUSE_MOVE),
        (ClipEvent::MouseDown, ClipEventFlag::MOUSE_DOWN),
        (ClipEvent::MouseUp, ClipEventFlag::MOUSE_UP),
        (ClipEvent::KeyDown, ClipEventFlag::KEY_DOWN),
        (ClipEvent::KeyUp, ClipEventFlag::KEY_UP),
        (ClipEvent::Data, ClipEventFlag::DATA),
        (ClipEvent::Initialize, ClipEventFlag::INITIALIZE),
        (ClipEvent::Press, ClipEventFlag::PRESS),
        (ClipEvent::Release, ClipEventFlag::RELEASE),
        (ClipEvent::ReleaseOutside, ClipEventFlag::RELEASE_OUTSIDE),
        (ClipEvent::RollOver, ClipEventFlag::ROLL_OVER),
        (ClipEvent::RollOut, ClipEventFlag::ROLL_OUT),
        (ClipEvent::DragOver, ClipEventFlag::DRAG_OVER),
        (ClipEvent::DragOut, ClipEventFlag::DRAG_OUT),
        (ClipEvent::KeyPress, ClipEventFlag::KEY_PRESS),
        (ClipEvent::Construct, ClipEventFlag::CONSTRUCT),
    ] {
        assert_eq!(event as u32, flag.bits(), "{event:?}");
    }
}

#[test]
fn all_clip_events() {
    // The events of all the clip actions can be overridden.
    let clip_actions = r#"clip_actions: [(events: [Load], actions: InlineBytes("00"))]"#;
    assert_eq!(
        compile_tags!(format!(
            "PlaceObject2(depth: 1, move: true, all_clip_events: [Load, Press], {clip_actions})"
        )),
        [
            0x96, 0x06, 0x81, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x01, 0x04, 0x00, 0x00, // all events
            0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // Load, size
            0x00, // actions
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
    assert_eq!(
        compile_tags!(format!(
            "PlaceObject2(depth: 1, move: true, all_clip_events: [], {clip_actions})"
        )),
        [
            0x96, 0x06, 0x81, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x00, 0x00, 0x00, 0x00, // all events
            0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // Load, size
            0x00, // actions
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
    // Without clip actions, the tag has clip actions with no event handlers.
    assert_eq!(
        compile_tags!("PlaceObject2(depth: 1, move: true, all_clip_events: [Load])"),
        [
            0x8D, 0x06, 0x81, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x01, 0x00, 0x00, 0x00, // all events
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
    // Before SWF 6, event flags have 16 bits.
    assert_eq!(
        compile_tags!(
            format!("PlaceObject2(depth: 1, move: true, all_clip_events: [Data], {clip_actions})"),
            version: 5
        ),
        [
            0x90, 0x06, 0x81, 0x01, 0x00, // header, flags, depth
            0x00, 0x00, // reserved
            0x00, 0x01, // all events
            0x01, 0x00, 0x01, 0x00, 0x00, 0x00, // Load, size
            0x00, // actions
            0x00, 0x00, // end
        ]
    );

    let err = |tag: &str, version: u8| tag_err!(tag, version: version);
    assert_err!(
        err(
            &format!("PlaceObject2(depth: 1, all_clip_events: [KeyPress], {clip_actions})"),
            5
        ),
        "tag #1: all_clip_events: KeyPress events are not supported before SWF 6"
    );
}

#[test]
fn place_object_2_errors() {
    // Unlike in PlaceObject, alpha terms are checked like the others.
    assert_err!(
        tag_err!("PlaceObject2(depth: 1, color_transform: (alpha_mult: -64.00390625))"),
        "tag #1: color_transform: alpha_mult: -64.00390625 is out of range"
    );
    assert_err!(
        tag_err!("PlaceObject2(depth: 1, color_transform: (alpha_add: -16385))"),
        "tag #1: color_transform: alpha_add: -16385 is out of range"
    );
}

#[test]
fn clip_action_errors() {
    let err = |clip_actions: &str, version: u8| {
        tag_err!(
            format!("PlaceObject2(depth: 1, clip_actions: {clip_actions})"),
            version: version
        )
    };
    for event in ["DragOut", "KeyPress", "Construct"] {
        assert_err!(
            err(
                &format!(r#"[(events: [{event}], key_code: 1, actions: InlineBytes(""))]"#),
                5
            ),
            &format!("clip action #0: {event} events are not supported before SWF 6")
        );
    }
    assert_err!(
        compile_err!(
            r#"Swf(version: 10, tags: [PlaceObject2(depth: 1, clip_actions: [
                (events: [Load], actions: InlineBytes("")),
                (events: [Load], actions: File("x")),
            ])])"#,
            &Failing
        ),
        r#"tag #0: clip_actions: clip action #1: failed to read file "x": no file named x"#
    );
}

#[test]
fn place_object_3() {
    // Like in PlaceObject2, the body is the flags (16-bit here), the depth,
    // and the fields that are set.
    assert_eq!(
        compile_tags!("PlaceObject3(depth: 0x1234, character: 0x5678)"),
        [
            0x86, 0x11, // header
            0x02, 0x00, // flags
            0x34, 0x12, // depth
            0x78, 0x56, // character
        ]
    );
    assert_eq!(
        compile_tags!("PlaceObject3(depth: 0x1234, move: true)"),
        [
            0x84, 0x11, // header
            0x01, 0x00, // flags
            0x34, 0x12, // depth
        ]
    );
    assert_eq!(
        compile_tags!(
            r##"PlaceObject3(
                depth: 1,
                move: true,
                character: 2,
                matrix: (),
                color_transform: (),
                ratio: 0x0304,
                name: "ab",
                clip_depth: 5,
                clip_actions: [],
                class_name: "cd",
                has_image: true,
                blend_mode: Multiply,
                bitmap_cache: 1,
                visible: 0,
                background_color: "#22334411",
            )"##
        ),
        [
            0xA3, 0x11, // header
            0xFF, 0x7E, // flags
            0x01, 0x00, // depth
            0x63, 0x64, 0x00, // class name
            0x02, 0x00, // character
            0x00, // matrix
            0x00, // color transform
            0x04, 0x03, // ratio
            0x61, 0x62, 0x00, // name
            0x05, 0x00, // clip depth
            0x03, // blend mode
            0x01, // bitmap cache
            0x00, // visible
            0x22, 0x33, 0x44, 0x11, // background color
            0x00, 0x00, // clip actions: reserved
            0x00, 0x00, 0x00, 0x00, // clip actions: all events
            0x00, 0x00, 0x00, 0x00, // clip actions: end
        ]
    );
}

#[test]
fn place_object_3_fields() {
    // The class name comes before the character.
    assert_eq!(
        compile_tags!(r#"PlaceObject3(depth: 1, character: 2, class_name: "a.B")"#),
        [
            0x8A, 0x11, // header
            0x02, 0x08, // flags
            0x01, 0x00, // depth
            0x61, 0x2E, 0x42, 0x00, // class name
            0x02, 0x00, // character
        ]
    );
    // The has image flag doesn't change which fields are written.
    assert_eq!(
        compile_tags!("PlaceObject3(depth: 1, has_image: true)"),
        [
            0x84, 0x11, // header
            0x00, 0x10, // flags
            0x01, 0x00, // depth
        ]
    );
    assert_eq!(
        compile_tags!("PlaceObject3(depth: 1, character: 2, has_image: true)"),
        [
            0x86, 0x11, // header
            0x02, 0x10, // flags
            0x01, 0x00, // depth
            0x02, 0x00, // character
        ]
    );
    assert_eq!(
        compile_tags!(r#"PlaceObject3(depth: 1, class_name: "a", has_image: true)"#),
        [
            0x86, 0x11, // header
            0x00, 0x18, // flags
            0x01, 0x00, // depth
            0x61, 0x00, // class name
        ]
    );
    assert_eq!(
        compile_tags!("PlaceObject3(depth: 1, bitmap_cache: 0, visible: 1)"),
        [
            0x86, 0x11, // header
            0x00, 0x24, // flags
            0x01, 0x00, // depth
            0x00, // bitmap cache
            0x01, // visible
        ]
    );
    // Clip actions come after the fields of PlaceObject3.
    assert_eq!(
        compile_tags!(
            r#"PlaceObject3(depth: 1, visible: 1, clip_actions: [
                (events: [Load], actions: InlineBytes("00")),
            ])"#
        ),
        [
            0x98, 0x11, // header
            0x80, 0x20, // flags
            0x01, 0x00, // depth
            0x01, // visible
            0x00, 0x00, // reserved
            0x01, 0x00, 0x00, 0x00, // all events
            0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // Load, size
            0x00, // actions
            0x00, 0x00, 0x00, 0x00, // end
        ]
    );
}

#[test]
fn blend_modes() {
    for (blend_mode, value) in [
        ("Normal", 0),
        ("Layer", 2),
        ("Multiply", 3),
        ("Screen", 4),
        ("Lighten", 5),
        ("Darken", 6),
        ("Difference", 7),
        ("Add", 8),
        ("Subtract", 9),
        ("Invert", 10),
        ("Alpha", 11),
        ("Erase", 12),
        ("Overlay", 13),
        ("HardLight", 14),
    ] {
        assert_eq!(
            compile_tags!(format!("PlaceObject3(depth: 1, blend_mode: {blend_mode})")),
            [
                0x85, 0x11, // header
                0x00, 0x02, // flags
                0x01, 0x00, // depth
                value,
            ],
            "{blend_mode}"
        );
    }
}

#[test]
fn place_object_3_errors() {
    assert_err!(
        tag_err!(r##"PlaceObject3(depth: 1, background_color: "#FF0000")"##),
        "tag #1: background_color: the color has no alpha, but is stored as RGBA"
    );
    for field in ["bitmap_cache", "visible"] {
        assert_err!(
            tag_err!(format!("PlaceObject3(depth: 1, {field}: 2)")),
            format!("tag #1: {field}: 2 can't be written, only 0 and 1 can")
        );
    }

    // PlaceObject2 can't encode the fields of PlaceObject3.
    for field in [
        r#"class_name: "a""#,
        "has_image: true",
        "blend_mode: Normal",
        "bitmap_cache: 0",
        "visible: 1",
        r##"background_color: "#00000000""##,
    ] {
        let name = field.split(':').next().unwrap();
        assert_err!(
            tag_err!(format!("PlaceObject2(depth: 1, {field})")),
            format!("tag #1: {name}: PlaceObject2 cannot encode it, PlaceObject3 can")
        );
    }
}

#[test]
fn define_button() {
    // The body is the character ID, the records terminated by a 0 byte, and
    // the actions.
    assert_eq!(
        compile_tags!(r#"DefineButton(id: 0x1234, records: [], actions: InlineBytes("00"))"#),
        [
            0xC4, 0x01, // header
            0x34, 0x12, // ID
            0x00, // end of records
            0x00, // actions
        ]
    );
    // A record is its flags, the character ID, the depth and the matrix, which
    // is the identity matrix by default.
    assert_eq!(
        compile_tags!(
            r#"DefineButton(
                id: 1,
                records: [(states: [Up, Over, Down, HitTest], character: 2, depth: 3)],
                actions: InlineBytes("07 00"),
            )"#
        ),
        [
            0xCB, 0x01, // header
            0x01, 0x00, // ID
            0x0F, 0x02, 0x00, 0x03, 0x00, 0x00, // all states, character, depth, matrix
            0x00, // end of records
            0x07, 0x00, // actions
        ]
    );
    assert_eq!(
        compile_tags!(
            r#"DefineButton(
                id: 1,
                records: [
                    (states: [Up], character: 5, depth: 1, matrix: (translate_x: 1, translate_y: -1)),
                    (states: [HitTest], character: 6, depth: 2),
                ],
                actions: InlineBytes("00"),
            )"#
        ),
        [
            0xD2, 0x01, // header
            0x01, 0x00, // ID
            0x01, 0x05, 0x00, 0x01, 0x00, 0x0C, 0xA5, 0x80, // Up, character, depth, matrix
            0x08, 0x06, 0x00, 0x02, 0x00, 0x00, // HitTest, character, depth, matrix
            0x00, // end of records
            0x00, // actions
        ]
    );
}

#[test]
fn define_button_malformed() {
    // Repeated states, states in any order, and characters that don't exist.
    assert_eq!(
        compile_tags!(
            r#"DefineButton(
                id: 1,
                records: [
                    (states: [HitTest, Up, Up], character: 0xFFFF, depth: 1),
                    (states: [Down], character: 0xFFFF, depth: 1),
                ],
                actions: InlineBytes("00"),
            )"#
        ),
        [
            0xD0, 0x01, // header
            0x01, 0x00, // ID
            0x09, 0xFF, 0xFF, 0x01, 0x00, 0x00, // HitTest and Up, character, depth, matrix
            0x04, 0xFF, 0xFF, 0x01, 0x00, 0x00, // Down, character, depth, matrix
            0x00, // end of records
            0x00, // actions
        ]
    );
    // A record without states.
    assert_eq!(
        compile_tags!(
            r#"DefineButton(id: 1, records: [(states: [], character: 1, depth: 1)], actions: InlineBytes("00"))"#
        ),
        [
            0xCA, 0x01, // header
            0x01, 0x00, // ID
            0x00, 0x01, 0x00, 0x01, 0x00, 0x00, // no states, character, depth, matrix
            0x00, // end of records
            0x00, // actions
        ]
    );
    // Actions are written as is: no End action is appended.
    assert_eq!(
        compile_tags!(r#"DefineButton(id: 1, records: [], actions: InlineBytes(""))"#),
        [
            0xC3, 0x01, // header
            0x01, 0x00, // ID
            0x00, // end of records
        ]
    );
}

#[test]
fn define_button_errors() {
    let record_err = |record: &str| {
        tag_err!(&format!(
            r#"DefineButton(
                id: 1,
                records: [(states: [Up], character: 1, depth: 1), {record}],
                actions: InlineBytes("00"),
            )"#
        ))
    };
    assert_err!(
        record_err("(states: [Up], character: 1, depth: 2, matrix: (scale_x: 0.1))"),
        "tag #1: records: record #1: matrix: scale_x: 0.1 is not representable as a 16.16 fixed point number"
    );
    assert_err!(
        record_err("(states: [Up], character: 1, depth: 2, color_transform: ())"),
        "tag #1: records: record #1: color_transform: DefineButton cannot encode it, \
         DefineButton2 can"
    );
    assert_err!(
        compile_err!(
            r#"Swf(version: 10, tags: [DefineButton(id: 1, records: [], actions: File("x"))])"#,
            &Failing
        ),
        r#"tag #0: actions: failed to read file "x": no file named x"#
    );
}

#[test]
fn define_button_2() {
    assert_eq!(
        compile_tags!(
            r#"DefineButton2(
                id: 0x1234,
                track_as_menu: true,
                records: [
                    (
                        states: [Up, HitTest],
                        character: 2,
                        depth: 3,
                        color_transform: (alpha_mult: 0.5),
                    ),
                    (states: [Over], character: 4, depth: 5),
                ],
                actions: [
                    (
                        conditions: [IdleToOverUp, OverDownToIdle],
                        key_press: 0x7F,
                        actions: InlineBytes("07 00"),
                    ),
                    (conditions: [], actions: InlineBytes("00")),
                ],
            )"#
        ),
        [
            0xA4, 0x08, // header: code 34, length 36
            0x34, 0x12, // ID
            0x01, // flags: track as menu
            0x16, 0x00, // offset of the actions: 22
            0x09, 0x02, 0x00, 0x03, 0x00,
            0x00, // states up and hit test, character, depth, matrix
            // Color transform: multiplication terms 1, 1, 1, 0.5 in 10 bits.
            0x69, 0x00, 0x40, 0x10, 0x02, 0x00, //
            0x02, 0x04, 0x00, 0x05, 0x00, 0x00, // state over, character, depth, matrix
            0x00, // color transform: identity
            0x00, // end of records
            0x06, 0x00, // size of the action record: 6
            0x01, 0xFF, // conditions: idle to over up, over down to idle, key press 127
            0x07, 0x00, // actions
            0x00, 0x00, // size of the last action record: 0
            0x00, 0x00, // no conditions
            0x00, // actions
        ]
    );
    assert_eq!(
        compile_tags!("DefineButton2(id: 1, records: [])"),
        [
            0x86, 0x08, // header: code 34, length 6
            0x01, 0x00, // ID
            0x00, // flags
            0x00, 0x00, // no actions
            0x00, // end of records
        ]
    );
    // Without actions, the offset of the actions is 0.
    assert_eq!(
        compile_tags!("DefineButton2(id: 1, records: [(states: [Up], character: 2, depth: 3)])"),
        [
            0x8D, 0x08, // header: code 34, length 13
            0x01, 0x00, // ID
            0x00, // flags
            0x00, 0x00, // no actions
            0x01, 0x02, 0x00, 0x03, 0x00, 0x00, // state up, character, depth, matrix
            0x00, // color transform: identity
            0x00, // end of records
        ]
    );
}

#[test]
fn define_button_2_conditions() {
    for (condition, flags) in [
        ("IdleToOverUp", [0x01, 0x00]),
        ("OverUpToIdle", [0x02, 0x00]),
        ("OverUpToOverDown", [0x04, 0x00]),
        ("OverDownToOverUp", [0x08, 0x00]),
        ("OverDownToOutDown", [0x10, 0x00]),
        ("OutDownToOverDown", [0x20, 0x00]),
        ("OutDownToIdle", [0x40, 0x00]),
        ("IdleToOverDown", [0x80, 0x00]),
        ("OverDownToIdle", [0x00, 0x01]),
    ] {
        assert_eq!(
            compile_tags!(format!(
                r#"DefineButton2(
                    id: 1,
                    records: [],
                    actions: [(conditions: [{condition}], actions: InlineBytes(""))],
                )"#
            )),
            [
                0x8A, 0x08, // header: code 34, length 10
                0x01, 0x00, // ID
                0x00, // flags
                0x03, 0x00, // offset of the actions: 3
                0x00, // end of records
                0x00, 0x00, // size of the last action record: 0
                flags[0], flags[1], // conditions
            ],
            "{condition}"
        );
    }
}

#[test]
fn define_button_2_max_offsets() {
    // Each record takes 7 bytes, so the actions after 9361 of them start at
    // 65530: after the 2 bytes of their offset, the records and the end flag.
    let records = |count: usize| "(states: [Up], character: 1, depth: 1),".repeat(count);
    let button = |count: usize| {
        format!(
            r#"DefineButton2(
                id: 1,
                records: [{}],
                actions: [(conditions: [], actions: InlineBytes(""))],
            )"#,
            records(count)
        )
    };
    let mut expected = vec![0xBF, 0x08, 0x01, 0x00, 0x01, 0x00]; // long header: length 65537
    expected.extend([0x01, 0x00, 0x00, 0xFA, 0xFF]); // ID, flags, offset of the actions
    expected.extend([0x01, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00].repeat(9361));
    expected.push(0x00); // end of records
    expected.extend([0x00, 0x00, 0x00, 0x00]); // the last action record
    assert_eq!(compile_tags!(button(9361)), expected);
    assert_err!(
        tag_err!(button(9362)),
        "tag #1: Invalid data: Button records are too long"
    );
    // Without actions, the offset is not written.
    assert_eq!(
        compile_tags!(format!(
            "DefineButton2(id: 1, records: [{}])",
            records(9362)
        ))
        .len(),
        6 + 5 + 7 * 9362 + 1
    );

    // An action record with 65531 bytes of actions takes 65535 bytes.
    let button = |len: usize, last: &str| {
        format!(
            r#"DefineButton2(
                id: 1,
                records: [],
                actions: [(conditions: [], actions: InlineBytes("{}")){last}],
            )"#,
            "00".repeat(len)
        )
    };
    let last = r#", (conditions: [], actions: InlineBytes(""))"#;
    let mut expected = vec![0xBF, 0x08, 0x09, 0x00, 0x01, 0x00]; // long header: length 65545
    expected.extend([0x01, 0x00, 0x00, 0x03, 0x00, 0x00]); // ID to the end of records
    expected.extend([0xFF, 0xFF, 0x00, 0x00]); // size of the action record, conditions
    expected.extend(vec![0x00; 65531]);
    expected.extend([0x00, 0x00, 0x00, 0x00]); // the last action record
    assert_eq!(compile_tags!(button(65531, last)), expected);
    assert_err!(
        tag_err!(button(65532, last)),
        "tag #1: actions: action #0: the record is 65536 bytes, which does not fit in 16 bits"
    );
    // The size of the last action record is not written.
    let mut expected = vec![0xBF, 0x08, 0x06, 0x00, 0x01, 0x00]; // long header: length 65542
    expected.extend([0x01, 0x00, 0x00, 0x03, 0x00, 0x00]); // ID to the end of records
    expected.extend([0x00, 0x00, 0x00, 0x00]); // size of the last action record, conditions
    expected.extend(vec![0x00; 65532]);
    assert_eq!(compile_tags!(button(65532, "")), expected);
}

#[test]
fn define_button_2_errors() {
    assert_err!(
        tag_err!(
            r#"DefineButton2(
                id: 1,
                records: [(states: [Up], character: 1, depth: 1, color_transform: (red_mult: 64))],
            )"#
        ),
        "tag #1: records: record #0: color_transform: red_mult: 64 is out of range"
    );
    assert_err!(
        tag_err!(
            r#"DefineButton2(
                id: 1,
                records: [],
                actions: [
                    (conditions: [], actions: InlineBytes("")),
                    (conditions: [], key_press: 128, actions: InlineBytes("")),
                ],
            )"#
        ),
        "tag #1: actions: action #1: key_press: 128 does not fit in 7 bits"
    );
    assert_err!(
        compile_err!(
            r#"Swf(version: 10, tags: [DefineButton2(
                id: 1,
                records: [],
                actions: [(conditions: [], actions: File("x"))],
            )])"#,
            &Failing
        ),
        r#"tag #0: actions: action #0: failed to read file "x": no file named x"#
    );
}

#[test]
fn define_button_cxform() {
    assert_eq!(
        compile_tags!(
            "DefineButtonCxform(
                button: 0x1234,
                color_transforms: [(red_mult: 0.5), (red_add: -1), ()],
            )"
        ),
        [
            0xCA, 0x05, // header: code 23, length 10
            0x34, 0x12, // button ID
            0x68, 0x80, 0x40, 0x10, 0x00, // multiplication terms 0.5, 1, 1 in 10 bits
            0x86, 0x00, // addition terms -1, 0, 0 in 1 bit
            0x00, // identity
        ]
    );
    assert_eq!(
        compile_tags!("DefineButtonCxform(button: 1, color_transforms: [])"),
        [0xC2, 0x05, 0x01, 0x00]
    );
}

#[test]
fn define_button_cxform_errors() {
    let err = |color_transform: &str| {
        tag_err!(format!(
            "DefineButtonCxform(button: 1, color_transforms: [(), {color_transform}])"
        ))
    };
    assert_err!(
        err("(alpha_mult: 0.5)"),
        "tag #1: color_transforms: color transform #1: DefineButtonCxform cannot encode \
         non-default alpha terms"
    );
    assert_err!(
        err("(alpha_add: 1)"),
        "tag #1: color_transforms: color transform #1: DefineButtonCxform cannot encode \
         non-default alpha terms"
    );
    assert_err!(
        err("(red_mult: 64)"),
        "tag #1: color_transforms: color transform #1: red_mult: 64 is out of range"
    );
}

#[test]
fn define_font() {
    assert_eq!(
        compile_tags!(
            "DefineFont(id: 0x1234, glyphs: [
                (records: [
                    StyleChange(move_to: (x: 1, y: -1), fill_style_0: 1),
                    StraightEdge(dx: 1),
                    StraightEdge(dy: 1),
                    StraightEdge(dx: -1, dy: -1),
                    CurvedEdge(control_dx: 1, anchor_dy: 1),
                ]),
                (),
                (records: [StyleChange(fill_style_1: 1, line_style: 0)]),
            ])"
        ),
        [
            0x9C, 0x02, // header: code 10, length 28
            0x34, 0x12, // ID
            0x06, 0x00, 0x15, 0x00, 0x17, 0x00, // offsets: 6, 21, 23
            0x10, // 1 bit of fill style indices, no bits of line style indices
            // Style change: move to 20, -20 twips in 6 bits, fill style 0 (24
            // bits), horizontal edge: 20 twips in 6 bits (14 bits), vertical
            // edge: 20 twips in 6 bits (14 bits), general edge: -20, -20 twips
            // in 6 bits (19 bits), curved edge: 20, 0, 0, 20 twips in 6 bits
            // (30 bits), and the end (6 bits).
            0x0C, 0xCA, 0x59, 0xD0, 0x53, 0x45, 0x4D, 0x36, 0x59, 0x22, 0x80, 0x00, 0xA0, 0x00,
            0x10, 0x00, // an empty glyph: bits of style indices, the end
            0x10, // bits of style indices
            // Style change: fill style 1 (7 bits), line style in no bits, and
            // the end (6 bits).
            0x32, 0x00,
        ]
    );
    // A font without glyphs has no offset table.
    assert_eq!(
        compile_tags!("DefineFont(id: 1, glyphs: [])"),
        [0x82, 0x02, 0x01, 0x00]
    );
}

#[test]
fn define_font_max_offset() {
    // Each empty glyph takes 2 bytes, and 2 bytes in the offset table, so the
    // last of 16384 glyphs starts at 65534.
    let font = |count: usize| format!("DefineFont(id: 1, glyphs: [{}])", "(),".repeat(count));
    let mut expected = vec![0xBF, 0x02, 0x02, 0x00, 0x01, 0x00, 0x01, 0x00]; // header, ID
    expected.extend((0..16384u16).flat_map(|i| (0x8000 + i * 2).to_le_bytes()));
    expected.extend([0x10, 0x00].repeat(16384));
    assert_eq!(compile_tags!(font(16384)), expected);
    // With one more glyph, the offset table grows too, so the error is about
    // the first glyph that doesn't fit, not the last one.
    assert_err!(
        tag_err!(font(16385)),
        "tag #1: glyphs: glyph #16383 starts at offset 65536, which does not fit in 16 bits"
    );
}

#[test]
fn define_font_errors() {
    let glyph_err = |records: &str| {
        tag_err!(format!(
            "DefineFont(id: 1, glyphs: [(), (records: [{records}])])"
        ))
    };
    assert_err!(
        glyph_err("StraightEdge(), StyleChange(fill_style_0: 2)"),
        "tag #1: glyphs: glyph #1: records: record #1: fill_style_0: 2 does not fit in the \
         1 bits of fill style indices"
    );
    assert_err!(
        glyph_err("StyleChange(fill_style_1: 2)"),
        "tag #1: glyphs: glyph #1: records: record #0: fill_style_1: 2 does not fit in the \
         1 bits of fill style indices"
    );
    assert_err!(
        glyph_err("StyleChange(line_style: 1)"),
        "tag #1: glyphs: glyph #1: records: record #0: line_style: 1 does not fit in the \
         0 bits of line style indices"
    );
    assert_err!(
        glyph_err("StraightEdge(dx: 3276.8)"),
        "tag #1: glyphs: glyph #1: records: record #0: dx: 3276.8px is out of range"
    );
}

#[test]
fn define_text() {
    assert_eq!(
        compile_tags!(
            "DefineText(
                id: 0x1234,
                bounds: (x: 1, y: -1, width: 1, height: 1),
                matrix: (translate_x: 1),
                records: [
                    (
                        font: 0x0102,
                        color: Rgb(0x33, 0x66, 0x99),
                        x_offset: 1,
                        y_offset: -1,
                        height: 2,
                        glyphs: [(index: 1, advance: 1), (index: 2, advance: -1)],
                    ),
                    (),
                    (x_offset: 0.05),
                ],
            )"
        ),
        [
            0xE2, 0x02, // header: code 11, length 34
            0x34, 0x12, // ID
            0x39, 0x45, 0x1B, 0x00, 0x00, // bounds: 20, 40, -20, 0 twips in 7 bits
            0x0C, 0xA0, 0x00, // matrix: translate 20, 0 twips in 6 bits
            0x02, 0x06, // 2 bits of glyph indices, 6 bits of advances
            0x8F, // flags: font, color, y offset, x offset
            0x02, 0x01, // font ID
            0x33, 0x66, 0x99, // color
            0x14, 0x00, // x offset: 20 twips
            0xEC, 0xFF, // y offset: -20 twips
            0x28, 0x00, // height: 40 twips
            0x02, // count of glyphs
            0x54, 0xAC, // glyphs: 1 with 20 twips, 2 with -20 twips
            0x80, 0x00, // a record without fields and glyphs
            0x81, 0x01, 0x00, 0x00, // a record with an x offset of 1 twip
            0x00, // the end of the records
        ]
    );
    assert_eq!(
        compile_tags!("DefineText(id: 1, bounds: (width: 0, height: 0))"),
        [
            0xC7, 0x02, // header: code 11, length 7
            0x01, 0x00, // ID
            0x00, // bounds: an empty rectangle
            0x00, // matrix: identity
            0x00, 0x00, // no bits of glyph indices and advances
            0x00, // the end of the records
        ]
    );
}

#[test]
fn define_text_max_values() {
    let text = |glyphs: usize| {
        format!(
            "DefineText(id: 1, bounds: (width: 0, height: 0), records: [(
                font: 1,
                x_offset: 1638.35,
                y_offset: -1638.4,
                height: 3276.75,
                glyphs: [{}],
            )])",
            "(index: 0, advance: 0),".repeat(glyphs)
        )
    };
    assert_eq!(
        compile_tags!(text(255)),
        [
            0xD1, 0x02, // header: code 11, length 17
            0x01, 0x00, // ID
            0x00, // bounds: an empty rectangle
            0x00, // matrix: identity
            0x00, 0x00, // no bits of glyph indices and advances
            0x8B, // flags: font, y offset, x offset
            0x01, 0x00, // font ID
            0xFF, 0x7F, // x offset: 32767 twips
            0x00, 0x80, // y offset: -32768 twips
            0xFF, 0xFF, // height: 65535 twips
            0xFF, // count of glyphs, which take no bits
            0x00, // the end of the records
        ]
    );
    assert_err!(
        tag_err!(text(256)),
        "tag #1: records: record #0: glyphs: too many glyphs: 256, at most 255"
    );
}

#[test]
fn define_text_errors() {
    let record_err = |record: &str| {
        tag_err!(format!(
            "DefineText(id: 1, bounds: (width: 0, height: 0), records: [(), ({record})])"
        ))
    };
    assert_err!(
        record_err("font: 1"),
        "tag #1: records: record #1: height: required when font is set"
    );
    assert_err!(
        record_err("height: 1"),
        "tag #1: records: record #1: font: required when height is set"
    );
    assert_err!(
        record_err("color: Rgba(0, 0, 0, 0)"),
        "tag #1: records: record #1: color: the color has alpha, but is stored as RGB"
    );
    assert_err!(
        record_err("x_offset: 1638.4"),
        "tag #1: records: record #1: x_offset: 1638.4px is out of range"
    );
    assert_err!(
        record_err("y_offset: -1638.45"),
        "tag #1: records: record #1: y_offset: -1638.45px is out of range"
    );
    assert_err!(
        record_err("font: 1, height: 3276.8"),
        "tag #1: records: record #1: height: 3276.8px is out of range"
    );
    assert_err!(
        record_err("font: 1, height: -0.05"),
        "tag #1: records: record #1: height: -0.05px is out of range"
    );
    assert_err!(
        record_err("glyphs: [(index: 0, advance: 0), (index: 0, advance: 0.01)]"),
        "tag #1: records: record #1: glyphs: glyph #1: advance: 0.01px is not a whole number \
         of twips"
    );
    assert_err!(
        tag_err!("DefineText(id: 1, bounds: (width: 0.01, height: 0))"),
        "tag #1: bounds: width: 0.01px is not a whole number of twips"
    );
    assert_err!(
        tag_err!("DefineText(id: 1, bounds: (width: 0, height: 0), matrix: (scale_x: 16384))"),
        "tag #1: matrix: scale_x: 16384 is out of range"
    );
}

#[test]
fn define_text_2() {
    assert_eq!(
        compile_tags!(
            "DefineText2(
                id: 1,
                bounds: (width: 0, height: 0),
                records: [(color: Rgba(0x33, 0x66, 0x99, 0x80))],
            )"
        ),
        [
            0x4D, 0x08, // header: code 33, length 13
            0x01, 0x00, // ID
            0x00, // bounds: an empty rectangle
            0x00, // matrix: identity
            0x00, 0x00, // no bits of glyph indices and advances
            0x84, // flags: color
            0x33, 0x66, 0x99, 0x80, // color
            0x00, // count of glyphs
            0x00, // the end of the records
        ]
    );
    // Without colors, the body is the same as in DefineText.
    let text = "(
        id: 0x1234,
        bounds: (x: 1, y: -1, width: 1, height: 1),
        matrix: (translate_x: 1),
        records: [
            (
                font: 0x0102,
                x_offset: 1,
                y_offset: -1,
                height: 2,
                glyphs: [(index: 1, advance: 1), (index: 2, advance: -1)],
            ),
            (),
        ],
    )";
    let mut expected = compile_tags!(format!("DefineText{text}"));
    expected[..2].copy_from_slice(&[0x5B, 0x08]); // header: code 33, length 27
    assert_eq!(compile_tags!(format!("DefineText2{text}")), expected);
}

#[test]
fn define_text_2_errors() {
    assert_err!(
        tag_err!(
            "DefineText2(
                id: 1,
                bounds: (width: 0, height: 0),
                records: [(), (color: Rgb(0, 0, 0))],
            )"
        ),
        "tag #1: records: record #1: color: the color has no alpha, but is stored as RGBA"
    );
}

#[test]
fn define_edit_text() {
    assert_eq!(
        compile_tags!("DefineEditText(id: 0x1234, bounds: (width: 0, height: 0))"),
        [
            0x46, 0x09, // header: code 37, length 6
            0x34, 0x12, // ID
            0x00, // bounds: an empty rectangle
            0x00, 0x00, // no flags
            0x00, // variable name
        ]
    );
    assert_eq!(
        compile_tags!(
            r#"DefineEditText(
                id: 0x1234,
                bounds: (x: 1, y: -1, width: 1, height: 1),
                font: 0x0102,
                font_height: 2,
                color: Rgba(0x33, 0x66, 0x99, 0x80),
                max_length: 0x0304,
                layout: (
                    align: Center,
                    left_margin: 1,
                    right_margin: 2,
                    indent: -1,
                    leading: -2,
                ),
                variable_name: "ab",
                initial_text: "cde",
            )"#
        ),
        [
            0x63, 0x09, // header: code 37, length 35
            0x34, 0x12, // ID
            0x39, 0x45, 0x1B, 0x00, 0x00, // bounds: 20, 40, -20, 0 twips in 7 bits
            // Flags: text, text color, max length, font; layout.
            0x87, 0x20, //
            0x02, 0x01, // font ID
            0x28, 0x00, // font height: 40 twips
            0x33, 0x66, 0x99, 0x80, // color
            0x04, 0x03, // max length
            0x02, // align
            0x14, 0x00, // left margin: 20 twips
            0x28, 0x00, // right margin: 40 twips
            0xEC, 0xFF, // indent: -20 twips
            0xD8, 0xFF, // leading: -40 twips
            b'a', b'b', 0x00, // variable name
            b'c', b'd', b'e', 0x00, // initial text
        ]
    );
    // A font class instead of a font.
    assert_eq!(
        compile_tags!(
            r#"DefineEditText(
                id: 1,
                bounds: (width: 0, height: 0),
                font_class: "ab",
                font_height: 3276.75,
            )"#
        ),
        [
            0x4B, 0x09, // header: code 37, length 11
            0x01, 0x00, // ID
            0x00, // bounds: an empty rectangle
            0x00, 0x80, // flags: font class
            b'a', b'b', 0x00, // font class
            0xFF, 0xFF, // font height: 65535 twips
            0x00, // variable name
        ]
    );
    // Optional fields are written when set, even if empty or 0.
    assert_eq!(
        compile_tags!(
            r#"DefineEditText(
                id: 1,
                bounds: (width: 0, height: 0),
                font: 0,
                font_height: 0,
                max_length: 0,
                layout: (),
                initial_text: "",
            )"#
        ),
        [
            0x56, 0x09, // header: code 37, length 22
            0x01, 0x00, // ID
            0x00, // bounds: an empty rectangle
            0x83, 0x20, // flags: text, max length, font; layout
            0x00, 0x00, // font ID
            0x00, 0x00, // font height
            0x00, 0x00, // max length
            0x00, // align
            0x00, 0x00, 0x00, 0x00, // margins
            0x00, 0x00, 0x00, 0x00, // indent, leading
            0x00, // variable name
            0x00, // initial text
        ]
    );
}

#[test]
fn define_edit_text_flags() {
    for (field, flags) in [
        ("word_wrap", [0x40, 0x00]),
        ("multiline", [0x20, 0x00]),
        ("password", [0x10, 0x00]),
        ("read_only", [0x08, 0x00]),
        ("auto_size", [0x00, 0x40]),
        ("no_select", [0x00, 0x10]),
        ("border", [0x00, 0x08]),
        ("was_static", [0x00, 0x04]),
        ("html", [0x00, 0x02]),
        ("use_outlines", [0x00, 0x01]),
    ] {
        assert_eq!(
            compile_tags!(format!(
                "DefineEditText(id: 1, bounds: (width: 0, height: 0), {field}: true)"
            )),
            [
                0x46, 0x09, // header: code 37, length 6
                0x01, 0x00, // ID
                0x00, // bounds: an empty rectangle
                flags[0], flags[1], //
                0x00,     // variable name
            ],
            "{field}"
        );
    }
}

#[test]
fn define_edit_text_layout() {
    let layout = |layout: &str| {
        format!("DefineEditText(id: 1, bounds: (width: 0, height: 0), layout: ({layout}))")
    };
    for (align, value) in [("Left", 0), ("Right", 1), ("Center", 2), ("Justify", 3)] {
        assert_eq!(
            compile_tags!(layout(&format!("align: {align}"))),
            [
                0x4F, 0x09, // header: code 37, length 15
                0x01, 0x00, // ID
                0x00, // bounds: an empty rectangle
                0x00, 0x20,  // flags: layout
                value, // align
                0x00, 0x00, 0x00, 0x00, // margins
                0x00, 0x00, 0x00, 0x00, // indent, leading
                0x00, // variable name
            ],
            "{align}"
        );
    }
    // The extremes of the ranges.
    assert_eq!(
        compile_tags!(layout(
            "left_margin: 3276.75, right_margin: 0, indent: -1638.4, leading: 1638.35"
        )),
        [
            0x4F, 0x09, // header: code 37, length 15
            0x01, 0x00, // ID
            0x00, // bounds: an empty rectangle
            0x00, 0x20, // flags: layout
            0x00, // align
            0xFF, 0xFF, // left margin: 65535 twips
            0x00, 0x00, // right margin
            0x00, 0x80, // indent: -32768 twips
            0xFF, 0x7F, // leading: 32767 twips
            0x00, // variable name
        ]
    );
}

#[test]
fn define_edit_text_errors() {
    let edit_text_err = |fields: &str| {
        tag_err!(format!(
            "DefineEditText(id: 1, bounds: (width: 0, height: 0), {fields})"
        ))
    };
    assert_err!(
        tag_err!("DefineEditText(id: 1, bounds: (width: 0.01, height: 0))"),
        "tag #1: bounds: width: 0.01px is not a whole number of twips"
    );
    assert_err!(
        edit_text_err(r#"font: 1, font_class: "a", font_height: 1"#),
        "tag #1: font_class: can't be written along with font"
    );
    assert_err!(
        edit_text_err("font: 1"),
        "tag #1: font_height: required when font or font_class is set"
    );
    assert_err!(
        edit_text_err(r#"font_class: "a""#),
        "tag #1: font_height: required when font or font_class is set"
    );
    assert_err!(
        edit_text_err("font_height: 1"),
        "tag #1: font_height: can only be set along with font or font_class"
    );
    assert_err!(
        edit_text_err("font: 1, font_height: 3276.8"),
        "tag #1: font_height: 3276.8px is out of range"
    );
    assert_err!(
        edit_text_err("font: 1, font_height: -0.05"),
        "tag #1: font_height: -0.05px is out of range"
    );
    assert_err!(
        edit_text_err("color: Rgb(0, 0, 0)"),
        "tag #1: color: the color has no alpha, but is stored as RGBA"
    );
    assert_err!(
        edit_text_err("layout: (left_margin: 3276.8)"),
        "tag #1: layout: left_margin: 3276.8px is out of range"
    );
    assert_err!(
        edit_text_err("layout: (right_margin: -0.05)"),
        "tag #1: layout: right_margin: -0.05px is out of range"
    );
    assert_err!(
        edit_text_err("layout: (indent: 1638.4)"),
        "tag #1: layout: indent: 1638.4px is out of range"
    );
    assert_err!(
        edit_text_err("layout: (leading: -1638.45)"),
        "tag #1: layout: leading: -1638.45px is out of range"
    );
    for field in ["font_class", "variable_name", "initial_text"] {
        assert_err!(
            edit_text_err(&format!(r#"{field}: "a\0b""#)),
            "null-terminated strings must not contain null bytes"
        );
    }
}

#[test]
fn define_font_info() {
    assert_eq!(
        compile_tags!(
            r#"DefineFontInfo(
                font: 0x1234,
                name: "ab",
                small_text: true,
                italic: true,
                bold: true,
                codes: [0x41, 0x2000],
            )"#
        ),
        [
            0x4A, 0x03, // header: code 13, length 10
            0x34, 0x12, // font ID
            0x02, 0x61, 0x62, // name
            0x27, // flags: small text, italic, bold, wide codes
            0x41, 0x00, 0x00, 0x20, // codes
        ]
    );
    // Codes in 8 bits.
    assert_eq!(
        compile_tags!("DefineFontInfo(font: 1, wide_codes: false, codes: [0x41, 0xFF])"),
        [
            0x46, 0x03, // header: code 13, length 6
            0x01, 0x00, // font ID
            0x00, // name
            0x00, // flags
            0x41, 0xFF, // codes
        ]
    );
    assert_eq!(
        compile_tags!("DefineFontInfo(font: 1)"),
        [0x44, 0x03, 0x01, 0x00, 0x00, 0x01]
    );
    // The name is not null-terminated, so it can contain null bytes.
    assert_eq!(
        compile_tags!(r#"DefineFontInfo(font: 1, name: Bytes("00 ff"))"#),
        [0x46, 0x03, 0x01, 0x00, 0x02, 0x00, 0xFF, 0x01]
    );
}

#[test]
fn define_font_info_max_name() {
    let mut expected = vec![0x7F, 0x03, 0x03, 0x01, 0x00, 0x00]; // long header
    expected.extend([0x01, 0x00, 0xFF]); // font ID, length of the name
    expected.extend([b'a'; 255]);
    expected.push(0x01); // flags: wide codes
    assert_eq!(
        compile_tags!(format!(
            r#"DefineFontInfo(font: 1, name: "{}")"#,
            "a".repeat(255)
        )),
        expected
    );
    assert_err!(
        tag_err!(format!(
            r#"DefineFontInfo(font: 1, name: "{}")"#,
            "a".repeat(256)
        )),
        "tag #1: Invalid data: Font info name is longer than 255 bytes"
    );
}

#[test]
fn define_font_info_code_errors() {
    assert_err!(
        tag_err!("DefineFontInfo(font: 1, wide_codes: false, codes: [0, 0x100])"),
        "tag #1: codes: code #1: 256 does not fit in 8 bits"
    );
}

#[test]
fn define_font_info_language() {
    // `None` is the default, so it's accepted.
    assert_eq!(
        compile_tags!("DefineFontInfo(font: 1, language: None)"),
        [0x44, 0x03, 0x01, 0x00, 0x00, 0x01]
    );
    assert_err!(
        tag_err!("DefineFontInfo(font: 1, language: Latin)"),
        "tag #1: language: DefineFontInfo cannot encode it, DefineFontInfo2 can"
    );
}

#[test]
fn define_font_info_2() {
    assert_eq!(
        compile_tags!(
            r#"DefineFontInfo2(
                font: 0x1234,
                name: "ab",
                small_text: true,
                italic: true,
                bold: true,
                language: Japanese,
                codes: [0x41, 0x2000],
            )"#
        ),
        [
            0x8B, 0x0F, // header: code 62, length 11
            0x34, 0x12, // font ID
            0x02, 0x61, 0x62, // name
            0x27, // flags: small text, italic, bold, wide codes
            0x02, // language
            0x41, 0x00, 0x00, 0x20, // codes
        ]
    );
    // Codes in 8 bits.
    assert_eq!(
        compile_tags!(
            "DefineFontInfo2(font: 1, italic: true, wide_codes: false, codes: [0x41, 0xFF])"
        ),
        [
            0x87, 0x0F, // header: code 62, length 7
            0x01, 0x00, // font ID
            0x00, // name
            0x04, // flags: italic
            0x00, // language
            0x41, 0xFF, // codes
        ]
    );
}

#[test]
fn define_font_info_2_code_errors() {
    assert_err!(
        tag_err!("DefineFontInfo2(font: 1, wide_codes: false, codes: [0, 0x100])"),
        "tag #1: codes: code #1: 256 does not fit in 8 bits"
    );
}

#[test]
fn define_font_info_2_languages() {
    for (language, code) in [
        ("None", 0),
        ("Latin", 1),
        ("Japanese", 2),
        ("Korean", 3),
        ("SimplifiedChinese", 4),
        ("TraditionalChinese", 5),
    ] {
        assert_eq!(
            compile_tags!(format!("DefineFontInfo2(font: 1, language: {language})")),
            [
                0x85, 0x0F, // header: code 62, length 5
                0x01, 0x00, // font ID
                0x00, // name
                0x01, // flags: wide codes
                code, // language
            ],
            "language: {language}"
        );
    }
}

#[test]
fn define_font_2() {
    assert_eq!(
        compile_tags!(
            r#"DefineFont2(
                id: 0x1234,
                shift_jis: true,
                small_text: true,
                ansi: true,
                italic: true,
                bold: true,
                language: Korean,
                name: "ab",
                glyphs: [
                    (records: [
                        StyleChange(move_to: (x: 1, y: -1), fill_style_0: 1),
                        StraightEdge(dx: 1),
                    ]),
                    (),
                ],
                codes: [0x41, 0x2000],
                layout: (
                    ascent: 0x0102,
                    descent: 0x0304,
                    leading: -2,
                    advances: [0x0506, 0x7FFF],
                    bounds: [(x: 1, y: -1, width: 1, height: 1), (width: 0, height: 0)],
                    kerning: [(left_code: 0x41, right_code: 0x2000, adjustment: -3)],
                ),
            )"#
        ),
        [
            0x34, 0x0C, // header: code 48, length 52
            0x34, 0x12, // ID
            0xF7, // flags: layout, Shift-JIS, small text, ANSI, wide codes, italic, bold
            0x03, // language
            0x02, 0x61, 0x62, // name
            0x02, 0x00, // count of glyphs
            0x06, 0x00, 0x0D, 0x00, // offsets: 6, 13
            0x0F, 0x00, // offset of the code table: 15
            // 1 bit of fill style indices, no bits of line style indices,
            // style change: move to 20, -20 twips in 6 bits, fill style 0 (24
            // bits), horizontal edge: 20 twips in 6 bits (14 bits), and the
            // end (6 bits).
            0x10, 0x0C, 0xCA, 0x59, 0xD0, 0x50, 0x00, //
            0x10, 0x00, // an empty glyph: bits of style indices, the end
            0x41, 0x00, 0x00, 0x20, // codes
            0x02, 0x01, // ascent
            0x04, 0x03, // descent
            0xFE, 0xFF, // leading
            0x06, 0x05, 0xFF, 0x7F, // advances
            // Bounds: 20, 40, -20, 0 twips in 7 bits, and an empty rectangle in
            // 0 bits.
            0x39, 0x45, 0x1B, 0x00, 0x00, 0x00, //
            0x01, 0x00, // count of kerning records
            0x41, 0x00, 0x00, 0x20, 0xFD, 0xFF, // kerning record
        ]
    );
    // Codes in 8 bits, without a layout.
    assert_eq!(
        compile_tags!("DefineFont2(id: 1, wide_codes: false, glyphs: [()], codes: [0xFF])"),
        [
            0x0E, 0x0C, // header: code 48, length 14
            0x01, 0x00, // ID
            0x00, // flags
            0x00, // language
            0x00, // name
            0x01, 0x00, // count of glyphs
            0x04, 0x00, // offset: 4
            0x06, 0x00, // offset of the code table: 6
            0x10, 0x00, // an empty glyph
            0xFF, // code
        ]
    );
    // A font without glyphs has no offset table nor code table.
    assert_eq!(
        compile_tags!("DefineFont2(id: 1, layout: ())"),
        [
            0x11, 0x0C, // header: code 48, length 17
            0x01, 0x00, // ID
            0x84, // flags: layout, wide codes
            0x00, // language
            0x00, // name
            0x00, 0x00, // count of glyphs
            0x02, 0x00, // offset of the code table: 2
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // ascent, descent, leading
            0x00, 0x00, // count of kerning records
        ]
    );
}

#[test]
fn define_font_2_languages() {
    for (language, code) in [
        ("None", 0),
        ("Latin", 1),
        ("Japanese", 2),
        ("Korean", 3),
        ("SimplifiedChinese", 4),
        ("TraditionalChinese", 5),
    ] {
        assert_eq!(
            compile_tags!(format!(
                "DefineFont2(id: 1, language: {language}, glyphs: [()], codes: [0])"
            )),
            [
                0x0F, 0x0C, // header: code 48, length 15
                0x01, 0x00, // ID
                0x04, // flags: wide codes
                code, // language
                0x00, // name
                0x01, 0x00, // count of glyphs
                0x04, 0x00, // offset: 4
                0x06, 0x00, // offset of the code table: 6
                0x10, 0x00, // an empty glyph
                0x00, 0x00, // code
            ],
            "language: {language}"
        );
    }
}

#[test]
fn define_font_2_wide_offsets() {
    assert_eq!(
        compile_tags!("DefineFont2(id: 1, wide_offsets: true, glyphs: [()], codes: [0x41])"),
        [
            0x13, 0x0C, // header: code 48, length 19
            0x01, 0x00, // ID
            0x0C, // flags: wide offsets, wide codes
            0x00, // language
            0x00, // name
            0x01, 0x00, // count of glyphs
            0x08, 0x00, 0x00, 0x00, // offset: 8
            0x0A, 0x00, 0x00, 0x00, // offset of the code table: 10
            0x10, 0x00, // an empty glyph
            0x41, 0x00, // code
        ]
    );
    assert_eq!(
        compile_tags!("DefineFont2(id: 1, wide_offsets: true, layout: ())"),
        [
            0x13, 0x0C, // header: code 48, length 19
            0x01, 0x00, // ID
            0x8C, // flags: layout, wide offsets, wide codes
            0x00, // language
            0x00, // name
            0x00, 0x00, // count of glyphs
            0x04, 0x00, 0x00, 0x00, // offset of the code table: 4
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // ascent, descent, leading
            0x00, 0x00, // count of kerning records
        ]
    );
}

#[test]
fn define_font_2_max_offset() {
    // Each empty glyph takes 2 bytes, 2 bytes in the offset table and 2 bytes
    // in the code table. The offset table is followed by 2 bytes of the offset
    // of the code table, so with 16383 glyphs, the code table starts at 65534.
    let font = |count: usize, wide_offsets: bool| {
        format!(
            "DefineFont2(id: 1, wide_offsets: {wide_offsets}, glyphs: [{}], codes: [{}])",
            "(),".repeat(count),
            "0,".repeat(count)
        )
    };
    let mut expected = vec![0x3F, 0x0C, 0x03, 0x80, 0x01, 0x00]; // long header
    expected.extend([0x01, 0x00, 0x04, 0x00, 0x00, 0xFF, 0x3F]); // ID to the count
    expected.extend((0..16383u16).flat_map(|i| (0x8000 + i * 2).to_le_bytes()));
    expected.extend([0xFE, 0xFF]); // offset of the code table
    expected.extend([0x10, 0x00].repeat(16383));
    expected.extend([0x00, 0x00].repeat(16383));
    assert_eq!(compile_tags!(font(16383, false)), expected);

    // With one more, the offsets don't fit in 16 bits.
    assert_err!(
        tag_err!(font(16384, false)),
        "tag #1: wide_offsets: must be true, as the offsets do not fit in 16 bits"
    );
    let mut expected = vec![0x3F, 0x0C, 0x0B, 0x00, 0x02, 0x00]; // long header
    expected.extend([0x01, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x40]); // ID to the count
    expected.extend((0..16384u32).flat_map(|i| (65540 + i * 2).to_le_bytes()));
    expected.extend(98308u32.to_le_bytes()); // offset of the code table
    expected.extend([0x10, 0x00].repeat(16384));
    expected.extend([0x00, 0x00].repeat(16384));
    assert_eq!(compile_tags!(font(16384, true)), expected);
}

#[test]
fn define_font_2_errors() {
    assert_err!(
        tag_err!(format!(
            r#"DefineFont2(id: 1, name: "{}", layout: ())"#,
            "a".repeat(256)
        )),
        "tag #1: Invalid data: Font name is longer than 255 bytes"
    );
    assert_err!(
        tag_err!(format!(
            "DefineFont2(id: 1, glyphs: [{}])",
            "(),".repeat(65536)
        )),
        "tag #1: glyphs: too many glyphs: 65536, at most 65535"
    );
    assert_err!(
        tag_err!(
            "DefineFont2(id: 1, glyphs: [(records: [StyleChange(fill_style_0: 2)])], codes: [0])"
        ),
        "tag #1: glyphs: glyph #0: records: record #0: fill_style_0: 2 does not fit in the 1 \
         bits of fill style indices"
    );
    assert_err!(
        tag_err!("DefineFont2(id: 1, glyphs: [()], codes: [])"),
        "tag #1: codes: expected one per glyph (1), got 0"
    );
    assert_err!(
        tag_err!("DefineFont2(id: 1, codes: [0])"),
        "tag #1: codes: expected one per glyph (0), got 1"
    );
    assert_err!(
        tag_err!("DefineFont2(id: 1)"),
        "tag #1: layout: required in a font without glyphs"
    );
}

#[test]
fn define_font_2_code_errors() {
    let narrow_err =
        |font: &str| tag_err!(format!("DefineFont2(id: 1, wide_codes: false, {font})"));
    assert_err!(
        narrow_err("glyphs: [(), ()], codes: [0xFF, 0x100]"),
        "tag #1: codes: code #1: 256 does not fit in 8 bits"
    );
    assert_err!(
        narrow_err("layout: (kerning: [(left_code: 0x100, right_code: 0, adjustment: 0)])"),
        "tag #1: layout: kerning: record #0: left_code: 256 does not fit in 8 bits"
    );
    assert_err!(
        narrow_err("layout: (kerning: [(left_code: 0, right_code: 0x100, adjustment: 0)])"),
        "tag #1: layout: kerning: record #0: right_code: 256 does not fit in 8 bits"
    );
}

#[test]
fn define_font_2_layout_errors() {
    let layout_err = |layout: &str| {
        tag_err!(format!(
            "DefineFont2(id: 1, glyphs: [()], codes: [0], layout: ({layout}))"
        ))
    };
    assert_err!(
        layout_err("bounds: [(width: 0, height: 0)]"),
        "tag #1: layout: advances: expected one per glyph (1), got 0"
    );
    assert_err!(
        layout_err("advances: [0]"),
        "tag #1: layout: bounds: expected one per glyph (1), got 0"
    );
    assert_err!(
        layout_err("advances: [32768], bounds: [(width: 0, height: 0)]"),
        "tag #1: layout: advances: advance #0: 32768 is too large, at most 32767"
    );
    assert_err!(
        layout_err("advances: [0], bounds: [(width: 0.01, height: 0)]"),
        "tag #1: layout: bounds: rectangle #0: width: 0.01px is not a whole number of twips"
    );
    assert_err!(
        tag_err!(format!(
            "DefineFont2(id: 1, layout: (kerning: [{}]))",
            "(left_code: 0, right_code: 0, adjustment: 0),".repeat(65536)
        )),
        "tag #1: layout: kerning: too many records: 65536, at most 65535"
    );
}

#[test]
fn define_scene_and_frame_label_data() {
    // The body is the count of the scenes and their frames and names, then
    // the same for the labeled frames.
    assert_eq!(
        compile_tags!(
            r#"DefineSceneAndFrameLabelData(
                scenes: [(frame: 0, name: "ab"), (frame: 5, name: "c")],
                frame_labels: [(frame: 7, name: "d")],
            )"#
        ),
        [
            0x8C, 0x15, // header: code 86, length 12
            0x02, // two scenes
            0x00, b'a', b'b', 0x00, // scene #0
            0x05, b'c', 0x00, // scene #1
            0x01, // one labeled frame
            0x07, b'd', 0x00, // frame #0
        ]
    );
    // Both lists default to empty, and the counts are still written.
    assert_eq!(
        compile_tags!("DefineSceneAndFrameLabelData()"),
        [0x82, 0x15, 0x00, 0x00]
    );
    // Frame numbers above 127 take more than one byte.
    assert_eq!(
        compile_tags!(r#"DefineSceneAndFrameLabelData(scenes: [(frame: 128, name: "")])"#),
        [
            0x85, 0x15, // header: code 86, length 5
            0x01, // one scene
            0x80, 0x01, 0x00, // scene #0: frame 128, an empty name
            0x00, // no labeled frames
        ]
    );
}

#[test]
fn define_binary_data() {
    // The body is the character ID, a reserved 32-bit field and the data.
    assert_eq!(
        compile_tags!(r#"DefineBinaryData(id: 0x1234, data: InlineBytes("01 02 ff"))"#),
        [
            0xC9, 0x15, 0x34, 0x12, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0xFF
        ]
    );
    assert_eq!(
        compile_tags!(r#"DefineBinaryData(id: 1, data: InlineBytes(["01", "", "02"]))"#),
        [0xC8, 0x15, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02]
    );
    assert_eq!(
        compile_tags!(r#"DefineBinaryData(id: 1, data: InlineBytes(""))"#),
        [0xC6, 0x15, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]
    );
}

#[test]
fn define_bits() {
    // The body is the character ID and the JPEG data, which is written as is.
    assert_eq!(
        compile_tags!(r#"DefineBits(id: 0x1234, data: InlineBytes("ff d8"))"#),
        [
            0x84, 0x01, // header: code 6, length 4
            0x34, 0x12, // ID
            0xFF, 0xD8, // data
        ]
    );
    assert_eq!(
        compile_tags!(r#"DefineBits(id: 1, data: InlineBytes(""))"#),
        [0x82, 0x01, 0x01, 0x00]
    );
}

#[test]
fn define_bits_jpeg_2() {
    // The body is the character ID and the JPEG data, which is written as is.
    assert_eq!(
        compile_tags!(r#"DefineBitsJpeg2(id: 0x1234, data: InlineBytes("ff d8"))"#),
        [
            0x44, 0x05, // header: code 21, length 4
            0x34, 0x12, // ID
            0xFF, 0xD8, // data
        ]
    );
    assert_eq!(
        compile_tags!(r#"DefineBitsJpeg2(id: 1, data: InlineBytes(""))"#),
        [0x42, 0x05, 0x01, 0x00]
    );
}

#[test]
fn define_bits_jpeg_3() {
    assert_eq!(
        compile_tags!(
            r#"DefineBitsJpeg3(
                id: 0x1234,
                data: InlineBytes("ff d8 ff"),
                alpha_data: InlineBytes("78 9c"),
            )"#
        ),
        [
            0xCB, 0x08, // header: code 35, length 11
            0x34, 0x12, // ID
            0x03, 0x00, 0x00, 0x00, // offset of the alpha data: 3
            0xFF, 0xD8, 0xFF, // image
            0x78, 0x9C, // alpha data
        ]
    );
    assert_eq!(
        compile_tags!(r#"DefineBitsJpeg3(id: 1, data: InlineBytes("ff d8"))"#),
        [
            0xC8, 0x08, // header: code 35, length 8
            0x01, 0x00, // ID
            0x02, 0x00, 0x00, 0x00, // offset of the alpha data: 2
            0xFF, 0xD8, // image
        ]
    );
    assert_eq!(
        compile_tags!(r#"DefineBitsJpeg3(id: 1, data: InlineBytes(""))"#),
        [0xC6, 0x08, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]
    );
}

#[test]
fn define_bits_jpeg_4() {
    assert_eq!(
        compile_tags!(
            r#"DefineBitsJpeg4(
                id: 0x1234,
                deblock_param: 1.5,
                data: InlineBytes("ff d8 ff"),
                alpha_data: InlineBytes("78 9c"),
            )"#
        ),
        [
            0x8D, 0x16, // header: code 90, length 13
            0x34, 0x12, // ID
            0x03, 0x00, 0x00, 0x00, // offset of the alpha data: 3
            0x80, 0x01, // deblocking parameter
            0xFF, 0xD8, 0xFF, // image
            0x78, 0x9C, // alpha data
        ]
    );
    assert_eq!(
        compile_tags!(r#"DefineBitsJpeg4(id: 1, data: InlineBytes("ff d8"))"#),
        [
            0x8A, 0x16, // header: code 90, length 10
            0x01, 0x00, // ID
            0x02, 0x00, 0x00, 0x00, // offset of the alpha data: 2
            0x00, 0x00, // deblocking parameter
            0xFF, 0xD8, // image
        ]
    );
}

#[test]
fn define_bits_jpeg_4_errors() {
    assert_err!(
        tag_err!(r#"DefineBitsJpeg4(id: 1, deblock_param: 0.001, data: InlineBytes(""))"#),
        "tag #1: deblock_param: 0.001 is not representable as an 8.8 fixed point number"
    );
    assert_err!(
        tag_err!(r#"DefineBitsJpeg4(id: 1, deblock_param: 128, data: InlineBytes(""))"#),
        "tag #1: deblock_param: 128 is not representable as an 8.8 fixed point number"
    );
}

#[test]
fn jpeg_tables() {
    // The body is the tables, written as is.
    assert_eq!(
        compile_tags!(r#"JpegTables(InlineBytes("ff d8 ff d9"))"#),
        [
            0x04, 0x02, // header: code 8, length 4
            0xFF, 0xD8, 0xFF, 0xD9, // tables
        ]
    );
    // The tag is written even with no tables at all.
    assert_eq!(
        compile_tags!(r#"JpegTables(InlineBytes(""))"#),
        [0x00, 0x02]
    );
}

#[test]
fn protect() {
    // Without a password, the body is empty.
    assert_eq!(compile_tags!("Protect()"), [0x00, 0x06]);
    // With one, it is two reserved bytes and the null-terminated hash.
    assert_eq!(
        compile_tags!(r#"Protect(password: "ab")"#),
        [
            0x05, 0x06, // header: code 24, length 5
            0x00, 0x00, // reserved
            b'a', b'b', 0x00, // password
        ]
    );
    assert_eq!(
        compile_tags!(r#"Protect(password: "")"#),
        [0x03, 0x06, 0x00, 0x00, 0x00]
    );
}

#[test]
fn enable_debugger() {
    assert_eq!(
        compile_tags!(r#"EnableDebugger(password: "ab")"#),
        [
            0x83, 0x0E, // header: code 58, length 3
            b'a', b'b', 0x00, // password
        ]
    );
    assert_eq!(
        compile_tags!(r#"EnableDebugger2(password: "ab")"#),
        [
            0x05, 0x10, // header: code 64, length 5
            0x00, 0x00, // reserved
            b'a', b'b', 0x00, // password
        ]
    );
}

#[test]
fn name_character() {
    // The body is the character ID and the null-terminated name.
    assert_eq!(
        compile_tags!(r#"NameCharacter(character: 0x1234, name: "ab")"#),
        [
            0x05, 0x0A, // header: code 40, length 5
            0x34, 0x12, // character
            b'a', b'b', 0x00, // name
        ]
    );
    // The name can be empty.
    assert_eq!(
        compile_tags!(r#"NameCharacter(character: 0xFFFF, name: "")"#),
        [0x03, 0x0A, 0xFF, 0xFF, 0x00]
    );
}

/// Returns a `NameCharacter` tag for character 1, with the given name without
/// its null terminator.
fn name_character_tag(name: &[u8]) -> Vec<u8> {
    let len = u8::try_from(name.len() + 3).unwrap();
    assert!(len < 0x3F, "the tag must have the short header");
    [&[len, 0x0A, 0x01, 0x00], name, &[0x00]].concat()
}

#[test]
fn encoded_strings() {
    let name = |string: &str| compile_tags!(format!("NameCharacter(character: 1, name: {string})"));
    assert_eq!(
        name(r#"Encoded(encoding: "shift_jis", string: "")"#),
        name_character_tag(b"")
    );
    assert_eq!(
        name(r#"Encoded(encoding: "shift_jis", string: "a\\日本語ｱ")"#),
        name_character_tag(b"a\\\x93\xFA\x96\x7B\x8C\xEA\xB1")
    );
    assert_eq!(
        name(r#"Encoded(encoding: "windows-1252", string: "café €")"#),
        name_character_tag(b"caf\xE9 \x80")
    );
    // Latin-1 is Windows-1252.
    assert_eq!(
        name(r#"Encoded(encoding: "latin1", string: "café €")"#),
        name_character_tag(b"caf\xE9 \x80")
    );
    // Labels are case-insensitive.
    assert_eq!(
        name(r#"Encoded(encoding: "GBK", string: "中文")"#),
        name_character_tag(b"\xD6\xD0\xCE\xC4")
    );
    assert_eq!(
        name(r#"Encoded(encoding: "utf-8", string: "ż")"#),
        name_character_tag(b"\xC5\xBC")
    );
    // Strings are written as given, regardless of the SWF version.
    assert_eq!(
        compile_tags!(
            r#"NameCharacter(character: 1, name: Encoded(encoding: "gbk", string: "中文"))"#,
            version: 5
        ),
        name_character_tag(b"\xD6\xD0\xCE\xC4")
    );
}

#[test]
fn encoded_string_errors() {
    let err = |string: &str| tag_err!(format!("NameCharacter(character: 1, name: {string})"));
    assert_err!(
        err(r#"Encoded(encoding: "shift_jis", string: "日ż")"#),
        "'ż' (U+017C) is not in Shift_JIS"
    );
    assert_err!(
        err(r#"Encoded(encoding: "windows-1252", string: "\u{1F30F}")"#),
        "'🌏' (U+1F30F) is not in windows-1252"
    );
    assert_err!(
        err(r#"Encoded(encoding: "utf-7", string: "a")"#),
        r#"unknown encoding "utf-7""#
    );
    assert_err!(
        err(r#"Encoded(encoding: "utf-16le", string: "a")"#),
        "strings can't be encoded as UTF-16LE"
    );
    // An encoding that only decodes, into U+FFFD.
    assert_err!(
        err(r#"Encoded(encoding: "iso-2022-kr", string: "a")"#),
        "strings can't be encoded as replacement"
    );
    assert_err!(
        err(r#"Encoded(encoding: "shift_jis", string: "a\0")"#),
        "null-terminated strings must not contain null bytes"
    );
    assert_err!(
        err(r#"Encoded(encoding: "gbk")"#),
        "Unexpected missing field named `string` in `Encoded`"
    );
    assert_err!(
        err(r#"Encoded(encoding: "gbk", string: "a", zzz: 1)"#),
        "Unexpected field named `zzz` in `Encoded`"
    );
    assert_err!(
        err(r#"Utf8("a")"#),
        "Unexpected variant named `Utf8` in enum `SwfString`, expected either `Encoded` or \
         `Bytes` instead"
    );
}

#[test]
fn string_bytes() {
    let name = |string: &str| compile_tags!(format!("NameCharacter(character: 1, name: {string})"));
    assert_eq!(name(r#"Bytes("")"#), name_character_tag(b""));
    // Invalid in UTF-8 and Shift-JIS.
    assert_eq!(
        name(r#"Bytes("82 ff c5")"#),
        name_character_tag(b"\x82\xFF\xC5")
    );
    assert_eq!(
        name(r#"Bytes(["61", "e9 ff"])"#),
        name_character_tag(b"a\xE9\xFF")
    );
}

#[test]
fn string_bytes_errors() {
    let err = |string: &str| tag_err!(format!("NameCharacter(character: 1, name: {string})"));
    assert_err!(
        err(r#"Bytes("61 00 62")"#),
        "null-terminated strings must not contain null bytes"
    );
    assert_err!(
        err(r#"Bytes("6")"#),
        r#"hex string "6" has an odd number of digits"#
    );
    assert_err!(err(r#"Bytes("0g")"#), "invalid hex digit 'g'");
}

#[test]
fn product_info() {
    assert_eq!(
        compile_tags!(
            "ProductInfo(
                product_id: 0x01020304,
                edition: 0x05060708,
                major_version: 0x09,
                minor_version: 0x0A,
                build_number: 0x0B0C0D0E0F101112,
                compilation_date: 0x131415161718191A,
            )"
        ),
        [
            0x5A, 0x0A, // header: code 41, length 26
            0x04, 0x03, 0x02, 0x01, // product ID
            0x08, 0x07, 0x06, 0x05, // edition
            0x09, // major version
            0x0A, // minor version
            0x12, 0x11, 0x10, 0x0F, 0x0E, 0x0D, 0x0C, 0x0B, // build number
            0x1A, 0x19, 0x18, 0x17, 0x16, 0x15, 0x14, 0x13, // compilation date
        ]
    );
}

#[test]
fn frame_label() {
    // The body is the null-terminated label.
    assert_eq!(
        compile_tags!(r#"FrameLabel("start")"#),
        [
            0xC6, 0x0A, // header
            0x73, 0x74, 0x61, 0x72, 0x74, 0x00, // label
        ]
    );
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "start")"#),
        compile_tags!(r#"FrameLabel("start")"#)
    );
    // The anchor flag is a byte of 1 after the label.
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "start", anchor: true)"#),
        [
            0xC7, 0x0A, // header
            0x73, 0x74, 0x61, 0x72, 0x74, 0x00, // label
            0x01, // anchor flag
        ]
    );
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "start", anchor: false)"#),
        compile_tags!(r#"FrameLabel("start")"#)
    );
    // The anchor flag is written in any SWF version.
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "a", anchor: true)"#, version: 5),
        [
            0xC3, 0x0A, // header
            0x61, 0x00, // label
            0x01, // anchor flag
        ]
    );
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "a")"#, version: 5),
        [
            0xC2, 0x0A, // header
            0x61, 0x00, // label
        ]
    );
    // Labels can be empty.
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "")"#),
        [
            0xC1, 0x0A, // header
            0x00, // label
        ]
    );
    assert_eq!(
        compile_tags!(r#"FrameLabel(label: "", anchor: true)"#),
        [
            0xC2, 0x0A, // header
            0x00, // label
            0x01, // anchor flag
        ]
    );
    // A frame can have several labels, and labels can repeat.
    assert_eq!(
        compile_tags!(
            r#"
                FrameLabel(label: "a"),
                FrameLabel(label: "a"),
                ShowFrame,
                FrameLabel(label: "a", anchor: true),
            "#
        ),
        [
            0xC2, 0x0A, 0x61, 0x00, // FrameLabel
            0xC2, 0x0A, 0x61, 0x00, // FrameLabel
            0x40, 0x00, // ShowFrame
            0xC3, 0x0A, 0x61, 0x00, 0x01, // FrameLabel
        ]
    );
}

#[test]
fn frame_label_errors() {
    assert_err!(tag_err!("FrameLabel(1)"), "Expected a label or a struct");
    assert_err!(tag_err!("FrameLabel()"), "Expected a label or a struct");
}

#[test]
fn export_assets() {
    // The body is the count, and the character ID and the null-terminated name
    // of each asset.
    assert_eq!(
        compile_tags!(r#"ExportAssets([(character: 0x1234, name: "ab")])"#),
        [
            0x07, 0x0E, // header
            0x01, 0x00, // count
            0x34, 0x12, b'a', b'b', 0x00, // asset #0
        ]
    );
    // Assets are written as is, even when they are repeated, the characters are
    // not defined, or the names are empty.
    assert_eq!(
        compile_tags!(
            r#"ExportAssets([
                (character: 1, name: "a"),
                (character: 1, name: "a"),
                (character: 2, name: ""),
            ])"#
        ),
        [
            0x0D, 0x0E, // header
            0x03, 0x00, // count
            0x01, 0x00, b'a', 0x00, // asset #0
            0x01, 0x00, b'a', 0x00, // asset #1
            0x02, 0x00, 0x00, // asset #2
        ]
    );
    assert_eq!(
        compile_tags!("ExportAssets([])"),
        [
            0x02, 0x0E, // header
            0x00, 0x00, // count
        ]
    );
}

#[test]
fn export_assets_max_count() {
    // The most assets that the count can hold.
    assert_eq!(
        compile_tags!(&format!(
            "ExportAssets([{}])",
            r#"(character: 1, name: ""),"#.repeat(0xFFFF)
        )),
        [
            [
                0x3F, 0x0E, 0xFF, 0xFF, 0x02, 0x00, // long header
                0xFF, 0xFF, // count
            ]
            .as_slice(),
            &[0x01, 0x00, 0x00].repeat(0xFFFF), // assets
        ]
        .concat()
    );
}

#[test]
fn export_assets_errors() {
    assert_err!(
        tag_err!(&format!(
            "ExportAssets([{}])",
            r#"(character: 1, name: ""),"#.repeat(0x10000)
        )),
        "tag #1: Invalid data: More than 65535 exported assets"
    );
}

#[test]
fn import_assets() {
    assert_eq!(
        compile_tags!(
            r#"ImportAssets(
                url: "u",
                assets: [(character: 0x1234, name: "ab"), (character: 1, name: "")],
            )"#
        ),
        [
            0x4C, 0x0E, // header: code 57, length 12
            b'u', 0x00, // URL
            0x02, 0x00, // count
            0x34, 0x12, b'a', b'b', 0x00, // asset #0
            0x01, 0x00, 0x00, // asset #1
        ]
    );
    assert_eq!(
        compile_tags!(r#"ImportAssets(url: "", assets: [])"#),
        [
            0x43, 0x0E, // header: code 57, length 3
            0x00, // URL
            0x00, 0x00, // count
        ]
    );
}

#[test]
fn import_assets_2() {
    assert_eq!(
        compile_tags!(
            r#"ImportAssets2(
                url: "u",
                assets: [(character: 0x1234, name: "ab"), (character: 1, name: "")],
            )"#
        ),
        [
            0xCE, 0x11, // header: code 71, length 14
            b'u', 0x00, // URL
            0x01, 0x00, // reserved
            0x02, 0x00, // count
            0x34, 0x12, b'a', b'b', 0x00, // asset #0
            0x01, 0x00, 0x00, // asset #1
        ]
    );
}

#[test]
fn import_assets_errors() {
    for tag in ["ImportAssets", "ImportAssets2"] {
        assert_err!(
            tag_err!(&format!(
                r#"{tag}(url: "a", assets: [{}])"#,
                r#"(character: 1, name: ""),"#.repeat(0x10000)
            )),
            "tag #1: Invalid data: More than 65535 imported assets"
        );
    }
}

#[test]
fn do_init_action() {
    assert_eq!(
        compile_tags!(r#"DoInitAction(sprite: 0x1234, actions: InlineBytes("07 00"))"#),
        [
            0xC4, 0x0E, // code 59, length 4
            0x34, 0x12, // sprite
            0x07, 0x00, // actions
        ]
    );
    assert_eq!(
        compile_tags!(r#"DoInitAction(sprite: 1, actions: InlineBytes(""))"#),
        [0xC2, 0x0E, 0x01, 0x00]
    );
    // Bytes are written as is: no End action is appended, and the bytecode is
    // not validated.
    assert_eq!(
        compile_tags!(r#"DoInitAction(sprite: 1, actions: InlineBytes("ff ff"))"#),
        [0xC4, 0x0E, 0x01, 0x00, 0xFF, 0xFF]
    );
    // The sprite doesn't have to be defined, and any ID is written.
    assert_eq!(
        compile_tags!(r#"DoInitAction(sprite: 0, actions: InlineBytes("00"))"#),
        [0xC3, 0x0E, 0x00, 0x00, 0x00]
    );
    assert_eq!(
        compile_tags!(r#"DoInitAction(sprite: 0xFFFF, actions: InlineBytes("00"))"#),
        [0xC3, 0x0E, 0xFF, 0xFF, 0x00]
    );
    // The tag is not rejected in sprites.
    assert_eq!(
        compile_tags!(
            r#"DefineSprite(id: 1, tags: [DoInitAction(sprite: 1, actions: InlineBytes("00"))])"#
        ),
        [
            0xC9, 0x09, // DefineSprite, length 9
            0x01, 0x00, // id
            0x00, 0x00, // num_frames
            0xC3, 0x0E, // DoInitAction, length 3
            0x01, 0x00, // sprite
            0x00, // actions
        ]
    );
}

#[test]
fn define_video_stream() {
    // The body is the character ID, the frame count, the width, the height,
    // the flags and the codec.
    assert_eq!(
        compile_tags!(
            "DefineVideoStream(
                id: 0x1234,
                num_frames: 0x5678,
                width: 0x9ABC,
                height: 0xDEF0,
                codec: H263,
            )"
        ),
        [
            0x0A, 0x0F, // header: code 60, length 10
            0x34, 0x12, // ID
            0x78, 0x56, // frame count
            0xBC, 0x9A, // width
            0xF0, 0xDE, // height
            0x00, // flags: no smoothing, the deblocking of the video packets
            0x02, // codec: H263
        ]
    );
    // The frame count doesn't have to match the number of `VideoFrame` tags, of
    // which there are none here.
    assert_eq!(
        compile_tags!(
            "DefineVideoStream(
                id: 1,
                num_frames: 0xFFFF,
                width: 0,
                height: 0,
                smoothing: true,
                deblocking: Level4,
                codec: H264,
            )"
        ),
        [
            0x0A, 0x0F, // header: code 60, length 10
            0x01, 0x00, // ID
            0xFF, 0xFF, // frame count
            0x00, 0x00, // width
            0x00, 0x00, // height
            0x0B, // flags: smoothing, deblocking level 4
            0x07, // codec: H264
        ]
    );
    // The tag is written in SWFs older than SWF 6, which introduced it.
    assert_eq!(
        compile_tags!(
            "DefineVideoStream(id: 1, num_frames: 1, width: 320, height: 240, codec: H263)",
            version: 1
        ),
        [
            0x0A, 0x0F, // header: code 60, length 10
            0x01, 0x00, // ID
            0x01, 0x00, // frame count
            0x40, 0x01, // width: 320
            0xF0, 0x00, // height: 240
            0x00, // flags
            0x02, // codec: H263
        ]
    );
}

#[test]
fn define_video_stream_flags() {
    // Smoothing is bit 0 of the flags and deblocking is bits 1 to 3; the other
    // 4 bits are reserved and written as 0.
    for (deblocking, value) in [
        ("UseVideoPacketValue", 0),
        ("Off", 1),
        ("Level1", 2),
        ("Level2", 3),
        ("Level3", 4),
        ("Level4", 5),
    ] {
        for (smoothing, bit) in [("false", 0), ("true", 1)] {
            let flags = value << 1 | bit;
            assert_eq!(
                compile_tags!(format!(
                    "DefineVideoStream(
                        id: 1,
                        num_frames: 0,
                        width: 0,
                        height: 0,
                        smoothing: {smoothing},
                        deblocking: {deblocking},
                        codec: H263,
                    )"
                )),
                [
                    0x0A, 0x0F, // header: code 60, length 10
                    0x01, 0x00, // ID
                    0x00, 0x00, // frame count
                    0x00, 0x00, // width
                    0x00, 0x00,  // height
                    flags, // flags
                    0x02,  // codec: H263
                ],
                "deblocking: {deblocking}, smoothing: {smoothing}"
            );
        }
    }
}

#[test]
fn define_video_stream_codecs() {
    for (codec, id) in [
        ("None", 0),
        ("H263", 2),
        ("ScreenVideo", 3),
        ("Vp6", 4),
        ("Vp6WithAlpha", 5),
        ("ScreenVideoV2", 6),
        ("H264", 7),
    ] {
        assert_eq!(
            compile_tags!(format!(
                "DefineVideoStream(
                    id: 1,
                    num_frames: 0,
                    width: 0,
                    height: 0,
                    codec: {codec},
                )"
            )),
            [
                0x0A, 0x0F, // header: code 60, length 10
                0x01, 0x00, // ID
                0x00, 0x00, // frame count
                0x00, 0x00, // width
                0x00, 0x00, // height
                0x00, // flags
                id,   // codec
            ],
            "codec: {codec}"
        );
    }
}

#[test]
fn video_frame() {
    // The body is the character ID of the stream, the number of the frame and
    // the data of the frame.
    assert_eq!(
        compile_tags!(r#"VideoFrame(stream: 0x1234, frame: 0x5678, data: InlineBytes("11 22"))"#),
        [
            0x46, 0x0F, // header: code 61, length 6
            0x34, 0x12, // stream
            0x78, 0x56, // frame number
            0x11, 0x22, // data
        ]
    );
    // The data is not checked against the codec of the stream.
    assert_eq!(
        compile_tags!(r#"VideoFrame(stream: 1, frame: 0, data: InlineBytes(""))"#),
        [
            0x44, 0x0F, // header: code 61, length 4
            0x01, 0x00, // stream
            0x00, 0x00, // frame number
        ]
    );
    assert_eq!(
        compile_tags!(r#"VideoFrame(stream: 1, frame: 0, data: InlineBytes("ff ff"))"#),
        [0x46, 0x0F, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF]
    );
    // The stream doesn't have to be defined, and frames can repeat or come out
    // of order.
    assert_eq!(
        compile_tags!(
            r#"VideoFrame(stream: 0, frame: 1, data: InlineBytes("00")),
               VideoFrame(stream: 0xFFFF, frame: 1, data: InlineBytes("00"))"#
        ),
        [
            0x45, 0x0F, 0x00, 0x00, 0x01, 0x00, 0x00, // frame #0
            0x45, 0x0F, 0xFF, 0xFF, 0x01, 0x00, 0x00, // frame #1
        ]
    );
}

#[test]
fn debug_id() {
    assert_eq!(
        compile_tags!(r#"DebugId(InlineBytes("000102030405060708090a0b0c0d0e0f"))"#),
        [
            [0xD0, 0x0F].as_slice(), // header: code 63, length 16
            &[
                0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D,
                0x0E, 0x0F,
            ],
        ]
        .concat()
    );
}

#[test]
fn debug_id_errors() {
    assert_err!(
        tag_err!(r#"DebugId(InlineBytes("00"))"#),
        "expected 16 bytes, got 1"
    );
    assert_err!(
        tag_err!(r#"DebugId(InlineBytes("000102030405060708090a0b0c0d0e0f10"))"#),
        "expected 16 bytes, got 17"
    );
    assert_err!(
        tag_err!(r#"DebugId(InlineBytes(""))"#),
        "expected 16 bytes, got 0"
    );
}

#[test]
fn set_tab_index() {
    assert_eq!(
        compile_tags!("SetTabIndex(depth: 0x1234, tab_index: 0x5678)"),
        [
            0x84, 0x10, // header: code 66, length 4
            0x34, 0x12, // depth
            0x78, 0x56, // tab index
        ]
    );
    // The depth doesn't have to hold a character.
    assert_eq!(
        compile_tags!("SetTabIndex(depth: 0, tab_index: 0xFFFF)"),
        [0x84, 0x10, 0x00, 0x00, 0xFF, 0xFF]
    );
}

#[test]
fn script_limits() {
    assert_eq!(
        compile_tags!("ScriptLimits(max_recursion_depth: 0x1234, timeout_seconds: 0x5678)"),
        [
            0x44, 0x10, // header: code 65, length 4
            0x34, 0x12, // max recursion depth
            0x78, 0x56, // timeout seconds
        ]
    );
    // The tag is written in SWFs older than SWF 7, which introduced it.
    assert_eq!(
        compile_tags!(
            "ScriptLimits(max_recursion_depth: 0, timeout_seconds: 65535)",
            version: 1
        ),
        [
            0x44, 0x10, // header: code 65, length 4
            0x00, 0x00, // max recursion depth: 0
            0xFF, 0xFF, // timeout seconds: 65535
        ]
    );
}

#[test]
fn do_abc() {
    // The body is the ABC data, written as is.
    assert_eq!(
        compile_tags!(r#"DoAbc(InlineBytes("10 00 2e 00"))"#),
        [
            0x04, 0x12, // header
            0x10, 0x00, 0x2E, 0x00, // data
        ]
    );
    // The data is not validated.
    assert_eq!(
        compile_tags!(r#"DoAbc(InlineBytes("ff"))"#),
        [
            0x01, 0x12, // header
            0xFF, // data
        ]
    );
    assert_eq!(
        compile_tags!(r#"DoAbc(InlineBytes(""))"#),
        [
            0x00, 0x12, // header
        ]
    );
}

#[test]
fn define_font_align_zones() {
    assert_eq!(
        compile_tags!(
            "DefineFontAlignZones(
                font: 0x1234,
                csm_table_hint: Medium,
                zones: [
                    (
                        data: [
                            (coordinate: 1, range: 0.5),
                            (coordinate: -2, range: 65504),
                        ],
                        mask_x: true,
                        mask_y: true,
                    ),
                    (
                        data: [
                            (coordinate: 0, range: -0.0),
                            (coordinate: 5.9604644775390625e-8, range: inf),
                        ],
                        mask_y: true,
                    ),
                ],
            )"
        ),
        [
            0x57, 0x12, // header: code 73, length 23
            0x34, 0x12, // font ID
            0x40, // CSM table hint
            0x02, // zone #0: count of zone data
            0x00, 0x3C, 0x00, 0x38, // data #0: 1, 0.5
            0x00, 0xC0, 0xFF, 0x7B, // data #1: -2, 65504 (the largest)
            0x03, // mask: X, Y
            0x02, // zone #1: count of zone data
            0x00, 0x00, 0x00, 0x80, // data #0: 0, -0
            0x01, 0x00, 0x00, 0x7C, // data #1: 2^-24 (the smallest), infinity
            0x02, // mask: Y
        ]
    );
    // The zones default to none.
    assert_eq!(
        compile_tags!("DefineFontAlignZones(font: 1, csm_table_hint: Thin)"),
        [0x43, 0x12, 0x01, 0x00, 0x00]
    );
}

#[test]
fn define_font_align_zones_value_errors() {
    for value in ["0.1", "65520", "NaN"] {
        assert_err!(
            tag_err!(format!(
                "DefineFontAlignZones(font: 1, csm_table_hint: Thin, zones: [
                    (data: [(coordinate: 0, range: 0), (coordinate: 0, range: {value})]),
                ])"
            )),
            format!(
                "tag #1: zones: zone #0: data: zone data #1: range: {} is not representable as \
                 a 16-bit floating point number",
                value.parse::<f64>().unwrap()
            )
        );
    }
}

#[test]
fn define_font_align_zones_hints() {
    for (hint, bits) in [("Thin", 0x00), ("Medium", 0x40), ("Thick", 0x80)] {
        assert_eq!(
            compile_tags!(format!(
                "DefineFontAlignZones(font: 1, csm_table_hint: {hint}, zones: [])"
            )),
            [0x43, 0x12, 0x01, 0x00, bits],
            "csm_table_hint: {hint}"
        );
    }
}

#[test]
fn define_font_align_zones_masks() {
    for (mask_x, mask_y, mask) in [
        (false, false, 0),
        (true, false, 1),
        (false, true, 2),
        (true, true, 3),
    ] {
        assert_eq!(
            compile_tags!(format!(
                "DefineFontAlignZones(
                    font: 1,
                    csm_table_hint: Thin,
                    zones: [(
                        data: [(coordinate: 0, range: 0), (coordinate: 0, range: 0)],
                        mask_x: {mask_x},
                        mask_y: {mask_y},
                    )],
                )"
            )),
            [
                0x4D, 0x12, 0x01, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                mask,
            ],
            "mask_x: {mask_x}, mask_y: {mask_y}"
        );
    }
}

#[test]
fn define_font_align_zones_data_count_errors() {
    for (data, count) in [
        ("", 0),
        ("(coordinate: 0, range: 0)", 1),
        (
            "(coordinate: 0, range: 0), (coordinate: 0, range: 0), (coordinate: 0, range: 0)",
            3,
        ),
    ] {
        assert_err!(
            tag_err!(format!(
                "DefineFontAlignZones(font: 1, csm_table_hint: Thin, zones: [
                    (data: [(coordinate: 0, range: 0), (coordinate: 0, range: 0)]),
                    (data: [{data}]),
                ])"
            )),
            format!("tag #1: zones: zone #1: data: expected 2 zone data, got {count}")
        );
    }
}

#[test]
fn csm_text_settings() {
    // The body is the character ID, the flags, the thickness, the sharpness
    // and a reserved byte.
    assert_eq!(
        compile_tags!(
            "CsmTextSettings(
                text: 0x1234,
                advanced_rendering: true,
                grid_fit: Pixel,
                thickness: 1.0,
                sharpness: -2.5,
            )"
        ),
        [
            0x8C, 0x12, // header: code 74, length 12
            0x34, 0x12, // text
            0x48, // advanced rendering, grid fit 1
            0x00, 0x00, 0x80, 0x3F, // thickness: 1.0
            0x00, 0x00, 0x20, 0xC0, // sharpness: -2.5
            0x00, // reserved
        ]
    );
    assert_eq!(
        compile_tags!("CsmTextSettings(text: 1)"),
        [
            0x8C, 0x12, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]
    );
}

#[test]
fn csm_text_settings_grid_fit() {
    // Grid fitting is bits 3 to 5 of the flags.
    for (grid_fit, flags) in [("None", 0x00), ("Pixel", 0x08), ("SubPixel", 0x10)] {
        assert_eq!(
            compile_tags!(format!("CsmTextSettings(text: 1, grid_fit: {grid_fit})")),
            [
                0x8C, 0x12, 0x01, 0x00, flags, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00,
            ],
            "grid_fit: {grid_fit}"
        );
    }
}

#[test]
fn symbol_class() {
    // The body is the count, and the character ID and the null-terminated class
    // name of each link.
    assert_eq!(
        compile_tags!(r#"SymbolClass([(character: 0x1234, name: "ab")])"#),
        [
            0x07, 0x13, // header
            0x01, 0x00, // count
            0x34, 0x12, b'a', b'b', 0x00, // link #0
        ]
    );
    // Links are written as is, even when they are repeated, the characters are
    // not defined, or the names are empty.
    assert_eq!(
        compile_tags!(
            r#"SymbolClass([
                (character: 0, name: "a.B"),
                (character: 0, name: "a.B"),
                (character: 0xFFFF, name: ""),
            ])"#
        ),
        [
            0x11, 0x13, // header
            0x03, 0x00, // count
            0x00, 0x00, b'a', b'.', b'B', 0x00, // link #0
            0x00, 0x00, b'a', b'.', b'B', 0x00, // link #1
            0xFF, 0xFF, 0x00, // link #2
        ]
    );
    assert_eq!(
        compile_tags!("SymbolClass([])"),
        [
            0x02, 0x13, // header
            0x00, 0x00, // count
        ]
    );
}

#[test]
fn symbol_class_max_count() {
    // The most links that the count can hold.
    assert_eq!(
        compile_tags!(&format!(
            "SymbolClass([{}])",
            r#"(character: 1, name: ""),"#.repeat(0xFFFF)
        )),
        [
            [
                0x3F, 0x13, 0xFF, 0xFF, 0x02, 0x00, // long header
                0xFF, 0xFF, // count
            ]
            .as_slice(),
            &[0x01, 0x00, 0x00].repeat(0xFFFF), // links
        ]
        .concat()
    );
}

#[test]
fn symbol_class_errors() {
    assert_err!(
        tag_err!(&format!(
            "SymbolClass([{}])",
            r#"(character: 1, name: ""),"#.repeat(0x10000)
        )),
        "tag #1: Invalid data: More than 65535 symbol classes"
    );
}

#[test]
fn metadata() {
    assert_eq!(
        compile_tags!(r#"Metadata(InlineBytes("3c 61 2f 3e"))"#),
        [
            0x45, 0x13, // header: code 77, length 5
            b'<', b'a', b'/', b'>', // metadata
            0x00, // null terminator
        ]
    );
    // Bytes that aren't valid UTF-8, several tags, an old SWF, and no
    // `has_metadata` flag.
    assert_eq!(
        compile_tags!(
            r#"FileAttributes(), Metadata(InlineBytes("")), Metadata(InlineBytes("ff fe"))"#,
            version: 1
        ),
        [
            0x44, 0x11, // header: code 69, length 4
            0x00, 0x00, 0x00, 0x00, // flags
            0x41, 0x13, // header: code 77, length 1
            0x00, // null terminator
            0x43, 0x13, // header: code 77, length 3
            0xFF, 0xFE, // metadata
            0x00, // null terminator
        ]
    );
}

#[test]
fn metadata_errors() {
    // The metadata is null-terminated, so it can't contain null bytes.
    assert_err!(
        tag_err!(r#"Metadata(InlineBytes("61 00 62"))"#),
        "tag #1: null byte at offset 1, which would end the string early"
    );
}

#[test]
fn define_scaling_grid() {
    // The body is the character ID and the rectangle, in twips.
    assert_eq!(
        compile_tags!(
            "DefineScalingGrid(character: 0x1234, splitter: (x: 10, y: 10, width: 80, height: 20))"
        ),
        [
            0x89, 0x13, // header: code 78, length 9
            0x34, 0x12, // character
            0x60, 0x64, 0x38, 0x40, 0x64, 0x12, 0xC0, // 200..1800, 200..600 twips
        ]
    );
    // x and y default to 0.
    assert_eq!(
        compile_tags!("DefineScalingGrid(character: 1, splitter: (width: 0, height: 0))"),
        [
            0x83, 0x13, // header: code 78, length 3
            0x01, 0x00, // character
            0x00, // an empty rectangle: no bits per edge
        ]
    );
}

#[test]
fn define_scaling_grid_errors() {
    let err = |fields: &str| tag_err!(format!("DefineScalingGrid({fields})"));
    // The edges are whole numbers of twips, within 31 signed bits.
    assert_err!(
        err("character: 1, splitter: (x: 0.01, width: 1, height: 1)"),
        "splitter: x: 0.01px is not a whole number of twips"
    );
    assert_err!(
        err("character: 1, splitter: (width: 53687091.2, height: 1)"),
        "splitter: width: 53687091.2px is out of range"
    );
}

#[test]
fn rect() {
    // Rectangles are tested in DefineScalingGrid, the smallest tag with one.
    // The edges are not required to be in order.
    assert_eq!(
        compile_tags!(
            "DefineScalingGrid(character: 1, splitter: (x: 1, y: 0.05, width: -2, height: -0.1))"
        ),
        [
            0x86, 0x13, // header: code 78, length 6
            0x01, 0x00, // character
            0x32, 0x96, 0x03, 0xF8, // 20, -20, 1, -1 twips in 6 bits
        ]
    );
    // The extremes of the range, which use all 31 bits.
    assert_eq!(
        compile_tags!(
            "DefineScalingGrid(
                character: 1,
                splitter: (x: -53687091.2, width: 107374182.35, height: 0),
            )"
        ),
        [
            0x93, 0x13, // header: code 78, length 19
            0x01, 0x00, // character
            // -2^30, 2^30 - 1, 0, 0 twips in 31 bits.
            0xFC, 0x00, 0x00, 0x00, 0x07, 0xFF, 0xFF, 0xFF, 0xE0, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00,
        ]
    );
}

#[test]
fn do_abc_2() {
    // The body is the flags, the null-terminated name and the ABC data.
    assert_eq!(
        compile_tags!(r#"DoAbc2(name: "ab", data: InlineBytes("10 00"))"#),
        [
            0x89, 0x14, // header
            0x00, 0x00, 0x00, 0x00, // flags
            b'a', b'b', 0x00, // name
            0x10, 0x00, // data
        ]
    );
    // The flags default to 0, and the name to an empty one.
    assert_eq!(
        compile_tags!(r#"DoAbc2(data: InlineBytes(""))"#),
        [
            0x85, 0x14, // header
            0x00, 0x00, 0x00, 0x00, // flags
            0x00, // name
        ]
    );
    // The data is not validated.
    assert_eq!(
        compile_tags!(r#"DoAbc2(lazy_initialize: true, data: InlineBytes("ff"))"#),
        [
            0x86, 0x14, // header
            0x01, 0x00, 0x00, 0x00, // flags
            0x00, // name
            0xFF, // data
        ]
    );
}

#[test]
fn define_font_name() {
    // The body is the character ID of the font, the null-terminated name and
    // the null-terminated copyright notice.
    assert_eq!(
        compile_tags!(r#"DefineFontName(font: 0x1234, name: "ab", copyright: "c")"#),
        [
            0x07, 0x16, // header: code 88, length 7
            0x34, 0x12, // font
            b'a', b'b', 0x00, // name
            b'c', 0x00, // copyright
        ]
    );
    // The copyright notice defaults to an empty string, which is still
    // written.
    assert_eq!(
        compile_tags!(r#"DefineFontName(font: 1, name: "a")"#),
        [0x05, 0x16, 0x01, 0x00, b'a', 0x00, 0x00]
    );
}

#[test]
fn start_sound_2() {
    assert_eq!(
        compile_tags!(r#"StartSound2(class_name: "ab", sound_info: (in_point: 0x01020304))"#),
        [
            0x48, 0x16, // header: code 89, length 8
            b'a', b'b', 0x00, // class name
            0x01, // flags: in point
            0x04, 0x03, 0x02, 0x01, // in point
        ]
    );
    assert_eq!(
        compile_tags!(r#"StartSound2(class_name: "a")"#),
        [
            0x43, 0x16, // header: code 89, length 3
            b'a', 0x00, // class name
            0x00, // flags
        ]
    );
}

#[test]
fn start_sound_2_errors() {
    assert_err!(
        tag_err!(r#"StartSound2(class_name: "a", sound_info: (loop_count: 0))"#),
        "tag #1: sound_info: loop_count: 0 has to be larger than 1"
    );
}

#[test]
fn enable_telemetry() {
    let hash = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
    let mut expected = vec![
        0x62, 0x17, // header: code 93, length 34
        0x00, 0x00, // reserved
    ];
    expected.extend(0..32); // password hash
    assert_eq!(
        compile_tags!(format!(
            r#"EnableTelemetry(password_hash: InlineBytes("{hash}"))"#
        )),
        expected
    );
    assert_eq!(
        compile_tags!("EnableTelemetry()"),
        [
            0x42, 0x17, // header: code 93, length 2
            0x00, 0x00, // reserved
        ]
    );
    // The hash is written as is, whatever its length.
    assert_eq!(
        compile_tags!(r#"EnableTelemetry(password_hash: InlineBytes("01 02 03"))"#),
        [
            0x45, 0x17, // header: code 93, length 5
            0x00, 0x00, // reserved
            0x01, 0x02, 0x03, // password hash
        ]
    );
}

#[test]
fn rascal_syntax() {
    let parse = |data: &str| -> Result<Data, String> {
        let swf = Compiler::new()
            .parse(&format!("Swf(version: 10, tags: [DoAction({data})])"))
            .map_err(|e| format!("{e:#}"))?;
        match swf.tags.into_iter().next() {
            Some(Tag::DoAction(data)) => Ok(data),
            tag => panic!("unexpected tag {tag:?}"),
        }
    };
    let rascal = |script| Ok(Data::Rascal(script));
    let inline = |text: &str| Rascal {
        source: ScriptSource::Inline(text.to_owned()),
        swf_version: None,
        fold_constants: true,
        promote_variables_to_registers: true,
    };
    let file = |path: &str| Rascal {
        source: ScriptSource::File(path.to_owned()),
        swf_version: None,
        fold_constants: true,
        promote_variables_to_registers: true,
    };

    assert_eq!(parse(r#"Rascal("trace(1);")"#), rascal(inline("trace(1);")));
    assert_eq!(
        parse(r##"Rascal(r#"trace("a");"#)"##),
        rascal(inline(r#"trace("a");"#))
    );
    assert_eq!(
        parse(r#"Rascal(source: "trace(1);")"#),
        rascal(inline("trace(1);"))
    );
    // The struct can also be written in its own parentheses.
    assert_eq!(
        parse(r#"Rascal((source: "trace(1);"))"#),
        rascal(inline("trace(1);"))
    );
    assert_eq!(parse(r#"Rascal(file: "a.as")"#), rascal(file("a.as")));
    assert_eq!(
        parse(r#"Rascal(source: "trace(1);", swf_version: 6)"#),
        rascal(Rascal {
            swf_version: Some(6),
            ..inline("trace(1);")
        })
    );
    assert_eq!(
        parse(r#"Rascal(swf_version: 6, file: "a.as")"#),
        rascal(Rascal {
            swf_version: Some(6),
            ..file("a.as")
        })
    );
    assert_eq!(
        parse(r#"Rascal(file: "a.as", fold_constants: false)"#),
        rascal(Rascal {
            fold_constants: false,
            ..file("a.as")
        })
    );
    assert_eq!(
        parse(r#"Rascal(file: "a.as", fold_constants: true)"#),
        rascal(file("a.as"))
    );
    assert_eq!(
        parse(r#"Rascal(file: "a.as", promote_variables_to_registers: false)"#),
        rascal(Rascal {
            promote_variables_to_registers: false,
            ..file("a.as")
        })
    );

    let parse_err = |data| parse(data).unwrap_err();
    assert_err!(
        parse_err("Rascal(source: \"a\", file: \"b\")"),
        "found both"
    );
    assert_err!(
        parse_err("Rascal(source: None)"),
        "expected `source` or `file`"
    );
    assert_err!(
        parse_err("Rascal(swf_version: 6)"),
        "expected `source` or `file`"
    );
    assert_err!(
        parse_err("Rascal(source: \"\", swf_version: 256)"),
        "Integer is out of bounds"
    );
    assert_err!(parse_err("Rascal(1)"), "Expected a script or a struct");
    assert_err!(parse_err("Rascal()"), "Expected a script or a struct");
    assert_err!(
        parse_err("Rascal(script: \"a\")"),
        "Unexpected field named `script` in `Rascal`, expected one of `source`, `file`, \
        `swf_version`, `fold_constants`, or `promote_variables_to_registers`"
    );
}

/// Provides the given files, with their contents as text.
#[cfg(any(feature = "rascal", feature = "asc"))]
struct TextFiles(&'static [(&'static str, &'static str)]);

#[cfg(any(feature = "rascal", feature = "asc"))]
impl FileProvider for TextFiles {
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        let (_, contents) = self
            .0
            .iter()
            .find(|(name, _)| *name == path)
            .ok_or_else(|| anyhow::anyhow!("no file named {path}"))?;
        Ok(contents.as_bytes().to_vec())
    }
}

#[cfg(feature = "rascal")]
mod rascal {
    use super::*;

    #[test]
    fn script() {
        // A constant pool with "hello", a push of the constant, Trace and End.
        let hello = [
            [0x12, 0x03, 0x88, 0x08, 0x00, 0x01, 0x00].as_slice(),
            b"hello\0",
            &[0x96, 0x02, 0x00, 0x08, 0x00, 0x26, 0x00],
        ]
        .concat();
        assert_eq!(
            compile_tags!(r##"DoAction(Rascal(r#"trace("hello");"#))"##),
            hello
        );
        assert_eq!(
            compile_tags!(r##"DoAction(Rascal(source: r#"trace("hello");"#))"##),
            hello
        );
        // A script without code compiles to no bytecode, not even End.
        assert_eq!(compile_tags!(r#"DoAction(Rascal(""))"#), [0x00, 0x03]);
        assert_eq!(
            compile_tags!(r#"DoAction(Rascal("// nothing"))"#),
            [0x00, 0x03]
        );
        // The bytecode can be used as any other data.
        assert_eq!(
            compile_tags!(r#"DefineBinaryData(id: 1, data: Rascal(""))"#),
            [0xC6, 0x15, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]
        );
        // Init actions are the same bytecode as frame actions.
        assert_eq!(
            compile_tags!(r##"DoInitAction(sprite: 1, actions: Rascal(r#"trace("hello");"#))"##),
            [
                [0xD4, 0x0E].as_slice(),         // code 59, length 20
                &[0x01, 0x00],                   // sprite
                &[0x88, 0x08, 0x00, 0x01, 0x00], // ConstantPool with
                b"hello\0",                      // "hello"
                &[0x96, 0x02, 0x00, 0x08, 0x00], // Push the constant
                &[0x26],                         // Trace
                &[0x00],                         // End
            ]
            .concat()
        );
    }

    #[test]
    fn pcode() {
        // An empty constant pool, a push of "hello", Trace and End.
        assert_eq!(
            compile_tags!(
                r##"DoAction(Rascal(r#"
                    @PCode {
                        Push "hello"
                        Trace
                    }
                "#))"##
            ),
            [
                [0x11, 0x03, 0x88, 0x02, 0x00, 0x00, 0x00].as_slice(),
                &[0x96, 0x07, 0x00, 0x00],
                b"hello\0",
                &[0x26, 0x00]
            ]
            .concat()
        );
    }

    #[test]
    fn swf_version() {
        // Functions are defined with DefineFunction2 (0x8E) from SWF 7, and with
        // DefineFunction (0x9B) before.
        let compile = |version, options| {
            compile_str(
                &format!(
                    r#"Swf(version: {version}, tags: [
                        DoAction(Rascal(source: "function f(a) {{ trace(a); }}"{options})),
                    ])"#
                ),
                &NoFiles,
            )
            .unwrap()
        };
        let swf6 = compile(6, "");
        let swf7 = compile(7, "");
        assert!(swf6.contains(&0x9B) && !swf6.contains(&0x8E));
        assert!(swf7.contains(&0x8E) && !swf7.contains(&0x9B));
        // The version can be overridden, which changes only the bytecode.
        let swf6_as_7 = compile(6, ", swf_version: 7");
        let swf7_as_6 = compile(7, ", swf_version: 6");
        assert!(swf6_as_7.contains(&0x8E) && !swf6_as_7.contains(&0x9B));
        assert!(swf7_as_6.contains(&0x9B) && !swf7_as_6.contains(&0x8E));
        assert_eq!(swf6_as_7[3], 6);
        assert_eq!(swf7_as_6[3], 7);
    }

    #[test]
    fn fold_constants() {
        // An empty constant pool, a push of the integer 3 and Trace.
        assert_eq!(
            compile_tags!(r#"DoAction(Rascal("trace(1 + 2);"))"#),
            [
                0x0F, 0x03, 0x88, 0x02, 0x00, 0x00, 0x00, 0x96, 0x05, 0x00, 0x07, 0x03, 0x00, 0x00,
                0x00, 0x26, 0x00
            ]
        );
        // A push of the integers 1 and 2, Add2 and Trace.
        assert_eq!(
            compile_tags!(r#"DoAction(Rascal(source: "trace(1 + 2);", fold_constants: false))"#),
            [
                0x15, 0x03, 0x88, 0x02, 0x00, 0x00, 0x00, 0x96, 0x0A, 0x00, 0x07, 0x01, 0x00, 0x00,
                0x00, 0x07, 0x02, 0x00, 0x00, 0x00, 0x47, 0x26, 0x00
            ]
        );
    }

    #[test]
    fn promote_variables_to_registers() {
        // A local variable is stored with StoreRegister (0x87) when it is
        // promoted to a register, and with DefineLocal (0x3C) otherwise.
        let promoted =
            compile_tags!(r#"DoAction(Rascal("function f() { var x = 1; trace(x); }"))"#);
        let not_promoted = compile_tags!(
            r#"DoAction(Rascal(
                source: "function f() { var x = 1; trace(x); }",
                promote_variables_to_registers: false,
            ))"#
        );
        assert!(promoted.contains(&0x87) && !promoted.contains(&0x3C));
        assert!(not_promoted.contains(&0x3C) && !not_promoted.contains(&0x87));

        // Before SWF 7, there are no registers to promote to.
        let compile = |options| {
            compile_str(
                &format!(
                    r#"Swf(version: 6, tags: [
                        DoAction(Rascal(source: "function f() {{ var x = 1; trace(x); }}"{options})),
                    ])"#
                ),
                &NoFiles,
            )
            .unwrap()
        };
        assert_eq!(
            compile(""),
            compile(", promote_variables_to_registers: false")
        );
    }

    #[test]
    fn includes() {
        let files = TextFiles(&[("a/b.as", r#"trace("hello");"#)]);
        assert_eq!(
            compile_tags!(r##"DoAction(Rascal(r#"#include "a/b.as""#))"##, &files),
            compile_tags!(r##"DoAction(Rascal(r#"trace("hello");"#))"##)
        );
        // Errors of the provider are kept.
        assert_err!(
            compile_err!(
                r##"Swf(version: 10, tags: [DoAction(Rascal(r#"#include "c.as""#))])"##,
                &files
            ),
            "Could not load file 'c.as': no file named c.as"
        );
        assert_err!(
            tag_err!(r##"DoAction(Rascal(r#"#include "c.as""#))"##),
            "Could not load file 'c.as': files are not available"
        );
    }

    #[test]
    fn file() {
        let files = TextFiles(&[
            ("a/b.as", r#"trace("hello");"#),
            // Included files are relative to the swfasm source, not to the
            // file that includes them.
            ("a/c.as", r#"#include "a/b.as""#),
            ("d.as", "class Foo {}"),
        ]);
        let inline = compile_tags!(r##"DoAction(Rascal(r#"trace("hello");"#))"##);
        assert_eq!(
            compile_tags!(r#"DoAction(Rascal(file: "a/b.as"))"#, &files),
            inline
        );
        assert_eq!(
            compile_tags!(r#"DoAction(Rascal(file: "a/c.as"))"#, &files),
            inline
        );
        // Errors point to the file.
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAction(Rascal(file: "d.as"))])"#,
                &files
            ),
            "failed to compile the ActionScript: error: Compile error\n  ╭▸ d.as:1:1"
        );
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAction(Rascal(file: "e.as"))])"#,
                &files
            ),
            "failed to compile the ActionScript: error: no file named e.as\n ─▸ e.as"
        );
    }

    #[test]
    fn errors() {
        assert_err!(
            tag_err!(r#"DoAction(Rascal("trace("))"#),
            "tag #1: failed to compile the ActionScript: error: Compile error"
        );
        assert_err!(
            tag_err!(r#"DoAction(Rascal("trace(\n1 2)"))"#),
            "╭▸ <inline>:2:3"
        );
        // Classes are loaded from files, and compiled into separate tags.
        let files = TextFiles(&[("Foo.as", "class Foo {}"), ("a/Bar.as", "class a.Bar {}")]);
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAction(Rascal("var foo = new Foo();"))])"#,
                &files
            ),
            "classes and interfaces are not supported"
        );
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAction(Rascal("import a.Bar; var bar: Bar;"))])"#,
                &files
            ),
            "classes and interfaces are not supported"
        );
        assert_err!(
            tag_err!(r#"DoAction(Rascal("class Foo {}"))"#),
            "Classes may only be defined in external ActionScript 2.0 class scripts"
        );
    }
}

#[cfg(not(feature = "rascal"))]
#[test]
fn rascal_not_available() {
    for data in [r#"Rascal("")"#, r#"Rascal(file: "a.as")"#] {
        let source = format!("Swf(version: 10, tags: [DoAction({data})])");
        // Sources that use Rascal are parsed, but fail to compile.
        Compiler::new().parse(&source).unwrap();
        assert_err!(compile_err!(source), "Rascal is not available");
    }
}

#[test]
fn asc_syntax() {
    let parse = |data: &str| -> Result<Data, String> {
        let swf = Compiler::new()
            .parse(&format!("Swf(version: 10, tags: [DoAbc({data})])"))
            .map_err(|e| format!("{e:#}"))?;
        match swf.tags.into_iter().next() {
            Some(Tag::DoAbc(data)) => Ok(data),
            tag => panic!("unexpected tag {tag:?}"),
        }
    };
    let asc = |script| Ok(Data::Asc(script));
    let inline = |text: &str| Asc {
        source: ScriptSource::Inline(text.to_owned()),
        scripts: vec![],
        optimize: true,
        debug: false,
    };
    let file = |path: &str| Asc {
        source: ScriptSource::File(path.to_owned()),
        scripts: vec![],
        optimize: true,
        debug: false,
    };

    assert_eq!(parse(r#"Asc("trace(1);")"#), asc(inline("trace(1);")));
    assert_eq!(
        parse(r#"Asc(source: "trace(1);")"#),
        asc(inline("trace(1);"))
    );
    assert_eq!(parse(r#"Asc(file: "a.as")"#), asc(file("a.as")));
    assert_eq!(
        parse(r#"Asc(file: "a.as", scripts: ["b.as", "c/d.as"])"#),
        asc(Asc {
            scripts: vec!["b.as".to_owned(), "c/d.as".to_owned()],
            ..file("a.as")
        })
    );
    assert_eq!(
        parse(r#"Asc(source: "", optimize: false, debug: true)"#),
        asc(Asc {
            optimize: false,
            debug: true,
            ..inline("")
        })
    );
    assert_eq!(
        parse(r#"Asc(source: "", optimize: true, debug: false)"#),
        asc(inline(""))
    );

    let parse_err = |data| parse(data).unwrap_err();
    assert_err!(parse_err("Asc(source: \"a\", file: \"b\")"), "found both");
    assert_err!(
        parse_err("Asc(scripts: [\"a.as\"])"),
        "expected `source` or `file`"
    );
    assert_err!(parse_err("Asc(1)"), "Expected a script or a struct");
    assert_err!(
        parse_err("Asc(script: \"a\")"),
        "Unexpected field named `script` in `Asc`, expected one of `source`, `file`, \
        `scripts`, `optimize`, or `debug`"
    );
}

#[cfg(feature = "asc")]
mod asc {
    use super::*;

    #[test]
    fn script() {
        assert_eq!(
            compile_tags!(r#"DoAbc(Asc(""))"#),
            [
                [0x22, 0x12].as_slice(),               // code 72, length 34
                &[0x10, 0x00, 0x2E, 0x00],             // minor version 16, major version 46
                &[0x00, 0x00, 0x00],                   // no ints, uints and doubles
                &[0x02, 0x00],                         // the string ""
                &[0x00, 0x00, 0x00],                   // no namespaces, sets and multinames
                &[0x01, 0x00, 0x00, 0x01, 0x00],       // a method named ""
                &[0x00, 0x00],                         // no metadata and classes
                &[0x01, 0x00, 0x00],                   // a script with the method as initializer
                &[0x01, 0x00, 0x01, 0x01, 0x01, 0x02], // the body of the method
                &[0x03, 0xD0, 0x30, 0x47],             // GetLocal0, PushScope, ReturnVoid
                &[0x00, 0x00],                         // no exceptions and traits
            ]
            .concat()
        );
        let hello = compile_tags!(r##"DoAbc(Asc(r#"trace("hello");"#))"##);
        assert_eq!(
            compile_tags!(r##"DoAbc(Asc(source: r#"trace("hello");"#))"##),
            hello
        );
        // The ABC file can be used as any other data.
        assert_eq!(
            compile_tags!(r#"DefineBinaryData(id: 1, data: Asc(""))"#)[8..],
            compile_tags!(r#"DoAbc(Asc(""))"#)[2..]
        );
    }

    #[test]
    fn file() {
        // asc writes the name of the file into the ABC file, so the files have
        // the name of the inline script.
        let files = TextFiles(&[
            ("inline", r#"trace("hello");"#),
            ("a/inline", r#"trace("hello");"#),
            ("./a/inline", r#"trace("hello");"#),
            ("b.as", r#"trace("hello");"#),
        ]);
        let inline = compile_tags!(r##"DoAbc(Asc(r#"trace("hello");"#))"##);
        assert_eq!(
            compile_tags!(r#"DoAbc(Asc(file: "inline"))"#, &files),
            inline
        );
        assert_eq!(
            compile_tags!(r#"DoAbc(Asc(file: "a/inline"))"#, &files),
            inline
        );
        assert_eq!(
            compile_tags!(r#"DoAbc(Asc(file: "./a/inline"))"#, &files),
            inline
        );
        assert_ne!(compile_tags!(r#"DoAbc(Asc(file: "b.as"))"#, &files), inline);
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAbc(Asc(file: "d.as"))])"#,
                &files
            ),
            "failed to compile the ActionScript: failed to read file \"d.as\": no file named d.as"
        );
    }

    #[test]
    fn scripts() {
        let files = TextFiles(&[
            (
                "Main.as",
                "package { import pkg.Other; public class Main { new Other(); } }",
            ),
            ("pkg/Other.as", "package pkg { public class Other {} }"),
        ]);
        let main = compile_tags!(r#"DoAbc(Asc(file: "Main.as"))"#, &files);
        let with_other = compile_tags!(
            r#"DoAbc(Asc(file: "Main.as", scripts: ["pkg/Other.as"]))"#,
            &files
        );
        assert_ne!(main, with_other);
        // The main script is compiled once, even if it is listed too, with any
        // spelling of its path.
        for main in ["Main.as", "./Main.as"] {
            assert_eq!(
                compile_tags!(
                    format!(r#"DoAbc(Asc(file: "Main.as", scripts: ["{main}", "pkg/Other.as"]))"#),
                    &files
                ),
                with_other
            );
        }
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAbc(Asc(file: "Main.as", scripts: ["e.as"]))])"#,
                &files
            ),
            "failed to read file \"e.as\": no file named e.as"
        );
    }

    #[test]
    fn options() {
        let script = r#"source: "var a = 1; var b = a; trace(b);""#;
        let compile = |options: &str| compile_tags!(format!("DoAbc(Asc({script}{options}))"));
        let default = compile("");
        assert_eq!(compile(", optimize: true, debug: false"), default);
        // The optimizer of asc doesn't change small scripts like this one, so
        // this only checks that asc accepts the option.
        assert_eq!(compile(", optimize: false"), default);
        assert_ne!(compile(", debug: true"), default);
    }

    #[test]
    fn errors() {
        assert_err!(
            tag_err!(r#"DoAbc(Asc("trace("))"#),
            "tag #1: failed to compile the ActionScript: asc failed: [Compiler] Error #1084"
        );
        assert_err!(tag_err!(r#"DoAbc(Asc("trace("))"#), "inline, Ln 2, Col 1");
        // Files are copied into a temporary directory, so their paths must stay
        // inside it.
        for path in ["../a.as", "/a.as", "a/../../b.as"] {
            assert_err!(
                compile_err!(
                    format!(r#"Swf(version: 10, tags: [DoAbc(Asc(file: "{path}"))])"#),
                    &PathAsContents
                ),
                format!("the path \"{path}\" must be relative and must not contain `..`")
            );
        }
        assert_err!(
            compile_err!(
                r#"Swf(version: 10, tags: [DoAbc(Asc(file: "."))])"#,
                &PathAsContents
            ),
            "the path \".\" does not name a file"
        );
        for path in ["inline", "./inline"] {
            assert_err!(
                tag_err!(format!(r#"DoAbc(Asc(source: "", scripts: ["{path}"]))"#)),
                format!("\"{path}\" is the path of the inline script")
            );
        }
    }
}

#[cfg(not(feature = "asc"))]
#[test]
fn asc_not_available() {
    for data in [r#"Asc("")"#, r#"Asc(file: "a.as")"#] {
        let source = format!("Swf(version: 10, tags: [DoAbc({data})])");
        // Sources that use asc are parsed, but fail to compile.
        Compiler::new().parse(&source).unwrap();
        assert_err!(compile_err!(source), "asc is not available");
    }
}
