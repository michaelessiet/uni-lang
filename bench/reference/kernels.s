// Hand-written ARM64 (Apple Silicon) kernels. Driver/arg parsing lives in bench_asm.c.
.text

// uint64_t fib_asm(uint64_t n)
// Second recursive call is turned into a loop: acc += fib(n-1); n -= 2
.globl _fib_asm
.p2align 2
_fib_asm:
    cmp     x0, #2
    b.lo    2f
    stp     x29, x30, [sp, #-32]!
    stp     x19, x20, [sp, #16]
    mov     x29, sp
    mov     x19, x0
    mov     x20, #0
1:  sub     x0, x19, #1
    bl      _fib_asm
    add     x20, x20, x0
    sub     x19, x19, #2
    cmp     x19, #2
    b.hs    1b
    add     x0, x20, x19
    ldp     x19, x20, [sp, #16]
    ldp     x29, x30, [sp], #32
2:  ret

// uint64_t sieve_asm(uint8_t *flags, uint64_t n)   flags = n+1 zeroed bytes
.globl _sieve_asm
.p2align 2
_sieve_asm:
    mov     x2, #2
    mov     w9, #1
Lsv_outer:
    mul     x3, x2, x2
    cmp     x3, x1
    b.hi    Lsv_count
    ldrb    w4, [x0, x2]
    cbnz    w4, Lsv_next
Lsv_mark:
    strb    w9, [x0, x3]
    add     x3, x3, x2
    cmp     x3, x1
    b.ls    Lsv_mark
Lsv_next:
    add     x2, x2, #1
    b       Lsv_outer
Lsv_count:
    mov     x5, #0
    mov     x2, #2
    add     x6, x1, #1
Lsv_vec:                            // NEON: count zero bytes 16 at a time
    add     x7, x2, #16
    cmp     x7, x6
    b.hi    Lsv_tail
    ldr     q0, [x0, x2]
    cmeq    v0.16b, v0.16b, #0
    ushr    v0.16b, v0.16b, #7
    uaddlv  h0, v0.16b
    fmov    w8, s0
    add     x5, x5, x8
    mov     x2, x7
    b       Lsv_vec
Lsv_tail:
    cmp     x2, x6
    b.hs    Lsv_done
    ldrb    w4, [x0, x2]
    cmp     w4, #0
    cinc    x5, x5, eq
    add     x2, x2, #1
    b       Lsv_tail
Lsv_done:
    mov     x0, x5
    ret

// uint64_t mandel_asm(int w, int h, int maxit)
.globl _mandel_asm
.p2align 2
_mandel_asm:
    scvtf   d16, w0
    scvtf   d17, w1
    fmov    d18, #2.0
    fmov    d19, #3.0
    fmov    d20, #4.0
    fmov    d21, #1.0
    mov     x3, #0                  // total
    mov     w4, #0                  // py
Lmb_y:
    cmp     w4, w1
    b.ge    Lmb_done
    scvtf   d0, w4
    fdiv    d0, d0, d17
    fmul    d0, d0, d18
    fsub    d22, d0, d21            // y0
    mov     w5, #0                  // px
Lmb_x:
    cmp     w5, w0
    b.ge    Lmb_xend
    scvtf   d0, w5
    fdiv    d0, d0, d16
    fmul    d0, d0, d19
    fsub    d23, d0, d18            // x0
    movi    d1, #0                  // x
    movi    d2, #0                  // y
    mov     w6, #0                  // it
Lmb_it:
    cmp     w6, w2
    b.ge    Lmb_itend
    fmul    d3, d1, d1              // x2
    fmul    d4, d2, d2              // y2
    fadd    d5, d3, d4
    fcmp    d5, d20
    b.gt    Lmb_itend
    fadd    d6, d1, d1
    fmul    d6, d6, d2
    fadd    d2, d6, d22             // y = 2xy + y0
    fsub    d1, d3, d4
    fadd    d1, d1, d23             // x = x2 - y2 + x0
    add     w6, w6, #1
    b       Lmb_it
Lmb_itend:
    add     x3, x3, x6
    add     w5, w5, #1
    b       Lmb_x
Lmb_xend:
    add     w4, w4, #1
    b       Lmb_y
Lmb_done:
    mov     x0, x3
    ret

// float dot_asm(const float *a, const float *b, size_t n)
// NEON, 8 independent accumulators, 32 floats per iteration, fused multiply-add
.globl _dot_asm
.p2align 2
_dot_asm:
    movi    v0.4s, #0
    movi    v1.4s, #0
    movi    v2.4s, #0
    movi    v3.4s, #0
    movi    v4.4s, #0
    movi    v5.4s, #0
    movi    v6.4s, #0
    movi    v7.4s, #0
    lsr     x3, x2, #5
    cbz     x3, Ldot_reduce
Ldot_loop:
    ldp     q16, q17, [x0], #32
    ldp     q18, q19, [x0], #32
    ldp     q20, q21, [x0], #32
    ldp     q22, q23, [x0], #32
    ldp     q24, q25, [x1], #32
    ldp     q26, q27, [x1], #32
    ldp     q28, q29, [x1], #32
    ldp     q30, q31, [x1], #32
    fmla    v0.4s, v16.4s, v24.4s
    fmla    v1.4s, v17.4s, v25.4s
    fmla    v2.4s, v18.4s, v26.4s
    fmla    v3.4s, v19.4s, v27.4s
    fmla    v4.4s, v20.4s, v28.4s
    fmla    v5.4s, v21.4s, v29.4s
    fmla    v6.4s, v22.4s, v30.4s
    fmla    v7.4s, v23.4s, v31.4s
    subs    x3, x3, #1
    b.ne    Ldot_loop
Ldot_reduce:
    fadd    v0.4s, v0.4s, v1.4s
    fadd    v2.4s, v2.4s, v3.4s
    fadd    v4.4s, v4.4s, v5.4s
    fadd    v6.4s, v6.4s, v7.4s
    fadd    v0.4s, v0.4s, v2.4s
    fadd    v4.4s, v4.4s, v6.4s
    fadd    v0.4s, v0.4s, v4.4s
    faddp   v0.4s, v0.4s, v0.4s
    faddp   s0, v0.2s
    and     x2, x2, #31
    cbz     x2, Ldot_done
Ldot_tail:
    ldr     s4, [x0], #4
    ldr     s5, [x1], #4
    fmadd   s0, s4, s5, s0
    subs    x2, x2, #1
    b.ne    Ldot_tail
Ldot_done:
    ret

// Node { Node *l, *r; }
// Node *make_asm(int depth)
.globl _make_asm
.p2align 2
_make_asm:
    stp     x29, x30, [sp, #-32]!
    stp     x19, x20, [sp, #16]
    mov     x29, sp
    mov     w19, w0
    mov     x0, #16
    bl      _malloc
    mov     x20, x0
    cbnz    w19, 1f
    stp     xzr, xzr, [x20]
    b       2f
1:  sub     w0, w19, #1
    bl      _make_asm
    str     x0, [x20]
    sub     w0, w19, #1
    bl      _make_asm
    str     x0, [x20, #8]
2:  mov     x0, x20
    ldp     x19, x20, [sp, #16]
    ldp     x29, x30, [sp], #32
    ret

// uint64_t check_asm(const Node *n)
.globl _check_asm
.p2align 2
_check_asm:
    ldr     x1, [x0]
    cbnz    x1, 1f
    mov     x0, #1
    ret
1:  stp     x29, x30, [sp, #-32]!
    stp     x19, x20, [sp, #16]
    mov     x29, sp
    ldr     x19, [x0, #8]
    mov     x0, x1
    bl      _check_asm
    mov     x20, x0
    mov     x0, x19
    bl      _check_asm
    add     x0, x0, x20
    add     x0, x0, #1
    ldp     x19, x20, [sp, #16]
    ldp     x29, x30, [sp], #32
    ret

// void destroy_asm(Node *n)
.globl _destroy_asm
.p2align 2
_destroy_asm:
    stp     x29, x30, [sp, #-32]!
    stp     x19, x20, [sp, #16]
    mov     x29, sp
    mov     x19, x0
    ldr     x0, [x19]
    cbz     x0, 1f
    bl      _destroy_asm
    ldr     x0, [x19, #8]
    bl      _destroy_asm
1:  mov     x0, x19
    ldp     x19, x20, [sp, #16]
    ldp     x29, x30, [sp], #32
    b       _free
