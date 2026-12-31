//! Checked offset-arena translation inputs and CPU-state service boundaries.
use crate::{
    image::{Build, Image, Result, moved_aliases, rename_moved_aliases},
    prepare::{Files, Options, SOURCES, prepare, replacements, shared_table, text},
};
use regex::Regex;
use std::collections::BTreeSet;

pub fn prepare_input(input: &[u8], options: Options) -> Result<Files> {
    let image = Image::load(input)?;
    let mut files = prepare(input, options)?;
    for &(path, bytes) in SOURCES {
        let Some(name) = path.strip_prefix("llasm-metadata/") else {
            continue;
        };
        match name {
            "global_aliases.sci" => {
                let aliases = image.aliases(
                    std::str::from_utf8(bytes).map_err(|_| "Invalid LLasm alias table")?,
                )?;
                files
                    .entry(name.into())
                    .or_default()
                    .extend_from_slice(aliases.as_bytes())
            }
            _ if name.ends_with(".sci") => {
                let table = std::str::from_utf8(bytes).map_err(|_| "Invalid LLasm table")?;
                files.insert(name.into(), image.relabel(table)?.into_bytes());
            }
            _ => {}
        }
    }
    // The shared table replaces the native one that prepare() wrote, with the same sites.
    let mut table = replacements(
        shared_table("instruction_replacements.sci", "llasm")?.as_bytes(),
        &image,
    )?;
    if options.v5_fixes {
        table += &replacements(shared_table("v5_fixes.sci", "llasm")?.as_bytes(), &image)?;
    }
    files.insert("instruction_replacements.sci".into(), table.into_bytes());
    Ok(files)
}

pub fn finish(mut files: Files, build: Build) -> Result<Files> {
    // Build 5.0: give exported names that moved their reference-image names again.
    let moved = moved_aliases(build)?;
    if !moved.is_empty() {
        for (name, bytes) in &mut files {
            if name.ends_with(".llasm") || name.ends_with(".llinc") {
                let text = std::str::from_utf8(bytes).map_err(|_| "Invalid LLasm encoding")?;
                *bytes = rename_moved_aliases(&moved, text)?.into_bytes();
            }
        }
    }
    files.insert("extern.llinc".into(), b"funcv rg_llasm_service $, service\nfunc rg_llasm_target $\nfunc rg_llasm_variant\nfuncv rg_translation_trap address\nextern rg_bios_ticks\nextern rg_skip_intro\nextern rg_load_save\n".to_vec());
    let mut wrappers = String::from(
        "proc rg_dispatch global c_rg_dispatch\ncall rg_llasm_target $\ntcall tmp0\nendp\n",
    );
    let runtime = SOURCES
        .iter()
        .find(|(name, _)| *name == "runtime/native_services.inc")
        .ok_or("Missing native service inventory")?
        .1;
    let services = [
        std::str::from_utf8(runtime).map_err(|_| "Invalid native services")?,
        text(&files, "glide_services.inc")?,
    ]
    .join("\n");
    let service_pattern =
        Regex::new(r"(?m)^HOST_SERVICE (\w+), (\d+)(?:, (\d+))?").map_err(|e| e.to_string())?;
    for service in service_pattern.captures_iter(&services) {
        wrappers.push_str(&format!(
            "proc {} public\ncall rg_llasm_service $, {}\nPOP tmp1\n",
            &service[1], &service[2]
        ));
        if let Some(pop) = service.get(3).filter(|v| v.as_str() != "0") {
            wrappers.push_str(&format!("add esp, esp, {}\n", pop.as_str()));
        }
        wrappers.push_str("tcall tmp1\nendp\n");
    }
    files.insert("host.llinc".into(), wrappers.into_bytes());
    let source = text(&files, "rgfx.llasm")?.trim_end_matches("\ninclude host.llinc\n");
    // Original: SR marks mixed LE objects constant. Replacement: writable data
    // segments, separate from LLVM function text. Effect: writes remain valid
    // without writable executable pages. Why: objects 5 and 7 mix both kinds.
    // Evidence: guarded LE flags in Image::translator_input and native pipeline.
    let source = source
        .replace("datasegment cseg05 constant", "datasegment cseg05")
        .replace("datasegment cseg07 constant", "datasegment cseg07");
    files.insert(
        "rgfx.llasm".into(),
        format!("{source}\ninclude host.llinc\n").into_bytes(),
    );
    let clock = Regex::new(r"(?m)^(;mov (?:dword \[ebp-0x[0-9a-f]+\]|eax|esi|edi), 0x46c\n(?:add tmpadr, ebp, -[0-9]+\n)?)(mov (?:eax|esi|edi|tmp\d), )0x46c$").map_err(|e| e.to_string())?;
    let action = Regex::new(r"(?m)^(ACTION_\w+)\s*$").map_err(|e| e.to_string())?;
    let mut actions = BTreeSet::new();
    let mut clocks = 0;
    for (name, bytes) in &mut files {
        if !name.starts_with("seg") || !name.ends_with("_code.llinc") {
            continue;
        }
        let code = std::str::from_utf8(bytes).map_err(|_| "Invalid LLasm code encoding")?;
        // Original: NASM instruments the clip-code entry at 0xD92D0.
        // Replacement: register-preserving CPU-state service. Effect: same
        // rendering diagnostics. Why: NASM ABI wrappers cannot run on ARM64.
        // Evidence: host service 0x800D92D0 and crates/xtask/src/probes/menu.rs.
        let entry = "proc rg_clip_code global c_rg_clip_code\n";
        if code.matches(entry).count() > 1 {
            return Err("LLasm clip trace inventory changed".into());
        }
        let code = code.replace(
            entry,
            &format!(
                "{entry}PUSH loc_20000\ncall rg_llasm_service $, 0x800d92d0\nadd esp, esp, 4\n"
            ),
        );
        // Original: 27 instructions load the BIOS clock literal 0x46c.
        // Replacement: pointer-offset address of the host atomic clock.
        // Effect: engine and host share a clock without mapping DOS low memory.
        // Why: Darwin forbids that mapping. Evidence: finish.rs uses the same
        // 27-site inventory and original literal comments required by this regex.
        clocks += clock.find_iter(&code).count();
        let code = clock.replace_all(&code, "${1}${2}rg_bios_ticks");
        actions.extend(
            action
                .captures_iter(&code)
                .map(|capture| capture[1].to_owned()),
        );
        *bytes = code.as_bytes().to_vec();
    }
    if clocks != 27 {
        return Err(format!("LLasm BIOS clock inventory changed: {clocks}"));
    }
    files.insert(
        "macros.llinc".into(),
        actions
            .into_iter()
            .map(|name| format!("macro {name}\nendm\n"))
            .collect::<String>()
            .into_bytes(),
    );
    Ok(files)
}

/// The browser LLasm adapter's command line (`patches/sr-llasm-browser.patch`): 64-bit pointers
/// relative to a base, for the Mac backend.
const OFFSET_COMMAND: &str =
    r#"llasm_main(["llasm", "-m64", "-inline-idiv", "-pic", "-ptrofs", "-O", "test.llasm"])"#;
/// The web backend's: LLasm's own 32-bit mode, in which a game address is the host address. In
/// 32-bit WebAssembly that is an address in the module's memory, so no base is added.
const WEB_COMMAND: &str = r#"llasm_main(["llasm", "-inline-idiv", "-O", "test.llasm"])"#;

/// The browser LLasm adapter source (`llasm.d` from a kit) with the web backend's command line.
pub fn web_adapter(source: &str) -> Result<String> {
    if source.matches(OFFSET_COMMAND).count() != 1 {
        return Err("LLasm adapter command line changed".into());
    }
    Ok(source.replace(OFFSET_COMMAND, WEB_COMMAND))
}

/// [`finish`] for the web backend, which has no clock thread.
pub fn finish_web(files: Files, build: Build) -> Result<Files> {
    let mut files = finish(files, build)?;
    // Original: the 27 reads of the BIOS tick count load its address (0x46c, relocated to
    // rg_bios_ticks by `finish`) and read the count, some of them in loops that wait for the next tick.
    // Replacement: call rg_bios_refresh at the start of each of these instructions, before the
    // address is loaded or a temporary is set. Effect: the count is current at every read and the
    // host may let the browser run while the game waits. Why: a browser page has one thread, so no
    // clock thread can advance the count while the game polls it. Evidence: the loop at 0xABC14
    // compares the count with a saved value and never calls the host; without the call the page
    // never draws again.
    let hook = Regex::new(r"(?m)^(;mov (?:dword \[ebp-0x[0-9a-f]+\]|eax|esi|edi), 0x46c\n)((?:add tmpadr, ebp, -[0-9]+\n)?mov (?:eax|esi|edi|tmp\d), rg_bios_ticks)$").map_err(|e| e.to_string())?;
    let mut hooks = 0;
    for (name, bytes) in &mut files {
        if !name.starts_with("seg") || !name.ends_with("_code.llinc") {
            continue;
        }
        let code = std::str::from_utf8(bytes).map_err(|_| "Invalid LLasm code encoding")?;
        hooks += hook.find_iter(code).count();
        *bytes = hook
            .replace_all(code, "${1}call rg_bios_refresh\n${2}")
            .into_owned()
            .into_bytes();
    }
    if hooks != 27 {
        return Err(format!(
            "LLasm BIOS clock refresh inventory changed: {hooks}"
        ));
    }
    files
        .get_mut("extern.llinc")
        .ok_or("Missing LLasm externals")?
        .extend_from_slice(b"funcv rg_bios_refresh\n");
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_backend_refreshes_the_clock_before_each_read() {
        let files = finish_web(translated(27), Build::Reference).unwrap();
        let code = text(&files, "seg01_code.llinc").unwrap();
        assert_eq!(
            code.matches(";mov eax, 0x46c\ncall rg_bios_refresh\nmov eax, rg_bios_ticks\n")
                .count(),
            27
        );
        assert!(
            text(&files, "extern.llinc")
                .unwrap()
                .ends_with("funcv rg_bios_refresh\n")
        );
        assert!(finish_web(translated(26), Build::Reference).is_err());
    }

    #[test]
    fn web_adapter_uses_32_bit_addresses() {
        let source = format!("int main() {{ auto code = {OFFSET_COMMAND}; }}");
        let web = web_adapter(&source).unwrap();
        assert!(web.contains(WEB_COMMAND) && !web.contains("-ptrofs"));
        assert!(web_adapter("int main() {}").is_err());
        assert!(web_adapter(&format!("{source}{source}")).is_err());
    }

    fn translated(clock_count: usize) -> Files {
        Files::from([
            (
                "rgfx.llasm".into(),
                b"datasegment cseg05 constant\ndatasegment cseg07 constant\n".to_vec(),
            ),
            (
                "glide_services.inc".into(),
                b"HOST_SERVICE host_glide_0, 8192, 12\n".to_vec(),
            ),
            (
                "seg01_code.llinc".into(),
                format!(
                    "proc rg_clip_code global c_rg_clip_code\nACTION_TEST\n{}",
                    ";mov eax, 0x46c\nmov eax, 0x46c\n".repeat(clock_count)
                )
                .into_bytes(),
            ),
        ])
    }

    #[test]
    fn emits_cpu_state_boundaries_and_relocates_clock() {
        let files = finish(translated(27), Build::Reference).unwrap();
        assert!(text(&files, "host.llinc").unwrap().contains("proc host_glide_0 public\ncall rg_llasm_service $, 8192\nPOP tmp1\nadd esp, esp, 12\ntcall tmp1\nendp"));
        assert!(
            text(&files, "rgfx.llasm")
                .unwrap()
                .ends_with("\ninclude host.llinc\n")
        );
        assert!(!text(&files, "rgfx.llasm").unwrap().contains("constant"));
        let code = text(&files, "seg01_code.llinc").unwrap();
        assert_eq!(code.matches("mov eax, rg_bios_ticks").count(), 27);
        assert_eq!(code.matches(";mov eax, 0x46c").count(), 27);
        assert!(
            code.contains("PUSH loc_20000\ncall rg_llasm_service $, 0x800d92d0\nadd esp, esp, 4\n")
        );
        assert_eq!(
            text(&files, "macros.llinc").unwrap(),
            "macro ACTION_TEST\nendm\n"
        );
    }

    #[test]
    fn refuses_incomplete_or_changed_translation() {
        for count in [0, 26, 28] {
            assert!(
                finish(translated(count), Build::Reference)
                    .unwrap_err()
                    .contains("BIOS clock inventory")
            );
        }
        let mut files = translated(27);
        files.remove("rgfx.llasm");
        assert!(
            finish(files, Build::Reference)
                .unwrap_err()
                .contains("Missing rgfx.llasm")
        );
    }

    /// SR rejects a replacement whose tail-called successor has no flags entry ("unknown flags on
    /// start of region"), and the successor needs an exported label to be reachable.
    #[test]
    fn comparison_successors_have_flags_and_labels() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../metadata/llasm/");
        let read = |name: &str| std::fs::read_to_string(format!("{dir}{name}")).unwrap();
        let (flags, aliases) = (read("instruction_flags.sci"), read("global_aliases.sci"));
        let listed =
            |table: &str, label: &str| table.lines().any(|l| l.starts_with(&format!("{label},")));
        let table = crate::prepare::shared_table("instruction_replacements.sci", "llasm").unwrap();
        for line in table.lines() {
            let Some(rest) = line.strip_suffix("|endp") else {
                continue;
            };
            let Some((body, successor)) = rest.rsplit_once("|tcall ") else {
                continue;
            };
            if body.contains("x86_compare") {
                assert!(
                    listed(&flags, successor),
                    "{successor} missing from instruction_flags.sci"
                );
                assert!(
                    listed(&aliases, successor),
                    "{successor} missing from global_aliases.sci"
                );
            }
        }
    }
}
