#!/usr/bin/env python3
"""RT-880 Diagnostics 1.0.0: inspect saved UART files; no serial or RF access."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import stat
import sys

from strict_abba import verify_run
from uart_decoder import MAX_CAPTURE_BYTES, READ_CHUNK_BYTES, StreamDecoder

VERSION = "1.0.0"
BASE_SHA = "87db5e7627f3c7f5d354ad42a877e8f61e381320"
RX_REPORT = 0x19C
# Treat any later boot marker as superseding previous RX evidence.
BOOT_MARKERS = frozenset({0x001, 0x100, 0x124, 0x300})

# Index exactly as in radio-runtime and radio_name. The last lane is an
# independent hardware flag count, and overlaps the DTMF path counts.
COUNTERS = (
    "dtmf_accepted",
    "dtmf_rejected_no_carrier_at_final_status",
    "dtmf_rejected_with_carrier",
    "radio_name_crc_snapshot_rejected",
    "radio_name_rejected_pending_irq",
    "radio_name_accepted",
    "radio_name_rejected_after_crc",
    "dtmf_irq_decoder_valid",
)
RU = (
    "DTMF: принято символов",
    "DTMF: отклонено, несущей в последней выборке нет",
    "DTMF: отклонено при наличии несущей",
    "Имя станции: проверка CRC не пройдена",
    "Имя станции: отклонено из-за нового ожидающего прерывания",
    "Имя станции: принято кадров",
    "Имя станции: отклонено после прохождения CRC",
    "DTMF: срабатывания с флагом валидного декодера (отдельный счётчик)",
)

LIMITS = (
    "A flush is an aggregate, not an individual packet or a timestamped test.",
    "Counter value 255 is saturated and means at least 255.",
    "The DTMF decoder-valid IRQ count can overlap other counts; do not add it to accepted/rejected totals.",
    "The telemetry tracks the station-name format, not numeric MDC1200 IDs.",
    "Missing reports and zero counters do not prove that reception succeeded or failed.",
    "Neither cause of rejection nor receiver sensitivity follows from these counters alone.",
)


def load_uart(path: Path) -> tuple[list[dict], StreamDecoder]:
    """Read a bounded regular file; never attempt to open a port or pipe."""
    path = path.resolve(strict=True)
    before = path.stat()
    if not stat.S_ISREG(before.st_mode):
        raise ValueError("требуется обычный локальный файл, не порт и не канал")
    if before.st_size > MAX_CAPTURE_BYTES:
        raise ValueError(f"размер журнала превышает {MAX_CAPTURE_BYTES // 1024} КиБ")
    decoder = StreamDecoder()
    events = []
    with path.open("rb") as stream:
        opened = os.fstat(stream.fileno())
        if not stat.S_ISREG(opened.st_mode):
            raise ValueError("требуется обычный файл")
        if not os.path.samestat(before, opened):
            raise ValueError("файл изменился при открытии")
        while True:
            chunk = stream.read(min(READ_CHUNK_BYTES, MAX_CAPTURE_BYTES + 1 - decoder.input_bytes))
            if not chunk:
                break
            if decoder.input_bytes + len(chunk) > MAX_CAPTURE_BYTES:
                raise ValueError(f"размер журнала превышает {MAX_CAPTURE_BYTES // 1024} КиБ")
            events.extend(decoder.feed(chunk))
    events.extend(decoder.finish())
    return events, decoder


def decode_rx(words: list[int]) -> dict:
    first, second, carrier = words
    if carrier not in (0, 1) or first == second == carrier == 0:
        raise ValueError("unexpected_carrier_flag_or_empty_report")
    raw = first.to_bytes(4, "little") + second.to_bytes(4, "little")
    return {
        "carrier_observed_before_quiet_flush": bool(carrier),
        "counters": dict(zip(COUNTERS, raw)),
        "saturated_counters": [name for name, count in zip(COUNTERS, raw) if count == 255],
    }


def last_rx(events: list[dict], decoder: StreamDecoder) -> dict:
    report = None
    latest_state = "no_report"
    invalid = 0
    last_boot = None
    dropped_after_event = 0
    for event in events:
        if event["kind"] == "rejected":
            dropped_after_event += 1
            continue
        if event["kind"] != "record":
            continue
        code = event["code"]
        if code in BOOT_MARKERS:
            last_boot = event["byte_offset"]
            report = None
            latest_state = "no_report"
            dropped_after_event = 0
        elif code == RX_REPORT:
            dropped_after_event = 0
            try:
                report = {"byte_offset": event["byte_offset"], **decode_rx(event["details"])}
            except ValueError:
                invalid += 1
                latest_state = "invalid_report"
                report = None
            else:
                latest_state = "report_found"
    return {
        "schema": 1,
        "tool_version": VERSION,
        "source_reference": BASE_SHA,
        "analysis": "rx",
        "status": latest_state,
        "last_boot_marker_offset": last_boot,
        "valid_uart_frames": decoder.valid_frames,
        "rejected_uart_frames": decoder.rejected_frames,
        "unframed_bytes": decoder.noise_bytes,
        "unsupported_0x19c_payloads": invalid,
        "rejected_frames_after_last_boot_or_report": dropped_after_event,
        "last_report": report,
        "limitations": LIMITS,
    }


def rx_text(result: dict) -> str:
    lines = ["Последний приём · RT-880"]
    report = result["last_report"]
    if report is None:
        if result["status"] == "invalid_report":
            lines.append("Последний кадр 0x19C имеет неизвестный формат. Более ранние данные не подставлены.")
        elif result["last_boot_marker_offset"] is not None:
            lines.append("После последней отметки запуска нет отчёта 0x19C.")
        else:
            lines.append("Отчёта 0x19C в этом файле нет.")
        if result["valid_uart_frames"] == 0:
            lines.append("В файле нет ни одного UART-кадра с верной контрольной суммой.")
        lines.append("Без отчёта нельзя сказать, что станция слышала. Трассировка могла быть выключена, "
                     "или журнал закончился до записи счётчиков после паузы.")
    else:
        lines.append("Несущая до записи отчёта: " + (
            "зафиксирована" if report["carrier_observed_before_quiet_flush"] else "не зафиксирована"
        ))
        for key, label in zip(COUNTERS, RU):
            n = report["counters"][key]
            lines.append(f"  {label}: {'≥' if n == 255 else ''}{n}")
        if not any(report["counters"].values()):
            lines.append("Отмечена только несущая. Что передавалось, отчёт не показывает.")
        lines.append("Счётчики отражают решения декодера, не число отправленных символов. "
                     "По ним нельзя установить точную причину пропуска. "
                     "Идентификаторы MDC1200 здесь не считаются.")
    if result["rejected_uart_frames"]:
        lines.append(f"Повреждённых или неполных UART-кадров: {result['rejected_uart_frames']}.")
    if report is not None and result["rejected_frames_after_last_boot_or_report"]:
        lines.append("После этого отчёта есть оборванные кадры: более поздние данные могли не попасть в разбор.")
    return "\n".join(lines)


def abba_text(result: dict) -> str:
    metric = result["metrics"]
    elapsed, bus = metric["elapsed_ms"], metric["bus_us"]
    lines = ["ABBA: проходы 1–12 приняты, 11 чтений и 7 записей на точку.",
             f"Развёртка: {elapsed['A']:g} → {elapsed['B']:g} мс ({elapsed['delta_percent']:+.2f}%).",
             f"Шина: {bus['A']:g} → {bus['B']:g} мкс ({bus['delta_percent']:+.2f}%).",
             f"Средний RSSI: {metric['rssi_mean_delta_raw']:+.2f} RAW по всей серии, "
             f"{metric['rssi_mean_paired_block_delta_raw']:+.2f} RAW внутри блоков."]
    if result["warnings"]:
        lines.append("Оценки RSSI расходятся даже по знаку. Направление изменения не подтверждено.")
    lines.append("RAW не измеряет чувствительность в дБ.")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", action="version", version=f"RT-880 Diagnostics {VERSION}")
    parser.add_argument("analysis", choices=("rx", "abba"), help="rx: last receive trace; abba: strict sweep check")
    parser.add_argument("log", type=Path, help="saved raw UART file (rx.bin)")
    parser.add_argument("--json", action="store_true", help="print machine-readable evidence to stdout")
    args = parser.parse_args(argv)
    try:
        events, decoder = load_uart(args.log)
        if args.analysis == "rx":
            result = last_rx(events, decoder)
        else:
            result = {"schema": 1, "tool_version": VERSION, "source_reference": BASE_SHA,
                      "analysis": "abba", **verify_run(events)}
    except (OSError, ValueError) as error:
        # Avoid exposing the path of the capture in structured output.
        detail = str(error) if isinstance(error, ValueError) else f"Не удалось открыть журнал (ошибка {error.errno})."
        if args.json:
            print(json.dumps({"schema": 1, "analysis": args.analysis,
                              "status": "failed", "error": detail}, ensure_ascii=False))
        else:
            print(f"Проверка не выполнена: {detail}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(result, ensure_ascii=False, indent=2))
    else:
        print(rx_text(result) if args.analysis == "rx" else abba_text(result))
    return 0 if result["status"] in {"verified", "report_found"} else 2


if __name__ == "__main__":
    raise SystemExit(main())
