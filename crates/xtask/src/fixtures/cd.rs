//! Independent ISO9660 fixtures for the DOS adapter and reference movie decode.
use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

const BLOCK: usize = 2048;
const ROOT: usize = 20 * BLOCK;

fn both(n: u32) -> [u8; 8] {
    let mut bytes = [0; 8];
    bytes[..4].copy_from_slice(&n.to_le_bytes());
    bytes[4..].copy_from_slice(&n.to_be_bytes());
    bytes
}

fn record(name: &[u8], extent: u32, size: u32, flags: u8) -> Vec<u8> {
    let mut r = vec![0; (33 + name.len()).next_multiple_of(2)];
    r[0] = r.len() as u8;
    r[2..10].copy_from_slice(&both(extent));
    r[10..18].copy_from_slice(&both(size));
    r[25] = flags;
    r[28..32].copy_from_slice(&[1, 0, 0, 1]);
    r[32] = name.len() as u8;
    r[33..33 + name.len()].copy_from_slice(name);
    r
}

fn synthetic() -> Vec<u8> {
    let mut image = vec![0; 24 * BLOCK];
    let descriptor = &mut image[16 * BLOCK..];
    descriptor[..7].copy_from_slice(b"\x01CD001\x01");
    descriptor[80..88].copy_from_slice(&both(24));
    descriptor[128..132].copy_from_slice(&[0, 8, 8, 0]);
    descriptor[156..190].copy_from_slice(&record(&[0], 20, 2048, 2));
    let entry = record(b"INTRO.SMK;1", 21, 5000, 0);
    image[ROOT..ROOT + entry.len()].copy_from_slice(&entry);
    for (index, byte) in image[21 * BLOCK..][..5000].iter_mut().enumerate() {
        *byte = (index * 13 + 7) as u8;
    }
    image
}

fn raw(iso: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for sector in iso.as_chunks::<BLOCK>().0 {
        bytes.extend([0xaa; 16]);
        bytes.extend_from_slice(sector);
        bytes.extend([0xbb; 288]);
    }
    bytes
}

pub fn check(executable: &Path, wine: bool) -> Result<()> {
    let dir = tempfile::tempdir_in(".")?;
    let root = dir.path().canonicalize()?;
    let exe = executable.canonicalize()?;
    let run = |name: &str, data: &[u8], mode: &str| -> Result<()> {
        let path = root.join(name);
        fs::write(&path, data)?;
        let mut command = super::bounded(20, wine);
        command.arg(&exe);
        if wine {
            command.arg(format!(
                "Z:{}",
                path.display().to_string().replace('/', "\\")
            ));
        } else {
            command.arg(path);
        }
        ensure!(
            command.arg(mode).status()?.success(),
            "DOS adapter failed for {name}"
        );
        Ok(())
    };
    let iso = synthetic();
    run("plain.iso", &iso, "valid")?;
    run("raw.bin", &raw(&iso), "valid")?;
    run("truncated.iso", &iso[..23 * BLOCK], "invalid")?;
    let mut bad = iso.clone();
    bad[ROOT + 2..ROOT + 10].copy_from_slice(&both(23));
    run("extent.iso", &bad, "invalid")?;
    bad.copy_from_slice(&iso);
    bad[ROOT + 6] ^= 1;
    run("endian.iso", &bad, "invalid")?;
    bad.copy_from_slice(&iso);
    let len = usize::from(iso[ROOT]);
    bad.copy_within(ROOT..ROOT + len, ROOT + len);
    run("duplicate.iso", &bad, "invalid")?;
    println!(
        "PASS ISO2048/raw2352, truncated/endian/extent/duplicate rejection and actual DOS file operations"
    );
    Ok(())
}

fn number(bytes: &[u8]) -> Result<u64> {
    let n = u32::from_le_bytes(bytes[..4].try_into()?);
    ensure!(bytes[..8] == both(n), "inconsistent ISO byte order");
    Ok(n.into())
}

pub fn extract(image: &Path, name: &str, output: &Path) -> Result<()> {
    ensure!(
        !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', ':']),
        "expected a root filename"
    );
    let file = File::open(image)?;
    let length = file.metadata()?.len();
    let mut input = BufReader::with_capacity(2352 * 128, file);
    let mut descriptor = [0; BLOCK];
    input.seek(SeekFrom::Start(16 * 2048))?;
    input.read_exact(&mut descriptor)?;
    let (sector, offset) = if &descriptor[..7] == b"\x01CD001\x01" {
        (2048, 0)
    } else {
        input.seek(SeekFrom::Start(16 * 2352 + 16))?;
        input.read_exact(&mut descriptor)?;
        ensure!(
            &descriptor[..7] == b"\x01CD001\x01",
            "expected ISO9660 or MODE1/2352"
        );
        (2352, 16)
    };
    ensure!(
        descriptor[156] >= 34 && descriptor[128..132] == [0, 8, 8, 0],
        "invalid primary descriptor"
    );
    let root = number(&descriptor[158..])?;
    let size = number(&descriptor[166..])?;
    ensure!(size <= 16 * 1024 * 1024, "oversized root directory");
    let mut found = None;
    let mut block = [0; BLOCK];
    input.seek(SeekFrom::Start(root * sector + offset))?;
    for index in 0..size.div_ceil(2048) {
        input.read_exact(&mut block)?;
        input.seek_relative(sector as i64 - 2048)?;
        let mut rest = &block[..(size - index * 2048).min(2048) as usize];
        while let Some(&len) = rest.first() {
            if len == 0 {
                break;
            }
            ensure!(
                len >= 34 && usize::from(len) <= rest.len(),
                "invalid root record"
            );
            let r;
            (r, rest) = rest.split_at(usize::from(len));
            let id = r
                .get(33..33 + usize::from(r[32]))
                .context("invalid root name")?;
            if id
                .split(|&b| b == b';')
                .next()
                .unwrap()
                .eq_ignore_ascii_case(name.as_bytes())
            {
                ensure!(
                    r[25] & 0x82 == 0 && found.is_none(),
                    "unsupported or duplicate root entry"
                );
                found = Some((number(&r[2..])?, number(&r[10..])?));
            }
        }
    }
    let (extent, size) = found.context("missing root file")?;
    ensure!(
        (extent + size.div_ceil(2048)) * sector <= length,
        "extent exceeds image"
    );
    input.seek(SeekFrom::Start(extent * sector + offset))?;
    let parent = output.parent().context("missing output directory")?;
    fs::create_dir_all(parent)?;
    ensure!(
        !output.try_exists()? || output.canonicalize()? != image.canonicalize()?,
        "extraction would overwrite the disc image"
    );
    let mut dest = tempfile::NamedTempFile::new_in(parent)?;
    for index in 0..size.div_ceil(2048) {
        input.read_exact(&mut block)?;
        dest.write_all(&block[..(size - index * 2048).min(2048) as usize])?;
        input.seek_relative(sector as i64 - 2048)?;
    }
    dest.persist(output)?;
    println!("{name}: {size} bytes from sector {extent}, layout {sector}/{offset}");
    Ok(())
}

#[test]
fn extracts_only_unique_complete_root_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("disc");
    let output = dir.path().join("intro");
    let mut iso = synthetic();
    for image in [&iso, &raw(&iso)] {
        fs::write(&path, image)?;
        assert!(extract(&path, "intro.smk", &path).is_err());
        extract(&path, "intro.smk", &output)?;
        assert_eq!(fs::read(&output)?, iso[21 * BLOCK..][..5000]);
    }
    fs::write(&path, &iso[..23 * BLOCK])?;
    assert!(extract(&path, "intro.smk", &output).is_err());
    let len = usize::from(iso[ROOT]);
    iso.copy_within(ROOT..ROOT + len, ROOT + len);
    fs::write(&path, iso)?;
    assert!(extract(&path, "intro.smk", &output).is_err());
    Ok(())
}
