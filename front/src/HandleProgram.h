// bennett-front's part of the declaration check of the handle interface (docs/HANDLES.md, section 4; docs/DESIGN.md,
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
//   direct call names it, so that the device writer can mark that address as a single primitive operation. Any
//   other module keeps the old layer's behaviour for the effect primitives (docs/MARKERS.md).
void checkHandleProgram(llvm::Module &module);

// Whether the function is an address entry generated for an interface primitive.
bool isPrimitiveAddress(const llvm::Function &function);

// Whether the old layer's classification (Classify.h: refuseQubitArgumentsLoweredAway and classify) runs on `module`:
// only when `module` uses a marker function (docs/MARKERS.md) or has a local variable with the qubit variables'
// metadata (Taint.h). Those are the classification's only sources of a dependence on a qubit; without them it would
// find none and classify no instruction. Every other module, ordinary C compiled by plain clang included, runs only
// the SROA the classification starts with (Passes.h, promoteLocals) and the rest of the pipeline. The check against
// mixing the two interfaces (checkHandleProgram) is unchanged and runs first. Measured on Grover over SQLite
// (docs/DESIGN.md, "Translating the handle interface"): the front took 382 s with the classification and 63 s
// without.
bool runsQubitClassification(const llvm::Module &module);

} // namespace bennett
