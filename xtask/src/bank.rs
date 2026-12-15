//! **Owner: lane TP** (the k-NN bank builder, wave 2; format 2 lane BNK, S2b). Pre-declared by lane S0s (R3); the
//! command is built in `tools/datagen/src/bank.rs` (format 1) and `tools/datagen/src/bank/v2.rs` (format 2).
//!
//! `cargo xtask bank [options]`: a driver for `enth-datagen bank`, which renders patches, pools their log-mel and
//! writes a retrieval bank beside its manifest: **format 1** (the default) holds generator-v1 specs, **`--format 2`**
//! the S2a bank, `ds2`'s draws with their patches and structure signatures (docs/r3.md, "The start portfolio and
//! k-NN retrieval" and "The S2a bank"). `cargo xtask bank check PATH` and `cargo xtask bank probe PATH` read the
//! format from the file. **xtask stays light** (no engine crate here), so the work lives in the tooling package
//! `enth-datagen` (`tools/datagen/`), and this is a thin driver the way `lesson.rs` is for `enth-lesson-tool`: it runs
//! `cargo run --release -p enth-datagen -- bank <args>` and forwards the exit status.

/// `cargo xtask bank`: runs `enth-datagen bank`.
pub fn bank(args: &[String]) -> Result<(), String> {
    let status = super::cargo()
        .args([
            "run",
            "--quiet",
            "--release",
            "--package",
            "enth-datagen",
            "--bin",
            "enth-datagen",
            "--",
            "bank",
        ])
        .args(args)
        .status()
        .map_err(|e| format!("cannot run cargo run: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("enth-datagen bank: failed (report above)".to_owned())
    }
}
