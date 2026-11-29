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

namespace {

// The first of the seven interface functions `module` uses, or empty.
std::string firstInterface(const Module &module) {
  for (const Primitive &primitive : allPrimitives()) {
    const Function *function = module.getFunction(primitive.name);
    if (primitive.group == PrimitiveGroup::Interface && function && !function->use_empty()) {
      return primitive.name;
    }
  }
  return "";
}

} // namespace

LinkedMarks::LinkedMarks(const Module &input) { note(input, "the program", false); }

void LinkedMarks::note(const Module &runtime, const std::string &what) { note(runtime, what, true); }

void LinkedMarks::note(const Module &module, const std::string &what, bool refuse) {
  Noted entry;
  if (const Function *function = firstUnmarked(module)) {
    entry.unmarked = "@" + function->getName().str() + " of " + what + ", at " + locationOf(function);
  }
  entry.interface = firstInterface(module);
  noted.push_back(entry);
  for (const Noted &earlier : noted) {
    if (refuse && !earlier.interface.empty()) {
      refuseIfUsed(earlier.interface);
      return;
    }
  }
}

void LinkedMarks::require(const Module &linked) const { refuseIfUsed(firstInterface(linked)); }

void LinkedMarks::refuseIfUsed(const std::string &used) const {
  if (used.empty()) {
    return;
  }
  const Noted *culprit = nullptr;
  for (const Noted &entry : noted) {
    if (!entry.unmarked.empty() && (!culprit || (culprit->interface.empty() && !entry.interface.empty()))) {
      culprit = &entry;
    }
  }
  if (culprit) {
    fail("the program, with the runtimes the front links into it, uses the handle interface (@" + used +
         "), and the function " + culprit->unmarked +
         ", lacks bennett-cc's mark: its unit has not passed the declaration check (docs/HANDLES.md, section 4); "
         "compile each unit, the runtimes' too, with bennett-cc, then link");
  }
}

} // namespace bennett
