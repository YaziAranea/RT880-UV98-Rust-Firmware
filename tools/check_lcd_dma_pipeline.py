"""Exercise the linked SPI3 DMA pixel pipeline on modeled Cortex-M4/MMIO."""

import argparse
from dataclasses import dataclass
from pathlib import Path
import shutil

from check_diag_preinit import FLASH_BASE, FLASH_SIZE, RETURN_PC, arm, read_elf, unicorn
from check_lcd_dma import (
    CS_CLR, CS_SET, DMA, DMA_CH3, DMA_CLR, DMA_DONE, DMA_FAULT, DMA_FLAGS,
    DMA_MUXSEL, DMA_MUX_CH3, DmaClock, FIXTURE, PROJECT, RAM, SPI, SPI_CTRL2,
    SPI_DT, SPI_STS, build,
)

MARK = RAM + 0xb000
DC_RESET_SET, DC_RESET_CLR = 0x40020818, 0x40020828
ROW_BYTES = 480
FIRST = bytes.fromhex("12 ab f8 00 07 e0 00 1f") * 60
SECOND = bytes.fromhex("aa aa ca fe 55 55 43 21 09 08 24 68 bb cc")
FAILURES = {"fault", "timeout", "spi_timeout", "stuck"}


@dataclass
class Row:
    address: int
    payload: bytes
    qualifying: bool
    polls: int = 0
    stopping: bool = False
    stop_polls: int = 0
    tail_polls: int = 0
    idle: bool = False


class Panel:
    def __init__(self, elf, scenario, expected):
        _, image, symbols = read_elf(elf)
        self.entry = symbols["pipeline_entry"]["value"] | 1
        self.rows_base, = {
            symbol["value"] for symbol in symbols.values()
            if symbol["size"] == 2 * ROW_BYTES and RAM <= symbol["value"] < MARK
        }
        self.scenario = scenario
        self.expected = expected
        self.rows = []
        self.frames = []
        self.marks = []
        self.resets = []
        self.capture = scenario != "window_end"
        self.selected = False
        self.qualifying = False
        self.is_data = True
        self.setup = self.hold = False
        self.ready_after_cs = True
        self.request = self.channel = False
        self.flags = DMA_FLAGS
        self.current = None
        self.frame = bytearray()
        self.cpu = unicorn.Uc(unicorn.UC_ARCH_ARM, unicorn.UC_MODE_THUMB | unicorn.UC_MODE_MCLASS)
        self.cpu.ctl_set_cpu_model(arm.UC_CPU_ARM_CORTEX_M4)
        self.cpu.mem_map(FLASH_BASE, FLASH_SIZE)
        self.cpu.mem_write(FLASH_BASE, image)
        self.cpu.mem_map(RAM, 0xc000)
        self.cpu.mem_map(0x40000000, 0x30000)
        self.clock = DmaClock(self.cpu, scenario == "reset_blocked")
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_READ | unicorn.UC_HOOK_MEM_WRITE,
                          self.mmio, begin=0x40000000, end=0x4002ffff)
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_WRITE, self.source_write,
                          begin=self.rows_base, end=self.rows_base + 2 * ROW_BYTES - 1)
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_WRITE, self.marker, begin=MARK, end=MARK + 3)

    def value(self, addr, size=4):
        return int.from_bytes(self.cpu.mem_read(addr, size), "little")

    def set(self, addr, value, size):
        self.cpu.mem_write(addr, value.to_bytes(size, "little"))

    def source_write(self, _, _kind, addr, size, _value, _data):
        if self.current is not None:
            active = self.current.address
            assert addr + size <= active or addr >= active + ROW_BYTES, "DMA buffer changed in flight"

    def marker(self, _, _kind, _addr, _size, value, _data):
        if value == 0x100:
            assert self.selected and not self.request
            self.setup = True
        elif value == 0x101:
            assert (self.selected or self.qualifying) and not self.request
            assert self.current is None or self.current.idle
            self.hold = True
        elif value == 0x102:
            assert not self.selected
            self.ready_after_cs = True
        elif value == 8:
            self.capture = True
        elif value == 9:
            # Model a later external stop after the backend reported a stuck channel.
            self.channel = False
            self.set(DMA_CH3, self.value(DMA_CH3) & ~1, 4)
        elif value == 10:
            assert not self.selected and not self.request
            self.qualifying = True
        elif value == 11:
            assert not self.selected and not self.request and not self.channel
            assert self.current.qualifying and self.current.idle
            self.current = None
            self.qualifying = False
        else:
            pending = self.current.polls if self.current is not None else None
            self.marks.append((value, len(self.rows), pending, self.selected))

    def finish_frame(self):
        assert not self.request, "CS released with SPI3 request enabled"
        aborted = self.current is not None and self.scenario in FAILURES
        if aborted:
            assert not self.hold, "fault signaled successful panel hold"
        else:
            assert not self.channel
            assert self.hold and (self.current is None or self.current.idle)
        if self.capture and not aborted:
            data = bytes(self.frame) if self.current is None else self.current.payload
            self.frames.append((self.is_data, data))
        self.current = None
        self.selected = False
        self.ready_after_cs = False

    def mmio(self, _, kind, addr, size, value, _data):
        self.clock.access(kind, addr, size, value)
        if kind == unicorn.UC_MEM_READ:
            self.read_mmio(addr, size)
            return
        if addr == CS_SET and value & (1 << 15) and self.selected:
            self.finish_frame()
        elif addr == CS_CLR and value & (1 << 15):
            assert not self.selected and not self.qualifying and self.ready_after_cs
            self.selected = True
            self.setup = self.hold = False
            self.frame.clear()
        elif addr in (DC_RESET_SET, DC_RESET_CLR):
            if value & (1 << 13):
                assert not self.selected
                self.is_data = addr == DC_RESET_SET
            if value & (1 << 14):
                assert not self.selected and not self.request
                self.resets.append((addr == DC_RESET_SET, len(self.rows)))
        elif addr == SPI_DT:
            assert self.selected and self.setup and self.current is None and not self.request
            self.frame.append(value & 0xff)
        elif addr == DMA_CLR:
            assert value == DMA_FLAGS
            self.flags &= ~value
        elif addr == DMA_CH3:
            if value & 1:
                assert value == 0x91 and (self.qualifying or (self.selected and self.setup))
                self.channel = True
            else:
                assert not self.request, "channel disable before SPI3 request disable"
                if self.current is not None:
                    self.current.stopping = True
                self.channel = self.scenario == "stuck" and self.current is not None
        elif addr == SPI_CTRL2:
            self.request = bool(value & 2)
            if self.request:
                self.start_row()

    def start_row(self):
        assert self.qualifying or (self.selected and self.setup and self.is_data)
        assert self.channel
        assert self.current is None and self.flags == 0
        assert self.value(DMA_MUXSEL) & 1 and self.value(DMA_MUX_CH3) == 15
        assert self.value(DMA_CH3 + 8) == SPI_DT
        address = self.value(DMA_CH3 + 12)
        length = self.value(DMA_CH3 + 4, 2)
        index = len(self.rows)
        assert index < len(self.expected), "unexpected extra DMA request"
        assert address in (self.rows_base, self.rows_base + ROW_BYTES)
        payload = bytes(self.cpu.mem_read(address, length))
        assert payload == self.expected[index]
        self.current = Row(address, payload, self.qualifying)
        self.rows.append(self.current)

    def read_mmio(self, addr, size):
        row = self.current
        if addr == DMA_CH3:
            if row is not None and row.stopping:
                row.stop_polls += 1
            self.set(addr, (self.value(addr) & ~1) | int(self.channel), size)
        elif addr == DMA:
            assert row is not None and (self.selected or self.qualifying)
            assert self.request and self.channel
            assert bytes(self.cpu.mem_read(row.address, len(row.payload))) == row.payload
            row.polls += 1
            if row.polls == 1 and self.scenario in {"alternating", "window_end", "large_slice"}:
                next_index = len(self.rows)
                if next_index < len(self.expected):
                    other = 2 * self.rows_base + ROW_BYTES - row.address
                    expected = self.expected[next_index]
                    assert bytes(self.cpu.mem_read(other, len(expected))) == expected, (
                        "next row must be packed before waiting on previous DMA"
                    )
            completes = self.scenario not in {"timeout", "qualify_fallback"}
            if row.polls == 2 and completes:
                self.flags = DMA_DONE | (DMA_FAULT if self.scenario == "fault" else 0)
                self.set(DMA_CH3 + 4, 0, 2)
            self.set(addr, self.flags, size)
        elif addr == SPI_STS:
            status = 2
            if row is not None and self.request:
                # Qualification snapshots SPI while the DMA request is enabled.
                assert row.qualifying
                status = 0x82 if self.flags & DMA_DONE else 2
            elif row is not None:
                assert not self.request and not self.channel
                row.tail_polls += 1
                if self.scenario == "spi_timeout":
                    status = 0x82
                elif self.scenario != "qualify_fallback":
                    # Exercise TDBE and BF independently before allowing CS release.
                    status = (0, 0x82, 0x82, 2)[min(row.tail_polls - 1, 3)]
                row.idle = status == 2
            self.set(addr, status, size)

    def run(self, case):
        self.cpu.reg_write(arm.UC_ARM_REG_SP, RAM + 0xc000 - 8)
        self.cpu.reg_write(arm.UC_ARM_REG_LR, RETURN_PC | 1)
        self.cpu.reg_write(arm.UC_ARM_REG_R0, case)
        self.cpu.emu_start(self.entry, RETURN_PC, count=8_000_000)
        actual = self.cpu.reg_read(arm.UC_ARM_REG_R0)
        assert self.cpu.reg_read(arm.UC_ARM_REG_PC) == RETURN_PC and actual == 0, (
            self.scenario, actual, self.marks
        )
        assert not self.request and not self.channel and not self.selected
        self.clock.verify(requested=self.scenario != "polling")
        assert len(self.rows) == len(self.expected)
        if self.scenario in FAILURES:
            row, = self.rows
            assert row.polls == (32 if self.scenario == "timeout" else 2)
            assert row.stop_polls == (4 if self.scenario == "stuck" else 1)
            assert row.tail_polls == (5 if self.scenario == "spi_timeout" else 0)
            assert self.value(SPI) & (1 << 6) == 0
        else:
            for row in self.rows:
                if row.qualifying:
                    # Includes one additional flags read from the register snapshot.
                    fallback = self.scenario == "qualify_fallback"
                    assert (row.polls, row.tail_polls) == ((33, 2) if fallback else (3, 4))
                else:
                    assert row.polls == 2 and row.tail_polls == 4
                assert row.stop_polls == 1 and row.idle
            offsets = [row.address - self.rows_base for row in self.rows]
            if self.scenario in {"drop", "qualify_ok"}:
                assert offsets == [0, 0]
            else:
                assert offsets == [ROW_BYTES * (index % 2) for index in range(len(self.rows))]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target_dir", type=Path, help="Cargo target dir with ARM release rlibs")
    parser.add_argument("out", type=Path, help="out-of-tree build directory")
    parser.add_argument("--rustc", default=shutil.which("rustc") or "rustc")
    parser.add_argument("--display-source", type=Path, default=PROJECT / "crates/display/src/lib.rs")
    parser.add_argument("--lcd-source", type=Path, default=PROJECT / "crates/lcd-at32/src/lib.rs")
    args = parser.parse_args()
    elf = build(args.target_dir.resolve(), args.out.resolve(), args.rustc, feature="dma-pipeline",
                fixture=FIXTURE / "pipeline.rs", display_source=args.display_source.resolve(),
                lcd_source=args.lcd_source.resolve())
    cases = [
        ("alternating", [FIRST, SECOND, FIRST[:18]]),
        ("fault", [SECOND]),
        ("timeout", [SECOND]),
        ("spi_timeout", [SECOND]),
        ("stuck", [SECOND]),
        ("barriers", [SECOND] * 4),
        ("drop", [SECOND, FIRST[:18]]),
        ("polling", []),
        ("window_end", [SECOND, FIRST[:14]]),
        ("large_slice", [bytes.fromhex("b0 5f") * 240, bytes.fromhex("b0 5f") * 3]),
        ("reset_blocked", []),
        ("qualify_ok", [bytes(ROW_BYTES), SECOND]),
        ("qualify_fallback", [bytes(ROW_BYTES)]),
    ]
    for case, (name, expected) in enumerate(cases):
        panel = Panel(elf, name, expected)
        panel.run(case)
        if name == "alternating":
            assert panel.marks == [(1, 1, 0, True), (2, 2, 0, True), (3, 3, 0, True),
                                   (4, 3, None, False)]
        elif name == "barriers":
            assert panel.frames == [(True, SECOND), (False, b"\x36"), (True, SECOND),
                                    (True, b"\x08"), (True, SECOND), (True, SECOND),
                                    (True, b"\xab\xcd")]
            assert (False, 3) in panel.resets
        elif name == "drop":
            assert panel.marks == [(1, 1, 0, True), (2, 1, None, False)]
        elif name == "polling":
            assert panel.frames == [(True, SECOND)]
            assert panel.marks == [(1, 0, None, False), (2, 0, None, False)]
        elif name == "window_end":
            assert panel.marks == [(1, 1, 0, True), (2, 2, 0, True), (3, 2, None, False)]
            assert panel.frames[-2:] == [(True, SECOND), (True, FIRST[:14])]
        elif name == "large_slice":
            assert panel.marks == [(1, 2, 0, True), (2, 2, None, False)]
        elif name == "qualify_ok":
            assert panel.frames == [(True, SECOND)]
            assert panel.marks == [(1, 2, 0, True), (2, 2, None, False)]
        elif name == "qualify_fallback":
            assert panel.frames == [(True, SECOND)]
            assert panel.marks == [(1, 1, None, False), (2, 1, None, False)]
        print(f"{name}: {len(panel.rows)} DMA rows")
    print(f"{len(cases)} linked ARM/PAC DMA-pipeline cases passed")


if __name__ == "__main__":
    main()
