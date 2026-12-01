//! Shared support for Bennett's integration tests.

#[cfg(feature = "front")]
mod front;
#[cfg(feature = "front")]
pub use front::*;

#[cfg(feature = "ir")]
/// Validation problems from a program that parses and fails validation.
pub fn problems(text: &str) -> Vec<bennett_ir::Problem> {
    let loaded = bennett_ir::load(text);
    let Err(bennett_ir::LoadError::Invalid(errors)) = loaded else {
        panic!("expected validation errors, got {loaded:?}");
    };
    errors.0.into_iter().map(|error| error.problem).collect()
}

#[cfg(feature = "exec")]
/// Enables reversal while preserving the other executor options.
pub fn reversible(options: bennett_exec::Options) -> bennett_exec::Options {
    bennett_exec::Options { reversible: true, ..options }
}
