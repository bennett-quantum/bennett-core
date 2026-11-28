#include "UnitMark.h"

#include "Diagnostic.h"
#include "Primitives.h"

#include <llvm/IR/Function.h>
#include <llvm/IR/Metadata.h>
#include <llvm/IR/Module.h>

using namespace llvm;

namespace bennett {

void markDefinitions(Module &module) {
  LLVMContext &context = module.getContext();
  MDNode *mark = MDNode::get(context, MDString::get(context, "passed the declaration check of bennett-cc"));
  for (Function &function : module) {
    if (!function.isDeclaration()) {
      function.setMetadata(driverMark, mark);
    }
  }
}

bool marked(const Function &function) { return function.getMetadata(driverMark) != nullptr; }

const Function *firstUnmarked(const Module &module) {
  for (const Function &function : module) {
    if (!function.isDeclaration() && !marked(function)) {
      return &function;
    }
  }
  return nullptr;
}

bool wholeMarked(const Module &module) {
  bool defines = false;
  for (const Function &function : module) {
    if (!function.isDeclaration()) {
      defines = true;
      if (!marked(function)) {
        return false;
      }
    }
  }
  return defines;
}

void requireMarks(const Module &module, const Function &interface) {
  if (const Function *function = firstUnmarked(module)) {
    misuse("the program uses the handle interface (@" + interface.getName().str() + "), and its function @" +
               function->getName().str() + " lacks bennett-cc's mark: it is in bitcode that did not come from "
               "bennett-cc, or it was linked from such bitcode, so its unit has not passed the declaration check "
               "(docs/HANDLES.md, section 4); compile each unit with bennett-cc, then link",
           function);
  }
}

void requireMarkedRuntime(const Module &program, const Module &runtime, const std::string &what) {
  if (!usesHandleInterface(program)) {
    return;
  }
  if (const Function *function = firstUnmarked(runtime)) {
    misuse("the program uses the handle interface, and the function @" + function->getName().str() + " of " + what +
               " lacks bennett-cc's mark: the runtime was not compiled with bennett-cc, so it has not passed the "
               "declaration check (docs/HANDLES.md, section 4); compile its units with bennett-cc, then link",
           function);
  }
}

} // namespace bennett
