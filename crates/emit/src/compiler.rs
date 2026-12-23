//! The gate emitter as the executor's compiler for both forms of `apply`.

use bennett_exec::{ApplyCompiler, ApplyInput, BlockApplyInput, GateBlock, RunError};

use crate::apply::{ApplyOptions, CompiledApply, compile_apply_with, compile_block_apply_with};

/// Compiles every `apply` the executor reaches, the register form and `apply` to a block, with one choice
/// of constructions, and gives `report` the applied function's name and the compiled circuit of each.
pub struct GateCompiler<R> {
    options: ApplyOptions,
    clearing: bool,
    report: R,
}

impl<R: FnMut(&str, &CompiledApply)> GateCompiler<R> {
    /// A compiler using `options` that reports each compiled `apply` to `report`.
    pub fn new(options: impl Into<ApplyOptions>, report: R) -> Self {
        Self { options: options.into(), clearing: false, report }
    }
}

impl<R> GateCompiler<R> {
    /// Clear the circuits' scratch by measuring it wherever that saves a Toffoli. A device must allow it
    /// ([`bennett_exec::Device::clearing`]).
    pub fn clearing_by_measurement(self) -> Self {
        Self { clearing: true, ..self }
    }

    fn finish(&self, compiled: CompiledApply) -> Result<CompiledApply, RunError> {
        if self.clearing { compiled.clear_by_measurement() } else { Ok(compiled) }
    }
}

impl GateCompiler<fn(&str, &CompiledApply)> {
    /// A compiler using `options` that reports nothing.
    pub fn quiet(options: impl Into<ApplyOptions>) -> Self {
        Self { options: options.into(), clearing: false, report: |_, _| {} }
    }
}

impl<R: FnMut(&str, &CompiledApply)> ApplyCompiler for GateCompiler<R> {
    fn clears_by_measurement(&self) -> bool {
        self.clearing
    }

    fn compile(&mut self, input: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        let function = &input.module.function(input.callee).name;
        let compiled = self.finish(compile_apply_with(input.clone(), self.options)?)?;
        (self.report)(function, &compiled);
        Ok(compiled.block)
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let function = &input.module.function(input.callee).name;
        let compiled = self.finish(compile_block_apply_with(input.clone(), self.options)?)?;
        (self.report)(function, &compiled);
        Ok(compiled.block)
    }
}
