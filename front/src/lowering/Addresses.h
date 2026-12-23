// Address arithmetic made explicit, so that LLVM's simplifiers see the steps the device program would take for it.
#pragma once

namespace llvm {
class Module;
} // namespace llvm

namespace bennett {

class ModuleWriter;

// After the last lowering that makes addresses. The device program has no address modes and no relocations, so:
// - every constant that names a global or a function (but not the callee of a direct call) becomes the integer
//   `writer` gives it. The function addresses a pointer is compared with are then the cases of one `switch`, where
//   LLVM's own relocatable constants leave a chain of comparisons;
// - every address computation becomes its scaled indices, sums and one byte offset, each an instruction.
// - the allocations a function makes once on entry become one.
// It moves no load, store or call. A constant or a computation the writer cannot give stays for it to refuse.
void lowerAddresses(llvm::Module &module, const ModuleWriter &writer);

} // namespace bennett
