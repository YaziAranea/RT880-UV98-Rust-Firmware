# Thumb-2 assembly guide · RT-880 / UV-98 Plus

The firmware targets ARMv7E-M in Thumb state. Start at the Rust caller for buffer
sizes and device preconditions, then find the symbol in the corresponding assembly
file. The same six fields describe whole functions, private branches, inline macros
and the small inline assembly blocks in Rust.

## Reading a contract · Как читать комментарии

| Field | What to check | По-русски |
|---|---|---|
| **Entry** | Calling convention, inputs, bounds and required hardware state | Кто передаёт управление, аргументы и допустимые значения |
| **Registers** | Live values, temporary storage, reuse and preserved registers | Что хранится в регистре на каждом этапе |
| **Exit** | Results, memory effects, continuations and non-returning paths | Что изменится в памяти, куда вернётся управление и при каких ошибках возврата нет |
| **Stack** | Local frame in bytes, saved registers and offsets from SP | Размер кадра, сохранённые регистры и положение аргументов |
| **Flags** | Condition codes used for branches and changes to interrupt masking | Какие флаги влияют на переходы и что происходит с маской прерываний |
| **Why** | Reason for the chosen sequence or constraint | Почему выбран такой порядок команд |

## Source map

| Start here | Follow the implementation |
|---|---|
| [Display wrappers](../crates/ui-render-thumb/src/lib.rs) | [rows.s](../crates/ui-render-thumb/src/rows.s) — glyph clipping, packed waterfall samples and precomputed bars |
| [Exception vectors and copy selection](../firmware-diagnostic/src/main.rs) | [memmove.s](../firmware-diagnostic/src/memmove.s) — both directions, [aeabi_fill.s](../firmware-diagnostic/src/aeabi_fill.s) — shared forward copy, clear and fill |
| [Settings journal](../crates/settings-store/src/hardware.rs) | [flash.s](../crates/settings-store/src/flash.s) — SRAM routine, controller checks and timeout paths |
| [Startup context and delay](../crates/diag-startup/src/hardware.rs) | [pre_init.s](../crates/diag-startup/src/pre_init.s) — reset and terminal paths, [early_log.s](../crates/diag-startup/src/early_log.s) — stackless formatter and UART |
| [Normal boot logger](../crates/boot-log/src/lib.rs) | Search for `asm!` to find the context snapshot and the DSB/ISB pair |
| [SPI2](../crates/board-at32/src/hardware.rs) and [SPI3](../crates/lcd-at32/src/hardware.rs) | [DMA handoff](../crates/lcd-at32/src/hardware/dma_tx.rs) — reset completion and buffer ordering |
| [Primary RF GPIO binding](../crates/rf-at32/src/hardware.rs) | [thumb.s](../crates/rf-at32/src/hardware/thumb.s) — BK4819 A sweep byte transmit and word receive, with CS and DATA direction owned by [the Rust bus](../crates/rf-bus/src/lib.rs) |
| [Standalone UART observer](../firmware-uart-probe/src/main.rs) | [probe.s](../firmware-uart-probe/src/probe.s) — separate reset entry, frame format, fault and halt paths |

The assembly listings in `research/` are evidence from the stock firmware.
They are kept separate from the hand-written sources above.

## Following register lifetimes

- **Ordinary calls.** For the word-sized arguments here, AAPCS passes the first
  four in `r0–r3`. `ip` is `r12`, `sp` is `r13`, `lr` is `r14`, and `pc` is
  `r15`. Treat `r0–r3`, `ip`, condition codes and the link register as volatile
  across calls. The returning functions here restore any borrowed `r4–r11`.
- **Example.** In `uv98_waterfall_row`, the fifth argument is a palette pointer at
  entry `[sp]`. Saving `r4–r8` and `lr` uses six 32-bit words. The pointer is now
  at `[sp, #24]`. The loop can reuse `lr` as a pixel count because the final
  pop loads the saved return address directly into `pc`.
- **Private branches.** `B` does not set a new return address. Before RAM
  initialization the formatter passes a Thumb continuation in `r3` to the byte
  sender. The outer path keeps its original `lr`. A macro
  expands in its caller and inherits that caller's live state.
- **Flags.** In APSR, N means negative, Z zero, C carry and V signed overflow.
  For unsigned subtraction C means **no borrow**. In the backward copy loop,
  `BHS` takes a complete block when C is set. In the glyph loop, C instead holds
  the bit shifted out by `LSLS`. Check the last flag-setting instruction on each
  incoming path. PRIMASK controls configurable interrupts separately.
- **Peripheral ordering.** DMB orders accesses. DSB waits for preceding explicit
  memory accesses to complete. ISB synchronizes the instruction stream. Device
  completion still requires the appropriate status checks.

## Reviewing changes

Keep the six fields next to the entry. State when an alias shares another
entry's contract. Keep braces out of comments in Rust assembly templates unless
escaped or compiled with `options(raw)`. Check the Rust wrapper whenever argument
order, alignment, clipping or register ownership changes.

From the repository root with the ARM target, offline Cargo dependencies,
Capstone and Unicorn installed, use fresh output directories.

```sh
python tools/build_release.py ../asm-release --profile voice-keyer
cargo build --locked --offline --release --target thumbv7em-none-eabi --target-dir ../asm-target -p uv98-uart-probe
python tools/check_uart_probe.py ../asm-target/thumbv7em-none-eabi/release/uv98-uart-probe --report ../asm-probe.json
```

For a linked firmware ELF with `rf-thumb`, run `python tools/check_rf_thumb.py
../r64-sweep.elf` to check GPIO traces, delay placement and AAPCS in Unicorn.
Pass `--phase-us 8` for an ELF built with `rf-thumb-8us`.

For comment-only changes compare the three exported BINs with a clean build
using the same compiler and options. For separate ELF targets compare loadable
segments, including their addresses and sizes. Debug line tables can change.
See [R63 verification](../AUDIT-R63.ru.md) for display and DMA checks.
Emulation cannot confirm physical timing or peripheral behavior on a radio.
