//! Translate synthetic LE instructions with the pinned SR backend.
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path, process::Command};

fn fixture() -> (Vec<u8>, String) {
    let mut image = vec![0u8; 512 + 4096];
    image[..2].copy_from_slice(b"MZ");
    image[0x18] = 0x40;
    image[0x3c] = 0x40;
    let le = &mut image[0x40..];
    le[..2].copy_from_slice(b"LE");
    // Two objects, one physical page and one fixup table.
    for (offset, value) in [
        (20, 1u32),
        (24, 1),
        (32, 2),
        (36, 4096),
        (40, 4096),
        (44, 4096),
        (64, 192),
        (68, 2),
        (72, 240),
        (104, 244),
        (108, 252),
        (128, 512),
    ] {
        le[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for (field, value) in le[192..240].as_chunks_mut::<4>().0.iter_mut().zip([
        4096u32, 0x20000, 0x2005, 1, 1, 0, 4096, 0x30000, 0x2003, 2, 0, 0,
    ]) {
        field.copy_from_slice(&value.to_le_bytes());
    }
    le[242] = 1;

    let (header, code) = image.split_at_mut(512);
    code[..1088].fill(0x90);
    let mut aliases = String::new();
    let mut case = |offset: usize, name: &str, bytes: &[u8]| {
        code[offset..offset + bytes.len()].copy_from_slice(bytes);
        aliases.push_str(&format!("loc_{:X},{name}\n", 0x20000 + offset));
    };
    case(0, "rg_test", b"\x0f\xc8\xc3");
    case(16, "rg_test_edi", b"\x0f\xcf\xc3");
    case(32, "rg_test_memory", b"\x8b\x03\x0f\xc8\x89\x03\xc3");
    case(48, "rg_test_float", b"\xd9\x03\xd8\x03\xd9\x1b\xc3");
    // Both paths reach a shared JZ consuming the first TEST's flags.
    case(
        80,
        "rg_flags",
        b"\x85\xc0\x75\x05\xb8\x11\x11\x11\x11\x74\x06\
        \xb8\x22\x22\x22\x22\xc3\xb8\x33\x33\x33\x33\xc3",
    );
    case(112, "rg_signed_divide", b"\x99\xf7\xff\xc3");
    case(128, "rg_unsigned_divide", b"\x31\xd2\xf7\xf7\xc3");
    case(
        160,
        "rg_compare",
        b"\x39\xf8\x75\x06\xb8\x00\x00\x00\x00\xc3\x7e\
        \x06\xb8\x01\x00\x00\x00\xc3\xb8\xff\xff\xff\xff\xc3",
    );
    // DC E0+i and DC F0+i reverse operands and write ST(i) without popping.
    for register in 1u8..=7 {
        let delta = usize::from(register - 1) * 16;
        case(
            224 + delta,
            &format!("rg_fsubr_to_{register}"),
            &[0xdc, 0xe0 + register, 0xc3],
        );
        case(
            336 + delta,
            &format!("rg_fdivr_to_{register}"),
            &[0xdc, 0xf0 + register, 0xc3],
        );
    }
    case(464, "rg_round", b"\xd9\xfc\xc3");
    case(480, "rg_load_extended", b"\xdb\x2b\xc3");
    case(496, "rg_remainder", b"\xd9\xf8\xc3");
    case(512, "rg_atan", b"\xd9\xf3\xc3");
    case(528, "rg_ftst", b"\xd9\xe4\xc3");
    case(
        544,
        "rg_jecxz",
        b"\xe3\x06\xb8\x01\x00\x00\x00\xc3\xb8\x02\x00\x00\x00\xc3",
    );
    case(
        560,
        "rg_jo",
        b"\x70\x06\xb8\x01\x00\x00\x00\xc3\xb8\x02\x00\x00\x00\xc3",
    );
    case(
        576,
        "rg_jno",
        b"\x71\x06\xb8\x01\x00\x00\x00\xc3\xb8\x02\x00\x00\x00\xc3",
    );
    case(592, "rg_store_extended", b"\xdb\x3b\xc3");
    case(608, "rg_scale", b"\xd9\xfd\xc3");
    case(624, "rg_exp2minus1", b"\xd9\xf0\xc3");
    case(640, "rg_log2e", b"\xd9\xea\xc3");
    case(656, "rg_log2ten", b"\xd9\xe9\xc3");
    case(
        704,
        "rg_pack_dwords",
        b"\x0f\x6f\x03\x0f\x6f\x4b\x08\x0f\x6b\xc1\x0f\x7f\x43\x10\x0f\x77\xc3",
    );
    case(736, "rg_byte_rotate", b"\xd2\xc8\xc3");
    case(752, "rg_variable_shift", b"\xd3\xea\xc3");
    case(768, "rg_high_not", b"\xf6\xd5\xc3");
    case(784, "rg_high_exchange", b"\x86\x37\xc3");
    case(800, "rg_byte_carry", b"\x10\xe0\xc3");
    case(832, "rg_bit_scan", b"\x0f\xbc\xd0\xc3");
    case(848, "rg_cpu_features", b"\x0f\xa2\xc3");
    case(864, "rg_scan_not_equal", b"\xf2\xaf\xc3");
    case(880, "rg_scan_equal", b"\xf3\xaf\xc3");
    case(896, "rg_high_logic", b"\x08\x2f\xc3");
    case(912, "rg_high_pair", b"\x86\xfc\xc3");
    case(928, "rg_overlap_test", b"\x66\xa9\x89\xcf\xc3");
    case(930, "rg_overlap_move", b"\x89\xcf\xc3");

    // Indexed relocations exercise x87 results across address calculation in tmp0.
    let indexed: &[(usize, &str, &[u8])] = &[
        (960, "rg_indexed_fst", b"\xd9\x14\x8d\x00\x00\x03\x00\xc3"),
        (976, "rg_indexed_fstp", b"\xd9\x1c\x8d\x00\x00\x03\x00\xc3"),
        (992, "rg_indexed_fist", b"\xdb\x14\x8d\x00\x00\x03\x00\xc3"),
        (
            1008,
            "rg_indexed_fistp",
            b"\xdb\x1c\x8d\x00\x00\x03\x00\xc3",
        ),
        (
            1024,
            "rg_indexed_fistp16",
            b"\xdf\x1c\x4d\x00\x00\x03\x00\xc3",
        ),
        (1040, "rg_indexed_cw", b"\xd9\x3c\x4d\x00\x00\x03\x00\xc3"),
        (1056, "rg_indexed_sw", b"\xdd\x3c\x4d\x00\x00\x03\x00\xc3"),
    ];
    header[0x40 + 248..0x40 + 252].copy_from_slice(&(9 * indexed.len() as u32).to_le_bytes());
    for (record, &(offset, name, bytes)) in header[0x40 + 252..]
        .as_chunks_mut::<9>()
        .0
        .iter_mut()
        .zip(indexed)
    {
        case(offset, name, bytes);
        let [lo, hi] = (offset as u16 + 3).to_le_bytes();
        record[..5].copy_from_slice(&[7, 0x10, lo, hi, 2]);
    }
    aliases.push_str("loc_203A4,rg_overlap_return\nloc_30000,rg_indexed_output\n");
    (image, aliases)
}

pub fn translate(translator: &Path, output: &Path) -> Result<()> {
    fs::create_dir_all(output)?;
    let (image, aliases) = fixture();
    fs::write(output.join("test.exe"), image)?;
    fs::write(output.join("global_aliases.sci"), aliases)?;
    fs::write(
        output.join("instruction_flags.sci"),
        include_str!("instruction_flags.sci"),
    )?;
    // Exercise both legal entry points of the real overlap expansion.
    let table = maiko_patcher::prepare::backend_table(
        include_bytes!("../../../../metadata/shared/instruction_replacements.sci"),
        "llasm",
    )
    .map_err(|e| anyhow::anyhow!(e))?;
    let replacement = table
        .lines()
        .find(|line| line.starts_with("loc_F70B6,"))
        .context("missing overlap expansion")?
        .replace("loc_F70B6,", "loc_203A0,")
        .replace("loc_F70BA", "loc_203A4");
    fs::write(
        output.join("instruction_replacements.sci"),
        format!("{replacement}\n"),
    )?;
    let log = fs::File::create(output.join("translation.log"))?;
    let status = Command::new(translator.canonicalize()?)
        .current_dir(output)
        .args(["test.exe", "test.llasm"])
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()?;
    ensure!(
        status.success(),
        "SR failed with {status}: {}",
        fs::read_to_string(output.join("translation.log"))?
    );
    println!("PASS synthetic LLasm opcode translation");
    Ok(())
}

#[test]
fn legacy_fixture_bytes() {
    let (image, aliases) = fixture();
    assert_eq!(
        maiko_patcher::image::hash(&image),
        "ebe865774e154405732508b09ce118ae3125de2efde4ed307c63783ec10fafb0"
    );
    assert_eq!(
        maiko_patcher::image::hash(aliases.as_bytes()),
        "871babede0eb7b3f0d9a4cf980d87cbba19bc195c656566acbf47421d2f5de5c"
    );
}
