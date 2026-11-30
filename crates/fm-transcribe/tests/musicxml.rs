//! The fixtures in `tests/fixtures` hold every feature of the format between them. They must
//! compile; and with `MUSICXML_XSD` naming a folder that holds the MusicXML 4.0 schema
//! (`tools/validate/README.md` says where to get it), what they compile to must be valid by
//! the schema (`tools/validate/xsdcheck.py`) and pass the structural check
//! (`tools/validate/check.py`). Without it the checks are skipped, so `cargo test` needs
//! neither Python nor the schema. `PYTHON` names the interpreter (default `python`).

use std::path::{Path, PathBuf};
use std::process::Command;

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("tests/fixtures")
        .map(|e| e.expect("a fixture").path())
        .filter(|p| p.extension().is_some_and(|x| x == "fmn"))
        .collect();
    files.sort();
    files
}

#[test]
fn the_fixtures_compile_to_valid_musicxml() {
    let files = fixtures();
    assert!(files.len() >= 3);
    let compiled: Vec<(PathBuf, String)> = files
        .iter()
        .map(|f| {
            let text = std::fs::read_to_string(f).expect("a fixture");
            let c = fm_transcribe::compile(&text).unwrap_or_else(|e| panic!("{f:?}: {e:#}"));
            assert!(c.warnings.is_empty(), "{f:?}: {:?}", c.warnings);
            (f.clone(), c.musicxml)
        })
        .collect();
    let Some(xsd) = std::env::var_os("MUSICXML_XSD") else {
        return;
    };
    let out = std::env::temp_dir().join(format!("fm-transcribe-musicxml-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("a folder for the MusicXML");
    let mut written = Vec::new();
    for (f, musicxml) in &compiled {
        let name = f.file_stem().expect("a name");
        let to = out.join(name).with_extension("musicxml");
        std::fs::write(&to, musicxml).expect("writing the MusicXML");
        // (the structural check reads which bars are short or free from the .fmn beside it)
        std::fs::copy(f, out.join(name).with_extension("fmn")).expect("copying the fixture");
        written.push(to);
    }
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/validate");
    let python = std::env::var("PYTHON").unwrap_or_else(|_| "python".into());
    let run = |args: &mut Command, what: &str| {
        let got = args
            .output()
            .unwrap_or_else(|e| panic!("running {python}: {e}"));
        assert!(
            got.status.success(),
            "{what}:\n{}{}",
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&got.stderr)
        );
    };
    run(
        Command::new(&python)
            .arg(tools.join("xsdcheck.py"))
            .arg(&xsd)
            .args(&written),
        "not valid by the MusicXML 4.0 schema",
    );
    run(
        Command::new(&python)
            .arg(tools.join("check.py"))
            .arg(&out)
            .arg("--fmn"),
        "the structural check",
    );
    let _ = std::fs::remove_dir_all(&out);
}
