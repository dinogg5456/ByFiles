//! Limits that would need gigabytes to reach through the public API.
use super::stage::Limits;
use super::*;
use byfiles_core::{ConvertOptions, format_by_id};
use std::io::Write;
use std::path::Path;

fn job(input: &Path, from: &str, to: &str, out: &Path) -> ConvertJob {
    let id = |f| format_by_id(f).unwrap().id;
    ConvertJob {
        input: input.into(),
        from: id(from),
        to: id(to),
        output_dir: out.into(),
        options: ConvertOptions::default(),
    }
}

fn tar_with(files: &[(&str, usize)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, size) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(*size as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, name, std::io::repeat(0).take(*size as u64)).unwrap();
    }
    tar.into_inner().unwrap()
}

use std::io::Read;

#[test]
fn bombs_are_stopped_and_leave_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("bomba.tar.gz");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), Default::default());
    gz.write_all(&tar_with(&[("a", 5 << 20)])).unwrap();
    fs::write(&input, gz.finish().unwrap()).unwrap();
    let out = dir.path().join("salida");
    let limited = |limits| convert(&job(&input, "targz", "folder", &out), &JobCtx::silent(), limits);

    let ratio = Limits { ratio: 100, ratio_floor: 1 << 20, ..Default::default() };
    assert!(matches!(limited(ratio), Err(ConvertError::InvalidInput(m)) if m.contains("suspicious")));
    let total = Limits { total: 1 << 20, ..Default::default() };
    assert!(limited(total).is_err());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    assert!(limited(Limits::default()).is_ok());
}

#[test]
fn too_many_entries() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("muchos.tar");
    fs::write(&input, tar_with(&[("a", 1), ("b", 1), ("c", 1)])).unwrap();
    let limits = Limits { entries: 2, ..Default::default() };
    let out = dir.path().join("salida");
    assert!(convert(&job(&input, "tar", "zip", &out), &JobCtx::silent(), limits).is_err());
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn declared_sizes_are_checked_before_unpacking() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("a.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&input).unwrap());
    zip.start_file("a", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::copy(&mut std::io::repeat(0).take(3 << 20), &mut zip).unwrap();
    zip.finish().unwrap();
    let limits = Limits { total: 1 << 20, ..Default::default() };
    let result = convert(&job(&input, "zip", "7z", &dir.path().join("s")), &JobCtx::silent(), limits);
    assert!(matches!(result, Err(ConvertError::InvalidInput(_))));
}
