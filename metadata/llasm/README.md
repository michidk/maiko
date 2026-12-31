# Original-game translation analysis

These files translate Redguard through SR's CPU-state LLasm backend. Emitting LLasm does not establish that the resulting game runs correctly.

`instruction_flags.sci` records inspected producer/consumer flag contracts. Its texture-size dispatch entries preserve carry and zero across shared CMP branches. Other entries preserve zero, signed comparison flags or CMPSB carry. They do not suppress all unknown-flag errors. The translator must still stop at unresolved regions.

The byte replacements live in `metadata/shared/instruction_replacements.sci` (and `v5_fixes.sci`), one entry per site with a `native:` and an `llasm:` line, so both backends patch the same sites with the same documentation and original-byte hash. The `llasm:` lines here also cover the five overlapping Watcom TEST expansions and the startup book/clock changes. `cargo xtask check-patch-tables` checks the annotations and that every native replacement has an LLasm one, and translation checks the original bytes. Unsupported system instructions call the Rust host's fatal `rg_translation_trap`; they never fall back to an interpreter.

`crates/xtask/src/fixtures/llasm.rs` and `tests/llasm_execution.c` execute the overlap expansion from the shared table at both entry points. Every AX value is checked for the defined TEST flags and preservation of unrelated flags and registers. Rust instruction helpers also have comparisons against x86 hardware for MMX operations, byte rotates, variable shifts and comparison flags.

From the repository root, with the independently built patched OUT_LLASM translator:

```sh
cargo xtask translate-llasm \
  --install /path/to/Redguard \
  --sr /path/to/patched/SR.exe
```

This regenerates the metadata and mixed code/data LE header overrides from the owned, hash-checked original image. It records the translator and metadata hashes and runs SR under a timeout. Output stays under ignored `artifacts/`. A failed translation returns a nonzero status. The emitted source includes the shared numeric host services and Glide wrappers. Rust enters guest code through an LLasm C wrapper, and each CPU state lives in the offset heap because floating helpers can return pointers into it.

Cross-link a successful translation using `cargo xtask macos --translation artifacts/llasm-analysis-<id>`. This also runs the synthetic instruction checks. Cross-linking does not establish execution on macOS; reports keep runtime and full-game verification separate from compilation.
