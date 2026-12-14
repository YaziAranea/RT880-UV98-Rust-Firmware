#!/usr/bin/env python3
"""Build the no-heap UI message catalog. No build-time dependency on Python.

Message IDs are the stable, zero-based row numbers of messages.tsv. Append new
messages; do not reorder existing rows. Rust uses ``\x1fNNN`` (three hex digits)
inside ordinary format strings. Numbers, protocol abbreviations, and saved
channel/zone names are not translated.
"""
from collections import Counter
import argparse
import csv
import re
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]
DIRECTORY = ROOT / "crates/handheld-ui/locales"
LANGUAGES = ("ru", "en", "de")
OFFSET_GROUP = 16


def audit_sources(rows):
    """Catch untranslated literals and invalid IDs in production screen code."""
    # A quote inside a Rust char pattern (e.g. a font glyph) is not the start
    # of a UI string. Mask complete char literals, not lifetimes such as 'a.
    lexer = re.compile(r'''//[^\n]*|/\*.*?\*/|'(?:\\.|[^'\\\n])'|"(?:\\.|[^"\\])*"''', re.S)
    sources = [
        ROOT / "crates/handheld-ui-state/src/controller.rs",
        *sorted((DIRECTORY.parent / "src").rglob("*.rs")),
    ]
    for path in sources:
        filename = path.name
        source = path.read_text(encoding="utf-8")
        masked = lexer.sub(lambda match: " " * len(match.group()), source)
        test_spans = []
        start = 0
        while (marker := source.find("#[cfg(test)]\nmod tests", start)) >= 0:
            opening = source.index("{", marker)
            depth = 1
            for position in range(opening + 1, len(source)):
                depth += (masked[position] == "{") - (masked[position] == "}")
                if depth == 0:
                    test_spans.append((marker, position + 1))
                    start = position + 1
                    break
            else:
                raise AssertionError(f"unclosed tests module in {filename}")
        for match in lexer.finditer(source):
            if not match.group().startswith('"') or any(a <= match.start() < b for a, b in test_spans):
                continue
            literal = match.group()
            if re.search("[А-Яа-яЁё]", literal):
                raise AssertionError(f"untranslated UI literal in {filename}: {literal}")
            for message_id in re.findall(r"\\x1f([0-9A-Fa-f]{3})", literal):
                index = int(message_id, 16)
                if index >= len(rows) or not all(rows[index]):
                    raise AssertionError(f"invalid message ID {message_id} in {filename}")


def read_source():
    with (DIRECTORY / "messages.tsv").open(encoding="utf-8", newline="") as handle:
        rows = [row or [""] * len(LANGUAGES) for row in csv.reader(handle, delimiter="\t")]
    assert tuple(rows.pop(0)) == LANGUAGES
    assert all(len(row) == len(LANGUAGES) and (all(row) or not any(row)) for row in rows)
    keys = [row[0] for row in rows if row[0]]
    assert len(set(keys)) == len(keys), "duplicate Russian key"
    assert len(rows) < 4096
    return rows


def pack_offsets(offsets):
    """Pack absolute low bytes and one high-byte checkpoint per group."""
    checkpoints = offsets[::OFFSET_GROUP]
    lows = bytes(offset & 0xff for offset in offsets)
    highs = bytes(offset >> 8 for offset in checkpoints)
    for index, offset in enumerate(offsets):
        group = index // OFFSET_GROUP
        first_low = lows[group * OFFSET_GROUP]
        low = lows[index]
        decoded = ((highs[group] + (low < first_low)) << 8) | low
        assert decoded == offset, f"message offsets exceed 255 bytes in group {group}"
    return lows + highs


def pack(messages):
    alphabet = sorted(set("".join(messages)))
    assert len(alphabet) < 256 and all(ord(c) <= 0xffff for c in alphabet)
    lookup = {char: i for i, char in enumerate(alphabet)}
    encoded = [bytes(lookup[c] for c in message) for message in messages]
    pairs = []
    depths = [0] * len(alphabet)
    while len(alphabet) + len(pairs) < 256:
        counts = Counter(pair for message in encoded for pair in zip(message, message[1:]))
        if not counts:
            break
        pair, count = min(counts.items(), key=lambda item: (-item[1], item[0]))
        if count <= 2:
            break
        token = len(alphabet) + len(pairs)
        encoded = [message.replace(bytes(pair), bytes([token])) for message in encoded]
        pairs.append(pair)
        depths.append(1 + max(depths[pair[0]], depths[pair[1]]))
    assert max(depths) < 24, "decoder's fixed stack would overflow"
    offsets = [0]
    for message in encoded:
        offsets.append(offsets[-1] + len(message))
    assert offsets[-1] <= 65535
    result = struct.pack("<HBB", len(messages), len(alphabet), len(pairs))
    result += b"".join(struct.pack("<H", ord(char)) for char in alphabet)
    result += bytes(value for pair in pairs for value in pair)
    result += pack_offsets(offsets)
    result += b"".join(encoded)
    return result, max(depths)


def verify_image(image, language, directory=DIRECTORY):
    """Match the exact packed catalog in the exported flash image."""
    linked = [code for code in LANGUAGES
              if (directory / f"messages-{code}.bin").read_bytes() in image]
    if linked != [language]:
        raise ValueError(f"Expected only the {language} UI catalog in BIN, found {linked}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--image", type=Path, help="verify the selected catalog in an exported BIN")
    parser.add_argument("--language", choices=LANGUAGES)
    args = parser.parse_args()
    if (args.image is None) != (args.language is None):
        parser.error("--image and --language must be given together")
    rows = read_source()
    audit_sources(rows)
    for code, messages in zip(LANGUAGES, zip(*rows)):
        packed, depth = pack(messages)
        destination = DIRECTORY / f"messages-{code}.bin"
        if args.check:
            assert destination.read_bytes() == packed, f"{destination.name} needs regeneration"
        else:
            destination.write_bytes(packed)
        print(f"{code}: {len(rows)} message slots, {len(packed)} bytes, decode depth {depth}")
    if args.image:
        verify_image(args.image.read_bytes(), args.language)
        print(f"Linked UI catalog: {args.language}")


if __name__ == "__main__":
    main()
