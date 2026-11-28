; llvm.vector.reduce.fmaximum and .fminimum, which clang 18 has no builtin for: a NaN element propagates and -0 is
; below +0. `entry(a, b, c)` takes three doubles' bits and returns the bits of the two reductions over <3 x double>
; mixed into one integer; `vector_reductions_nan.c` calls it natively.

define i64 @entry(i64 %a, i64 %b, i64 %c) {
  %x = bitcast i64 %a to double
  %y = bitcast i64 %b to double
  %z = bitcast i64 %c to double
  %v0 = insertelement <3 x double> poison, double %x, i64 0
  %v1 = insertelement <3 x double> %v0, double %y, i64 1
  %v = insertelement <3 x double> %v1, double %z, i64 2
  %max = call double @llvm.vector.reduce.fmaximum.v3f64(<3 x double> %v)
  %min = call double @llvm.vector.reduce.fminimum.v3f64(<3 x double> %v)
  %maxbits = bitcast double %max to i64
  %minbits = bitcast double %min to i64
  %high = mul i64 %maxbits, 1099511628211
  %mixed = xor i64 %high, %minbits
  ret i64 %mixed
}

declare double @llvm.vector.reduce.fmaximum.v3f64(<3 x double>)
declare double @llvm.vector.reduce.fminimum.v3f64(<3 x double>)
