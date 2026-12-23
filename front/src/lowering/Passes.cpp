#include "Passes.h"

#include "Diagnostic.h"
#include "Emit.h"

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

namespace {

// What is left as `unreachable` is a stop the device program makes, with the named fault `unreachable`; to LLVM it
// says that no input comes here, and its simplifiers would delete the branch to it. A call in front that they know
// nothing about but that it does not return keeps the branch. The emitter writes nothing for the call.
void keepStops(Module &module) {
  FunctionCallee stop = module.getOrInsertFunction(deviceStop, Type::getVoidTy(module.getContext()));
  cast<Function>(stop.getCallee())->setDoesNotReturn();
  for (Function &function : module) {
    for (BasicBlock &block : function) {
      if (auto *end = dyn_cast<UnreachableInst>(block.getTerminator())) {
        CallInst::Create(stop, "", end)->setDoesNotReturn();
      }
    }
  }
}

void simplifyLowered(Module &module, const char *pipeline) {
  Analyses analyses;
  FunctionPassManager passes;
  if (Error error = analyses.builder.parsePassPipeline(passes, pipeline)) {
    fail("internal: " + toString(std::move(error)));
  }
  for (Function &function : module) {
    if (!function.isDeclaration() && !function.callsFunctionThatReturnsTwice()) {
      passes.run(function, analyses.functions);
    }
  }
}

} // namespace

void shareLowered(Module &module) {
  keepStops(module);
  simplifyLowered(module, "loop(loop-unroll-full),early-cse<memssa>,instcombine<no-verify-fixpoint>,simplifycfg,gvn,"
                          "adce,instcombine<no-verify-fixpoint>,simplifycfg");
}

void finishLowered(Module &module) { simplifyLowered(module, "early-cse<memssa>,simplifycfg,adce"); }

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
