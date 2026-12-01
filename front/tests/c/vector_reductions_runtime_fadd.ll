; A floating-point runtime of the program's own (`--float-runtime`) whose comparison sums two magnitudes with an
; ordered reduction over a vector of fixed length, `llvm.vector.reduce.fadd.v2f32`, which clang 18 writes from no C
; at this length. The front expands it before the runtime's own floating-point lowering (front/src/lowering/Reductions.h);
; the addition left by the expansion is a floating-point operation, which a runtime cannot compute for itself, and
; the front refuses it by name. `__nesf2` returns nonzero exactly when `a != b`, as libgcc's does. 2139095040 is
; 0x7f800000, the bits of +infinity: a magnitude above it is a NaN.
target datalayout = "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128"
target triple = "x86_64-pc-linux-gnu"

define i32 @__nesf2(float %a, float %b) {
entry:
  %x = bitcast float %a to i32
  %y = bitcast float %b to i32
  %ma = call float @llvm.fabs.f32(float %a)
  %mx = bitcast float %ma to i32
  %nan.a = icmp ugt i32 %mx, 2139095040
  br i1 %nan.a, label %done, label %second

second:
  %mb = call float @llvm.fabs.f32(float %b)
  %my = bitcast float %mb to i32
  %nan.b = icmp ugt i32 %my, 2139095040
  br i1 %nan.b, label %done, label %ordered

ordered:
  %v0 = insertelement <2 x float> poison, float %ma, i64 0
  %v = insertelement <2 x float> %v0, float %mb, i64 1
  %sum = call float @llvm.vector.reduce.fadd.v2f32(float 0.0, <2 x float> %v)
  %sum.bits = bitcast float %sum to i32
  %nonzero = icmp ne i32 %sum.bits, 0
  %differ = icmp ne i32 %x, %y
  %both = and i1 %differ, %nonzero
  %r = zext i1 %both to i32
  br label %done

done:
  %result = phi i32 [ 1, %entry ], [ 1, %second ], [ %r, %ordered ]
  ret i32 %result
}

define i32 @__eqsf2(float %a, float %b) {
  %r = call i32 @__nesf2(float %a, float %b)
  ret i32 %r
}

declare float @llvm.fabs.f32(float)
declare float @llvm.vector.reduce.fadd.v2f32(float, <2 x float>)
