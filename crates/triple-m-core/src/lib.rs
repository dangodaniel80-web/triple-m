//! Core library for triple-m: the capability trait, the registry, the problem
//! backlog and a runner that enforces a time limit.

pub mod backlog;
pub mod capability;
pub mod checks;
pub mod deps;
pub mod error;
pub mod registry;
pub mod rules;
pub mod runner;
pub mod snapshot;

#[cfg(test)]
pub(crate) mod test_support;

pub use backlog::{Backlog, Evidence, ExistingSolution, Problem, Scope, Status};
pub use capability::{Capability, CapabilityError};
pub use checks::{CheckResult, CheckSpec, CheckStatus};
pub use deps::{check_dependencies, Ecosystem, Outcome};
pub use error::CoreError;
pub use registry::Registry;
pub use rules::{Rule, Violation};
pub use runner::{run_with_timeout, DEFAULT_TIMEOUT};
pub use snapshot::{Manifest, RestorePlan};

/// The problem backlog, compiled into the binary so the CLI works from any folder.
pub const EMBEDDED_BACKLOG: &str = include_str!("../../../problems.json");

/// The registry of built-in capabilities. It is empty until the first capability
/// is added in a later milestone.
pub fn builtin_registry() -> Registry {
    Registry::new()
}
