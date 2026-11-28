// The mark of the declaration check (docs/DESIGN.md, "The declaration check", rules 6 and 7): bennett-cc attaches
// the metadata `!bennett.cc` to every function it defines in a unit that passed the check, and bennett-front
// requires it of every function defined in a program that uses the handle interface. The mark is per function, so
// that it survives a link as the functions do: llvm-link keeps each function's metadata, and a function from a
// unit that never crossed the check has none, whichever way it reached the program (a link by hand, a bitcode
// archive, a module merged beforehand from checked and unchecked units). A named metadata node for the whole
// module is no evidence: llvm-link keeps it if any one unit had it.
#pragma once

#include <string>

namespace llvm {
class Function;
class Module;
} // namespace llvm

namespace bennett {

// The metadata kind of the mark.
constexpr const char *driverMark = "bennett.cc";

// bennett-cc: marks every function `module` defines.
void markDefinitions(llvm::Module &module);

// Whether `function` carries the mark.
bool marked(const llvm::Function &function);

// The first function `module` defines without the mark, or null.
const llvm::Function *firstUnmarked(const llvm::Module &module);

// Whether `module` defines a function and every one carries the mark: a program all of whose units came from
// bennett-cc.
bool wholeMarked(const llvm::Module &module);

// Refuses by name (status 2) a program that uses the handle interface and defines a function without the mark,
// naming the function and `interface`, the first interface function it uses.
void requireMarks(const llvm::Module &module, const llvm::Function &interface);

// Refuses by name (status 2) a runtime the front links into `program` (`what` names it: "the floating-point
// runtime <path>") that defines a function without the mark, if `program` uses the handle interface. The front's
// own runtimes are compiled through bennett-cc (front/CMakeLists.txt); one given at link time must be too.
void requireMarkedRuntime(const llvm::Module &program, const llvm::Module &runtime, const std::string &what);

} // namespace bennett
