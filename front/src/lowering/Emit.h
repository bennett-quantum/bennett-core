// Writing the device program's text form. `bennett-front` only writes text; the one reader and validator
// of the device program are in crates/ir.
#pragma once

#include <cstdint>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <vector>

namespace llvm {
class BasicBlock;
class Constant;
class DataLayout;
class Function;
class GlobalVariable;
class Instruction;
class Module;
class Type;
class Value;
} // namespace llvm

namespace bennett {

struct Options {
  uint64_t stackBytes = 0; // memory above the static data, for the stack
};

// The widest integer of the device program.
inline constexpr unsigned deviceMaxBits = 128;

// The alignment of every `alloca` result in the device program (docs/SYNTAX.md). A wider alignment is
// made by allocating more and rounding the address up.
inline constexpr uint64_t deviceAllocaAlign = 8;

// A call that marks a stop for LLVM's simplifiers (Passes.cpp): no instruction of the device program. C cannot name it.
inline constexpr const char *deviceStop = "__bennett.stop";

// Unique names in one scope, made from LLVM names where they are usable.
class Namer {
public:
  std::string fresh(const std::string &hint);

private:
  std::set<std::string> used;
  std::map<std::string, unsigned> next; // the last suffix given for each base
};

class ModuleWriter {
public:
  ModuleWriter(llvm::Module &module, const Options &options);

  // The whole program text.
  std::string write();

  const Options &options;
  const llvm::DataLayout &layout() const;
  std::string functionName(const llvm::Function *function) const;
  // Refuses to take the address of `function` if LLVM may assume more alignment of it than its device
  // address (its index plus 1) has.
  void checkFunctionAddress(const llvm::Function *function) const;
  // The integer an LLVM constant denotes: integers, null, addresses of globals and functions, and constant
  // expressions over them. Undefined values denote 0.
  std::optional<uint64_t> constantValue(const llvm::Constant *constant) const;

private:
  llvm::Module &module;
  std::map<const llvm::Function *, std::string> names;
  std::map<const llvm::Function *, uint64_t> indices;
  std::map<const llvm::GlobalVariable *, uint64_t> addresses;
  Namer functionNames;
  uint64_t staticEnd = 0;
  size_t definedCount = 0;

  void layoutGlobals();
  std::string dataSegments() const;
};

// Writes one function body.
class BodyWriter {
public:
  BodyWriter(ModuleWriter &module, const llvm::Function *function);

  // The whole `func` text of an ordinary LLVM function.
  std::string function();

  // Naming. `operand` is a slot or an untyped constant; `typed` a slot or a typed constant.
  std::string slot(const llvm::Value *value);
  std::string operand(const llvm::Value *value);
  std::string typed(const llvm::Value *value);
  std::string fresh(const std::string &hint) { return "%" + names.fresh(hint); }
  void bind(const llvm::Value *value, const std::string &slotName) { slots[value] = slotName; }
  void alias(const llvm::Value *value, const llvm::Value *to) { aliases[value] = to; }
  static unsigned widthOf(const llvm::Type *type, const llvm::Value *at);
  static std::string intType(unsigned bits) { return "i" + std::to_string(bits); }

  void line(const std::string &text) { out += "    " + text + "\n"; }
  // Lowers one non-terminator; the result, if any, is named slot(&inst).
  void instruction(const llvm::Instruction &inst);
  // Values that read as other values: casts that change nothing.
  void findAliases(const llvm::Function &function);

  std::string out;

protected:
  ModuleWriter &module;
  const llvm::Function *current;
  Namer names;
  std::map<const llvm::Value *, std::string> slots;
  std::map<const llvm::Value *, const llvm::Value *> aliases;
  std::map<const llvm::BasicBlock *, std::string> labels;

  const llvm::Value *resolve(const llvm::Value *value) const;
  std::string label(const llvm::BasicBlock *block);
  std::string target(const llvm::BasicBlock *from, const llvm::BasicBlock *to);
  std::string header(const llvm::Function &function);
  void terminator(const llvm::Instruction &term);
  void body(const llvm::Function &function);
  void call(const llvm::Instruction &inst);
  void address(const llvm::Instruction &inst);
};

} // namespace bennett
