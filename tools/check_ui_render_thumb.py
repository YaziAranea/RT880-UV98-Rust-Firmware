"""Check Thumb row kernels for RGB565 equivalence, memory bounds and AAPCS.

Requires Unicorn and Capstone like the other linked Cortex-M4 checks.
Executed instruction counts do not model MCU cycles or SPI timing.
"""
import argparse
from pathlib import Path
import statistics
import struct
import subprocess
from tempfile import TemporaryDirectory

from check_diag_preinit import FLASH_BASE, FLASH_SIZE, RETURN_PC, arm, read_elf, unicorn

RAM = 0x20000000
STACK = RAM + 0x1000
OUTPUT = RAM + 0x3000
LEVELS = RAM + 0x4000
PALETTE = RAM + 0x5000
COLORS = (0x0842, 0x6000, 0xf800, 0xfde0, 0x87e0, 0x07e0, 0x07ff, 0x001f)
INITIAL = struct.pack("<240H", *((i * 9931) & 0xffff for i in range(240)))
ARGS = (arm.UC_ARM_REG_R0, arm.UC_ARM_REG_R1, arm.UC_ARM_REG_R2, arm.UC_ARM_REG_R3)
SAVED = (arm.UC_ARM_REG_R4, arm.UC_ARM_REG_R5, arm.UC_ARM_REG_R6, arm.UC_ARM_REG_R7,
         arm.UC_ARM_REG_R8, arm.UC_ARM_REG_R9, arm.UC_ARM_REG_R10, arm.UC_ARM_REG_R11)
VALUES = tuple(0xa7b89c31 + index * 0x10121 for index in range(len(SAVED)))


class Probe:
    def __init__(self, path):
        _, image, self.symbols = read_elf(path)
        self.cpu = unicorn.Uc(unicorn.UC_ARCH_ARM, unicorn.UC_MODE_THUMB | unicorn.UC_MODE_MCLASS)
        self.cpu.ctl_set_cpu_model(arm.UC_CPU_ARM_CORTEX_M4)
        self.cpu.mem_map(FLASH_BASE, FLASH_SIZE)
        self.cpu.mem_write(FLASH_BASE, image)
        self.cpu.mem_map(RAM, 0x6000)
        self.cpu.mem_write(PALETTE, struct.pack("<8H", *COLORS))
        self.cpu.hook_add(unicorn.UC_HOOK_CODE, self.count)
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_READ | unicorn.UC_HOOK_MEM_WRITE, self.access,
                          begin=RAM, end=RAM + 0x5fff)

    def count(self, *_):
        self.instructions += 1

    def access(self, _, mode, start, size, _value, _context):
        end = start + size
        if STACK - 128 <= start and end <= STACK + 4:
            return  # Function frame plus the incoming stack argument.
        if mode == unicorn.UC_MEM_WRITE:
            assert self.start <= start and end <= self.end, (hex(start), size, self.debug)
        else:
            assert (LEVELS <= start and end <= LEVELS + self.level_bytes
                    or PALETTE <= start and end <= PALETTE + 16), (hex(start), size, self.debug)

    def run(self, symbol, inputs, fifth, expected, length, *, level_bytes=0):
        self.cpu.mem_write(OUTPUT, INITIAL)
        self.start, self.end = OUTPUT, OUTPUT + length
        self.level_bytes = level_bytes
        self.debug = symbol, inputs, fifth
        for register, value in zip(ARGS, inputs):
            self.cpu.reg_write(register, value)
        for register, value in zip(SAVED, VALUES):
            self.cpu.reg_write(register, value)
        self.cpu.mem_write(STACK, struct.pack("<I", fifth))
        self.cpu.reg_write(arm.UC_ARM_REG_SP, STACK)
        self.cpu.reg_write(arm.UC_ARM_REG_LR, RETURN_PC | 1)
        self.instructions = 0
        self.cpu.emu_start(self.symbols[symbol]["value"] | 1, RETURN_PC, count=10_000)
        assert self.cpu.reg_read(arm.UC_ARM_REG_PC) == RETURN_PC, (symbol, inputs, fifth)
        assert self.cpu.reg_read(arm.UC_ARM_REG_SP) == STACK
        assert tuple(self.cpu.reg_read(reg) for reg in SAVED) == VALUES
        assert self.cpu.mem_read(OUTPUT, len(INITIAL)) == expected, (symbol, inputs, fifth)
        return self.instructions


def glyphs(old, new):
    (old_name,) = [name for name in old.symbols if name.endswith("14draw_glyph_row")]
    new_name = "uv98_glyph_row"
    cases = []
    typical = {}
    for scale in (0, 1, 2, 3, 4, 16, 240):
        for origin in (0, 17, 234, 235, 236, 237, 238, 239, 240, 241):
            for bits in range(32):
                color = (0xef00 ^ (scale * 149 + origin * 31 + bits * 151)) & 0xffff
                pixels = list(struct.unpack("<240H", INITIAL))
                for column in range(5):
                    if bits & (16 >> column):
                        start = origin + column * scale
                        end = min(start + scale, 240)
                        if start < end:
                            pixels[start:end] = [color] * (end - start)
                expected = struct.pack("<240H", *pixels)
                b = new.run(new_name, (OUTPUT, origin, bits, scale), color, expected, 480)
                if scale == 0:
                    continue
                a = old.run(old_name, (OUTPUT, origin, bits, scale), color, expected, 480)
                cases.append((a, b))
                if scale in (1, 2, 3) and origin in (0, 17):
                    typical.setdefault(scale, []).append((a, b))
    report("glyph row", old, old_name, new, new_name, cases)
    for scale, sequence in sorted(typical.items()):
        report(f"glyph row (scale {scale}, without clipping)", old, old_name, new, new_name, sequence)


def waterfall(old, new):
    old_name, new_name = "baseline_waterfall", "uv98_waterfall_row"
    cases = []
    typical = []
    for count in range(1, 82):
        step = ((216 << 16) + count - 1) // count
        for pattern in range(5):
            levels = [((i * i >> pattern) + i + pattern + count) & 7 for i in range(count)]
            packed_int = sum(level << (3 * i) for i, level in enumerate(levels))
            used = (count * 3 + 7) // 8
            packed = packed_int.to_bytes(used, "little")
            old.cpu.mem_write(LEVELS, packed + b"\x00" * (32 - used))
            new.cpu.mem_write(LEVELS, packed + b"\xff" * (32 - used))
            pixels = [COLORS[levels[index]] for index in range(count)
                      for _ in range((index + 1) * 216 // count - index * 216 // count)]
            assert len(pixels) == 216
            expected = struct.pack("<216H", *pixels) + INITIAL[432:]
            args = OUTPUT, LEVELS, count, step
            a = old.run(old_name, args, PALETTE, expected, 432, level_bytes=32)
            b = new.run(new_name, args, PALETTE, expected, 432, level_bytes=used)
            cases.append((a, b))
            if count in (5, 11, 21, 41, 81):
                typical.append((a, b))
    report("waterfall row", old, old_name, new, new_name, cases)
    report("waterfall row (preset bins)", old, old_name, new, new_name, typical)
    for count in (5, 11, 21, 41, 81):
        print(f"  {count} bins, instructions {cases[(count - 1) * 5]}")


def report(label, old, old_name, new, new_name, cases):
    before, after = zip(*cases)
    ratios = [b / a for a, b in cases]
    ratio = sum(after) / sum(before)
    slower = sum(a < b for a, b in cases)
    print(f"{label}: {len(cases)} cases, ELF function bytes "
          f"{old.symbols[old_name]['size']} -> {new.symbols[new_name]['size']}, "
          f"instructions {sum(before)} -> {sum(after)} ({(ratio - 1) * 100:+.1f}%), "
          f"median {(statistics.median(ratios) - 1) * 100:+.1f}%, "
          f"{slower} cases slower")


def build_harness(temp, rustc):
    source = temp / "baseline.rs"
    linker_script = temp / "baseline.ld"
    source.write_text(HARNESS, encoding="utf-8")
    linker_script.write_text(LINKER_SCRIPT, encoding="utf-8")
    project = Path(__file__).resolve().parent.parent
    library = temp / "libuv98_ui_render_thumb.rlib"
    harness = temp / "baseline.elf"
    flags = [rustc, "--edition", "2021", "--target", "thumbv7em-none-eabi",
             "-C", "opt-level=2", "-C", "panic=abort"]
    subprocess.run(flags + ["--crate-type", "rlib", "--crate-name", "uv98_ui_render_thumb",
                            str(project / "crates/ui-render-thumb/src/lib.rs"),
                            "-o", str(library)], check=True, cwd=temp)
    # Unicorn with instruction hooks mishandles IT blocks containing a branch.
    # Use simple IT blocks in the standalone Rust reference. Production flags
    # and the user-supplied ELF are unaffected.
    subprocess.run(flags + ["-C", "llvm-args=-arm-restrict-it",
                            "--extern", f"uv98_ui_render_thumb={library}",
                            "-C", f"link-arg=-T{linker_script}",
                            "-C", "link-arg=--no-gc-sections", str(source),
                            "-o", str(harness)], check=True, cwd=temp)
    return harness


def checked_wrappers(probe):
    for bins in (0, 82, 255):
        probe.run("checked_waterfall", (OUTPUT, LEVELS, bins, PALETTE), 0, INITIAL, 0)
    for bins in (1, 81):
        used = (bins * 3 + 7) // 8
        probe.cpu.mem_write(LEVELS, bytes(used))
        pixels = struct.pack("<216H", *([COLORS[0]] * 216)) + INITIAL[432:]
        probe.run("checked_waterfall", (OUTPUT, LEVELS, bins, PALETTE), 0,
                  pixels, 432, level_bytes=used)
    glyph = struct.pack("<240H", *([0xaabb] * 240))
    probe.run("checked_glyph", (OUTPUT, 0, 0xff, 0xffffffff), 0xaabb, glyph, 480)
    probe.run("checked_glyph", (OUTPUT, 0xffffffff, 0xff, 240), 0xaabb, INITIAL, 0)
    print("safe entry points: 7 valid/invalid edge cases")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("r61", type=Path, help="linked R61 ELF with draw_glyph_row")
    parser.add_argument("candidate", nargs="?", type=Path, help="linked R62 ELF")
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args()
    with TemporaryDirectory(prefix="uv98-render-thumb-") as path:
        reference = Probe(build_harness(Path(path), args.rustc))
        checked_wrappers(reference)
        candidate = Probe(args.candidate) if args.candidate else reference
        glyphs(Probe(args.r61), candidate)
        waterfall(reference, candidate)


HARNESS = r'''
#![no_std]
#![no_main]
use core::panic::PanicInfo;
#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! { loop {} }
#[no_mangle]
pub extern "C" fn start() {}
#[no_mangle]
#[inline(never)]
pub extern "C" fn baseline_waterfall(out: &mut [u16; 216], levels: &[u8; 32], bins: usize, step: usize, palette: &[u16; 8]) {
    let mut start = 0;
    for index in 0..bins {
        let end = ((index + 1) * step) >> 16;
        let bit = index * 3;
        let i = bit / 8;
        let pair = u16::from_le_bytes([levels[i], levels[i + 1]]);
        let level = ((pair >> (bit % 8)) & 7) as usize;
        out[start..end].fill(palette[level]);
        start = end;
    }
}

#[no_mangle]
pub extern "C" fn checked_glyph(out: &mut [u16; 240], origin: usize, bits: u8, scale: usize, color: u16) {
    uv98_ui_render_thumb::draw_glyph(out, origin, bits, scale, color);
}

#[no_mangle]
pub extern "C" fn checked_waterfall(out: &mut [u16; 216], levels: &[u8; 32], bins: u8, palette: &[u16; 8]) {
    uv98_ui_render_thumb::draw_waterfall(out, levels, bins, palette);
}
'''

LINKER_SCRIPT = r'''
ENTRY(start)
SECTIONS {
 . = 0x08003000;
 .text : { *(.text .text.*) *(.rodata .rodata.*) }
 /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) }
}
'''


if __name__ == "__main__":
    main()
