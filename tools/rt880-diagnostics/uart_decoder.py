# Ported from RT880-UV98-Rust-Firmware r64-field-menu, MIT; see LICENSE.

"""Offline UV98 UART framing and checksum decoder; no port access."""
from __future__ import annotations
import re

MARKER = b"UV98D1 "
FRAME_BYTES = 47
MAX_LINE_BYTES = 160
MAX_CAPTURE_BYTES = 128 * 1024

READ_CHUNK_BYTES = 1024

FRAME = re.compile(rb"UV98D1 ([0-9A-F]{8}) ([0-9A-F]{8}) ([0-9A-F]{8}) ([0-9A-F]{8})\*([0-9A-F]{2})\r\n")
STAGES = {
    0x1: "early_identity", 0x2: "early_rf_off_requests", 0x3: "early_preinit_complete",
    0x100: "rust_entry", 0x101: "early_quiesce_ok", 0x102: "initialize_begin",
    0x103: "initialize_ok", 0x104: "dwt_ok", 0x110: "rf_shutdown_begin",
    0x111: "rf_shutdown_ok", 0x120: "peripherals_prepared", 0x121: "app_start_begin",
    0x122: "app_start_ok", 0x123: "rf_verify_backlight_begin", 0x124: "ready_marker",
    0x130: "key_input", 0x131: "heartbeat",
    0x132: "ui_key_screen_channel",
    0x140: "lcd_initialize", 0x141: "calibration_read", 0x142: "channel_read",
    0x143: "render", 0x144: "app_complete",
    0x150: "nor_prefix_bytes_00_11", 0x151: "nor_prefix_bytes_12_23",
    0x152: "nor_spi2_ctrl1_ctrl2_sts", 0x153: "nor_gpiob_cfgr_odrvr_muxh",
    0x154: "nor_gpiob_idt_odt_pull",
    0x160: "lcd_spi3_ctrl1_ctrl2_sts", 0x161: "lcd_gpio_idt_b_a_c",
    0x170: "radio_state_frequency_power",
    0x171: "sidekeys_adc_raw_key_pb6",
    0x172: "loop_render_timing_rows",
    0x173: "radio_fault_state_code_cleanup",
    0x174: "receive_signal_status_agc",
    0x175: "receive_gain_audio_registers",
    0x176: "loop_work_and_redraw_backlog",
    0x177: "ui_page_paint",
    0x178: "ptt_id_trace",
    0x179: "spectrum_batch_cycles", 0x17A: "startup_graph_cycles",
    0x17B: "lcd_dma_preflight", 0x17C: "lcd_dma_render_error",
    0x17D: "spectrum_sweep_grid", 0x17E: "spectrum_sweep_timing",
    0x17F: "spectrum_sweep_rssi",
    0x19C: "rx_signaling_counts",  # packed counters; contains no payload
    0x1A0: "spectrum_sweep_grid_b", 0x1A1: "spectrum_sweep_timing_b",
    0x1A2: "spectrum_sweep_rssi_b",
    0xE001: "error_watchdog_feed", 0xE002: "error_zero_constant",
    0xE00F: "error_early_quiesce", 0xE010: "error_initialize",
    0xE011: "error_mcu_peripherals_taken", 0xE012: "error_core_peripherals_taken",
    0xE013: "error_no_cycle_counter", 0xE014: "error_cycle_counter_stopped",
    0xE015: "error_cycle_time_initialize", 0xE016: "error_cycle_time_sample",
    0xE020: "error_rf_shutdown_initialize", 0xE021: "error_rf_shutdown_run",
    0xE022: "error_rf_verify_off", 0xE023: "error_backlight",
    0xE030: "error_key_timing", 0xE031: "error_app_start", 0xE032: "error_app_sample",
    0xE033: "error_nor_prefix_read", 0xE034: "error_lcd_dma_setup",
    0xE035: "error_lcd_benchmark",
    0xE040: "error_uart_takeover", 0xE0FF: "panic",
    0xE1000001: "early_error_pid", 0xE1000002: "early_error_flash",
    0xE1000003: "early_error_irq_banks", 0xE1000004: "early_error_lext",
    0xE1000005: "early_error_gpio_clock", 0xE1000006: "early_error_pin_lock",
    0xE1000007: "early_error_series",
    0xE1000008: "early_error_context_control_ipsr_msp",
    0xE1000009: "early_error_family_series_expected_mask",
    0xE1FF0000: "exception_ipsr_cfsr_hfsr",
    0x200: "probe_first_marker", 0x201: "probe_entry_context",
    0x202: "probe_initial_crm", 0x203: "probe_initial_misc_pll",
    0x210: "probe_before_cpuid", 0x211: "probe_cpuid",
    0x212: "probe_before_pid", 0x213: "probe_pid",
    0x214: "probe_before_series", 0x215: "probe_series",
    0x216: "probe_before_flash_size", 0x217: "probe_flash_size",
    0x220: "probe_complete",
    0xE2FF0000: "probe_exception_ipsr_cfsr_hfsr",
    # 0.1.3 pre_init.s: 302 observes clocks AFTER HICK8 normalization.
    # Watchdog/guard records are observations, not evidence of passed checks.
    0x300: "preinit_bootstrap_marker",
    0x301: "preinit_context_control_ipsr_msp",
    0x302: "preinit_normalized_crm_ctrl_cfg_pllcfg",
    0x303: "preinit_guard_lext_ictr_ahben1",
    0x304: "preinit_gpio_lock_a_b_c",
    0x305: "preinit_gpio_lock_f_wdt_sts_winv",
    0x306: "preinit_wdt_div_rld_wwdt_ctrl",
}
# Rust fatal headers reserve E000..E0FF, including new0.1.8 integration stages.
# The header still needs the strict length/truncated/reserved fields below.
# Radio metadata0173 is NOT an ErrorText header despite carrying an error code.
RUST_FAULTS = set(range(0xE000, 0xE100))
SWEEP_A = (0x17D, 0x17E, 0x17F)
SWEEP_B = (0x1A0, 0x1A1, 0x1A2)


def code_label(code):
    if code in STAGES:
        return STAGES[code]
    if code in RUST_FAULTS:
        return "rust_fault"
    if 0x1F000000 <= code <= 0x1F000007:
        return "fault_text_chunk"
    return "unknown_code"



def parse_frame(raw):
    """Strict complete-frame parser, not a serial or hardware operation."""
    if len(raw) != FRAME_BYTES:
        raise ValueError("frame_length")
    match = FRAME.fullmatch(raw)
    if match is None:
        raise ValueError("frame_syntax")
    if (sum(raw[:42]) & 255) != int(match[5], 16):
        raise ValueError("frame_checksum")
    values = [int(match[index], 16) for index in range(1, 5)]
    result = {"code": values[0], "code_hex": f"0x{values[0]:08X}",
            "label": code_label(values[0]),
            "details": values[1:], "details_hex": [f"0x{x:08X}" for x in values[1:]],
            "checksum_valid": True}
    # Name transmitted fields without inferring physical RF, watts, button B,
    # measured clock accuracy, or a successful boot from a software state code.
    code, a, b, c = values
    if code == 0xE056 and 0x100 <= a <= 0x17F and b <= 0xFFFF and c <= 0xFFFF:
        result["decoded_details"] = {"reason": "readback", "register": a & 0x7F,
                                     "expected": b, "observed": c}
    elif code == 0xE056 and 0x81 <= a <= 0x86 and b in (0, 1) and c <= 255:
        reason = ("bus", "control", "clock", "configuration_timeout", "state", "other")[a - 0x81]
        result["decoded_details"] = {"reason": reason, "cleanup_attempted": bool(b),
                                     "cleanup_failures": c}
    elif code == 0x170:
        result["decoded_details"] = {"state_code": a, "frequency_10hz": b, "power_code": c}
    elif code == 0x171:
        result["decoded_details"] = {"adc_raw": a, "stock_auxiliary_code": b,
            "stock_auxiliary_hex": f"0x{b:02X}",
            "auxiliary_name": {0x16: "Aux16", 0x17: "Aux17", 0x18: "Aux18", 0xFF: "Released"}.get(b, "Unknown"),
            "pb6_pressed_code": c, "pb6_pressed": bool(c) if c in (0, 1) else None}
    elif code == 0x172:
        result["decoded_details"] = {"max_loop_us": a, "max_render_us": b, "rows": c}
    elif code == 0x173:
        result["decoded_details"] = {"state_code": a, "fault_code": b, "cleanup_failures": c}
    elif code == 0x174:
        result["decoded_details"] = {"frequency_10hz": a, "raw_rssi":b>>16, "status_0c":b&65535,
            "am":bool(c&1), "monitor":bool(c&2), "audio_open":bool(c&4), "am_gain_index":(c>>8)&255}
    elif code == 0x175:
        result["decoded_details"] = {"register_7e":a>>16,"register_13":a&65535,
            "register_47":b>>16,"register_48":b&65535,"register_01":c}
    elif code == 0x176:
        result["decoded_details"] = {"loop_count": a, "active_loop_us": b,
            "max_redraw_backlog_ms": c}
    elif code == 0x177:
        result["decoded_details"] = {"screen": a, "first_render_batch_ms": b, "drained_ms": c}
    elif code in (0x179, 0x17A):
        result["decoded_details"] = {"rows": a, "batch_cycles": b, "pixel_transfer_cycles": c,
                                     "other_cycles": b-c if b >= c else None}
    elif code == 0x17B:
        result["decoded_details"] = {"dma_status": a, "remaining_bytes": b, "spi_status": c,
                                     "complete_without_error": (a & 0xA00) == 0x200 and b == 0}
    elif code == 0x17C:
        result["decoded_details"] = {"render_bus_error": a, "remaining_bytes": b, "spi_status": c}
    elif code in (SWEEP_A[0], SWEEP_B[0]):
        result["decoded_details"] = {"start_10hz": a, "step_10hz": b, "bins": c >> 24,
                                     "sequence": c & 0xFFFFFF}
    elif code in (SWEEP_A[1], SWEEP_B[1]):
        result["decoded_details"] = {"elapsed_ms": a, "bus_cycles": b,
                                     "reads": c >> 16, "writes": c & 0xFFFF}
    elif code in (SWEEP_A[2], SWEEP_B[2]):
        result["decoded_details"] = {"sum_raw": a, "min_raw": b >> 16, "max_raw": b & 0xFFFF,
                                     "strongest_bin": c >> 16, "fresh_count": c & 0xFFFF}
    elif code == 0x178:
        details = {
            kind: {"expected": bool(word & 1), "staged": bool(word & 2),
                   "armed": bool(word & 4), "tx_finished": bool(word & 8),
                   "arm_ms_from_tx_start": word >> 16 if word & 4 else None}
            for kind, word in zip(("mdc_bot", "mdc_eot", "name_eot"), (a, b, c))
        }
        if c & 0x8000:
            details["session_sequence"] = ((a >> 4) & 0xFFF) | ((b & 0xF0) << 8)
            details["reports_dropped"] = ((b >> 8) & 0xFF) | ((c & 0xFF0) << 4)
            details["last_in_boot_budget"] = bool(c & 0x4000)
        result["decoded_details"] = details
    return result


class StreamDecoder:
    """Resynchronizes across noise, fragmentation and power loss mid-record.

    A new marker before newline rejects the unfinished record; it never joins
    records from two starts. The buffer stays <=MAX_LINE_BYTES between calls.
    The caller bounds total input, so event history is bounded as well.
    """
    def __init__(self):
        self.buffer = bytearray()
        self.buffer_offset = 0
        self.input_bytes = 0
        self.noise_bytes = 0
        self.valid_frames = 0
        self.rejected_frames = 0
        self.last_record = None
        self.ready_markers = 0
        self.early_identity_markers = 0
        self.rust_entry_markers = 0
        self.pending_text = None
        self.finished = False

    def _drop(self, count):
        del self.buffer[:count]
        self.buffer_offset += count

    def _rejection(self, count, reason, received_ms):
        self.rejected_frames += 1
        return {"kind": "rejected", "byte_offset": self.buffer_offset,
                "bytes": count, "reason": reason,
                "prefix_hex": bytes(self.buffer[:min(count, MAX_LINE_BYTES)]).hex(),
                "received_monotonic_ms": received_ms}

    def _finish_text(self, reason):
        pending = self.pending_text
        if pending is None:
            return []
        self.pending_text = None
        data = bytes(pending.pop("data"))
        length = pending["expected_bytes"]
        complete = reason == "complete" and len(data) >= length and not any(data[length:])
        return [{"kind": "fault_text", **pending, "complete": complete,
                 "stop_reason": reason if complete or reason != "complete" else "nonzero_padding",
                 "received_bytes": min(len(data), length), "raw_hex": data[:length].hex(),
                 "text_ascii": data[:length].decode("ascii", errors="backslashreplace")}]

    def _annotate(self, event):
        code, details = event["code"], event["details"]
        extra = []
        is_text = 0x1F000000 <= code <= 0x1F000007
        if self.pending_text is not None and not is_text:
            extra.extend(self._finish_text("interrupted_by_record"))
        if code == 0x124:
            self.ready_markers += 1
        elif code == 0x1:
            self.early_identity_markers += 1
        elif code == 0x100:
            self.rust_entry_markers += 1
        if code in RUST_FAULTS and 1 <= details[0] <= 96 and details[1] in (0, 1) and details[2] == 0:
            self.pending_text = {"fault_code_hex": event["code_hex"],
                                 "byte_offset": event["byte_offset"], "expected_bytes": details[0],
                                 "source_truncated": bool(details[1]), "next_index": 0, "data": bytearray()}
        if is_text:
            index = code & 7
            data = b"".join(value.to_bytes(4, "little") for value in details)
            event["text_chunk_index"] = index
            event["text_chunk_hex"] = data.hex()
            event["text_chunk_associated"] = False
            if self.pending_text is not None:
                if index != self.pending_text["next_index"]:
                    extra.extend(self._finish_text("missing_or_reordered_chunk"))
                else:
                    event["text_chunk_associated"] = True
                    self.pending_text["data"].extend(data)
                    self.pending_text["next_index"] += 1
                    if len(self.pending_text["data"]) >= self.pending_text["expected_bytes"]:
                        extra.extend(self._finish_text("complete"))
        return extra

    def feed(self, data, received_ms=None):
        if self.finished:
            raise ValueError("Decoder already finished")
        self.buffer.extend(data)
        self.input_bytes += len(data)
        events = []
        while self.buffer:
            start = self.buffer.find(MARKER)
            if start < 0:
                # Preserve the possible beginning of a marker crossing chunks.
                count = max(0, len(self.buffer) - len(MARKER) + 1)
                if count:
                    events.extend(self._finish_text("unexpected_bytes"))
                self.noise_bytes += count
                self._drop(count)
                break
            if start:
                events.extend(self._finish_text("unexpected_bytes"))
                self.noise_bytes += start
                self._drop(start)
            newline = self.buffer.find(b"\n")
            restart = self.buffer.find(MARKER, len(MARKER))
            if restart >= 0 and (newline < 0 or restart < newline):
                events.extend(self._finish_text("rejected_record"))
                events.append(self._rejection(restart, "new_marker_before_terminator", received_ms))
                self._drop(restart)
                continue
            if newline >= 0:
                count = newline + 1
                raw = bytes(self.buffer[:count])
                try:
                    value = parse_frame(raw)
                except ValueError as error:
                    events.extend(self._finish_text("rejected_record"))
                    events.append(self._rejection(count, str(error), received_ms))
                else:
                    self.valid_frames += 1
                    event = {"kind": "record", "byte_offset": self.buffer_offset,
                             "bytes": count, "received_monotonic_ms": received_ms, **value}
                    self.last_record = event
                    events.append(event)
                    events.extend(self._annotate(event))
                self._drop(count)
                continue
            if len(self.buffer) > MAX_LINE_BYTES:
                events.extend(self._finish_text("rejected_record"))
                count = len(self.buffer) - len(MARKER) + 1
                events.append(self._rejection(count, "unterminated_frame_limit", received_ms))
                self._drop(count)
                continue
            break
        return events

    def finish(self):
        if self.finished:
            return []
        self.finished = True
        events = []
        if self.buffer.startswith(MARKER):
            events.append(self._rejection(len(self.buffer), "partial_at_capture_end", None))
        else:
            self.noise_bytes += len(self.buffer)
        self._drop(len(self.buffer))
        events.extend(self._finish_text("capture_ended"))
        return events

    def summary(self):
        return {"valid_records": self.valid_frames, "rejected_records": self.rejected_frames,
                "noise_bytes": self.noise_bytes, "last_record": self.last_record,
                "device_boot_outcome": "not_inferred_from_capture",
                "ready_markers_observed": self.ready_markers,
                "early_identity_markers_observed": self.early_identity_markers,
                "rust_entry_markers_observed": self.rust_entry_markers,
                "timestamps_are_host_receive_times": True}


