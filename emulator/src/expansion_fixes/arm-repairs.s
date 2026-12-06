    @ Reference assembly for the injected Thumb code in expansion_fixes.rs.
    @ All addresses are ARMv7 guest virtual addresses for Hunter Island 2.02.
    .syntax unified
    .thumb
    .fpu neon
    .text
    .equ stock_roundf, 0x323ee8
    .equ stock_objc_msgsend, 0x323c4c

    .org 0x5400
    .thumb_func
capture_display:
    push {r4, lr}
    vldr s0, [sp, #0x1e8]
    vmov r4, s0
    blx stock_roundf
    movs r3, #0
    movt r3, #0x42c8
    cmp r0, r3
    bne capture_done
    movs r3, #0
    movt r3, #0x3f80
    cmp r4, r3
    bhs capture_done
    movt r0, #0x42c6
capture_done:
    pop {r4, pc}

    .org 0x5440
    .thumb_func
dungeon_bonus_label:
    push {r4, lr}
    ldr r4, [sp, #0x58]
    movw ip, #10000
    cmp r4, ip
    bhs label_done
    blx stock_objc_msgsend
label_done:
    pop {r4, pc}

    .org 0x5480
    .thumb_func
signed_element_cache:
    @ s0 has the rounded stat. Keep negative values only for the six signed
    @ element modifiers (Life, Death, Water, Fire, Earth and Air).
    vcvt.s32.f32 s0, s0
    vmov r5, s0
    cmp r5, #0
    bge signed_element_done
    cmp r4, #7
    blo clear_negative_stat
    cmp r4, #12
    bls signed_element_done
clear_negative_stat:
    movs r5, #0
signed_element_done:
    bx lr

    .org 0x54a0
    .thumb_func
element_percent:
    @ r0 is the cached signed percentage. Continue the original path for
    @ nonnegative modifiers, including its rounding and stat caching.
    cmp r0, #0
    bmi apply_element_penalty
    vmov d16, r0, r0
    vcvt.f32.s32 d0, d16
    bx lr
apply_element_penalty:
    @ r5 is the already rounded stat including flat bonuses. Multiply before
    @ dividing, then truncate as the guest does for positive percentages.
    adds r0, #100
    it mi
    movmi r0, #0
    vmov s0, r0
    vcvt.f64.s32 d16, s0
    vmov s0, r5
    vcvt.f64.s32 d17, s0
    vmul.f64 d16, d16, d17
    movs r0, #100
    vmov s0, r0
    vcvt.f64.s32 d17, s0
    vdiv.f64 d16, d16, d17
    vcvt.s32.f64 s0, d16
    vmov r5, s0
    b.w store_cached_stat

    .org 0xb5d2c
    bl signed_element_cache
    nop.w
    nop.w

    .org 0xb5d78
    bl element_percent
    nop.w

    .org 0xb5db2
store_cached_stat:

    .org 0xb5de4
    @ Preserve the final integer MaxHP across the cache write.
    mov r3, r5

    .org 0xb5dea
    bne.n restore_stat_register

    .org 0xb5dfa
    @ r0 is the address of current HP. Clamp downward only.
    ldr r1, [r0]
    cmp r1, r3
    it gt
    strgt r3, [r0]
    .rept 12
    nop
    .endr
restore_stat_register:
    ldr r5, [sp, #0xc]

    .org 0x12c1a4
    bl dungeon_bonus_label

    .org 0x1a2362
    bl capture_display
