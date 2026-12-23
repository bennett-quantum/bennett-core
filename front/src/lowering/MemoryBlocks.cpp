#include "MemoryBlocks.h"

#include "Emit.h"

#include <llvm/Analysis/TargetTransformInfo.h>
#include <llvm/Analysis/TargetTransformInfoImpl.h>
#include <llvm/IR/IRBuilder.h>
#include <llvm/IR/IntrinsicInst.h>
#include <llvm/IR/Module.h>
#include <llvm/Transforms/Utils/BasicBlockUtils.h>
#include <llvm/Transforms/Utils/LowerMemIntrinsics.h>

#include <vector>

using namespace llvm;

namespace bennett {

namespace {

constexpr unsigned wordBytes = deviceMaxBits / 8;

// What LLVM's expansion of memcpy asks its target: the type of the loop's accesses and of the rest's.
struct DeviceWords : TargetTransformInfoImplCRTPBase<DeviceWords> {
  explicit DeviceWords(const DataLayout &layout) : TargetTransformInfoImplCRTPBase(layout) {}

  Type *getMemcpyLoopLoweringType(LLVMContext &context, Value *length, unsigned, unsigned, unsigned, unsigned,
                                  std::optional<uint32_t>) const {
    return Type::getIntNTy(context, isa<ConstantInt>(length) ? deviceMaxBits : 8);
  }

  void getMemcpyLoopResidualLoweringType(SmallVectorImpl<Type *> &types, LLVMContext &context, unsigned bytes,
                                         unsigned, unsigned, unsigned, unsigned, std::optional<uint32_t>) const {
    for (unsigned size = wordBytes; size != 0; size /= 2) {
      for (; bytes >= size; bytes -= size) {
        types.push_back(Type::getIntNTy(context, 8 * size));
      }
    }
  }
};

// `byte` in every byte of a word of `type`.
Value *splat(IRBuilder<> &b, Value *byte, IntegerType *type) {
  Value *ones = ConstantInt::get(type, APInt::getSplat(type->getBitWidth(), APInt(8, 1)));
  return b.CreateMul(b.CreateZExt(byte, type), ones);
}

} // namespace

void expandMemSet(MemSetInst &call) {
  auto *length = dyn_cast<ConstantInt>(call.getLength());
  if (!length) {
    expandMemSetAsLoop(&call);
    return;
  }
  uint64_t bytes = length->getZExtValue();
  uint64_t words = bytes / wordBytes;
  IRBuilder<> b(&call);
  Type *byte = b.getInt8Ty();
  Value *start = call.getRawDest();
  // The widest word that is stored; the narrower ones are its low bytes.
  Value *value = nullptr;
  auto store = [&](IRBuilder<> &at, Value *address, unsigned size) {
    at.CreateAlignedStore(at.CreateTrunc(value, at.getIntNTy(8 * size)), address, Align(1), call.isVolatile());
  };
  uint64_t done = 0;
  for (unsigned size = wordBytes; size != 0; size /= 2) {
    if (bytes - done < size) {
      continue;
    }
    if (!value) {
      value = splat(b, call.getValue(), b.getIntNTy(8 * size));
    }
    if (size == wordBytes && words > 1) {
      BasicBlock *before = call.getParent();
      BasicBlock *after = SplitBlock(before, &call);
      BasicBlock *loop = BasicBlock::Create(call.getContext(), "memset.words", before->getParent(), after);
      before->getTerminator()->setSuccessor(0, loop);
      IRBuilder<> l(loop);
      PHINode *offset = l.CreatePHI(b.getInt64Ty(), 2);
      store(l, l.CreateInBoundsGEP(byte, start, offset), wordBytes);
      Value *next = l.CreateNUWAdd(offset, b.getInt64(wordBytes));
      l.CreateCondBr(l.CreateICmpULT(next, b.getInt64(words * wordBytes)), loop, after);
      offset->addIncoming(b.getInt64(0), before);
      offset->addIncoming(next, loop);
      b.SetInsertPoint(&call);
      done = words * wordBytes;
      continue;
    }
    store(b, b.CreateInBoundsGEP(byte, start, b.getInt64(done)), size);
    done += size;
  }
}

void expandMemCpy(MemCpyInst &call) {
  expandMemCpyAsLoop(&call, TargetTransformInfo(DeviceWords(call.getModule()->getDataLayout())));
}

bool expandMemMove(MemMoveInst &call) {
  return expandMemMoveAsLoop(&call, TargetTransformInfo(call.getModule()->getDataLayout()));
}

} // namespace bennett
