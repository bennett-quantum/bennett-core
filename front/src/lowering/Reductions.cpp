#include "Reductions.h"

#include "Diagnostic.h"

#include <llvm/IR/DerivedTypes.h>
#include <llvm/IR/IRBuilder.h>
#include <llvm/IR/InstIterator.h>
#include <llvm/IR/IntrinsicInst.h>
#include <llvm/IR/Module.h>

#include <optional>
#include <string>
#include <vector>

using namespace llvm;

namespace bennett {

namespace {

// How a reduction combines two elements, and whether it starts from an operand of its own.
struct Combine {
  enum Kind { Binary, Compare, Float, FloatIntrinsic };
  Kind kind = Binary;
  Instruction::BinaryOps binary = Instruction::Add; // Binary, Float
  CmpInst::Predicate predicate = CmpInst::ICMP_SGT;  // Compare: select the left element where it holds
  Intrinsic::ID intrinsic = Intrinsic::not_intrinsic; // FloatIntrinsic
  bool start = false;                                 // fadd and fmul take the start value first
};

std::optional<Combine> combineOf(Intrinsic::ID id) {
  auto binary = [](Instruction::BinaryOps op) { return Combine{Combine::Binary, op}; };
  auto compare = [](CmpInst::Predicate p) { return Combine{Combine::Compare, Instruction::Add, p}; };
  auto floatIntrinsic = [](Intrinsic::ID f) {
    return Combine{Combine::FloatIntrinsic, Instruction::FAdd, CmpInst::ICMP_SGT, f};
  };
  switch (id) {
  case Intrinsic::vector_reduce_add:
    return binary(Instruction::Add);
  case Intrinsic::vector_reduce_mul:
    return binary(Instruction::Mul);
  case Intrinsic::vector_reduce_and:
    return binary(Instruction::And);
  case Intrinsic::vector_reduce_or:
    return binary(Instruction::Or);
  case Intrinsic::vector_reduce_xor:
    return binary(Instruction::Xor);
  case Intrinsic::vector_reduce_smax:
    return compare(CmpInst::ICMP_SGT);
  case Intrinsic::vector_reduce_smin:
    return compare(CmpInst::ICMP_SLT);
  case Intrinsic::vector_reduce_umax:
    return compare(CmpInst::ICMP_UGT);
  case Intrinsic::vector_reduce_umin:
    return compare(CmpInst::ICMP_ULT);
  case Intrinsic::vector_reduce_fadd:
    return Combine{Combine::Float, Instruction::FAdd, CmpInst::ICMP_SGT, Intrinsic::not_intrinsic, true};
  case Intrinsic::vector_reduce_fmul:
    return Combine{Combine::Float, Instruction::FMul, CmpInst::ICMP_SGT, Intrinsic::not_intrinsic, true};
  case Intrinsic::vector_reduce_fmax:
    return floatIntrinsic(Intrinsic::maxnum);
  case Intrinsic::vector_reduce_fmin:
    return floatIntrinsic(Intrinsic::minnum);
  case Intrinsic::vector_reduce_fmaximum:
    return floatIntrinsic(Intrinsic::maximum);
  case Intrinsic::vector_reduce_fminimum:
    return floatIntrinsic(Intrinsic::minimum);
  default:
    return std::nullopt; // not a reduction
  }
}

void expand(IntrinsicInst *call, const Combine &how) {
  Value *vector = call->getArgOperand(how.start ? 1 : 0);
  auto *fixed = dyn_cast<FixedVectorType>(vector->getType());
  if (!fixed) {
    notHandled("a vector reduction (@" + call->getCalledFunction()->getName().str() + ") over a vector of scalable "
                   "length",
               call);
  }
  IRBuilder<> b(call);
  if (isa<FPMathOperator>(call)) {
    b.setFastMathFlags(call->getFastMathFlags());
  }
  Value *result = how.start ? call->getArgOperand(0) : nullptr;
  for (unsigned lane = 0; lane < fixed->getNumElements(); ++lane) {
    Value *element = b.CreateExtractElement(vector, lane);
    if (!result) {
      result = element;
      continue;
    }
    switch (how.kind) {
    case Combine::Binary:
    case Combine::Float:
      result = b.CreateBinOp(how.binary, result, element);
      break;
    case Combine::Compare:
      result = b.CreateSelect(b.CreateICmp(how.predicate, result, element), result, element);
      break;
    case Combine::FloatIntrinsic:
      result = b.CreateBinaryIntrinsic(how.intrinsic, result, element);
      break;
    }
  }
  if (!result) {
    fail("internal: a vector reduction over no element");
  }
  result->takeName(call);
  call->replaceAllUsesWith(result);
  call->eraseFromParent();
}

} // namespace

void expandReductions(Module &module) {
  std::vector<std::pair<IntrinsicInst *, Combine>> calls;
  for (Function &function : module) {
    for (Instruction &inst : instructions(function)) {
      if (auto *call = dyn_cast<IntrinsicInst>(&inst)) {
        if (std::optional<Combine> how = combineOf(call->getIntrinsicID())) {
          calls.emplace_back(call, *how);
        }
      }
    }
  }
  for (auto &[call, how] : calls) {
    expand(call, how);
  }
}

} // namespace bennett
