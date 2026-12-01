// bennett-front's part of the declaration check of the handle interface (docs/HANDLES.md, section 4; docs/design/front.md,
// "The declaration check", rule 7), run on every module before anything else.
#pragma once

namespace llvm {
class Function;
class Module;
} // namespace llvm

namespace bennett {

// In order:
// - removes the claims from every call through a pointer (Claims.h), which is sound for every module;
// - refuses by name a global that redirects a primitive and a call of a primitive's declaration of another type or
//   calling convention (Primitives.h, checkRedirection and checkCallShape);
// - refuses by name a program that uses a function of the removed marker interface (bennett_x and the others), and
//   a module that uses one of the seven interface functions and defines a function without the mark of bennett-cc
//   (UnitMark.h: "compile each unit with bennett-cc, then link");
// - marks the program's apply targets (HandleCalls.h, markApplyTargets), whose calls the writer later translates
//   one device instruction each (translateInterfaceCall);
// - in a module whose every defined function has the mark, gives each primitive whose address the program takes a
//   callable device function, `<name>.address`, internal, whose body is the direct call; every use other than a
//   direct call names it, so that the device writer can mark that address as a single primitive operation. In any
//   other module, ordinary C compiled by clang alone, a call of an effect primitive through a pointer stays refused
//   by name (front/tests/tests/device.rs).
void checkHandleProgram(llvm::Module &module);

// Whether the function is an address entry generated for an interface primitive.
bool isPrimitiveAddress(const llvm::Function &function);

} // namespace bennett
