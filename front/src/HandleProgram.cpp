#include "HandleProgram.h"

#include "Claims.h"
#include "Diagnostic.h"
#include "HandleCalls.h"
#include "Markers.h"
#include "Primitives.h"
#include "Taint.h"
#include "UnitMark.h"

#include <llvm/IR/Function.h>
#include <llvm/IR/IRBuilder.h>
#include <llvm/IR/InstIterator.h>
#include <llvm/IR/InstrTypes.h>
#include <llvm/IR/Instructions.h>
#include <llvm/IR/Module.h>

#include <string>
#include <vector>

using namespace llvm;

namespace bennett {

namespace {

constexpr const char *primitiveAddress = "bennett.primitive_address";

// Whether the program uses `function` other than as the target of a direct call: then a call through a pointer
// may reach it.
bool addressTaken(const Function &function) {
  for (const Use &use : function.uses()) {
    const auto *call = dyn_cast<CallBase>(use.getUser());
    if (!call || !call->isCallee(&use)) {
      return true;
    }
  }
  return false;
}

// The first interface function the module uses, if any.
const Function *firstInterfaceFunction(const Module &module) {
  for (const Primitive &primitive : allPrimitives()) {
    const Function *function = module.getFunction(primitive.name);
    if (primitive.group == PrimitiveGroup::Interface && function && !function->use_empty()) {
      return function;
    }
  }
  return nullptr;
}

const Value *firstUse(const Function &function) {
  for (const User *user : function.users()) {
    if (isa<CallBase>(user)) {
      return user;
    }
  }
  return &function;
}

// The functions of the marker interface, which was removed: bennett_ and one of these.
constexpr const char *removedMarkers[] = {"x",  "h",  "z",  "s",       "sdg",           "t",  "tdg",
                                          "rx", "ry", "rz", "measure", "measure_bytes", "bit"};

// Refuses by name a program that uses a function of the removed marker interface. A declaration nothing uses is
// no use.
void refuseMarkers(const Module &module) {
  for (const Function &function : module) {
    if (function.use_empty() || !function.getName().starts_with("bennett_")) {
      continue;
    }
    StringRef rest = function.getName().drop_front(StringRef("bennett_").size());
    for (const char *marker : removedMarkers) {
      if (rest == marker) {
        misuse("the program uses @" + function.getName().str() +
                   " of the marker interface, which was removed; write quantum C with the handle interface of "
                   "bq.h (docs/HANDLES.md)",
               firstUse(function));
      }
    }
  }
}

// Gives each primitive whose address the program takes a callable device function (HandleProgram.h). Only in a
// module from bennett-cc: on the marker path a call of a device function through a pointer stays refused by name
// (front/tests/tests/device.rs), as the old layer has it.
void giveAddresses(Module &module) {
  for (const Primitive &primitive : allPrimitives()) {
    Function *function = module.getFunction(primitive.name);
    if (!function || !addressTaken(*function)) {
      continue;
    }
    Function *address = Function::Create(function->getFunctionType(), GlobalValue::InternalLinkage,
                                         std::string(primitive.name) + ".address", module);
    // A pointer call uses the original ABI, including extension of narrow parameters.
    address->setAttributes(function->getAttributes());
    address->addFnAttr(primitiveAddress);
    BasicBlock *entry = BasicBlock::Create(module.getContext(), "entry", address);
    IRBuilder<> builder(entry);
    std::vector<Value *> args;
    for (Argument &arg : address->args()) {
      args.push_back(&arg);
    }
    CallInst *call = builder.CreateCall(function, args);
    if (function->doesNotReturn()) {
      call->setDoesNotReturn();
      address->setDoesNotReturn();
      builder.CreateUnreachable();
    } else if (function->getReturnType()->isVoidTy()) {
      builder.CreateRetVoid();
    } else {
      builder.CreateRet(call);
    }
    function->replaceUsesWithIf(address, [](Use &use) {
      const auto *user = dyn_cast<CallBase>(use.getUser());
      return !user || !user->isCallee(&use);
    });
  }
}

} // namespace

void checkHandleProgram(Module &module) {
  removePointerCallClaims(module);
  checkRedirection(module);
  checkCallShape(module);
  refuseMarkers(module);
  const Function *handle = firstInterfaceFunction(module);
  if (handle) {
    requireMarks(module, *handle);
  }
  // The apply targets, from the module as compiled, before any lowering (HandleCalls.h); then the primitives'
  // device functions, which are never targets (none has the type of one).
  for (Function &function : module) {
    function.removeFnAttr(primitiveAddress);
  }
  markApplyTargets(module);
  if (wholeMarked(module)) {
    giveAddresses(module);
  }
}

bool isPrimitiveAddress(const Function &function) {
  return function.hasFnAttribute(primitiveAddress);
}

bool runsQubitClassification(const Module &module) {
  for (const Function &function : module) {
    if (!function.use_empty() && markerOf(&function)) {
      return true;
    }
    for (const Instruction &inst : instructions(function)) {
      if (isa<AllocaInst>(inst) && inst.getMetadata(qubitMetadata)) {
        return true;
      }
    }
  }
  return false;
}

} // namespace bennett
