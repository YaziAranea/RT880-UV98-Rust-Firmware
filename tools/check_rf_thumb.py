"""Check linked BK4819-A sweep kernels in a Cortex-M4 GPIO model.

The instruction model checks exact ordered GPIO requests and clock-delay
placement. It does not measure real MCU cycles, edges or RF behavior.
"""

import argparse
from pathlib import Path
import struct

from check_diag_preinit import FLASH_BASE, FLASH_SIZE, RETURN_PC, arm, capstone, read_elf, unicorn


GPIOC = 0x40020800
GPIOF = 0x40021400
IDT, SCR, CLR = 0x10, 0x18, 0x28
DATA, SCK = 1 << 9, 1 << 6
RAM = 0x20000000
STACK = RAM + 0x1000
WRITE = "uv98_rf_thumb_write_byte"
READ = "uv98_rf_thumb_read_word"
SAVED_REGISTERS = (arm.UC_ARM_REG_R4, arm.UC_ARM_REG_R5, arm.UC_ARM_REG_R6,
                   arm.UC_ARM_REG_R7, arm.UC_ARM_REG_R8, arm.UC_ARM_REG_R9,
                   arm.UC_ARM_REG_R10, arm.UC_ARM_REG_R11)
SAVED_VALUES = tuple(0x1234ADD0 + 0x12D3 * i for i in range(len(SAVED_REGISTERS)))
WAIT = ("wait",)


def bits(word, width):
    return [(word >> bit) & 1 for bit in reversed(range(width))]


class Probe:
    def __init__(self, path, phase_us):
        _, image, self.symbols = read_elf(path)
        self.cpu = unicorn.Uc(unicorn.UC_ARCH_ARM, unicorn.UC_MODE_THUMB | unicorn.UC_MODE_MCLASS)
        self.cpu.ctl_set_cpu_model(arm.UC_CPU_ARM_CORTEX_M4)
        self.cpu.mem_map(FLASH_BASE, FLASH_SIZE, unicorn.UC_PROT_EXEC | unicorn.UC_PROT_READ)
        self.cpu.mem_write(FLASH_BASE, image)
        self.cpu.mem_map(RAM, 0x1000, unicorn.UC_PROT_READ | unicorn.UC_PROT_WRITE)
        self.cpu.mem_map(0x40020000, 0x2000)
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_READ | unicorn.UC_HOOK_MEM_WRITE,
                          self.mmio, begin=0x40020000, end=0x40021fff)
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_READ | unicorn.UC_HOOK_MEM_WRITE,
                          self.stack, begin=RAM, end=STACK - 1)
        loops = (154 * phase_us + 3) // 3
        self.check_delays(image, WRITE, loops)
        self.check_delays(image, READ, loops)

    def check_delays(self, image, name, loops):
        decoder = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB | capstone.CS_MODE_MCLASS)
        address, length = (self.symbols[name][field] for field in ("value", "size"))
        assert address & 1 and length > 0
        start = (address & ~1) - FLASH_BASE
        instructions = list(decoder.disasm(image[start:start + length], address & ~1))
        assert sum(item.size for item in instructions) == length
        starts = [i for i, insn in enumerate(instructions)
                  if insn.mnemonic == "movw" and insn.op_str.startswith("r6, #")]
        assert len(starts) == 3
        for index in starts:
            load, step, branch = instructions[index:index + 3]
            assert int(load.op_str.split("#")[1], 0) == loops
            assert (step.mnemonic, step.op_str) == ("subs", "r6, #1")
            assert branch.mnemonic == "bne" and int(branch.op_str[1:], 0) == step.address
            # Record each entry to the inspected, fixed-count loop.
            self.cpu.hook_add(unicorn.UC_HOOK_CODE, self.wait, begin=load.address, end=load.address)

    def wait(self, *_):
        self.trace.append(WAIT)

    def stack(self, _cpu, _access, address, size, _value, _context):
        assert STACK - 16 <= address < address + size <= STACK

    def mmio(self, cpu, access, address, size, value, _context):
        assert size == 4 and self.selected
        if access == unicorn.UC_MEM_READ:
            assert address == GPIOC + IDT and self.input and self.clock
            bit = self.input_bits.pop(0)
            cpu.mem_write(address, struct.pack("<I", (0xA5A5A5A5 & ~DATA) | bit * DATA))
            self.trace.append(("sample", bit))
        elif address in (GPIOF + SCR, GPIOF + CLR):
            assert value == SCK
            self.clock = int(address == GPIOF + SCR)
            self.trace.append(("clock", self.clock))
        else:
            assert address in (GPIOC + SCR, GPIOC + CLR) and value == DATA
            assert not self.input and not self.clock
            self.data = int(address == GPIOC + SCR)
            self.trace.append(("data", self.data))

    def call(self, name, r0=0, r1=0):
        cpu = self.cpu
        for register, value in zip(SAVED_REGISTERS, SAVED_VALUES):
            cpu.reg_write(register, value)
        cpu.reg_write(arm.UC_ARM_REG_SP, STACK)
        cpu.reg_write(arm.UC_ARM_REG_LR, RETURN_PC | 1)
        cpu.reg_write(arm.UC_ARM_REG_R0, r0)
        cpu.reg_write(arm.UC_ARM_REG_R1, r1)
        cpu.emu_start(self.symbols[name]["value"], RETURN_PC, count=40_000)
        assert cpu.reg_read(arm.UC_ARM_REG_PC) == RETURN_PC
        assert cpu.reg_read(arm.UC_ARM_REG_SP) == STACK
        assert tuple(cpu.reg_read(register) for register in SAVED_REGISTERS) == SAVED_VALUES
        return cpu.reg_read(arm.UC_ARM_REG_R0)

    def write(self, byte, turnaround):
        self.selected, self.input = True, False
        self.clock, self.data = 0, 0
        self.trace = []
        self.call(WRITE, byte, turnaround)
        expected = []
        for bit in bits(byte, 8):
            expected.extend([("clock", 0), ("data", bit), WAIT, ("clock", 1), WAIT])
        if turnaround:
            expected.append(WAIT)
        assert self.trace == expected, (byte, turnaround, self.trace)
        assert self.clock == 1 and self.data == byte & 1

    def read(self, word):
        self.selected, self.input = True, True
        self.clock = 0
        self.input_bits = bits(word, 16)
        self.trace = []
        assert self.call(READ) == word
        expected = [WAIT]  # tNXT follows the address's falling edge.
        for bit in bits(word, 16):
            expected.extend([("clock", 1), ("sample", bit), WAIT, ("clock", 0), WAIT])
        assert self.trace == expected, (word, self.trace)
        assert not self.input_bits and self.clock == 0


def main():
    if not __debug__:
        raise SystemExit("assertions are required for linked verification")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("--phase-us", type=int, choices=(8, 10), default=10)
    args = parser.parse_args()
    probe = Probe(args.elf, args.phase_us)
    for byte in range(256):
        for turnaround in (0, 1):
            probe.write(byte, turnaround)
    words = (0, 0xffff, 0x55aa, 0xaa55, *(1 << i for i in range(16)),
             *(0xffff ^ (1 << i) for i in range(16)))
    for word in words:
        probe.read(word)
    print(f"{args.phase_us} us: 512 byte traces, {len(words)} word traces, loop order and AAPCS PASS")


if __name__ == "__main__":
    main()
