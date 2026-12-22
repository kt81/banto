//! End-to-end scenarios: the real banto binary in a PTY, in a world of its own
//! (`env.rs`), with synthetic sessions and database rows (`seed.rs`), driven a
//! key at a time and judged by its screen (`driver.rs`). The real agents, where
//! a scenario needs them, talk to a stand-in model endpoint (`stub`).
//!
//! Not part of `cargo test --workspace` (`test = false` in `Cargo.toml`). Run them
//! with `cargo test -p banto --test e2e`; lint them with
//! `cargo clippy -p banto --test e2e -- -D warnings`.

mod agy;
mod brigade;
mod claude;
mod codex;
mod crit;
mod driver;
mod env;
mod mcp;
mod memory;
mod panes;
mod plans;
mod real_agents;
mod scenarios;
mod seed;
// The stub is built ahead of the scenarios that use it, so parts of its API
// have no caller yet; its own tests (`stub::selftest`) exercise the rest.
#[allow(dead_code)]
mod stub;
mod worlds;
