// Every LLVM pass the front runs as a whole: the optimiser, SROA, dead-global removal, the Scalarizer with
// InstCombine, and the scalar simplifiers on one function.
#pragma once

namespace llvm {
class Function;
class Module;
} // namespace llvm

namespace bennett {

// LLVM's O2 pipeline without the vectorisers (the device program has no vector values). Functions that came from
// `clang -O0` lose `optnone` and the `noinline` that comes with it first: the front end, not the user's flags, fixes
// the pipeline. A crash inside LLVM is refused by name.
void optimise(llvm::Module &module);

// SROA on every function: local variables whose address never escapes become values. It rewrites only the
// accesses to those variables; it moves, merges and removes no other load, store or call. Runs before the
// optimiser.
void promoteLocals(llvm::Module &module);

// Deletes globals and functions nothing refers to, then infers attributes again.
void removeDeadGlobals(llvm::Module &module);

// One round of the Scalarizer (vector loads, stores and variable element indices included), InstCombine and
// dead-code elimination over every function.
void scalariseVectors(llvm::Module &module);

// After the lowerings: LLVM's simplifiers on every function, on the instructions the device program will take. They
// share repeated work, merge blocks and turn comparison chains into switches, and move nothing to a path that did
// not have it. A function that calls one that returns twice (`setjmp`) is left as it is.
void shareLowered(llvm::Module &module);

// The same without InstCombine, which would make intrinsics again.
void finishLowered(llvm::Module &module);

// LLVM's scalar simplifiers on one function, including its CFG: SCCP, InstCombine, SimplifyCFG, EarlyCSE and
// aggressive dead-code elimination, to a fixed point of the pipeline's own choosing.
void simplifyDeep(llvm::Function &function);

} // namespace bennett
