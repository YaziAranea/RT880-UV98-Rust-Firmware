#!/usr/bin/env python3
"""SPI3 DMA timing bounds for R61 RGB565 rows. No device or toolchain needed."""

import argparse
from dataclasses import dataclass, asdict
import json
import unittest


CPU_HZ = 150_000_000
SPI_HZ = 9_375_000
CYCLES_PER_BYTE = CPU_HZ * 8 // SPI_HZ
PANEL_WIDTH = 240


@dataclass(frozen=True)
class Row:
    """A panel row within one window, including its CPU preparation cost."""

    pixels: tuple[int, ...]
    render_cycles: int

    def r61_bytes(self):
        result = bytearray()
        for pixel in self.pixels:
            result.extend((pixel >> 8, pixel & 0xff))
        return bytes(result)

    def prepare_dma(self):
        return b"".join(pixel.to_bytes(2, "big") for pixel in self.pixels)


@dataclass(frozen=True)
class Result:
    payload_bytes: int
    wire_cycles: int
    r61_cpu_cycles: int
    r61_total_cycles: int
    dma_cpu_cycles: int
    dma_total_cycles: int
    staging_bytes: int


def compare(rows, *, dma_control_cycles, pack_cycles_per_pixel):
    """Runs a one-engine, two-slot pipeline.

    R61 emits high byte first and waits for every row to drain. The model uses
    ideal uninterrupted SPI clocks for both paths. Both complete a row before
    its source can be reused. Control time is charged serially per row, while
    rendering and packing the alternate row may overlap the wire. It assumes
    no DMA starvation or contention and excludes equal CS/DC and command costs.
    """
    if not rows or any(not 1 <= len(r.pixels) <= PANEL_WIDTH for r in rows):
        raise ValueError("empty job or row outside the RT-880 panel")
    if min(dma_control_cycles, pack_cycles_per_pixel, *(r.render_cycles for r in rows)) < 0:
        raise ValueError("cycle costs cannot be negative")

    dma, baseline = bytearray(), bytearray()
    # wire_free is the modeled instant of the final shifted bit. DMA completion
    # usually occurs earlier, when the last byte is written to SPI_DT.
    wire_free = cpu_free = 0
    slots_free = [0, 0]
    total_render = 0
    for i, row in enumerate(rows):
        packed = row.prepare_dma()
        baseline.extend(row.r61_bytes())

        slot = i % len(slots_free)
        ready = (max(cpu_free, slots_free[slot]) + row.render_cycles
                 + len(row.pixels) * pack_cycles_per_pixel)
        cpu_free = max(ready, wire_free) + dma_control_cycles
        wire_free = cpu_free + len(packed) * CYCLES_PER_BYTE
        slots_free[slot] = wire_free
        total_render += row.render_cycles
        dma.extend(packed)

    if dma != baseline:
        raise AssertionError("DMA changed the panel's RGB565 byte stream")
    bytes_sent = len(dma)
    wire_cycles = bytes_sent * CYCLES_PER_BYTE
    return Result(
        payload_bytes=bytes_sent,
        wire_cycles=wire_cycles,
        r61_cpu_cycles=total_render + wire_cycles,
        r61_total_cycles=total_render + wire_cycles,
        dma_cpu_cycles=(total_render + bytes_sent // 2 * pack_cycles_per_pixel
                        + len(rows) * dma_control_cycles),
        dma_total_cycles=wire_free,
        staging_bytes=len(slots_free) * 2 * PANEL_WIDTH,
    )


def sample_rows(width, count, render_cycles):
    """Alternating color runs and edge pixels like RGB565 spectrum bands."""
    palette = (0x0000, 0x001f, 0x07e0, 0xf800, 0xffff, 0x0123, 0x4567, 0xabcd)
    return [Row(tuple(palette[((i // 3) + y) % len(palette)] for i in range(width)),
                render_cycles)
            for y in range(count)]


class TestLcdDmaBudget(unittest.TestCase):
    def test_pixel_order_at_full_width_and_clipped_edges(self):
        for width in range(1, PANEL_WIDTH + 1):
            pixels = (0xf812, 0x00ef, 0x04bf) + (0x1234,) * PANEL_WIDTH
            row = Row(pixels[:width], 0)
            self.assertEqual(row.r61_bytes(), row.prepare_dma())
            self.assertEqual(row.prepare_dma()[:6], b"\xf8\x12\x00\xef\x04\xbf"[:2 * width])

    def test_wire_floor_at_r61_clock(self):
        r = compare(sample_rows(240, 6, 0), dma_control_cycles=0, pack_cycles_per_pixel=0)
        self.assertEqual(r.payload_bytes, 2880)
        self.assertEqual(r.wire_cycles, 368_640)
        self.assertEqual(r.r61_total_cycles, r.dma_total_cycles)
        self.assertEqual(r.staging_bytes, 960)

    def test_priming_and_final_shifter_drain(self):
        # Preparation overlaps exactly five rows with a six-row update.
        r = compare(sample_rows(240, 6, 10_000), dma_control_cycles=0, pack_cycles_per_pixel=0)
        self.assertEqual(r.dma_total_cycles, 10_000 + r.wire_cycles)
        self.assertEqual(r.r61_total_cycles - r.dma_total_cycles, 50_000)

    def test_single_row_pays_conversion_and_setup(self):
        r = compare(sample_rows(240, 1, 10_000), dma_control_cycles=500, pack_cycles_per_pixel=10)
        self.assertEqual(r.dma_total_cycles - r.r61_total_cycles, 2_900)

    def test_short_rows_can_be_slower_for_cpu_and_wall_time(self):
        r = compare(sample_rows(3, 16, 0), dma_control_cycles=1000, pack_cycles_per_pixel=10)
        self.assertGreater(r.dma_cpu_cycles, r.r61_cpu_cycles)
        self.assertGreater(r.dma_total_cycles, r.r61_total_cycles)

    def test_slow_composition_leaves_spi_idle(self):
        r = compare(sample_rows(240, 2, 70_000), dma_control_cycles=200, pack_cycles_per_pixel=0)
        self.assertEqual(r.dma_total_cycles, 2 * (70_000 + 200) + 61_440)

    def test_invalid_parameters(self):
        for rows, ctrl, pack in [((), 0, 0), ([Row((), 0)], 0, 0),
                                 (sample_rows(241, 1, 0), 0, 0),
                                 (sample_rows(240, 1, -1), 0, 0),
                                 (sample_rows(240, 1, 0), -1, 0)]:
            with self.assertRaises(ValueError):
                compare(rows, dma_control_cycles=ctrl, pack_cycles_per_pixel=pack)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--test", action="store_true", help="run standalone model tests")
    ap.add_argument("--render-cycles", type=int, default=10_000)
    ap.add_argument("--dma-control-cycles", type=int, default=500)
    ap.add_argument("--pack-cycles-per-pixel", type=int, default=10)
    args = ap.parse_args()
    if args.test:
        unittest.main(argv=[__file__])
        return

    costs = dict(dma_control_cycles=args.dma_control_cycles,
                 pack_cycles_per_pixel=args.pack_cycles_per_pixel)
    cases = {
        "one_full_row": (240, 1),
        "six_full_rows": (240, 6),
        "three_pixel_marker": (3, 16),
    }
    print(json.dumps({
        "cpu_hz": CPU_HZ,
        "spi_hz": SPI_HZ,
        "assumed_render_cycles_per_row": args.render_cycles,
        "assumed_costs": costs,
        "scenarios": {
            name: asdict(compare(sample_rows(width, count, args.render_cycles), **costs))
            for name, (width, count) in cases.items()
        },
    }, indent=2))


if __name__ == "__main__":
    main()
