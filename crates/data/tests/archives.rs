mod common;

use byfiles_core::{ConvertError, ConvertOptions, JobCtx};
use common::{Bench, password};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DATE: u64 = 1_700_000_000;

fn date() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(DATE)
}

fn big() -> Vec<u8> {
    (0..300_000u32).flat_map(|i| (i.wrapping_mul(2_654_435_761)).to_le_bytes()).collect()
}

/// Path -> content, None for folders.
type Tree = BTreeMap<String, Option<Vec<u8>>>;

fn sample() -> Tree {
    BTreeMap::from([
        ("informe añejo.txt".into(), Some("¡Hola, señor!".into())),
        ("carpeta/vacía".into(), None),
        ("carpeta/sub/datos.bin".into(), Some(big())),
        ("carpeta/vacío.txt".into(), Some(vec![])),
    ])
}

fn tar_bytes(tree: &Tree) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for (name, data) in tree {
        let mut header = tar::Header::new_gnu();
        header.set_mtime(DATE);
        header.set_mode(0o640);
        header.set_entry_type(if data.is_some() { tar::EntryType::Regular } else { tar::EntryType::Directory });
        header.set_size(data.as_ref().map_or(0, |d| d.len() as u64));
        tar.append_data(&mut header, name, data.as_deref().unwrap_or_default()).unwrap();
    }
    tar.into_inner().unwrap()
}

/// Reads the folder a conversion made, skipping parents that only exist because of their content.
fn folder_tree(root: &Path) -> Tree {
    fn walk(root: &Path, dir: &Path, out: &mut Tree) {
        let mut empty = true;
        for entry in fs::read_dir(dir).unwrap().flatten() {
            empty = false;
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() { walk(root, &path, out) } else { drop(out.insert(name, Some(fs::read(&path).unwrap()))) }
        }
        if empty && dir != root {
            out.insert(dir.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), None);
        }
    }
    let mut out = Tree::new();
    walk(root, root, &mut out);
    out
}

fn assert_date(path: &Path) {
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    assert_eq!(modified, date(), "{}", path.display());
}

#[test]
fn every_route_keeps_content_dates_and_empty_folders() {
    let bench = Bench::new();
    let tar = bench.put("Copia ñ.tar", tar_bytes(&sample()));
    let mut sources = vec![tar.clone()];
    for to in ["zip", "7z", "targz"] {
        sources.push(bench.run(&tar, to).remove(0));
    }
    // From another source, so that writing a tar is tested too.
    sources.push(bench.run(&sources[1], "tar").remove(0));
    for source in &sources {
        for to in ["zip", "7z", "tar", "targz", "folder"] {
            if byfiles_core::detect_format(source).unwrap().id == to {
                continue;
            }
            let made = bench.run(source, to).remove(0);
            let folder = if to == "folder" { made } else { bench.run(&made, "folder").remove(0) };
            assert_eq!(folder_tree(&folder), sample(), "{} -> {to}", source.display());
            assert_date(&folder.join("informe añejo.txt"));
            assert_date(&folder.join("carpeta/vacío.txt"));
            assert_date(&folder.join("carpeta/vacía"));
        }
    }
}

#[test]
fn unix_permissions_go_from_tar_to_zip() {
    let bench = Bench::new();
    let tar = bench.put("a.tar", tar_bytes(&sample()));
    let mut zip = zip::ZipArchive::new(File::open(&bench.run(&tar, "zip")[0]).unwrap()).unwrap();
    assert_eq!(zip.by_name("informe añejo.txt").unwrap().unix_mode().unwrap() & 0o777, 0o640);
}

fn raw_tar(name: &str, kind: tar::EntryType, link: &str, data: &[u8]) -> Vec<u8> {
    let mut header = tar::Header::new_old();
    header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
    header.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
    header.set_entry_type(kind);
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    let mut out = header.as_bytes().to_vec();
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}

fn raw_zip(name: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"malo").unwrap();
    zip.finish().unwrap().into_inner()
}

fn raw_7z(name: &str) -> Vec<u8> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
    writer.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(&b"malo"[..])).unwrap();
    writer.finish().unwrap().into_inner()
}

const EVIL: [&str; 10] = [
    "../fuera.txt",
    "a/../../fuera.txt",
    "..\\fuera.txt",
    "/fuera.txt",
    "C:\\fuera.txt",
    "C:fuera.txt",
    "a.txt:oculto",
    "NUL",
    "a/com1.txt",
    ".. /fuera.txt",
];

#[test]
fn malicious_names_are_refused_in_every_format() {
    let bench = Bench::new();
    for (i, name) in EVIL.iter().enumerate() {
        let files = [
            bench.put(&format!("{i}.tar"), raw_tar(name, tar::EntryType::Regular, "", b"malo")),
            bench.put(&format!("{i}.zip"), raw_zip(name)),
            bench.put(&format!("{i}.7z"), raw_7z(name)),
        ];
        for file in files {
            for to in ["folder", "targz"] {
                let error = bench.fail(&file, to);
                assert!(matches!(error, ConvertError::InvalidInput(_)), "{name} in {}: {error}", file.display());
            }
        }
    }
    assert!(!bench.path("fuera.txt").exists());
}

#[test]
fn links_become_copies_only_when_they_stay_inside() {
    let bench = Bench::new();
    let file = || raw_tar("d/a.txt", tar::EntryType::Regular, "", b"hola");
    for (kind, target) in [
        (tar::EntryType::Symlink, "../../fuera"),
        (tar::EntryType::Symlink, "/etc/passwd"),
        (tar::EntryType::Symlink, "C:\\Windows\\win.ini"),
        (tar::EntryType::Link, "../fuera"),
        (tar::EntryType::Symlink, "no existe"),
        (tar::EntryType::Symlink, "."),
    ] {
        let evil = bench.put("e.tar", [file(), raw_tar("d/l", kind, target, b"")].concat());
        for to in ["folder", "zip"] {
            assert!(matches!(bench.fail(&evil, to), ConvertError::InvalidInput(_)), "{target}");
        }
    }
    // Writing through a link that was unpacked first.
    let through = [
        file(),
        raw_tar("l", tar::EntryType::Symlink, "d/a.txt", b""),
        raw_tar("l/x", tar::EntryType::Regular, "", b"x"),
    ];
    bench.fail(&bench.put("t.tar", through.concat()), "folder");

    let good = [
        raw_tar("suave", tar::EntryType::Symlink, "d/a.txt", b""),
        file(),
        raw_tar("duro", tar::EntryType::Link, "d/a.txt", b""),
        raw_tar("carpeta", tar::EntryType::Symlink, "d", b""),
        raw_tar("x/cadena", tar::EntryType::Symlink, "../suave", b""),
    ];
    let folder = bench.run(&bench.put("bueno.tar", good.concat()), "folder").remove(0);
    let hola = || Some(b"hola".to_vec());
    let expected = ["carpeta/a.txt", "d/a.txt", "duro", "suave", "x/cadena"].map(|p| (p.to_string(), hola()));
    assert_eq!(folder_tree(&folder), BTreeMap::from(expected));

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.add_symlink("l", "../../fuera", zip::write::SimpleFileOptions::default()).unwrap();
    bench.fail(&bench.put("l.zip", zip.finish().unwrap().into_inner()), "folder");
}

#[test]
fn names_that_clash_on_windows_are_both_kept() {
    let bench = Bench::new();
    let tar = [("A.txt", "1"), ("a.txt", "2"), ("q?.txt", "3"), ("Dr./x", "4")]
        .map(|(n, d)| raw_tar(n, tar::EntryType::Regular, "", d.as_bytes()));
    let input = bench.put("c.tar", tar.concat());
    let folder = bench.run(&input, "folder").remove(0);
    let names: Vec<_> = folder_tree(&folder).into_keys().collect();
    assert_eq!(names, ["A.txt", "Dr_/x", "a (2).txt", "q_.txt"]);
    let zip = zip::ZipArchive::new(File::open(&bench.run(&input, "zip")[0]).unwrap()).unwrap();
    assert_eq!(
        zip.file_names().map(|n| n.unwrap().into_owned()).collect::<Vec<_>>(),
        ["A.txt", "a.txt", "q?.txt", "Dr./x"]
    );
}

#[test]
fn long_paths() {
    let bench = Bench::new();
    let name = format!("{}/fin.txt", vec!["carpeta bastante larga"; 20].join("/"));
    let tree = BTreeMap::from([(name, Some(b"x".to_vec()))]);
    let zip = bench.run(&bench.put("l.tar", tar_bytes(&tree)), "zip").remove(0);
    let folder = bench.run(&zip, "folder").remove(0);
    assert_eq!(folder_tree(&folder), tree);
}

#[test]
fn passwords() {
    let bench = Bench::new();
    let data = b"secreto".repeat(100);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "cláve");
    zip.start_file("s.txt", options).unwrap();
    zip.write_all(&data).unwrap();
    let zip = bench.put("p.zip", zip.finish().unwrap().into_inner());

    let mut files = vec![zip];
    for hide_names in [true, false] {
        let mut writer = sevenz_rust2::ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        let aes = sevenz_rust2::encoder_options::AesEncoderOptions::new("cláve".into());
        writer.set_content_methods(vec![aes.into(), sevenz_rust2::encoder_options::Lzma2Options::from_level(5).into()]);
        writer.set_encrypt_header(hide_names);
        writer.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file("s.txt"), Some(&data[..])).unwrap();
        files.push(bench.put(&format!("p{hide_names}.7z"), writer.finish().unwrap().into_inner()));
    }
    for file in files {
        assert!(matches!(bench.fail(&file, "tar"), ConvertError::Password), "{}", file.display());
        let wrong = bench.run_with(&file, "tar", password("otra"), &JobCtx::silent());
        assert!(matches!(wrong, Err(ConvertError::Password)), "{}: {wrong:?}", file.display());
        let folder = bench.run_with(&file, "folder", password("cláve"), &JobCtx::silent()).unwrap().remove(0);
        assert_eq!(fs::read(folder.join("s.txt")).unwrap(), data);
    }
}

#[test]
fn damaged_archives_fail_cleanly() {
    let bench = Bench::new();
    let tar = bench.put("bien.tar", tar_bytes(&sample()));
    for to in ["zip", "7z", "targz"] {
        let good = fs::read(&bench.run(&tar, to)[0]).unwrap();
        let ext = if to == "targz" { "tar.gz" } else { to };
        for cut in [1, 10, good.len() / 2, good.len() - 5] {
            let bad = bench.put(&format!("mal.{ext}"), &good[..cut]);
            assert!(matches!(bench.fail(&bad, "folder"), ConvertError::InvalidInput(_)), "{to} cut at {cut}");
        }
        let mut flipped = good.clone();
        flipped[good.len() / 2] ^= 0xFF;
        bench.fail(&bench.put(&format!("mal.{ext}"), flipped), "folder");
    }
    let cut = fs::read(&tar).unwrap();
    bench.fail(&bench.put("mal.tar", &cut[..100_000]), "zip");
    for name in ["x.zip", "x.7z", "x.tar", "x.tar.gz", "x.rar"] {
        bench.fail(
            &bench.put(name, "esto no es un archivo comprimido".repeat(50)),
            if name == "x.zip" { "tar" } else { "zip" },
        );
        bench.fail(&bench.put(name, ""), "folder");
    }
}

#[test]
fn cancelling_leaves_nothing() {
    let bench = Bench::new();
    let tar = bench.put("a.tar", tar_bytes(&sample()));
    let zip = bench.run(&tar, "zip").remove(0);
    let before = bench.count();
    for (input, to) in [(&tar, "7z"), (&tar, "targz"), (&tar, "zip"), (&zip, "folder"), (&zip, "tar")] {
        for stage in ["reading", "writing"] {
            let flag = Arc::new(AtomicBool::new(false));
            let trigger = flag.clone();
            let ctx = JobCtx::new(flag, move |fraction, now| {
                if now == stage && fraction > 0.01 {
                    trigger.store(true, Ordering::Relaxed);
                }
            });
            let result = bench.run_with(input, to, ConvertOptions::default(), &ctx);
            assert!(matches!(result, Err(ConvertError::Cancelled)), "{to} {stage}: {result:?}");
            assert_eq!(bench.count(), before);
        }
    }
}

#[test]
fn progress_never_goes_back() {
    let bench = Bench::new();
    let tar = bench.put("a.tar", tar_bytes(&sample()));
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    let ctx = JobCtx::new(Default::default(), move |f, s| sink.lock().unwrap().push((f, s.to_string())));
    bench.run_with(&tar, "zip", ConvertOptions::default(), &ctx).unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "{seen:?}");
    assert!(seen.len() > 10);
    assert_eq!(seen.last().unwrap().0, 1.0);
}

// RAR ---------------------------------------------------------------------------------------------
// No free program may create compressed RAR files, but the uncompressed RAR 4 container is simple
// enough to build here. The encrypted sample is from the test data of the `unrar` crate.

fn crc(data: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(data);
    crc.sum()
}

fn rar_block(body: &[u8]) -> Vec<u8> {
    [&(crc(body) as u16).to_le_bytes()[..], body].concat()
}

struct RarItem<'a> {
    name: &'a str,
    data: &'a [u8],
    dir: bool,
    symlink: bool,
}

fn rar(items: &[RarItem]) -> Vec<u8> {
    let mut out = b"Rar!\x1a\x07\x00".to_vec();
    out.extend(rar_block(&[0x73, 0, 0, 13, 0, 0, 0, 0, 0, 0, 0]));
    for item in items {
        let mut flags: u16 = 0x8000;
        if item.dir {
            flags |= 0xE0;
        }
        // A plain name, then a zero and the Unicode one: here, groups of four Latin-1 characters.
        let mut name: Vec<u8> = item.name.chars().map(|c| if c.is_ascii() { c as u8 } else { b'_' }).collect();
        if !item.name.is_ascii() {
            flags |= 0x200;
            name.extend([0, 0]);
            for group in item.name.chars().collect::<Vec<_>>().chunks(4) {
                name.push(0);
                name.extend(group.iter().map(|c| *c as u8));
            }
        }
        let size = 32 + name.len() as u16;
        let (host, mode): (u8, u32) = match (item.symlink, item.dir) {
            (true, _) => (3, 0o120777),
            (_, true) => (2, 0x10),
            _ => (2, 0x20),
        };
        let len = (item.data.len() as u32).to_le_bytes();
        // 2023-11-14 12:30:10 as an MS-DOS date.
        let dos: u32 = ((43 << 9 | 11 << 5 | 14) << 16) | (12 << 11 | 30 << 5 | 5);
        let body = [
            &[0x74][..],
            &flags.to_le_bytes(),
            &size.to_le_bytes(),
            &len,
            &len,
            &[host],
            &crc(item.data).to_le_bytes(),
            &dos.to_le_bytes(),
            &[20, 0x30],
            &(name.len() as u16).to_le_bytes(),
            &mode.to_le_bytes(),
            &name,
        ];
        out.extend(rar_block(&body.concat()));
        out.extend(item.data);
    }
    out.extend(rar_block(&[0x7b, 0, 0x40, 7, 0]));
    out
}

fn rar_file<'a>(name: &'a str, data: &'a [u8]) -> RarItem<'a> {
    RarItem { name, data, dir: false, symlink: false }
}

#[test]
fn rar_to_every_target() {
    let bench = Bench::new();
    let data = big();
    let input = bench.put(
        "Año.rar",
        rar(&[
            rar_file("carpeta\\datos.bin", &data),
            rar_file("añejo.txt", "¡Hola!".as_bytes()),
            RarItem { name: "vacia", data: b"", dir: true, symlink: false },
        ]),
    );
    let expected = BTreeMap::from([
        ("carpeta/datos.bin".to_string(), Some(data)),
        ("añejo.txt".into(), Some("¡Hola!".into())),
        ("vacia".into(), None),
    ]);
    for to in ["zip", "7z", "tar", "targz", "folder"] {
        let made: PathBuf = bench.run(&input, to).remove(0);
        let folder = if to == "folder" { made } else { bench.run(&made, "folder").remove(0) };
        assert_eq!(folder_tree(&folder), expected, "{to}");
        let modified = fs::metadata(folder.join("añejo.txt")).unwrap().modified().unwrap();
        let local = chrono::DateTime::<chrono::Local>::from(modified);
        assert_eq!(local.format("%Y-%m-%d %H:%M:%S").to_string(), "2023-11-14 12:30:10", "{to}");
    }
}

/// Kind of link and its target.
type Link<'a> = Option<(u8, &'a str)>;

/// RAR 5: name, content and, for links, the kind of link and its target.
fn rar5(items: &[(&str, &[u8], Link)]) -> Vec<u8> {
    fn number(mut n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while n > 0x7f {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
        out
    }
    fn text(s: &str) -> Vec<u8> {
        [number(s.len()), s.into()].concat()
    }
    fn block(body: &[u8]) -> Vec<u8> {
        let sized = [number(body.len()), body.into()].concat();
        [&crc(&sized).to_le_bytes()[..], &sized].concat()
    }
    let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
    out.extend(block(&[1, 0, 0]));
    for (name, data, link) in items {
        let extra = link.map_or(Vec::new(), |(kind, target)| {
            let record = [&[5, kind, 0][..], &text(target)].concat();
            [number(record.len()), record].concat()
        });
        let body = [
            vec![2, 3],
            number(extra.len()),
            number(data.len()),
            vec![4],
            number(data.len()),
            number(0o100644),
            crc(data).to_le_bytes().into(),
            vec![0, 1],
            text(name),
            extra,
        ];
        out.extend(block(&body.concat()));
        out.extend(*data);
    }
    out.extend(block(&[5, 0, 0]));
    out
}

#[test]
fn rar5_with_links() {
    let bench = Bench::new();
    let long = format!("{}/año ❤.txt", vec!["carpeta bastante larga"; 60].join("/"));
    let good = rar5(&[
        ("d/a.txt", b"hola", None),
        ("suave", b"", Some((1, "d/a.txt"))),
        ("ventana", b"", Some((2, "d\\a.txt"))),
        ("duro", b"", Some((4, "d/a.txt"))),
        ("copia", b"", Some((5, "d/a.txt"))),
        (&long, b"hola", None),
    ]);
    let folder = bench.run(&bench.put("5.rar", good), "folder").remove(0);
    let names = ["d/a.txt", "suave", "ventana", "duro", "copia", &long];
    let expected: Tree = names.iter().map(|n| (n.to_string(), Some(b"hola".to_vec()))).collect();
    assert_eq!(folder_tree(&folder), expected);

    for (kind, target) in
        [(1, "../fuera"), (1, "/etc/passwd"), (2, "C:\\Windows\\win.ini"), (3, "\\??\\C:\\"), (4, "../fuera")]
    {
        let evil = rar5(&[("d/a.txt", b"hola", None), ("l", b"", Some((kind, target)))]);
        let error = bench.fail(&bench.put("mal.rar", evil), "folder");
        assert!(matches!(error, ConvertError::InvalidInput(_)), "{target}: {error}");
    }
}

#[test]
fn malicious_rar() {
    let bench = Bench::new();
    for (i, name) in EVIL.iter().enumerate() {
        let file = bench.put(&format!("{i}.rar"), rar(&[rar_file(name, b"malo")]));
        // The UnRAR library already cleans some names, so either result is fine if nothing escapes.
        if let Ok(done) = bench.run_with(&file, "folder", ConvertOptions::default(), &JobCtx::silent()) {
            let inside = folder_tree(&done[0]);
            assert!(inside.keys().all(|k| !k.contains("..") && !k.contains(':')), "{name} -> {inside:?}");
            println!("{name} -> {:?}", inside.keys());
        }
    }
    assert!(!bench.path("fuera.txt").exists() && !bench.out().join("fuera.txt").exists());
    let old_link = RarItem { name: "l", data: b"x", dir: false, symlink: true };
    assert!(matches!(bench.fail(&bench.put("l.rar", rar(&[old_link])), "folder"), ConvertError::Unsupported(_)));
    let mut broken = rar(&[rar_file("a.bin", &big())]);
    let half = broken.len() / 2;
    broken[half] ^= 0xFF;
    assert!(matches!(bench.fail(&bench.put("roto.rar", &broken), "zip"), ConvertError::InvalidInput(_)));
    bench.fail(&bench.put("roto.rar", &broken[..half]), "zip");
}

#[test]
fn cancelling_a_rar() {
    let bench = Bench::new();
    let data = big();
    let input = bench.put("c.rar", rar(&[rar_file("a", &data), rar_file("b", &data)]));
    let flag = Arc::new(AtomicBool::new(false));
    let trigger = flag.clone();
    let ctx = JobCtx::new(flag, move |f, _| trigger.store(f > 0.1, Ordering::Relaxed));
    let result = bench.run_with(&input, "zip", ConvertOptions::default(), &ctx);
    assert!(matches!(result, Err(ConvertError::Cancelled)), "{result:?}");
    assert_eq!(bench.count(), 0);
}

#[test]
fn encrypted_rar() {
    let bench = Bench::new();
    let input = bench.put("c.rar", ENCRYPTED_RAR);
    assert!(matches!(bench.fail(&input, "zip"), ConvertError::Password));
    let wrong = bench.run_with(&input, "zip", password("mal"), &JobCtx::silent());
    assert!(matches!(wrong, Err(ConvertError::Password)), "{wrong:?}");
    let folder = bench.run_with(&input, "folder", password("unrar"), &JobCtx::silent()).unwrap().remove(0);
    let mut text = String::new();
    File::open(folder.join(".gitignore")).unwrap().read_to_string(&mut text).unwrap();
    assert_eq!(text, "target\nCargo.lock\n");
}
const ENCRYPTED_RAR: [u8; 109] = [
    0x52, 0x61, 0x72, 0x21, 0x1a, 0x07, 0x00, 0xcf, 0x90, 0x73, 0x00, 0x00, 0x0d, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xd3, 0xd9, 0x74, 0x24, 0x84, 0x32, 0x00, 0x20, 0x00, 0x00, 0x00, 0x12, 0x00, 0x00, 0x00, 0x03, 0xf3, 0x8a,
    0x03, 0x6e, 0x2d, 0x81, 0x03, 0x47, 0x1d, 0x33, 0x0a, 0x00, 0xa4, 0x81, 0x00, 0x00, 0x2e, 0x67, 0x69, 0x74, 0x69,
    0x67, 0x6e, 0x6f, 0x72, 0x65, 0x89, 0x04, 0xba, 0x8c, 0x93, 0x06, 0x43, 0x22, 0x1f, 0x39, 0x85, 0xf9, 0x6f, 0x25,
    0x5f, 0x39, 0xcf, 0xe9, 0x21, 0x24, 0x06, 0x56, 0x3c, 0x12, 0x4f, 0x90, 0x06, 0xca, 0xfc, 0xd9, 0x62, 0xd8, 0x5f,
    0xf0, 0xc7, 0x23, 0x32, 0xa5, 0x2e, 0x6d, 0xc4, 0x3d, 0x7b, 0x00, 0x40, 0x07, 0x00,
];
