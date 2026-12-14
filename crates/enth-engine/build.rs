//! Links the gungraun benches with the system's GNU `ld` instead of rust-lld (lane SAF, 2026-12-14).
//!
//! valgrind 3.22 (Ubuntu 24.04's, so CI's `budget` runner's) reads no symbols at all from some executables that
//! rust-lld lays out, depending only on the sizes of their segments. callgrind then never sees the bench wrapper that
//! gungraun toggles collection on, so the case reads **0 instructions**, which passes any hard limit silently.
//! Measured on `benches/cost.rs` (rustc 1.99.1, rust-lld 23.1.1): linked by rust-lld, `valgrind -v` printed no
//! "Reading syms from" line for the bench and every case read 0; relinked with GNU `ld`, the symbols load and the
//! counts are real. The linker does not change the code, so the counts are the same instructions either way.
//!
//! Only bench targets on Linux get the flag; the library, tests, examples and every other target link as before.
#![allow(
    clippy::disallowed_methods,
    reason = "a build script reads cargo's description of the target; the crate does no I/O at run time"
)]
#![allow(
    clippy::print_stdout,
    reason = "cargo's build-script protocol is lines on stdout"
)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo::rustc-link-arg-benches=-fuse-ld=bfd");
    }
}
