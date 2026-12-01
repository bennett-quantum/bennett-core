#include "Passes.h"

#include "Diagnostic.h"

#include <llvm/Analysis/AliasAnalysis.h>
#include <llvm/IR/Module.h>
#include <llvm/Passes/PassBuilder.h>
#include <llvm/Support/CrashRecoveryContext.h>
#include <llvm/Transforms/InstCombine/InstCombine.h>
#include <llvm/Transforms/Scalar/DCE.h>
#include <llvm/Transforms/Scalar/Scalarizer.h>

#include <string>

using namespace llvm;

namespace bennett {

namespace {

// Fresh analysis managers for one run, with LLVM's default alias analysis.
struct Analyses {
  LoopAnalysisManager loops;
  FunctionAnalysisManager functions;
  CGSCCAnalysisManager sccs;
  ModuleAnalysisManager modules;
  PassBuilder builder;

  explicit Analyses(PipelineTuningOptions tuning = PipelineTuningOptions()) : builder(nullptr, tuning) {
    functions.registerPass([this] { return builder.buildDefaultAAPipeline(); });
    builder.registerModuleAnalyses(modules);
    builder.registerCGSCCAnalyses(sccs);
    builder.registerFunctionAnalyses(functions);
    builder.registerLoopAnalyses(loops);
    builder.crossRegisterProxies(loops, functions, sccs, modules);
  }
  Analyses(const Analyses &) = delete;
  Analyses &operator=(const Analyses &) = delete;

  ModulePassManager parse(const char *pipeline) {
    ModulePassManager passes;
    if (Error error = builder.parsePassPipeline(passes, pipeline)) {
      fail("internal: " + toString(std::move(error)));
    }
    return passes;
  }
};

} // namespace

void optimise(Module &module) {
  for (Function &function : module) {
    if (function.hasFnAttribute(Attribute::OptimizeNone)) {
      function.removeFnAttr(Attribute::OptimizeNone);
      function.removeFnAttr(Attribute::NoInline);
    }
  }
  PipelineTuningOptions tuning;
  tuning.LoopVectorization = false; // the device program has no vector values
  tuning.SLPVectorization = false;
  // LLVM's optimiser has bugs of its own. A crash inside it is reported by name; no device program is written.
  CrashRecoveryContext::Enable();
  CrashRecoveryContext recovery;
  bool finished = recovery.RunSafely([&] {
    Analyses analyses(tuning);
    ModulePassManager passes = analyses.builder.buildPerModuleDefaultPipeline(OptimizationLevel::O2);
    passes.run(module, analyses.modules);
  });
  CrashRecoveryContext::Disable();
  if (!finished) {
    fail("LLVM's optimiser crashed on this module (a bug in LLVM); no device program was written");
  }
}

void promoteLocals(Module &module) {
  Analyses analyses;
  ModulePassManager passes = analyses.parse("function(sroa<preserve-cfg>)");
  passes.run(module, analyses.modules);
}

void removeDeadGlobals(Module &module) {
  Analyses analyses;
  ModulePassManager passes = analyses.parse("globaldce,cgscc(function-attrs)");
  passes.run(module, analyses.modules);
}

void scalariseVectors(Module &module) {
  Analyses analyses;
  ScalarizerPassOptions options;
  options.ScalarizeLoadStore = true;
  options.ScalarizeVariableInsertExtract = true;
  FunctionPassManager passes;
  passes.addPass(ScalarizerPass(options));
  passes.addPass(InstCombinePass());
  passes.addPass(DCEPass());
  ModulePassManager modulePasses;
  modulePasses.addPass(createModuleToFunctionPassAdaptor(std::move(passes)));
  modulePasses.run(module, analyses.modules);
}

void simplifyDeep(Function &function) {
  Analyses analyses;
  FunctionPassManager passes;
  if (Error error = analyses.builder.parsePassPipeline(
          passes, "sccp,instcombine,simplifycfg,early-cse,instcombine,simplifycfg,adce,instcombine,simplifycfg")) {
    fail("internal: " + toString(std::move(error)));
  }
  passes.run(function, analyses.functions);
}

} // namespace bennett
