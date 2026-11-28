// bennett-front's part of the declaration check of the handle interface (docs/HANDLES.md, section 4; docs/DESIGN.md,
// "The declaration check", rule 7), run on every module before anything else.
#pragma once

namespace llvm {
class Module;
} // namespace llvm

namespace bennett {

// In order:
// - removes the claims from every call through a pointer (Claims.h), which is sound for every module;
// - refuses by name a global that redirects a primitive and a call of a primitive's declaration of another type or
//   calling convention (Primitives.h, checkRedirection and checkCallShape);
// - refuses by name a module that uses one of the seven interface functions and lacks the mark of bennett-cc
//   ("compile each unit with bennett-cc"), and a program that uses both the marker interface (docs/MARKERS.md) and
//   the handle interface;
// - marks the program's apply targets (HandleCalls.h, markApplyTargets), whose calls the writer later translates
//   one device instruction each (translateInterfaceCall);
// - in a module with the mark, gives each primitive whose address the program takes a callable device function,
//   `<name>.address`, internal, whose body is the direct call; every use other than a direct call names it, so that
//   a call through a pointer reaches the primitive as a direct call does. A module without the mark keeps the old
//   layer's behaviour for the effect primitives (docs/MARKERS.md).
void checkHandleProgram(llvm::Module &module);

// Whether the old layer's classification (Classify.h: refuseQubitArgumentsLoweredAway and classify) runs on `module`.
// It does not for a module with the mark of bennett-cc that uses no marker function (docs/MARKERS.md) and has no
// local variable with the qubit variables' metadata (Taint.h): those are the classification's only sources of a
// dependence on a qubit, so it would find none and classify no instruction. bennett-front then runs only the SROA the
// classification starts with (Passes.h, promoteLocals) and the rest of the pipeline as for every C program. The
// check against mixing the two interfaces (checkHandleProgram) is unchanged and runs first. Measured on Grover over
// SQLite: the classification's alias analysis took most of the front's time on the linked amalgamation.
bool runsQubitClassification(const llvm::Module &module);

} // namespace bennett
