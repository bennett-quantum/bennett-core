//! The gate emitter as the executor's compiler for both forms of `apply`.

use bennett_exec::{ApplyCompiler, ApplyInput, BlockApplyInput, GateBlock, RunError};

use crate::apply::{ApplyMode, CompiledApply, compile_apply_with, compile_block_apply_with};

/// Compiles every `apply` the executor reaches, the register form and `apply` to a block, with one choice
/// of constructions, and gives `report` the applied function's name and the compiled circuit of each.
pub struct GateCompiler<R> {
    mode: ApplyMode,
    report: R,
}

impl<R: FnMut(&str, &CompiledApply)> GateCompiler<R> {
    /// A compiler using `mode` that reports each compiled `apply` to `report`.
    pub fn new(mode: ApplyMode, report: R) -> Self {
        Self { mode, report }
    }
}

impl GateCompiler<fn(&str, &CompiledApply)> {
    /// A compiler using `mode` that reports nothing.
    pub fn quiet(mode: ApplyMode) -> Self {
        Self { mode, report: |_, _| {} }
    }
}

impl<R: FnMut(&str, &CompiledApply)> ApplyCompiler for GateCompiler<R> {
    fn compile(&mut self, input: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        let function = &input.module.function(input.callee).name;
        let compiled = compile_apply_with(input.clone(), self.mode)?;
        (self.report)(function, &compiled);
        Ok(compiled.block)
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let function = &input.module.function(input.callee).name;
        let compiled = compile_block_apply_with(input.clone(), self.mode)?;
        (self.report)(function, &compiled);
        Ok(compiled.block)
    }
}
