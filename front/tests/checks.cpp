// Compile a real C++ translation unit against the public header of the handle interface.
#include "bq.h"
#include <llvm/IR/Attributes.h>
#include <cstdlib>
#include <iostream>
#include <type_traits>

static_assert(std::is_same_v<decltype(&bq_alloc), bq_reg (*)(uint64_t)>);
static_assert(std::is_same_v<decltype(&__bennett_effect), void (*)(char)>);
static_assert(std::is_same_v<decltype(&__bennett_exit), void (*)(int)>);

// bq-prefix.h takes the address of every primitive (its __used__ table), so this host program defines them; it never
// calls one.
extern "C" {
bq_reg bq_alloc(uint64_t) { std::abort(); }
void bq_free(bq_reg) { std::abort(); }
uint64_t bq_width(bq_reg) { std::abort(); }
uint64_t bq_measure(bq_reg, uint64_t, uint64_t) { std::abort(); }
void bq_gate(uint64_t, bq_reg, uint64_t, const bq_bit *, uint64_t) { std::abort(); }
void bq_rotate(uint64_t, double, bq_reg, uint64_t, const bq_bit *, uint64_t) { std::abort(); }
void bq_apply(void (*)(void *), uint64_t, bq_reg, const void *, uint64_t, const bq_field *, uint64_t, const bq_bit *,
              uint64_t) {
  std::abort();
}
void __bennett_effect(char) { std::abort(); }
void __bennett_exit(int) { std::abort(); }
void __bennett_out_of_memory(void) { std::abort(); }
void __bennett_bad_argument(void) { std::abort(); }
}

enum class Policy { handled, ignored, refused };
Policy classify(llvm::Attribute::AttrKind kind) {
  // No default: -Werror=switch-enum makes every new LLVM kind demand a decision.
  switch (kind) {
  case llvm::Attribute::EmptyKey:
  case llvm::Attribute::TombstoneKey:
  case llvm::Attribute::None:
  case llvm::Attribute::EndAttrKinds:
    break;
#define BENNETT_ATTRIBUTE(kind, policy, reason) case llvm::Attribute::kind: return Policy::policy;
#include "lowering/Attributes.def"
#undef BENNETT_ATTRIBUTE
  }
  std::abort();
}

int main() {
  unsigned count = 0;
  for (unsigned k = 1; k < llvm::Attribute::EndAttrKinds; ++k) {
    (void)classify(static_cast<llvm::Attribute::AttrKind>(k));
    ++count;
  }
  std::cout << "front checks: C++ header compiled; " << count << " LLVM attribute kinds classified\n";
}
