// A floating-point runtime of the program's own (`--float-runtime`) whose comparison takes the maximum of two
// magnitudes with a vector reduction (`llvm.vector.reduce.fmax.v2f32` at -O2) to recognise signed zeros. The front
// expands the runtime's reductions before the runtime's own floating-point lowering (front/src/lowering/Reductions.h); the
// maximum left by the expansion is a floating-point operation, which a runtime cannot compute for itself, and the
// front refuses it by name. `__nesf2` returns nonzero exactly when `a != b`, as libgcc's does.
typedef float pair __attribute__((ext_vector_type(2)));

int __nesf2(float a, float b) {
  unsigned x, y;
  __builtin_memcpy(&x, &a, sizeof x);
  __builtin_memcpy(&y, &b, sizeof y);
  if ((x & 0x7fffffffU) > 0x7f800000U || (y & 0x7fffffffU) > 0x7f800000U) return 1;
  pair magnitudes = {__builtin_fabsf(a), __builtin_fabsf(b)};
  float maximum = __builtin_reduce_max(magnitudes);
  unsigned maximum_bits;
  __builtin_memcpy(&maximum_bits, &maximum, sizeof maximum_bits);
  return maximum_bits != 0 && x != y;
}
int __eqsf2(float a, float b) { return __nesf2(a, b); }
