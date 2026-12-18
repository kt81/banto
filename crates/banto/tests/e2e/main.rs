//! End-to-end scenarios: the real banto binary in a PTY, in a world of its own
//! (`env.rs`), with synthetic sessions and database rows (`seed.rs`), driven a
//! key at a time and judged by its screen (`driver.rs`).
//!
//! Not part of `cargo test --workspace` (`test = false` in `Cargo.toml`). Run them
//! with `cargo test -p banto --test e2e`; lint them with
//! `cargo clippy -p banto --test e2e -- -D warnings`.

mod driver;
mod env;
mod scenarios;
mod seed;
