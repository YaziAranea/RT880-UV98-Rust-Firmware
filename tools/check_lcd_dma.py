"""Exercise the real Thumb/PAC DMA probe against modeled SPI3/DMA1 MMIO."""

import argparse
from pathlib import Path
import shutil
import subprocess

from check_diag_preinit import FLASH_BASE, FLASH_SIZE, RETURN_PC, arm, read_elf, unicorn


PROJECT = Path(__file__).resolve().parent.parent
FIXTURE = PROJECT / "tools/fixtures/lcd-dma"
TARGET = "thumbv7em-none-eabi"
RAM = 0x20000000
SPI = 0x40003c00
SPI_CTRL2 = SPI + 4
SPI_STS = SPI + 8
SPI_DT = SPI + 12
DMA = 0x40026000
DMA_CLR = DMA + 4
DMA_CH3 = DMA + 0x30
DMA_FLAGS = 0x0f << 8
DMA_DONE = 1 << 9
DMA_FAULT = 1 << 11
DMA_MUXSEL = DMA + 0x100
DMA_MUX_CH3 = DMA + 0x10c
CS_SET = 0x40020018
CS_CLR = 0x40020028
PIXELS = bytes.fromhex("12 34 f8 00 07 e0 00 1f") * 60


def build(target_dir, out, rustc):
    """Link from ARM release dependency artifacts already built by Cargo."""
    deps = target_dir / TARGET / "release/deps"
    host_deps = target_dir / "release/deps"
    board = list(deps.glob("libuv98_board_pins-*.rlib"))
    display = list(deps.glob("libuv98_display-*.rlib"))
    assert board and display, "Missing dependency rlibs from the firmware build"
    out.mkdir(parents=True, exist_ok=True)
    lcd = out / "libuv98_lcd_at32.rlib"
    elf = out / "probe.elf"
    common = [rustc, "--edition", "2021", "--target", TARGET, "-L", f"dependency={deps}",
              "-L", f"dependency={host_deps}", "-C", "panic=abort", "-C", "opt-level=s",
              "--extern", f"uv98_display={display[0]}"]
    errors = []
    for pac in sorted(deps.glob("libat32f4xx_pac-*.rlib")):
        for pins in board:
            deps_args = ["--extern", f"at32f4xx_pac={pac}", "--extern", f"uv98_board_pins={pins}"]
            compile_lib = subprocess.run(
                common + deps_args + ["--crate-name", "uv98_lcd_at32", "--crate-type", "rlib",
                                      "--cfg", 'feature="hardware"', "--cfg", 'feature="dma-probe"',
                                      "-o", str(lcd), str(PROJECT / "crates/lcd-at32/src/lib.rs")],
                capture_output=True, text=True,
            )
            if compile_lib.returncode:
                errors.append(compile_lib.stderr)
                continue
            link = subprocess.run(
                common + deps_args + ["--extern", f"uv98_lcd_at32={lcd}", "-C",
                                      f"link-arg=-T{FIXTURE / 'probe.ld'}", "-o", str(elf),
                                      str(FIXTURE / "probe.rs")],
                capture_output=True, text=True,
            )
            if not link.returncode:
                return elf
            errors.append(link.stderr)
    raise RuntimeError("Could not link LCD DMA probe:\n" + "\n".join(errors))


class Panel:
    def __init__(self, elf, scenario):
        _, image, syms = read_elf(elf)
        self.scenario = scenario
        self.entry = syms["probe_entry"]["value"] | 1
        self.source = syms["PROBE_PIXELS"]["value"]
        self.cpu = unicorn.Uc(unicorn.UC_ARCH_ARM, unicorn.UC_MODE_THUMB | unicorn.UC_MODE_MCLASS)
        self.cpu.ctl_set_cpu_model(arm.UC_CPU_ARM_CORTEX_M4)
        self.cpu.mem_map(FLASH_BASE, FLASH_SIZE)
        self.cpu.mem_write(FLASH_BASE, image)
        self.cpu.mem_map(RAM, 0xc000)
        self.cpu.mem_write(self.source, PIXELS)
        self.cpu.mem_map(0x40000000, 0x30000)
        self.events = []
        self.sent = b""
        self.dma_polls = 0
        self.tail_polls = 0
        self.selected = False
        self.completed = False
        self.armed = False
        self.dma_enabled = False
        self.flags = DMA_FLAGS   # verifies W1C of stale completion and error
        self.cpu.hook_add(unicorn.UC_HOOK_MEM_READ | unicorn.UC_HOOK_MEM_WRITE,
                          self.access, begin=0x40000000, end=0x4002ffff)

    def value(self, addr, size=4):
        return int.from_bytes(self.cpu.mem_read(addr, size), "little")

    def set(self, addr, value, size):
        self.cpu.mem_write(addr, value.to_bytes(size, "little"))

    def access(self, cpu, kind, addr, size, value, _):
        if kind == unicorn.UC_MEM_WRITE:
            if addr == CS_SET and value & (1 << 15):
                if self.selected:
                    self.events.append("cs_release")
                self.selected = False
            if addr == CS_CLR and value & (1 << 15):
                assert not self.selected
                self.selected = True
                self.events.append("cs_assert")
            if addr == SPI_DT:
                raise AssertionError("probe wrote SPI_DT via CPU")
            if addr == DMA_CLR:
                assert value == DMA_FLAGS
                self.flags &= ~value
            if addr == DMA_CH3:
                self.dma_enabled = bool(value & 1)
                if self.dma_enabled:
                    assert value == 0x91, "direction, increment, byte widths"
                    self.events.append("channel_on")
                elif self.armed:
                    self.events.append("channel_off")
            if addr == SPI_CTRL2:
                if value & 2:
                    assert self.selected and self.dma_enabled
                    assert self.value(DMA_MUXSEL) & 1 and self.value(DMA_MUX_CH3) == 15
                    assert self.value(DMA_CH3 + 8) == SPI_DT
                    assert self.value(DMA_CH3 + 12) == self.source
                    assert self.value(DMA_CH3 + 4, 2) == self.length
                    assert self.flags == 0
                    self.armed = True
                    self.events.append("request_on")
                elif self.armed:
                    self.events.append("request_off")
            return

        if addr == DMA_CH3 and self.armed and self.scenario.endswith("_stuck"):
            self.set(addr, self.value(addr) | 1, size)
            return
        if addr == DMA and self.armed:
            assert self.selected and self.dma_enabled
            assert self.value(SPI_CTRL2) & 2
            self.dma_polls += 1
            if self.dma_polls == 2:
                row = bytes(cpu.mem_read(self.value(DMA_CH3 + 12), self.length))
                if self.scenario.startswith("fault"):
                    self.sent = row[:2]
                    self.flags = DMA_DONE | DMA_FAULT if self.scenario == "fault_and_done" else DMA_FAULT
                    self.events.append("dma_fault")
                elif not self.scenario.startswith("timeout"):
                    self.sent = row
                    self.flags = DMA_DONE
                    self.completed = True
                    self.events.append("dma_done")
            self.set(addr, self.flags, size)
            return
        if addr == SPI_STS:
            status = 2
            if self.completed:
                assert not self.dma_enabled and not self.value(SPI_CTRL2) & 2
                assert self.selected
                self.tail_polls += 1
                if self.scenario == "spi_timeout":
                    status = 0x82
                else:
                    status = [0x80, 0x82, 0x82, 2][min(self.tail_polls - 1, 3)]
                    if status == 2:
                        self.events.append("spi_idle")
            self.set(addr, status, size)

    def run(self, expected, length):
        self.length = length
        self.cpu.reg_write(arm.UC_ARM_REG_SP, RAM + 0xc000 - 8)
        self.cpu.reg_write(arm.UC_ARM_REG_LR, RETURN_PC | 1)
        self.cpu.reg_write(arm.UC_ARM_REG_R0, length)
        self.cpu.emu_start(self.entry, RETURN_PC, count=50_000)
        actual = self.cpu.reg_read(arm.UC_ARM_REG_R0)
        assert self.cpu.reg_read(arm.UC_ARM_REG_PC) == RETURN_PC
        assert actual == expected, (self.scenario, actual, expected, self.events)
        assert not self.selected and self.value(SPI_CTRL2) & 2 == 0
        if expected == 5:
            assert not self.events
            return
        assert self.events[:3] == ["cs_assert", "channel_on", "request_on"], self.events
        assert self.events[-1] == "cs_release"
        assert self.events.index("request_off") < self.events.index("channel_off")
        if self.completed:
            assert self.sent == PIXELS[:length]
        if expected == 0:
            assert self.events.index("dma_done") < self.events.index("spi_idle")
            assert self.tail_polls == 4
        if self.scenario == "spi_timeout":
            assert self.tail_polls == 5
        if self.scenario.startswith("timeout"):
            assert self.dma_polls == 4


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target_dir", type=Path, help="Cargo target dir with ARM release rlibs")
    parser.add_argument("out", type=Path, help="out-of-tree build directory")
    parser.add_argument("--rustc", default=shutil.which("rustc") or "rustc")
    args = parser.parse_args()
    elf = build(args.target_dir.resolve(), args.out.resolve(), args.rustc)
    cases = {
        "ok": (0, 480), "short": (0, 8), "fault": (1, 480),
        "fault_and_done": (1, 480), "timeout": (2, 480), "success_stuck": (3, 480),
        "fault_stuck": (3, 480), "timeout_stuck": (3, 480), "spi_timeout": (4, 480),
        "odd_length": (5, 3), "flash_source": (5, 481),
    }
    for case, (code, length) in cases.items():
        panel = Panel(elf, case)
        panel.run(code, length)
        print(case, code, f"{len(panel.sent)} bytes", " ".join(panel.events))
    print(f"{len(cases)} linked ARM/PAC MMIO cases passed")


if __name__ == "__main__":
    main()
