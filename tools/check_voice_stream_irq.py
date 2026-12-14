"""Execute the foreground voice stream setup and TMR2 ISR in the linked Cortex-M4 ELF.

Inputs start after RF authorization, at the inlined Stream::begin. The probe
supplies the linked slot accessor's iterator, simulated cycle counter/interrupt
flags and a timely foreground lease. No radio, startup or RF path is emulated.
"""
import argparse
import binascii
import hashlib
import json
import re
import struct
from pathlib import Path
from typing import NamedTuple, Optional

import capstone
from capstone import arm as cs_arm
import unicorn
from unicorn import arm_const as arm

from check_diag_preinit import FLASH_BASE, FLASH_SIZE, RETURN_PC, read_elf, require
from check_voice_clip import (
    HEADER_SIZE, MAGIC, MAX_FRAMES, RAM_BASE, RAM_SIZE, SLOT_SIZE, linked_thumb, reference_dac,
)

COUNTER = 0xE0001004
TIMER = 0x40000000
IRQ_ENABLE = TIMER + 0x0C
IRQ_STATUS = TIMER + 0x10
DAC = 0x4000741C
NVIC_ENABLE, NVIC_DISABLE, NVIC_CLEAR = 0xE000E100, 0xE000E180, 0xE000E280
IRQ_BIT = 1 << 28
BASE_TIME = 0xFFFFC000  # Exercise counter wrap within the first few samples.
PERIOD = 150_000_000 // 8000  # DWT cycles. TMR2 runs at 75 MHz.
STACK = RAM_BASE + 0x2000
IMMEDIATE = r"(0x[0-9a-f]+|\d+)"
CALLEE_SAVED = {getattr(cs_arm, f"ARM_REG_R{n}"): getattr(arm, f"UC_ARM_REG_R{n}")
                for n in range(4, 12)}


def stack_offset(instructions):
    """Recognize the direct and split forms of an SP-relative argument in r0."""
    if len(instructions) == 1 and instructions[0].mnemonic == "add.w":
        direct = re.fullmatch(rf"r0, sp, #{IMMEDIATE}", instructions[0].op_str)
        return int(direct[1], 0) if direct else None
    if [i.mnemonic for i in instructions] == ["add", "add.w"]:
        low = re.fullmatch(rf"r0, sp, #{IMMEDIATE}", instructions[0].op_str)
        high = re.fullmatch(rf"r0, r0, #{IMMEDIATE}", instructions[1].op_str)
        if low and high:
            return int(low[1], 0) + int(high[1], 0)
    return None


def word_spill(instructions):
    """Read six distinct iterator registers in the order written to the stack."""
    stores = []
    for ins in instructions:
        source, destination = ins.operands
        require(source.type == cs_arm.ARM_OP_REG and source.reg in CALLEE_SAVED
                and destination.type == cs_arm.ARM_OP_MEM
                and destination.mem.base == cs_arm.ARM_REG_R0
                and destination.mem.index == cs_arm.ARM_REG_INVALID and not ins.writeback,
                "unsupported ABI: iterator word store operands")
        stores.append((destination.mem.disp, CALLEE_SAVED[source.reg]))
    stores.sort()
    first = stores[0][0]
    registers = tuple(register for _, register in stores)
    require([offset for offset, _ in stores] == list(range(first, first + 24, 4))
            and len(set(registers)) == 6, "unsupported ABI: iterator word store layout")
    return first, registers


def interleaved_tail(final, middle, split_pair):
    """Accept only the paired STM/STR layouts observed in the linked foreground."""
    # In R65 LLVM swaps R8 and SB between words 3 and 5. SB holds CYCCNT
    # after the STM, so it must be seeded with word 3 *before* that load.
    if middle == "r1, {r5, r8, fp}":
        fourth, sixth, last = arm.UC_ARM_REG_R8, arm.UC_ARM_REG_R9, "sb"
    elif split_pair and middle == "r1, {r5, sb, fp}":
        fourth, sixth, last = arm.UC_ARM_REG_R9, arm.UC_ARM_REG_R8, "r8"
    else:
        raise AssertionError("unsupported ABI: iterator spill registers")
    store = re.fullmatch(rf"{last}, \[r0, #{IMMEDIATE}\]", final)
    require(store, "unsupported ABI: iterator spill registers")
    return int(store[1], 0), fourth, sixth


class ForegroundLayout(NamedTuple):
    start: int
    iterator: int
    pointer_slot: Optional[int]
    iterator_registers: tuple
    stack_words: tuple = ()
    argument_register: Optional[int] = None


def check_counter_address(image, literal, counter, destination):
    address_load = re.fullmatch(rf"r0, \[pc, #{IMMEDIATE}\]", literal.op_str)
    require(address_load and counter.op_str == f"{destination}, [r0]",
            "unsupported ABI: DWT counter load")
    literal_at = ((literal.address + 4) & ~3) + int(address_load[1], 0) - FLASH_BASE
    require(0 <= literal_at <= len(image) - 4
            and struct.unpack_from("<I", image, literal_at)[0] == COUNTER,
            "foreground does not read DWT CYCCNT")


def register_argument(md, code, address, offset, iterator_offset, register="sl"):
    """Find a split SP-relative constructor that preserves its low part."""
    constructors = set()
    protected = {cs_arm.ARM_REG_R1, cs_arm.ARM_REG_SP, cs_arm.ARM_REG_PC}
    for at in range(32, offset - 46, 2):
        codeword = struct.unpack_from("<H", code, at)[0]
        if codeword >> 11 != 30:
            continue
        add = next(md.disasm(code[at:at+4], address + at), None)
        if not add or add.mnemonic != "add.w":
            continue
        high = re.fullmatch(rf"{register}, r1, #{IMMEDIATE}", add.op_str)
        if not high:
            continue
        for distance in range(2, 33, 2):
            before = list(md.disasm(code[at-distance:at], address + at - distance))
            if not before or before[0].mnemonic != "add" or sum(i.size for i in before) != distance:
                continue
            low = re.fullmatch(rf"r1, sp, #{IMMEDIATE}", before[0].op_str)
            if not low or int(low[1], 0) + int(high[1], 0) != iterator_offset:
                continue
            if all(i.mnemonic in ("str.w", "strb.w", "movs", "movw", "mov", "add")
                   and not protected.intersection(i.regs_access()[1]) for i in before[1:]):
                constructors.add(add.address)
    require(len(constructors) == 1,
            f"unsupported ABI: no unique spill pointer formation in {register.upper()}")


def register_spill_start(image, md, code, address, offset, pre):
    """R62 keeps the spill pointer in SL and seeds two words from stack slots."""
    if [i.mnemonic for i in pre] != (["add", "add.w", "ldr.w", "str.w", "ldr.w", "str.w", "ldr"]
                                     + ["str.w"] * 4 + ["ldr.w", "mov"]):
        return None
    require(pre[-1].address + pre[-1].size == address + offset,
            "unsupported ABI: discontinuous iterator setup")
    low = re.fullmatch(rf"r0, sp, #{IMMEDIATE}", pre[0].op_str)
    high = re.fullmatch(rf"r5, r0, #{IMMEDIATE}", pre[1].op_str)
    require(low and high and pre[-1].op_str == "r0, sl",
            "unsupported ABI: iterator argument in SL")
    base = int(low[1], 0) + int(high[1], 0)
    offsets = {}
    for word, index, register in ((0, 7, "r4"), (1, 8, "r8"), (2, 3, "r0"),
                                  (3, 9, "fp"), (4, 10, "sb"), (5, 5, "r0")):
        store = re.fullmatch(rf"{register}, \[r5, #{IMMEDIATE}\]", pre[index].op_str)
        require(store, "unsupported ABI: iterator spill write")
        offsets[word] = int(store[1], 0)
    first = offsets[0]
    require(first % 4 == 0 and list(offsets.values()) == list(range(first, first + 24, 4)),
            "unsupported ABI: iterator spill offsets")
    iterator_offset = base + first
    iterator = STACK + iterator_offset
    require(iterator % 4 == 0 and STACK <= iterator <= RAM_BASE + RAM_SIZE - 24,
            "iterator outside test stack")

    stack_words = []
    for word, index in ((2, 2), (5, 4)):
        load = re.fullmatch(rf"r0, \[sp, #{IMMEDIATE}\]", pre[index].op_str)
        require(load, "unsupported ABI: iterator spill source")
        slot = STACK + int(load[1], 0)
        require(slot % 4 == 0 and STACK <= slot <= iterator - 4,
                "unsupported ABI: iterator stack overlap")
        stack_words.append((slot, word))
    require(stack_words[0][0] != stack_words[1][0], "unsupported ABI: iterator stack sources alias")
    register_argument(md, code, address, offset, iterator_offset)
    check_counter_address(image, pre[6], pre[-2], "fp")

    # On success, the five words left by next() are loaded from SL + 4.
    copy_prefix = check_interior_load(md, code, address, offset, "sl")
    instructions = {(i.mnemonic, i.op_str) for i in copy_prefix}
    require({("ldr.w", f"sb, [r5, #{first:#x}]"), ("mov", "r8, r6"), ("mov", "ip, r1")}
            <= instructions, "unsupported ABI: iterator interior register pointer")
    registers = (arm.UC_ARM_REG_R4, arm.UC_ARM_REG_R8, None,
                 arm.UC_ARM_REG_R11, arm.UC_ARM_REG_R9, None)
    return ForegroundLayout(pre[0].address, iterator, None, registers,
                            tuple(stack_words), arm.UC_ARM_REG_R10)


def scheduled_spill(image, pre):
    """Resolve a straight-line spill with interleaved stack and DWT loads."""
    if (not pre or pre[0].mnemonic not in ("add", "add.w")
            or not re.fullmatch(rf"r[0-7], sp, #{IMMEDIATE}", pre[0].op_str)):
        return None
    registers = {reg: ("register", reg) for reg in CALLEE_SAVED}
    registers[cs_arm.ARM_REG_SP] = ("stack", 0)
    stores = {}
    counter_reads = 0
    for ins in pre:
        if ins.writeback or ins.cc != cs_arm.ARM_CC_AL or not ins.operands:
            return None
        dest, *args = ins.operands
        if dest.type != cs_arm.ARM_OP_REG or dest.reg in (cs_arm.ARM_REG_SP, cs_arm.ARM_REG_PC):
            return None
        if (ins.mnemonic in ("add", "add.w") and len(args) == 2
                and args[0].type == cs_arm.ARM_OP_REG and args[1].type == cs_arm.ARM_OP_IMM):
            kind, base = registers.get(args[0].reg, (None, None))
            if kind != "stack":
                return None
            registers[dest.reg] = ("stack", base + args[1].imm)
        elif ins.mnemonic == "mov" and len(args) == 1 and args[0].type == cs_arm.ARM_OP_REG:
            registers[dest.reg] = registers.get(args[0].reg, (None, None))
        elif (ins.mnemonic in ("ldr", "ldr.w", "str.w") and len(args) == 1
              and args[0].type == cs_arm.ARM_OP_MEM and not args[0].mem.index):
            mem = args[0].mem
            kind, base = registers.get(mem.base, (None, None))
            if ins.mnemonic == "str.w":
                if kind != "stack" or base + mem.disp in stores:
                    return None
                stores[base + mem.disp] = registers.get(dest.reg, (None, None))
            elif mem.base == cs_arm.ARM_REG_PC:
                at = ((ins.address + 4) & ~3) + mem.disp - FLASH_BASE
                if not 0 <= at <= len(image) - 4:
                    return None
                registers[dest.reg] = ("literal", struct.unpack_from("<I", image, at)[0])
            elif kind == "stack":
                registers[dest.reg] = ("slot", base + mem.disp)
            elif kind == "literal" and base + mem.disp == COUNTER and dest.reg in CALLEE_SAVED:
                registers[dest.reg] = ("counter", None)
                counter_reads += 1
            else:
                return None
        else:
            return None

    argument = registers.get(cs_arm.ARM_REG_R0)
    if len(stores) != 6 or counter_reads != 1 or argument is None or argument[0] != "register":
        return None
    first = min(stores)
    require(sorted(stores) == list(range(first, first + 24, 4))
            and first % 4 == 0 and STACK <= STACK + first <= RAM_BASE + RAM_SIZE - 24,
            "unsupported ABI: scheduled iterator spill location")
    iterator_registers = []
    stack_words = []
    for word, offset in enumerate(sorted(stores)):
        kind, source = stores[offset]
        if kind == "register":
            require(source != argument[1], "unsupported ABI: iterator argument aliases a spill register")
            iterator_registers.append(CALLEE_SAVED[source])
        else:
            require(kind == "slot" and source % 4 == 0 and 0 <= source < first,
                    "unsupported ABI: scheduled iterator spill source")
            iterator_registers.append(None)
            stack_words.append((STACK + source, word))
    seeds = [reg for reg in iterator_registers if reg is not None]
    stack_slots = {slot for slot, _ in stack_words}
    require(len(set(seeds)) == len(seeds) and len(stack_words) in (2, 3)
            and len(stack_slots) == len(stack_words), "unsupported ABI: scheduled iterator seed layout")
    return first, argument[1], tuple(iterator_registers), tuple(stack_words)


def check_interior_load(md, code, address, offset, name):
    early = list(md.disasm(code[offset+4:offset+44], address + offset + 4))
    require(early and early[0].mnemonic == "lsls" and early[0].op_str == "r0, r0, #0x1f",
            "unsupported ABI: iterator result tag test")
    interior = [index for index, ins in enumerate(early) if ins.mnemonic == "add.w"
                and ins.op_str in (f"r0, {name}, #4", f"r1, {name}, #4")]
    require(len(interior) == 1, "unsupported ABI: iterator interior pointer")
    start = interior[0]
    base = early[start].operands[0].reg
    tail = early[start+1:]
    load = [index for index, ins in enumerate(tail) if ins.mnemonic == "ldm.w"
            and ins.op_str == f"{md.reg_name(base)}, {{r2, r3, r4, r5, r6}}"]
    require(len(load) == 1 and not any(base in ins.regs_access()[1] for ins in tail[:load[0]]),
            "unsupported ABI: iterator interior load")
    return early[:start+1+load[0]]


def scheduled_spill_start(image, md, code, address, offset):
    for size in (44, 46, 48, 50):
        pre = list(md.disasm(code[offset-size:offset], address + offset - size))
        if sum(i.size for i in pre) != size:
            continue
        spill = scheduled_spill(image, pre)
        if spill is None:
            continue
        iterator_offset, argument, registers, stack_words = spill
        name = md.reg_name(argument)
        register_argument(md, code, address, offset, iterator_offset, name)
        check_interior_load(md, code, address, offset, name)
        return ForegroundLayout(pre[0].address, STACK + iterator_offset, None, registers,
                                stack_words, CALLEE_SAVED[argument])
    return None


def foreground_start(image, symbols, decoder):
    """Locate the start block by its real decoder call. Reject other private ABIs."""
    main = [s for name, s in symbols.items() if name.endswith("___cortex_m_rt_main")]
    require(len(main) == 1, "missing unique linked foreground")
    address = main[0]["value"] & ~1
    code = image[address - FLASH_BASE:address - FLASH_BASE + main[0]["size"]]
    md = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB | capstone.CS_MODE_MCLASS)
    md.detail = True
    calls = []
    for offset in range(12, len(code) - 3, 2):
        if struct.unpack_from("<H", code, offset)[0] >> 11 != 30:
            continue
        ins = next(md.disasm(code[offset:offset+4], address + offset), None)
        if ins and ins.id == cs_arm.ARM_INS_BL and ins.operands[0].imm == decoder & ~1:
            calls.append(offset)
    require(len(calls) == 1, "unsupported ABI: expected one inlined foreground iterator start")
    offset = calls[0]
    immediate = IMMEDIATE
    iterator_registers = ()
    spill_offset = None

    def preceding(size):
        return list(md.disasm(code[offset-size:offset], address + offset - size))

    register_layout = register_spill_start(image, md, code, address, offset, preceding(46))
    if register_layout is not None:
        return register_layout
    register_layout = scheduled_spill_start(image, md, code, address, offset)
    if register_layout is not None:
        return register_layout

    # Later LLVM output uses six word stores and can form the decoder's
    # argument with one wide add. Recover register order from those stores.
    word_ops = ["add", "add.w"] + ["str.w"] * 6 + ["ldr", "ldr.w"]
    for size, arg_ops in ((40, ["add.w"]), (42, ["add", "add.w"])):
        pre = preceding(size)
        if [i.mnemonic for i in pre] == word_ops + arg_ops:
            spill_base = stack_offset(pre[:2])
            require(spill_base is not None, "unsupported ABI: iterator spill stack base")
            first, iterator_registers = word_spill(pre[2:8])
            spill_offset = spill_base + first
            literal, counter, *argument = pre[8:]
            break
    else:
        pre = preceding(12)
        if [i.mnemonic for i in pre] == ["ldr", "ldr.w", "add", "add.w"]:
            literal, counter, *argument = pre
        else:
            # R57 interleaves register stores with the DWT address load.
            # The first two words can be stored by STRD or two STR.W.
            for size, pair_ops in ((34, ["strd"]), (38, ["str.w", "str.w"])):
                pre = preceding(size)
                if [i.mnemonic for i in pre] == (
                    ["add", "add.w", "add.w"] + pair_ops
                    + ["str.w", "ldr", "stm.w", "ldr.w", "add", "add.w"]
                ):
                    break
            else:
                raise AssertionError("unsupported ABI: DWT/iterator setup")
            interior, *pair, final, literal, middle, counter = pre[2:-2]
            argument = pre[-2:]
            base = stack_offset(pre[:2])
            middle_disp = re.fullmatch(rf"r1, r0, #{immediate}", interior.op_str)
            final_disp, fourth, sixth = interleaved_tail(final.op_str, middle.op_str, len(pair) == 2)
            require(base is not None and middle_disp, "unsupported ABI: iterator spill registers")
            if len(pair) == 1:
                first = re.fullmatch(rf"sl, r6, \[r0, #{immediate}\]", pair[0].op_str)
                require(first, "unsupported ABI: iterator pair store registers")
            else:
                first = re.fullmatch(rf"sl, \[r0, #{immediate}\]", pair[0].op_str)
                second = re.fullmatch(rf"r6, \[r0, #{immediate}\]", pair[1].op_str)
                require(first and second, "unsupported ABI: iterator pair store registers")
                require(int(second[1], 0) == int(first[1], 0) + 4,
                        "unsupported ABI: iterator pair store offsets")
            pair_off = int(first[1], 0)
            require(int(middle_disp[1], 0) == pair_off + 8
                    and final_disp == pair_off + 20,
                    "unsupported ABI: iterator spill offsets")
            spill_offset = base + pair_off
            iterator_registers = (
                arm.UC_ARM_REG_R10, arm.UC_ARM_REG_R6, arm.UC_ARM_REG_R5,
                fourth, arm.UC_ARM_REG_R11, sixth,
            )
    require(pre[-1].address + pre[-1].size == address + offset,
            "unsupported ABI: discontinuous iterator setup")
    check_counter_address(image, literal, counter, "sb")
    iterator_offset = stack_offset(argument)
    require(iterator_offset is not None, "unsupported ABI: iterator stack location")
    iterator = STACK + iterator_offset
    require(STACK <= iterator <= RAM_BASE + RAM_SIZE - 24, "iterator outside test stack")
    if iterator_registers:
        require(spill_offset == iterator_offset,
                "iterator spill and decoder stack locations differ")
    # Stream::begin consumes the first sample, then copies the rest of its
    # iterator from an interior pointer retained in main's stack frame.
    early = list(md.disasm(code[offset+4:offset+70], address + offset + 4))
    indirect = [m for i in early if i.mnemonic == "ldr.w" and
                (m := re.fullmatch(r"r[01], \[sp, #(0x[0-9a-f]+|\d+)\]", i.op_str))]
    require(len(indirect) == 1, "unsupported ABI: iterator interior stack pointer")
    pointer_slot = STACK + int(indirect[0][1], 0)
    require(STACK <= pointer_slot < iterator, "unsupported ABI: iterator stack overlap")
    return ForegroundLayout(pre[0].address, iterator, pointer_slot, iterator_registers)


class Probe:
    def __init__(self, image, player):
        self.player = player
        self.samples = bytearray()
        self.cpu = unicorn.Uc(unicorn.UC_ARCH_ARM, unicorn.UC_MODE_THUMB | unicorn.UC_MODE_MCLASS)
        self.cpu.ctl_set_cpu_model(arm.UC_CPU_ARM_CORTEX_M4)
        self.cpu.mem_map(FLASH_BASE, FLASH_SIZE)
        self.cpu.mem_write(FLASH_BASE, image)
        self.cpu.mem_protect(FLASH_BASE, FLASH_SIZE, unicorn.UC_PROT_READ | unicorn.UC_PROT_EXEC)
        for base, size in ((RAM_BASE, RAM_SIZE), (TIMER, 4096), (DAC & ~4095, 4096),
                           (COUNTER & ~4095, 4096), (NVIC_ENABLE & ~4095, 4096)):
            self.cpu.mem_map(base, size)
        self.cpu.reg_write(arm.UC_ARM_REG_SP, STACK)
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_WRITE, self.write_dac, begin=DAC, end=DAC+3)

    def write_dac(self, _cpu, _access, _addr, size, value, _user):
        require(size == 4 and 0 <= value <= 255, "unexpected DAC access")
        self.samples.append(value)

    def read(self, address, size=4):
        return int.from_bytes(self.cpu.mem_read(address, size), "little")

    def put(self, address, value):
        self.cpu.mem_write(address, struct.pack("<I", value & 0xffffffff))

    def call(self, entry, budget):
        self.cpu.reg_write(arm.UC_ARM_REG_LR, RETURN_PC | 1)
        self.cpu.emu_start(entry, RETURN_PC, count=budget)
        require(self.cpu.reg_read(arm.UC_ARM_REG_PC) == RETURN_PC
                and self.cpu.reg_read(arm.UC_ARM_REG_SP) == STACK, "linked call did not return cleanly")

    def begin(self, accessor, decoder, slot, layout, expected):
        start, iterator, pointer_slot, iterator_registers, stack_words, argument_register = layout
        self.cpu.reg_write(arm.UC_ARM_REG_R0, iterator)
        self.call(accessor, 400_000)
        require(self.read(iterator) == slot + HEADER_SIZE, "unexpected iterator result ABI")
        initial = bytes(self.cpu.mem_read(iterator, 24))
        if iterator_registers:
            words = struct.unpack("<6I", initial)
            for register, word in zip(iterator_registers, words):
                if register is not None:
                    self.cpu.reg_write(register, word)
            for stack_slot, word_index in stack_words:
                self.put(stack_slot, words[word_index])
            # Force every word to be written by the linked spill, including
            # fields whose initial value happens to be zero.
            self.cpu.mem_write(iterator, bytes(b ^ 0xff for b in initial))
        if pointer_slot is not None:
            self.put(pointer_slot, iterator + 4)
        if argument_register is not None:
            self.cpu.reg_write(argument_register, iterator)
        self.put(COUNTER, BASE_TIME)
        self.cpu.reg_write(arm.UC_ARM_REG_PRIMASK, 1)

        def check_decoder_argument(cpu, _address, _size, _user):
            require(cpu.reg_read(arm.UC_ARM_REG_R0) == iterator
                    and cpu.mem_read(iterator, 24) == initial,
                    "linked foreground did not initialize the decoder argument")

        entry = decoder & ~1
        arg_check = self.cpu.hook_add(unicorn.UC_HOOK_CODE, check_decoder_argument,
                                      begin=entry, end=entry)
        # Stop just after the real start sequence writes TMR2_CTRL1. The
        # enclosing foreground critical-section return is outside this probe.
        mark = self.cpu.hook_add(unicorn.UC_HOOK_MEM_WRITE, lambda cpu, *_: cpu.emu_stop(),
                                 begin=TIMER, end=TIMER+3)
        self.cpu.emu_start(start | 1, RETURN_PC, count=700)
        self.cpu.hook_del(arg_check)
        self.cpu.hook_del(mark)
        self.cpu.reg_write(arm.UC_ARM_REG_PRIMASK, 0)
        require(self.samples == expected[:1] and self.read(TIMER) == 1 and self.read(IRQ_ENABLE) == 1
                and self.read(NVIC_ENABLE) == IRQ_BIT, "linked foreground did not start TMR2/DAC")
        require(self.read(self.player) == 0 and self.read(self.player+4) == slot + HEADER_SIZE
                and all(self.read(self.player+n) == BASE_TIME for n in (28, 32, 36))
                and self.read(self.player+40, 2) == MAX_FRAMES * 2 - 1
                and self.read(self.player+44, 1) == 0, "unsupported linked Player/Stream ABI")

    def interrupt(self, handler, cycles, pending=True):
        self.put(COUNTER, cycles)
        self.put(IRQ_STATUS, int(pending))
        self.call(handler, 1500)
        require(self.read(IRQ_STATUS) == 0 and self.cpu.reg_read(arm.UC_ARM_REG_PRIMASK) == 0,
                "timer flag or interrupt mask not restored")


def check(path):
    raw, image, symbols = read_elf(path)
    policy = symbols["UV98_RELEASE_POLICY"]["value"] - FLASH_BASE
    version = struct.unpack_from("<I", image, policy+12)[0]
    require(version in (0x564B3032, 0x564B3033), "expected a VK02 or VK03 voice-key image")
    accessor = linked_thumb(symbols, "uv98_diag_firmware", "voice_clip", "7samples")
    decoder = linked_thumb(symbols, "uv98_voice_clip", "Samples", "Iterator", "4next")
    layout = foreground_start(image, symbols, decoder)
    players = [s for name, s in symbols.items() if name.endswith("voice_keyer6PLAYER")]
    require(len(players) == 1 and players[0]["size"] == 48, "unsupported Player symbol or size")
    player = players[0]["value"]
    require(RAM_BASE <= player < STACK - 48, "unexpected Player RAM location")
    vector = symbols["__vector_table"]["value"]
    handler = symbols["TMR2"]["value"]
    require(handler & 1 and handler == struct.unpack_from("<I", image, vector - FLASH_BASE + 4 * 44)[0],
            "vector entry for external IRQ28 does not point to linked Thumb TMR2")
    slot = symbols["UV98_VOICE_CLIP"]
    require(slot["size"] == SLOT_SIZE, "unexpected slot size")
    at = slot["value"] - FLASH_BASE
    original = image[at:at+SLOT_SIZE]
    require(original.startswith(MAGIC) and image.count(MAGIC) == 1, "missing unique voice slot")
    # A full synthetic slot also exercises the 12,000-sample hard boundary.
    body = struct.pack("<H", MAX_FRAMES) + bytes((i * 83 + 7) & 255 for i in range(MAX_FRAMES // 2))
    full = MAGIC + struct.pack("<H", binascii.crc_hqx(body, 0xffff)) + body
    cases = {}
    for name in ("original", "full", "stalled_irq", "lease_expired", "spurious"):
        clip = original if name == "original" else full
        expected = reference_dac(clip)
        probe = Probe(image[:at] + clip + image[at+SLOT_SIZE:], player)
        probe.begin(accessor, decoder, slot["value"], layout, expected)
        if name == "spurious":
            probe.interrupt(handler, BASE_TIME+PERIOD, False)
            require(probe.samples == expected[:1] and probe.read(TIMER) == 1
                    and probe.read(IRQ_ENABLE) == 1, "spurious IRQ advanced or stopped stream")
            cases[name] = {"spurious_writes": 0}
            continue
        complete = name in ("original", "full")
        count = len(expected) if complete else (1 if name == "stalled_irq" else 160)
        for n in range(1, count+1):
            now = BASE_TIME + (PERIOD * 3 // 2 if name == "stalled_irq" else PERIOD * n)
            if complete and n % 32 == 0 and n < count:
                # Model a granted lease every 4 ms. Physical input qualification
                # and the separate foreground maintain function are out of scope.
                probe.put(player+32, now)
            probe.interrupt(handler, now)
        require(probe.samples == expected[:count] + bytes([128]), f"{name}: wrong DAC sequence/park")
        require(probe.read(TIMER) == probe.read(IRQ_ENABLE) == probe.read(player+4) == 0
                and probe.read(NVIC_DISABLE) == probe.read(NVIC_CLEAR) == IRQ_BIT
                and probe.read(player+44, 1) == int(complete), f"{name}: wrong stop state")
        cases[name] = {"dac_samples_before_park": count, "completed": complete,
                       "dac_sha256": hashlib.sha256(probe.samples[:-1]).hexdigest()}
    return {"passed": True, "elf_sha256": hashlib.sha256(raw).hexdigest(), "cases": cases,
            "release_policy": f"{version:#010x}", "foreground_start": f"{layout.start:#010x}",
            "tmr2_vector": f"{handler:#010x}",
            "scope": __doc__, "hardware_qualified": False, "device_accessed": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    result = check(args.elf)
    if args.report:
        args.report.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print("PASS: linked foreground and TMR2 match DAC reference, EOF and both abort deadlines")
