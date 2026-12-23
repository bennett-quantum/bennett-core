// llvm.memset, llvm.memcpy and llvm.memmove as loads and stores of the device program's words.
#pragma once

namespace llvm {
class MemCpyInst;
class MemMoveInst;
class MemSetInst;
} // namespace llvm

namespace bennett {

// Each writes the loads, stores and loops of `call` before it and leaves the call for the caller to delete. A size
// known here is done in the widest words the device program has, 16 bytes, and one word of each smaller size for
// the rest: every instruction costs a step, whatever its width, and memory has no alignment. A size known only at
// run time is done byte by byte, as LLVM's own expansion does it.
void expandMemSet(llvm::MemSetInst &call);
void expandMemCpy(llvm::MemCpyInst &call);
// False if LLVM cannot expand it (between address spaces).
bool expandMemMove(llvm::MemMoveInst &call);

} // namespace bennett
