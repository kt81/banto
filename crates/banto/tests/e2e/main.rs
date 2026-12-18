//! End-to-end harness: a real banto, and real agents against a stand-in model
//! endpoint. Run by name (`cargo test -p banto --test e2e`); `Cargo.toml`
//! keeps it out of `cargo test --workspace`.

// The stub is built ahead of the scenarios that use it, so parts of its API
// have no caller yet; its own tests (`stub::selftest`) exercise the rest.
#[allow(dead_code)]
mod stub;

mod real_agents;
