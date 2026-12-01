// Vector reductions (`llvm.vector.reduce.*`) in ordinary C (docs/design/front.md, "From C to a device program", vector
// values).
#pragma once

namespace llvm {
class Module;
} // namespace llvm

namespace bennett {

// Rewrites every call of a vector reduction over a vector of fixed length, any number of elements, into scalar
// operations on its elements in element order, before floating-point values are lowered (SoftFloat.h), which
// would otherwise take a reduction for an element-wise operation. clang's loop vectoriser writes reductions for
// loops that accumulate (a checksum: a `<4 x i32>` accumulator, started by `insertelement` and ended by
// `llvm.vector.reduce.add`), and `__builtin_reduce_*` writes them at any length (`<3 x i8>`):
// - add, mul, and, or, xor: the binary operation, element 0 first; smax, smin, umax, umin: a comparison and a
//   select. The result over integers does not depend on the order.
// - fadd, fmul: from the start operand, element 0 first, `((start + e0) + e1) + ...`. That is the order an
//   ordered reduction (one without `reassoc`) has; a reduction with `reassoc` may be computed in any order, and
//   this is one of them, which may round otherwise than a native build's (a tree of shuffles). The call's
//   fast-math flags go to each operation.
// - fmax, fmin: `maxnum`, `minnum` (a quiet NaN element is ignored, as the reduction's definition says); fmaximum,
//   fminimum: `maximum`, `minimum` (a NaN propagates); each with the call's fast-math flags, which the
//   floating-point lowering then gives its own composition.
// A reduction over a vector of scalable length is refused by name (no target of the front makes one).
//
// bennett-front runs it twice: before the floating-point lowering, on the program and the complex helpers linked
// into it, and in the lowering (SoftFloat.cpp), on what the floating-point runtime brought (`--float-runtime` takes
// any bitcode), once it is linked and before the runtime's own lowering. A floating-point reduction there becomes
// floating-point operations, which a runtime cannot compute for itself: the runtime's lowering refuses each by name.
void expandReductions(llvm::Module &module);

} // namespace bennett
