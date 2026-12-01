// The mark of the declaration check (docs/design/front.md, "The declaration check", rules 6 and 7): bennett-cc attaches
// the metadata `!bennett.cc` to every function it defines in a unit that passed the check, and bennett-front
// requires it of every function defined in a program that uses the handle interface. The mark is per function, so
// that it survives a link as the functions do: llvm-link keeps each function's metadata, and a function from a
// unit that never crossed the check has none, whichever way it reached the program (a link by hand, a bitcode
// archive, a module merged beforehand from checked and unchecked units). A named metadata node for the whole
// module is no evidence: llvm-link keeps it if any one unit had it.
#pragma once

#include <string>
#include <vector>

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

// The modules bennett-front links into one program, the input and each runtime of its own (the floating-point and
// complex helpers), each noted as it is read, before the front changes it or links it: for each, the first function
// it defines without the mark and the first interface function it uses. Whether the program uses the
// handle interface is decided on everything linked, the runtimes included, so that a runtime that calls the
// interface is held to the mark, and holds the input to it, even beside an input that does not call it. The front's
// own runtimes are compiled through bennett-cc (front/CMakeLists.txt); one given at link time must be too, if the
// program uses the interface.
class LinkedMarks {
public:
  // Notes the input as read, before checkHandleProgram, which refuses it alone if it uses the interface and lacks
  // the mark; the front's own functions (`<name>.address`, start-up) come later and are not noted.
  explicit LinkedMarks(const llvm::Module &input);

  // Notes a runtime as read, named by `what` ("the floating-point runtime <path>"), and refuses by name (status 2),
  // naming the function, its module and its location, if what is noted so far uses the interface and defines a
  // function without the mark: before the front looks for the routines it needs in the runtime.
  void note(const llvm::Module &runtime, const std::string &what);

  // Once every runtime is linked: the same refusal if the linked module `linked` uses the interface.
  void require(const llvm::Module &linked) const;

private:
  // Notes `module`; with `refuse`, refuses as `note` says.
  void note(const llvm::Module &module, const std::string &what, bool refuse);

  // What is noted of one module.
  struct Noted {
    std::string unmarked;  // "@f of <what>, at <location>" for its first function without the mark; empty if none
    std::string interface; // the first interface function it uses; empty if none
  };

  // Refuses if `used` (an interface function) is not empty and a noted module defines a function without the mark,
  // naming that of a module that uses the interface itself if one does, else the first.
  void refuseIfUsed(const std::string &used) const;

  std::vector<Noted> noted;
};

} // namespace bennett
