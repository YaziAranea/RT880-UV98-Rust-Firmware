"""Execute complete primary-register transactions from R63/R64 linked ELFs.

The private Rust ABI and Bus<PrimaryPins, Timing> layout below are specific to
these builds. Verify return values, register preservation and every observed
GPIO request. Instruction counts include the delay loops, not hardware cycles.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

from check_rf_thumb import (
    FLASH_BASE, FLASH_SIZE, GPIOC, IDT, DATA, RAM, STACK, RETURN_PC,
    SAVED_REGISTERS, SAVED_VALUES, arm, read_elf, unicorn,
)


class Bus:
    def __init__(self, elf):
        raw, image, symbols = read_elf(elf)
        self.sha = hashlib.sha256(raw).hexdigest()
        self.entry = {}
        for operation in ("4read", "5write"):
            entry, = (s["value"] for n, s in symbols.items()
                      if "11PrimaryPins" in n and "10RegisterIo" + operation in n)
            self.entry[operation] = entry
        cpu = self.cpu = unicorn.Uc(unicorn.UC_ARCH_ARM,
                                    unicorn.UC_MODE_THUMB | unicorn.UC_MODE_MCLASS)
        cpu.ctl_set_cpu_model(arm.UC_CPU_ARM_CORTEX_M4)
        cpu.mem_map(FLASH_BASE, FLASH_SIZE, unicorn.UC_PROT_EXEC | unicorn.UC_PROT_READ)
        cpu.mem_write(FLASH_BASE, image)
        cpu.mem_map(RAM, 0x1000)
        cpu.mem_map(0x40020000, 0x2000)
        cpu.hook_add(unicorn.UC_HOOK_MEM_READ | unicorn.UC_HOOK_MEM_WRITE,
                     self.io, begin=0x40020000, end=0x40021fff)
        cpu.hook_add(unicorn.UC_HOOK_CODE, self.count)

    def count(self, *_):
        self.instructions += 1

    def io(self, cpu, access, address, size, value, _context):
        assert size == 4
        if access == unicorn.UC_MEM_READ:
            if address == GPIOC + IDT:
                assert self.remaining
                self.remaining -= 1
                bit = (self.word >> self.remaining) & 1
                cpu.mem_write(address, struct.pack("<I", DATA * bit))
            value = int.from_bytes(cpu.mem_read(address, size), "little")
        self.trace.append((access, address, value))

    def transaction(self, read, register, word, fast):
        cpu = self.cpu
        self.trace = []
        self.instructions = 0
        self.remaining = 16 if read else 0
        self.word = word
        # Direction, DATA latch, selected, PA8, PC9, PF6, profile A, poison,
        # started and optional R64 sweep_fast. R63 ignores the last byte.
        cpu.mem_write(RAM, bytes([1, 0, 0, 0, 8, 1, 9, 2, 6, 0, 0, 0, int(fast)]))
        cpu.mem_write(GPIOC, struct.pack("<4I", 1 << 18, 0, 2 << 18, 0))
        for reg, value in zip(SAVED_REGISTERS, SAVED_VALUES):
            cpu.reg_write(reg, value)
        cpu.reg_write(arm.UC_ARM_REG_SP, STACK)
        cpu.reg_write(arm.UC_ARM_REG_LR, RETURN_PC | 1)
        cpu.reg_write(arm.UC_ARM_REG_R0, RAM)
        cpu.reg_write(arm.UC_ARM_REG_R1, register)
        cpu.reg_write(arm.UC_ARM_REG_R2, word)
        cpu.emu_start(self.entry["4read" if read else "5write"], RETURN_PC, count=150_000)
        assert cpu.reg_read(arm.UC_ARM_REG_PC) == RETURN_PC
        assert cpu.reg_read(arm.UC_ARM_REG_SP) == STACK
        assert tuple(cpu.reg_read(reg) for reg in SAVED_REGISTERS) == SAVED_VALUES
        result = cpu.reg_read(arm.UC_ARM_REG_R0)
        assert (result == word << 16 if read else result & 255 == 255), hex(result)
        assert not self.remaining and cpu.mem_read(RAM, 1) == b"\x01"
        assert cpu.mem_read(RAM + 2, 1) == b"\x00"
        assert self.trace.count((unicorn.UC_MEM_WRITE, 0x40021418, 64)) == 24
        assert self.trace.count((unicorn.UC_MEM_WRITE, 0x40020028, 256)) == 1
        assert self.trace.count((unicorn.UC_MEM_WRITE, 0x40020018, 256)) == 1
        return self.trace, self.instructions


def compare(reference, candidate):
    old, new = Bus(reference), Bus(candidate)
    rows = []
    for read in (False, True):
        for reg, word in ((0, 0), (0x30, 0xbff1), (0x67, 0x0155), (0x7f, 0xffff)):
            trace, a = old.transaction(read, reg, word, False)
            control, b = new.transaction(read, reg, word, False)
            fast, c = new.transaction(read, reg, word, True)
            assert trace == control == fast, (read, reg, word)
            rows.append(dict(operation="read" if read else "write", register=reg,
                             word=word, gpio_requests=len(trace), reference=a,
                             control=b, optimized=c, change_percent=100 * (c - a) / a))
    return dict(reference_elf_sha256=old.sha, candidate_elf_sha256=new.sha,
                metric="emulated Thumb instructions per transaction, including waits",
                device_accessed=False, matching_gpio=True, cases=rows)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions are required for linked verification")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.reference, args.candidate), indent=2))
