#include "Addresses.h"

#include "Emit.h"

#include <llvm/ADT/MapVector.h>
#include <llvm/ADT/STLExtras.h>
#include <llvm/Analysis/LoopInfo.h>
#include <llvm/IR/Dominators.h>
#include <llvm/IR/IRBuilder.h>
#include <llvm/IR/InstIterator.h>
#include <llvm/IR/IntrinsicInst.h>
#include <llvm/IR/Module.h>
#include <llvm/IR/Operator.h>

#include <algorithm>
#include <vector>

using namespace llvm;

namespace bennett {

namespace {

// The integer that `constant` is on the device, as a constant of its type; null if it names no address or the
// writer has no integer for it.
Constant *resolved(Constant *constant, const ModuleWriter &writer) {
  Type *type = constant->getType();
  if (isa<ConstantData>(constant) || !(type->isPointerTy() || type->isIntegerTy())) {
    return nullptr;
  }
  std::optional<uint64_t> value = writer.constantValue(constant);
  if (!value) {
    return nullptr;
  }
  if (type->isIntegerTy()) {
    return ConstantInt::get(type, *value);
  }
  return ConstantExpr::getIntToPtr(ConstantInt::get(Type::getInt64Ty(type->getContext()), *value), type);
}

void resolveOperands(Instruction &inst, const ModuleWriter &writer) {
  auto *call = dyn_cast<CallBase>(&inst);
  if (isa<IntrinsicInst>(inst)) {
    return; // what the writer reads of the ones that are left is not an address
  }
  for (Use &use : inst.operands()) {
    auto *constant = dyn_cast<Constant>(use.get());
    if (!constant || (call && !call->isDataOperand(&use))) {
      continue;
    }
    if (Constant *value = resolved(constant, writer)) {
      use.set(value);
    }
  }
}

// base + index * scale + ... + constant, one instruction for each step.
void lowerComputation(GetElementPtrInst &computation, const DataLayout &layout) {
  if (computation.getType()->isVectorTy()) {
    return;
  }
  MapVector<Value *, APInt> variables;
  APInt constant(64, 0);
  if (!cast<GEPOperator>(computation).collectOffset(layout, 64, variables, constant)) {
    return;
  }
  IRBuilder<> b(&computation);
  Value *address = computation.getPointerOperand();
  for (auto &[index, scale] : variables) {
    Value *term = b.CreateSExtOrTrunc(index, b.getInt64Ty());
    if (scale != 1) {
      term = b.CreateMul(term, b.getInt(scale));
    }
    address = b.CreateGEP(b.getInt8Ty(), address, term);
  }
  if (constant != 0) {
    address = b.CreateGEP(b.getInt8Ty(), address, b.getInt(constant));
  }
  if (address->getType() != computation.getType()) {
    return;
  }
  if (!address->hasName()) {
    address->takeName(&computation);
  }
  computation.replaceAllUsesWith(address);
  computation.eraseFromParent();
}

// Where to compute a value that `users` read so that a path computes it at most once, and only a path that comes to
// their nearest common dominator: there, or before the outermost loop around it.
Instruction *placeFor(ArrayRef<Use *> uses, const DominatorTree &dominators, const LoopInfo &loops) {
  BasicBlock *common = nullptr;
  for (Use *use : uses) {
    auto *user = cast<Instruction>(use->getUser());
    auto *phi = dyn_cast<PHINode>(user);
    BasicBlock *block = phi ? phi->getIncomingBlock(*use) : user->getParent();
    if (dominators.isReachableFromEntry(block)) {
      common = common ? dominators.findNearestCommonDominator(common, block) : block;
    }
  }
  if (!common) {
    return nullptr;
  }
  while (const Loop *loop = loops.getLoopFor(common)) {
    common = dominators.getNode(loop->getOutermostLoop()->getHeader())->getIDom()->getBlock();
  }
  Instruction *place = common->getTerminator();
  for (Use *use : uses) {
    auto *user = cast<Instruction>(use->getUser());
    if (!isa<PHINode>(user) && user->getParent() == common && user->comesBefore(place)) {
      place = user;
    }
  }
  return place;
}

// The allocations a function makes once, on entry, as one: each is a step on every path, also on those that never
// read it. The first keeps the frame's own address, and each other address is a sum made where it is needed.
void joinFrame(Function &function, const DataLayout &layout) {
  std::vector<AllocaInst *> allocas;
  for (Instruction &inst : function.getEntryBlock()) {
    auto *alloca = dyn_cast<AllocaInst>(&inst);
    if (alloca && alloca->isStaticAlloca() && !alloca->isUsedWithInAlloca() &&
        !layout.getTypeAllocSize(alloca->getAllocatedType()).isScalable()) {
      allocas.push_back(alloca);
    }
  }
  if (allocas.size() < 2) {
    return;
  }
  auto alignment = [](const AllocaInst *alloca) { return std::max(alloca->getAlign(), Align(deviceAllocaAlign)); };
  std::stable_sort(allocas.begin(), allocas.end(),
                   [&](const AllocaInst *a, const AllocaInst *b) { return alignment(a) > alignment(b); });
  std::vector<uint64_t> offsets;
  uint64_t size = 0;
  for (const AllocaInst *alloca : allocas) {
    offsets.push_back(alignTo(size, alignment(alloca)));
    size = offsets.back() + layout.getTypeAllocSize(alloca->getAllocatedType()).getFixedValue() *
                                cast<ConstantInt>(alloca->getArraySize())->getZExtValue();
  }
  IRBuilder<> b(&function.getEntryBlock(), function.getEntryBlock().getFirstInsertionPt());
  AllocaInst *frame = b.CreateAlloca(ArrayType::get(b.getInt8Ty(), size), nullptr, "frame");
  frame->setAlignment(alignment(allocas.front()));
  DominatorTree dominators(function);
  LoopInfo loops(dominators);
  for (size_t i = 0; i < allocas.size(); ++i) {
    std::vector<Use *> uses;
    for (Use &use : allocas[i]->uses()) {
      uses.push_back(&use);
    }
    Value *address = frame;
    if (Instruction *place = offsets[i] == 0 ? nullptr : placeFor(uses, dominators, loops)) {
      IRBuilder<> at(place);
      address = at.CreateInBoundsGEP(at.getInt8Ty(), frame, at.getInt64(offsets[i]));
      address->takeName(allocas[i]);
    }
    allocas[i]->replaceAllUsesWith(address);
    allocas[i]->eraseFromParent();
  }
}

} // namespace

void lowerAddresses(Module &module, const ModuleWriter &writer) {
  const DataLayout &layout = module.getDataLayout();
  for (Function &function : module) {
    if (!function.isDeclaration() && !function.callsFunctionThatReturnsTwice()) {
      joinFrame(function, layout);
    }
    for (Instruction &inst : make_early_inc_range(instructions(function))) {
      resolveOperands(inst, writer);
      if (auto *computation = dyn_cast<GetElementPtrInst>(&inst)) {
        lowerComputation(*computation, layout);
      }
    }
  }
}

} // namespace bennett
