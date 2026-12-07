.syntax unified
.thumb
.section .data.ram_func, "awx", %progbits
.p2align 2
.global __uv98_flash_op
.global __uv98_flash_op_end
.type __uv98_flash_op, %function
.thumb_func

/* Entry: __uv98_flash_op (AAPCS, runs in SRAM). r0 = journal address, r1 =
 *    program word, r2 = program (1) or sector erase (2), r3 = positive timeout
 *    in cycles. The caller supplies an active watchdog, DWT and exclusive
 *    controller access.
 * Registers: r0 becomes status. r1 becomes control/status scratch, r2 elapsed
 *    cycles. r3 stays the limit. r4 holds entry PRIMASK, r5 the FLASH base, r6
 *    constants then the cycle counter address, r7 range/status scratch then the
 *    fallback counter. r12 records the starting cycle.
 * Exit: r0 = 0 success, 1 controller or argument failure, 2 operation failure, 3
 *    protected. r1-r3 and r12 are volatile. Busy on entry, poll timeout or
 *    unconfirmed relock leads to a non-returning SRAM loop.
 * Stack: 20 B for r4-r7 and LR. No calls while SP is only word aligned. Normal
 *    exits restore r4-r7 and pop the return address into PC. The watchdog path
 *    never unwinds.
 * Flags: NZCV are scratch. CPSID i masks configurable interrupts. MSR restores
 *    the saved PRIMASK on every return. The watchdog loop keeps them masked.
 * Why: Same-bank Flash reads may stall during an operation. Keep code, operands
 *    and return decisions in SRAM, registers or MMIO until it is safe to leave.
 */
__uv98_flash_op:
    push    {{r4-r7, lr}}
    mrs     r4, primask
    cpsid   i

    movw    r6, #0xf000
    movt    r6, #0x0803
    /* Unsigned subtraction rejects addresses below 0x0803f000 as well as
     * offsets >= 4096. Require a word boundary, and for erase a 2 KiB base. */
    subs    r7, r0, r6
    cmp.w   r7, #0x1000
    bhs     .Lcontroller
    tst     r7, #3
    bne     .Lcontroller
    cmp     r2, #1
    beq     .Lcheck_bus
    cmp     r2, #2
    bne     .Lcontroller
    ubfx    r7, r7, #0, #11
    cmp     r7, #0
    bne     .Lcontroller

.Lcheck_bus:
    movw    r5, #{flash_base_lo}
    movt    r5, #{flash_base_hi}    /* AT32F423 FLASH: 0x40023c00 */
    ldr     r6, [r5, #0x0c]
    tst     r6, #1                  /* OBF */
    bne     .Lawait_watchdog
    ldr     r6, [r5, #0x10]
    cmp     r6, #0x80               /* OPLK, no inherited operation or IRQ */
    beq     .Linitial_lock
    cmp     r6, #0                  /* inherit only idle, otherwise refuse */
    bne     .Lcontroller
    movs    r7, #0x80
    str     r7, [r5, #0x10]
    ldr     r6, [r5, #0x10]
    cmp     r6, r7
    bne     .Lcontroller
.Linitial_lock:
    movs    r7, #0x34               /* W1C PRGMERR, EPPERR, ODF */
    str     r7, [r5, #0x0c]
    ldr     r6, [r5, #0x0c]
    tst     r6, #0x35
    bne     .Lcontroller

    /* Only unlock after verifying idle control and clearing old W1C bits.
     * Read back both the unlock and the selected mode before triggering. */
    movw    r6, #0x0123
    movt    r6, #0x4567
    str     r6, [r5, #4]
    movw    r6, #0x89ab
    movt    r6, #0xcdef
    str     r6, [r5, #4]
    ldr     r6, [r5, #0x10]
    cmp     r6, #0
    bne     .Lbad_mode
    str     r2, [r5, #0x10]
    ldr     r6, [r5, #0x10]
    cmp     r6, r2
    bne     .Lbad_mode

    movw    r6, #0x1004
    movt    r6, #0xe000             /* DWT_CYCCNT */
    ldr     r12, [r6]
    mov     r7, r3                  /* iteration cap if DWT stalls */
    cmp     r2, #1
    bne     .Lsector
    str     r1, [r0]                /* program one aligned word */
    b       .Lwait
.Lsector:
    str     r0, [r5, #0x14]         /* FLASH_ADDR is write-only (RM §5.8.6) */
    movs    r1, #0x42               /* SECERS | ERSTR */
    str     r1, [r5, #0x10]
.Lwait:
    dsb     sy
.Lpoll:
    ldr     r1, [r5, #0x0c]
    tst     r1, #1
    beq     .Lcomplete
    ldr     r2, [r6]
    /* Modular subtraction tolerates a CYCCNT wrap within this short budget.
     * The separate r7 countdown still expires if the cycle counter stops. */
    subs    r2, r2, r12
    cmp     r2, r3
    bhs     .Lawait_watchdog
    subs    r7, r7, #1
    bne     .Lpoll
.Lawait_watchdog:
    /* Returning to Flash while busy can stall execution. Keep IRQs masked
     * and wait for the already armed independent watchdog in SRAM. */
    b       .Lawait_watchdog

.Lcomplete:
    ands    r1, r1, #0x34
    tst     r1, #0x10               /* EPPERR, including sLib protection */
    bne     .Lprotected
    cmp     r1, #0x20               /* ODF set and no error */
    bne     .Loperation_fault
    movs    r0, #0
    b       .Llock
.Loperation_fault:
    movs    r0, #2
    b       .Llock
.Lprotected:
    movs    r0, #3
    b       .Llock
.Lbad_mode:
    movs    r0, #1
/* Preserve the tentative result in r0 while checking the lock and clearing
 * latched status. A failed final status check overrides it with code 1. */
.Llock:
    movs    r6, #0x80
    str     r6, [r5, #0x10]         /* clear mode bits and set OPLK */
    ldr     r1, [r5, #0x10]
    cmp     r1, r6
    bne     .Lawait_watchdog
    movs    r6, #0x34
    str     r6, [r5, #0x0c]
    ldr     r1, [r5, #0x0c]
    tst     r1, #0x35
    bne     .Lcontroller
    b       .Lreturn
.Lcontroller:
    movs    r0, #1
.Lreturn:
    dsb     sy
    isb     sy
    msr     primask, r4
    pop     {{r4-r7, pc}}
__uv98_flash_op_end:
.size __uv98_flash_op, . - __uv98_flash_op
