"""Prepare a separate V1 operator profile for returning from R60-150 to R60-96.

Only substitute the ten long-digit fields that actually contain a new action.
Never edit the source files, flash a device or bypass CPS semantic validation.
"""
import argparse
from pathlib import Path
import zlib

MAGIC = b"UV98OPSETv1\0"
DIGITS = range(72 + 21, 72 + 31)  # V1 menu offset, then 1..9, 0
TONES = (18, 19)


def validate(record: bytes, legacy: bool) -> None:
    if len(record) != 156 or not record.startswith(MAGIC):
        raise ValueError("Expected a complete V1 operator profile")
    if zlib.crc32(record[:-4]) != int.from_bytes(record[-4:], "little"):
        raise ValueError("Profile CRC mismatch")
    if not any(record[12:44]) or int.from_bytes(record[60:64], "little") >> 6 > 11:
        raise ValueError("Invalid calibration binding or voice key")
    for index in DIGITS:
        if record[index] > 16 and (legacy or record[index] not in TONES):
            raise ValueError("Unsupported digit assignment")


def convert(previous: bytes, current: bytes) -> bytes:
    validate(previous, legacy=True)
    validate(current, legacy=False)
    if previous[12:44] != current[12:44]:
        raise ValueError("Calibration bindings differ")
    output = bytearray(current)
    for index in DIGITS:
        if current[index] in TONES:
            output[index] = previous[index]
    output[-4:] = zlib.crc32(output[:-4]).to_bytes(4, "little")
    validate(output, legacy=True)
    return bytes(output)


def save(previous: Path, current: Path, destination: Path) -> None:
    data = convert(previous.read_bytes(), current.read_bytes())
    with destination.open("xb") as output:
        output.write(data)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path, help="R60-96 profile from this device")
    parser.add_argument("current", type=Path, help="R60-150 profile from this device")
    parser.add_argument("destination", type=Path, help="New .uv98profile for CPS import")
    args = parser.parse_args()
    try:
        save(args.previous, args.current, args.destination)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
