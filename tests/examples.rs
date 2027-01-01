//! Checks that the examples compile into the SWFs stored next to them.

use libtest_mimic::{Arguments, Failed, Trial};
use std::path::{Path, PathBuf};
use swfasm::Compiler;
use swfasm::asc::{AscConfig, AscFile};
use swfasm::files::Directory;
use swfasm::source::ron_extentions;
use walkdir::WalkDir;

fn main() {
    let args = Arguments::from_args();
    let examples_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let trials = WalkDir::new(&examples_dir)
        .sort_by_file_name()
        .into_iter()
        .map(|entry| entry.expect("failed to read the examples directory"))
        .filter(|entry| entry.file_type().is_file())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "swfasm"))
        .map(|entry| {
            let path = entry.into_path();
            let name = path
                .strip_prefix(&examples_dir)
                .unwrap()
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            Trial::test(name, move || run_test(&path))
        })
        .collect();
    libtest_mimic::run(&args, trials).exit()
}

fn check_serializaion_round_trip(source: &String) -> Result<(), Failed> {
    let swf = Compiler::new()
        .parse(source)
        .map_err(|e| format!("{e:#}"))?;
    let serialized_source = ron::Options::default()
        .with_default_extension(ron_extentions())
        .to_string(&swf)?;
    let deserialized_swf = Compiler::new()
        .parse(&serialized_source)
        .map_err(|e| format!("{e:#}"))?;
    if deserialized_swf != swf {
        return Err(format!(
            "the serialized source ({}) deserialize to the wrong SWF {:?}",
            serialized_source, deserialized_swf
        )
        .into());
    } else {
        return Ok(());
    }
}

fn run_test(source_path: &Path) -> Result<(), Failed> {
    let expected_path = source_path.with_extension("swf");
    let regenerate = || {
        format!(
            "regenerate it with `cargo run -p swfasm-cli -- {}`",
            relative_to_workspace(source_path).display()
        )
    };

    let source = std::fs::read_to_string(source_path)?;
    check_serializaion_round_trip(&source)?;

    let files = Directory::new(source_path.parent().unwrap());
    let asc_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/asc");
    let asc = AscConfig {
        jar: AscFile::Path(asc_dir.join("asc.jar")),
        playerglobal: AscFile::Path(asc_dir.join("playerglobal.abc")),
    };
    let actual = Compiler::new()
        .with_files(&files)
        .with_asc(asc)
        .compile_str(&source)
        .map_err(|e| format!("{e:#}"))?;
    let expected = std::fs::read(&expected_path).map_err(|e| {
        format!(
            "failed to read {}: {e}, {}",
            relative_to_workspace(&expected_path).display(),
            regenerate()
        )
    })?;

    check_same(&actual, &expected, &expected_path)
}

fn check_same(actual: &[u8], expected: &[u8], expected_path: &Path) -> Result<(), Failed> {
    if actual != expected {
        let offset = actual
            .iter()
            .zip(expected)
            .position(|(a, b)| a != b)
            .unwrap_or(actual.len().min(expected.len()));
        return Err(format!(
            "the compiled SWF ({} bytes) differs from {} ({} bytes), starting at offset {offset}",
            actual.len(),
            relative_to_workspace(expected_path).display(),
            expected.len()
        )
        .into());
    }
    Ok(())
}

fn relative_to_workspace(path: &Path) -> PathBuf {
    let workspace_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    path.strip_prefix(workspace_dir)
        .unwrap_or(path)
        .to_path_buf()
}
