// A floating-point runtime of the program's own (`--float-runtime`) whose comparison sums four byte differences
// with a vector reduction (`llvm.vector.reduce.add.v4i32` at -O2): the front expands the reductions the runtime
// brings as well (front/src/lowering/Reductions.h). `__nesf2` returns nonzero exactly when `a != b`, as libgcc's does.
typedef unsigned char bytes __attribute__((ext_vector_type(4)));
typedef unsigned words __attribute__((ext_vector_type(4)));

int __nesf2(float a, float b) {
  unsigned x, y;
  __builtin_memcpy(&x, &a, 4);
  __builtin_memcpy(&y, &b, 4);
  unsigned ax = x & 0x7fffffff, ay = y & 0x7fffffff;
  if (ax > 0x7f800000 || ay > 0x7f800000) return 1;
  if (!(ax | ay)) return 0;
  bytes v;
  unsigned different = x ^ y;
  __builtin_memcpy(&v, &different, 4);
  return (int)__builtin_reduce_add(__builtin_convertvector(v, words));
}
int __eqsf2(float a, float b) { return __nesf2(a, b); }
