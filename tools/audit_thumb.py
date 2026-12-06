"""Inventory the linked Thumb image, including RAM code and literal pools.

Byte-identical bodies are leads, not a claim of safe aliasing. PC-relative
loads and branches can give the same bytes different meanings. Repeated
windows overlap and are never summed as potential Flash savings.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path

from capstone import Cs, CS_ARCH_ARM, CS_MODE_MCLASS, CS_MODE_THUMB
from elftools.elf.elffile import ELFFile


def audit(path):
    md = Cs(CS_ARCH_ARM, CS_MODE_THUMB | CS_MODE_MCLASS)
    md.skipdata = True
    ops, windows, calls = Counter(), Counter(), Counter()
    sections, functions, unknown = {}, {}, []
    by_body = defaultdict(list)
    with path.open("rb") as stream:
        elf = ELFFile(stream)
        symbols = list(elf.get_section_by_name(".symtab").iter_symbols())
        for i, sec in enumerate(elf.iter_sections()):
            if sec["sh_flags"] & 6 != 6 or not sec["sh_size"]:
                continue
            raw, base = sec.data(), sec["sh_addr"]
            maps = {}
            for sym in symbols:
                if sym["st_shndx"] != i:
                    continue
                addr = sym["st_value"] & ~1
                if sym.name.startswith(("$d", "$t")):
                    maps[addr] = sym.name[1]
                if sym["st_info"]["type"] == "STT_FUNC" and sym["st_size"]:
                    length = sym["st_size"]
                    functions.setdefault(addr, (length, sym.name))
                    if length >= 16:
                        group = by_body[raw[addr-base:addr-base+length]]
                        if addr not in group:
                            group.append(addr)
            addresses = sorted(maps) + [base + len(raw)]
            kinds = Counter(prefix=addresses[0] - base)
            for start, end in zip(addresses, addresses[1:]):
                if maps[start] == "d":
                    kinds["data"] += end - start
                    continue
                block = raw[start-base:end-base]
                tail = []
                pos = start
                for at, size, op, args in md.disasm_lite(block, start):
                    assert pos == at
                    pos += size
                    if op == ".byte":
                        unknown.append((hex(at), args))
                        kinds["undecoded"] += size
                        tail.clear()
                        continue
                    kinds["thumb"] += size
                    ops[op] += 1
                    if op in ("bl", "blx") and args.startswith("#"):
                        calls[int(args[1:], 0)] += 1
                    if op.startswith(("b", "cb", "it", "pop", "tbb", "tbh")) or "pc" in args:
                        tail.clear()
                        continue
                    tail.append(op + " " + args)
                    if len(tail) == 6:
                        windows[tuple(tail)] += 1
                        tail.pop(0)
                if pos != end:
                    unknown.append((hex(pos), "tail"))
                    kinds["undecoded"] += end - pos
            assert sum(kinds.values()) == len(raw)
            sections[sec.name] = dict(size=len(raw), **kinds)
        sizes = {s.name: s["sh_size"] for s in elf.iter_sections() if s["sh_flags"] & 2}
    def fn(addr):
        size, name = functions.get(addr, (0, "?"))
        return dict(address=hex(addr), name=name, size=size)
    return dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                sections=sizes, executable=sections, unknown=unknown,
                instructions=sum(ops.values()), opcodes=dict(ops.most_common()),
                functions=[fn(a) for a in sorted(functions, key=lambda a: -functions[a][0])],
                direct_call_sites=[dict(target=fn(a), sites=n) for a, n in calls.most_common()],
                identical_bodies=[[fn(a) for a in group] for group in by_body.values() if len(group) > 1],
                repeated_six=[dict(sequence=k, count=n) for k, n in windows.most_common() if n > 1])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    report = audit(args.elf)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(args.output.name, report["executable"], report["instructions"], "instructions,",
          len(report["identical_bodies"]), "identical groups,", len(report["repeated_six"]), "patterns")
