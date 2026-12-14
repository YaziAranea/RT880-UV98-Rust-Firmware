"""Package the checked R65 Windows kit offline, with no serial or device access."""
from __future__ import annotations

import argparse
import hashlib
from html import escape
from io import BytesIO
import json
from pathlib import Path, PurePosixPath
import re
import struct
import subprocess
from tempfile import TemporaryDirectory
import tomllib
from urllib.parse import unquote
import zipfile

from check_flash_budget import check_budget
from export_diagnostic_image import VERSION, export
from pe_imports import imports
from release_source import identity, ROOT


HOST = "x86_64-pc-windows-gnullvm"
CPS = "0.15.0"
LANGS = ("ru", "en", "de")
LICENSE_ZIP = "c7aaa9c1d4d2b452d8722ebd6daabcbd34cd2dbd5fc0b4d7e177dc4afc4974c6"
CPS_GRAPH = "f82696d6af9ff8654693be52afedc6dfa70b2d0111f89cabccce25c4c4919b2c"
KIT_NAME = "R65-RT880-UV98.zip"
CPS_NAME = f"UV98-CPS-{CPS}.zip"
SOURCES = "UV98-r65-source.zip"
REPOSITORY = "https://github.com/YaziAranea/RT880-UV98-Rust-Firmware"
SOURCE_PREFIX = "RT880-UV98-Rust-Firmware-r65/"
DOCS = [f"{doc}.{lang}" for doc in ("GETTING-STARTED", "UPDATING", "RECOVERY")
        for lang in LANGS] + ["OPERATOR-PROFILE.ru"]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encoded(value):
    return (json.dumps(value, indent=2, ensure_ascii=False) + "\n").encode()


def checksums(files):
    return "".join(f"{sha(files[n])}  {n}\n" for n in sorted(files)).encode()


def archive(files):
    out = BytesIO()
    seen = set()
    with zipfile.ZipFile(out, "w") as z:
        for name, data in sorted(files.items()):
            parts = name.split("/")
            require(name.casefold() not in seen and not any(p in ("", ".", "..") for p in parts)
                    and not any(c in name for c in "\\:\r\n"), f"invalid package name: {name}")
            seen.add(name.casefold())
            info = zipfile.ZipInfo(name)  # fixed 1980-01-01, no build-host timestamps
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            z.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(out) as z:
        require(z.namelist() == sorted(files) and all(z.read(n) == b for n, b in files.items()),
                "ZIP readback differs")
    return out.getvalue()


def source_archive(commit):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=ROOT)

    tracked = {}
    omitted = {"research/band-switch/relay-schematic-detail.png",
               "research/band-switch/mcu-pin-labels-detail.png"}
    for row in git("ls-tree", "-rz", commit).split(b"\0"):
        if not row:
            continue
        meta, name = row.decode().split("\t", 1)
        mode, kind, digest = meta.split()
        if name.startswith("artifacts/") or name in omitted:
            continue
        require(kind == "blob" and mode in ("100644", "100755"), f"unexpected source: {name}")
        if name.endswith(".bin"):
            require(re.fullmatch(r"crates/handheld-ui/(fonts/(chakra-|rajdhani-)?frequency-2bpp|"
                                 r"locales/messages-(ru|en|de))\.bin", name), f"unexpected BIN: {name}")
        require(not name.lower().endswith((".elf", ".exe", ".dll", ".zip", ".uv98profile",
                                            ".880dmf", ".98pdmf", ".pem", ".key", ".env")),
                f"unexpected source attachment: {name}")
        tracked[name] = (mode, digest)
    # Git, not a worktree glob, controls source membership. Preserve file modes.
    blob = git("archive", "--format=zip", f"--prefix={SOURCE_PREFIX}", commit)
    with zipfile.ZipFile(BytesIO(blob)) as z:
        entries = [i for i in z.infolist() if not i.is_dir()]
        require(z.comment.decode() == commit and len(entries) == len(tracked), "source ZIP mismatch")
        for item in entries:
            require(item.filename.startswith(SOURCE_PREFIX), "source prefix")
            mode, digest = tracked.pop(item.filename[len(SOURCE_PREFIX):])
            data = z.read(item)
            actual = hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
            require(actual == digest and bool((item.external_attr >> 16) & 0o111) == (mode == "100755"),
                    f"source blob differs: {item.filename}")
        require(not tracked, "source ZIP incomplete")
    return blob


def license_files(path):
    # Reuse only the audited, immutable license inventory, never an old program or DLL.
    blob = path.read_bytes()
    require(sha(blob) == LICENSE_ZIP, "expected the published R64 CPS license archive")
    graph = subprocess.check_output(
        ["cargo", "tree", "--locked", "--offline", "--target", HOST, "-p", "uv98-cps",
         "--edges", "normal,build,features", "--charset", "ascii", "--format", "{p} {f}"], cwd=ROOT)
    graph = graph.replace(str(ROOT).encode(), b"<workspace>")
    graph = graph.replace(f"uv98-cps v{CPS}".encode(), b"uv98-cps v<version>")
    require(sha(graph) == CPS_GRAPH, "dependency or feature graph changed; regenerate licenses")
    with zipfile.ZipFile(BytesIO(blob)) as z:
        files = {n: z.read(n) for n in z.namelist() if n.startswith("licenses/")}
    locked = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    registry = {(d["name"], d["version"]): d["checksum"] for d in locked if "source" in d}
    listed = json.loads(files["licenses/dependencies.json"])
    require(len(files) == 572 and len(registry) == len(listed) == 349 and
            set(registry) == {(d["name"], d["version"]) for d in listed}, "license list differs")
    for name, data in files.items():
        if name.startswith("licenses/source/"):
            require(sha(data) == registry[tuple(PurePosixPath(name).stem.rsplit("-", 1))],
                    f"source notice differs: {name}")
    return files


def wire_digest(data):
    """Independent digest oracle for the CPS catalog; no transport."""
    require(len(data) == 251904, "expected a full application template")
    digest = hashlib.sha256()

    def append(kind, offset, payload):
        record = struct.pack(">BH", kind, offset & 0xffff) + payload
        digest.update(record + bytes([sum(record) & 255]))

    for command in (0x10, 0x10, 0x55):
        append(0x39, 0x3305, bytes([command]))
    for offset in range(0, len(data), 1024):
        append(0x57, offset, data[offset:offset + 1024])
    return digest.hexdigest()


def pinned():
    text = (ROOT / "apps/cps/src/firmware_pane/setup.rs").read_text(encoding="utf-8")
    found = re.findall(r'const R65: \[&str; 3\] = \[(.*?)\];', text, re.S)
    require(len(found) == 1, "missing CPS R65 source pins")
    values = re.findall(r'"([a-f0-9]{64})"', found[0])
    require(len(values) == len(set(values)) == 3, "invalid CPS pin list")
    return dict(zip(LANGS, values))


def clean_binary(data):
    lower = data.lower()
    for part in ("\\users\\", "/users/", "/home/", "\\appdata\\", "/workspace/",
                 str(ROOT).lower(), str(Path.home()).lower()):
        require(all(part.encode(enc) not in lower for enc in ("utf-8", "utf-16-le")),
                "local build path in distributable")


def checked_images(directory, source, pins):
    report = json.loads((directory / "flash-budget.json").read_bytes())
    require(all(report.get(k) == v for k, v in source.items()) and
            report["profile"] == "voice-keyer" and set(report["languages"]) == set(LANGS),
            "ARM receipt missing or wrong revision / profile")
    images, entries, manifest = {}, [], {}
    for lang in LANGS:
        folder = directory / lang
        image = folder / "image"
        elf = (image / f"UV98-diag-{VERSION}.elf").read_bytes()
        data, layout = export(elf)
        budget = check_budget(elf, lang, "voice-keyer")
        require(budget == report["languages"][lang] ==
                json.loads((folder / "flash-budget.json").read_bytes())
                and budget["status"] == "passed" and budget["release_gate_applied"] is True
                and budget["minimum_remaining_flash_bytes"] == 4096
                and budget["remaining_flash_bytes"] >= 4096, f"{lang}: flash gate")
        require(data == (image / f"UV98-diag-{VERSION}.bin").read_bytes() and
                sha(data) == budget["bin_sha256"] == pins[lang]
                and layout == json.loads((image / "image-layout.json").read_bytes()),
                f"{lang}: ELF, BIN, source pins or layout differ")
        clean_binary(data)
        require(data.count(b"R65") == 1, f"{lang}: version marker")
        for stem in ("device-profile-check", "early-machine-code-check", "voice-clip",
                     "voice-config", "voice-stream_irq"):
            check = json.loads((image / f"{stem}.json").read_bytes())
            require(check["passed"] is True and check["elf_sha256"] == sha(elf),
                    f"{lang}: {stem} mismatch")
            if stem == "device-profile-check":
                start = int(check["profile_address"], 16) - int(layout["application_base"], 16)
                require(0 <= start < len(data) - 48 and data[start + 16:start + 48] == bytes(32),
                        f"{lang}: not a public template")
        name = f"UV98-r65-{lang}.bin"
        path = "firmware/" + name
        wire = wire_digest(data)
        images[name] = data
        entries.append({"label": f"R65 · {lang.upper()}", "file": path, "path": path,
                        "sha256": sha(data), "bytes": len(data), "tx_sha256": wire})
        manifest[lang] = {"file": name, "sha256": sha(data), "bytes": len(data),
                          "wire_sha256": wire, "remaining_flash_bytes": budget["remaining_flash_bytes"]}
    catalog = {"schema": 1, "profile": "iradio-uv98-app-v1",
               "default_image": entries[0]["file"], "images": entries}
    return images, catalog, manifest


def checked_cps(portable, source, pins):
    summary = json.loads((ROOT / "validation/cps-build-summary.json").read_bytes())
    require(all(summary.get(k) == v for k, v in source.items()) and
            summary["status"] == "passed" and summary["host"] == HOST
            and "release: 1.99.1" in summary["rustc"] and summary["private_calibration_tests"] is False
            and summary["reproducible_flags"] is True and summary["device_accessed"] is False,
            "expected a matching public reproducible CPS build")
    names = {"UV98-CPS.exe", "libunwind.dll"}
    require({p.name for p in portable.iterdir()} == names, "unexpected portable files")
    exe = portable / "UV98-CPS.exe"
    data = exe.read_bytes()
    dll = (portable / "libunwind.dll").read_bytes()
    clean_binary(data)
    require(sha(data) == summary["app_sha256"] and len(data) == summary["app_bytes"]
            and CPS.encode() in data and all(d.encode() in data for d in pins.values()),
            "CPS executable, version or embedded pins differ")
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    require(struct.unpack_from("<I", data, pe + 8)[0] == 0, "unexpected PE timestamp")
    require("libunwind.dll" in [n.lower() for n in imports(exe)]
            and sha(dll) == "13bf4e99b0193634ebdeb0bbdeff9753b39f1d04799183f664111014aabf4c2c",
            "unexpected runtime for this release")
    # The exact upstream runtime above contains the LLVM builder's public
    # build root. Exclude only this known prefix from the path scan, in RAM.
    # Never rewrite the library delivered alongside the application.
    clean_binary(dll.replace(b"/home/runner/work/llvm-mingw/llvm-mingw", b""))
    return {exe.name: data, "libunwind.dll": dll}


NOTICES = {
    "ru": ("Проект экспериментальный (pre-alpha). Эту сборку на рации не проверяли. "
           "Распакуйте весь ZIP и откройте START-HERE.html. Не записывайте исходный BIN напрямую. "
           "Если уже установлена Rust, сначала сохраните профиль. В CPS 0.15.0 подготовьте "
           "персональный образ R65 для своей рации."),
    "en": ("Experimental pre-alpha project. This build has not been tested on a radio. "
           "Extract the entire ZIP and open START-HERE.html. Never flash a public template directly. "
           "Already on Rust? Export your settings first. Use CPS 0.15.0 to prepare a personal R65 image for your radio."),
    "de": ("Experimentelles Projekt (Pre-Alpha). Dieser Build wurde nicht am Funkgerät getestet. "
           "Das gesamte ZIP entpacken und START-HERE.html öffnen. Die öffentliche BIN nie direkt flashen. "
           "Bereits Rust installiert? Zuerst die Einstellungen exportieren. Mit CPS 0.15.0 ein persönliches "
           "R65-Image für das eigene Funkgerät erstellen."),
}
LINKS = {
    "ru": ("Русский", "Первая установка", "Обновление с настройками", "Возврат на сток"),
    "en": ("English", "First installation", "Update and keep settings", "Restore stock firmware"),
    "de": ("Deutsch", "Erstinstallation", "Update mit Einstellungen", "Werksfirmware wiederherstellen"),
}
TITLE = "R65 · RT-880 / UV-98 Plus · CPS 0.15.0"
STYLE = """
:root{color-scheme:light}body{font:17px/1.6 system-ui,sans-serif;background:#eef4f6;color:#152630;margin:0}
header{background:#153a47;padding:18px 5%;color:white}main{max-width:58rem;margin:auto;padding:1em 5% 3em}
section{background:white;border-radius:1em;padding:1em 1.4em;margin:1.3em 0}
h1,h2,h3{line-height:1.25;color:#153a47}a{color:#00616c;overflow-wrap:anywhere}header a{color:white}
nav{display:flex;gap:1em;flex-wrap:wrap}nav a{font-weight:650}
code,pre{background:#e0e9eb;overflow-wrap:anywhere;white-space:pre-wrap}pre{padding:1em}
img{display:block;max-width:100%;height:auto}blockquote{padding:.25em 1em;background:#fff4dd;border-left:4px solid #bf7103}
table{border-collapse:collapse;background:white}td,th{padding:.45em;text-align:left;border:1px solid #b8c6ca}
@media print{body{background:white;font-size:12pt}h2,h3{break-after:avoid}img{break-inside:avoid}}
"""


def page(lang, content, index=False):
    home = TITLE if index else f'<a href="../START-HERE.html">{TITLE}</a>'
    return (f'<!doctype html><html lang="{lang}"><head><meta charset="utf-8">'
            f'<meta name="viewport" content="width=device-width,initial-scale=1">'
            f'<title>{TITLE}</title><style>{STYLE}</style></head><body>'
            f'<header>{home}</header><main>{content}</main></body></html>\n').encode()


def documentation():
    from markdown_it import MarkdownIt

    files = {"START-HERE.txt": (TITLE + "\n\n" + "\n\n".join(
        lang.upper() + " · " + NOTICES[lang] for lang in LANGS) + "\n").encode()}
    sections = []
    for lang in LANGS:
        labels = LINKS[lang]
        links = [f'<a href="docs/{doc}.{lang}.html">{label}</a>'
                 for doc, label in zip(("GETTING-STARTED", "UPDATING", "RECOVERY"), labels[1:])]
        sections.append(f'<section lang="{lang}"><h2>{labels[0]}</h2>'
                        f'<nav>{"".join(links)}</nav><p>{escape(NOTICES[lang])}</p></section>')
        for name in [f"r42/{lang}-radio-name.png", *(f"setup-{lang}-{n}.png" for n in range(1, 5))]:
            path = "docs/images/" + name
            files[path] = (ROOT / path).read_bytes()
    files["START-HERE.html"] = page("ru", "".join(sections), True)
    parser = MarkdownIt("commonmark", {"html": False}).enable("table")
    targets, anchors = [], {}
    for doc in DOCS:
        path = f"docs/{doc}.html"
        tokens = parser.parse((ROOT / f"docs/{doc}.md").read_text(encoding="utf-8"))
        anchors[path] = set()
        for index, token in enumerate(tokens):
            if token.type == "heading_open":
                text = "".join(t.content for t in tokens[index + 1].children)
                slug = re.sub(r"[^\w -]", "", text.lower()).replace(" ", "-")
                token.attrSet("id", slug)
                anchors[path].add(slug)
            for item in token.children or []:
                if item.type not in ("link_open", "image"):
                    continue
                attr = "src" if item.type == "image" else "href"
                url = item.attrGet(attr)
                if url.startswith("https://"):
                    continue
                part, _, fragment = url.partition("#")
                if part.startswith("../") and part != "../LICENSE":
                    item.attrSet(attr, f"{REPOSITORY}/blob/r65/" + url[3:])
                elif part.endswith(".md"):
                    local = part[:-3] + ".html"
                    item.attrSet(attr, local + ("#" + fragment if fragment else ""))
                    targets.append(("docs/" + local, unquote(fragment)))
                elif part != "../LICENSE":
                    targets.append(("docs/" + part, ""))
        files[path] = page(doc[-2:], parser.renderer.render(tokens, parser.options, {}))
    for name, anchor in targets:
        require(name in files and (not anchor or anchor in anchors[name]), f"missing help target {name}#{anchor}")
    return files


def build(commit, arm, portable, licenses, destination):
    if destination.exists():
        raise FileExistsError(f"output already exists: {destination}")
    source = identity(commit)
    pins = pinned()
    images, catalog, entries = checked_images(arm, source, pins)
    cps = checked_cps(portable, source, pins)
    cps.update(license_files(licenses))
    for name in ("LICENSE", "THIRD-PARTY-NOTICES.md"):
        cps[name] = (ROOT / name).read_bytes()
    sources = source_archive(commit)
    manifest = {
        "release": "r65", **source, "firmware_commit": commit, "cps_commit": commit,
        "prerelease": False, "hardware_qualified": False,
        "hardware_scope": "PC tests and emulation only. This build has not been tested on a radio.",
        "rf_thumb": True, "rf_phase_min_us": 10, "rf_profile": False, "rf_ab": False,
        "rf_fast_sweep": False, "lcd_dma": True, "lcd_bench": False, "lcd_profile": False,
        "profile": "voice-keyer", "operator_profile_schema": 1, "calibration_template_digest": "zero",
        "public_templates_require_personalization": True, "images": entries, "cps": CPS,
        "cps_exe_sha256": sha(cps["UV98-CPS.exe"]), "cps_dependency_graph_sha256": CPS_GRAPH,
        "rustc": "1.99.1", "host": HOST, "target": "thumbv7em-none-eabi",
        "source_zip_sha256": sha(sources), "minimum_flash_reserve": 4096,
    }
    kit = {**cps, **documentation(), "firmware/catalog.json": encoded(catalog),
           "release-manifest.json": encoded(manifest)}
    for name in ("RELEASE-NOTES-R65.md", "AUDIT-R65-PC.ru.md", "tools/rollback_tone_keys.py"):
        kit[name] = (ROOT / name).read_bytes()
    kit.update({"firmware/" + n: data for n, data in images.items()})
    kit["SHA256SUMS.txt"] = checksums(kit)
    require(len(kit) == 612 and len(cps) == 576, "incomplete kit")
    files = {KIT_NAME: archive(kit), CPS_NAME: archive(cps), SOURCES: sources,
             "release-manifest.json": kit["release-manifest.json"], **images}
    files["SHA256SUMS.txt"] = checksums(files)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix=".r65-", dir=destination.parent) as work:
        stage = Path(work) / "delivery"
        stage.mkdir()
        for name, data in files.items():
            (stage / name).write_bytes(data)
            require((stage / name).read_bytes() == data, f"copy mismatch: {name}")
        require(identity(commit) == source, "source changed during packaging")
        stage.rename(destination)
    return {n: {"sha256": sha(b), "bytes": len(b)} for n, b in sorted(files.items())}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory outside the source checkout")
    parser.add_argument("--source-commit", required=True, help="same full SHA used by both builders")
    parser.add_argument("--arm", type=Path, required=True, help="checked build_release.py output")
    parser.add_argument("--cps", type=Path, default=ROOT / "target/cps-portable")
    parser.add_argument("--licenses", type=Path, required=True,
                        help="original UV98-CPS-0.14.2.zip; only pinned licenses/ files are read")
    args = parser.parse_args()
    print(json.dumps(build(args.source_commit, args.arm, args.cps, args.licenses, args.output), indent=2))


if __name__ == "__main__":
    main()
