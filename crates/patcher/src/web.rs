//! Game-free link inputs and compiler commands for the browser runtime.
use crate::image::Result;

pub const HELPERS: [&str; 10] = [
    "llasm_cmps",
    "llasm_divide",
    "llasm_float",
    "llasm_fs_mem",
    "llasm_inout",
    "llasm_movmem",
    "llasm_movs",
    "llasm_pushx",
    "llasm_scas",
    "llasm_stos",
];
const OFFSET_LAYOUT: &str = "target datalayout = \"e-p:32:32-f64:32:64-n32\"";
const WASM_LAYOUT: &str = "target datalayout = \"e-m:e-p:32:32-p10:8:8-p20:8:8-i64:64-n32:64-S128-ni:1:10:20\"\ntarget triple = \"wasm32-unknown-unknown\"";

/// LLasm's 32-bit address layout with LLVM's WebAssembly target metadata.
pub fn llvm(input: &[u8]) -> Result<Vec<u8>> {
    let source = std::str::from_utf8(input).map_err(|_| "Invalid LLVM text")?;
    let suffix = source
        .strip_prefix(OFFSET_LAYOUT)
        .filter(|suffix| suffix.starts_with('\n'))
        .ok_or("LLasm did not produce 32-bit LLVM input")?;
    Ok(format!("{WASM_LAYOUT}{suffix}").into_bytes())
}

pub fn linker_inputs() -> Vec<String> {
    [
        "support/link/host.a".into(),
        "support/link/exports.txt".into(),
    ]
    .into_iter()
    .chain(HELPERS.map(|name| format!("support/link/{name}.o")))
    .collect()
}

/// Bindgen descriptors require their public accessors and destructors to survive
/// the static-library link too. In particular, keeping a field's descriptor while
/// discarding its `__wbg_get_*` export makes binding generation panic.
pub fn binding_export(name: &str) -> bool {
    ["__wbindgen_", "__externref_", "__wbg_"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub fn compilation(exports: &[u8]) -> Result<Vec<(&'static str, Vec<String>, String)>> {
    let exports = std::str::from_utf8(exports).map_err(|_| "Invalid browser exports")?;
    if exports.is_empty() || exports.len() > 1024 * 1024 {
        return Err("Invalid browser exports".into());
    }
    let mut symbols = Vec::new();
    for name in exports.lines() {
        if !binding_export(name) {
            return Err("Invalid browser export symbol".into());
        }
        symbols.push(format!("--export={name}"));
    }
    let words = |values: &[&str]| {
        values
            .iter()
            .map(|word| (*word).into())
            .collect::<Vec<String>>()
    };
    let mut link = words(&[
        "llvm-box",
        "wasm-ld",
        "--no-entry",
        "--export=maiko_main",
        "--export-memory",
        "--export-table",
        "--stack-first",
        "-z",
        "stack-size=1048576",
        "--max-memory=2147483648",
        "--allow-undefined",
        "game.o",
        "--whole-archive",
        "support/link/host.a",
        "--no-whole-archive",
    ]);
    link.extend(symbols);
    link.extend(HELPERS.map(|name| format!("support/link/{name}.o")));
    link.extend(words(&["-o", "maiko.wasm"]));
    Ok(vec![
        (
            "llvm",
            words(&[
                "llvm-box",
                "clang",
                "--target=wasm32-unknown-unknown",
                // LLasm already optimizes the block graph. LLVM optimization of its
                // roughly 60,000 block functions makes the first browser build impractical.
                "-O0",
                "-mtail-call",
                "-mbulk-memory",
                "-mnontrapping-fptoint",
                "-msign-ext",
                "-mmutable-globals",
                "-c",
                "game.ll",
                "-o",
                "game.o",
            ]),
            "game.o".into(),
        ),
        ("llvm", link, "maiko.wasm".into()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_link_preserves_public_struct_bindings() {
        let commands = compilation(
            concat!(
                "__wbindgen_describe___wbg_get_streamconfig_channels_1234\n",
                "__wbg_get_streamconfig_channels_1234\n",
                "__wbg_set_streamconfig_channels_1234\n",
                "__wbg_streamconfig_free_1234\n",
                "__externref_table_alloc\n",
            )
            .as_bytes(),
        )
        .unwrap();
        let exports: Vec<_> = commands[1]
            .1
            .iter()
            .filter_map(|argument| argument.strip_prefix("--export="))
            .collect();
        assert_eq!(
            exports,
            [
                "maiko_main",
                "__wbindgen_describe___wbg_get_streamconfig_channels_1234",
                "__wbg_get_streamconfig_channels_1234",
                "__wbg_set_streamconfig_channels_1234",
                "__wbg_streamconfig_free_1234",
                "__externref_table_alloc",
            ]
        );
    }

    #[test]
    fn llvm_rejects_native_pointer_layouts_and_preserves_the_program() {
        let input = format!("{OFFSET_LAYOUT}\n; program\n");
        let converted = String::from_utf8(llvm(input.as_bytes()).unwrap()).unwrap();
        assert!(converted.contains("target triple = \"wasm32-unknown-unknown\"\n; program\n"));
        assert!(llvm(b"target datalayout = \"e-p:64:64\"\n").is_err());
    }
}
