"""Build all standard channel-TX images and publish the local folder after all checks pass."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from export_diagnostic_image import VERSION
from pack_ui_locales import LANGUAGES
from release_source import identity

ROOT = Path(__file__).resolve().parent.parent
TARGET = "thumbv7em-none-eabi"


HOST = "x86_64-pc-windows-gnullvm"
HOST_LINKER = "CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER"


def cargo_build(arguments):
    """Use the bundled linker only if the default gnullvm host linker is missing.

    A cross build still links proc macros and build scripts for the host. Give
    Cargo config and explicit linkers first choice. Never change the ARM linker,
    environment of the invoking shell or compiler flags.
    """
    if sys.platform != "win32" or HOST_LINKER in os.environ:
        return subprocess.run(arguments, cwd=ROOT, check=True)
    result = subprocess.run(arguments, cwd=ROOT, stderr=subprocess.PIPE)
    missing = b"error: linker `x86_64-w64-mingw32-clang` not found"
    if result.returncode and missing in result.stderr:
        rustc = os.environ.get("RUSTC", "rustc")
        info = subprocess.check_output([rustc, "-vV"], cwd=ROOT, text=True)
        if f"host: {HOST}" in info.splitlines():
            sysroot = subprocess.check_output([rustc, "--print", "sysroot"],
                                              cwd=ROOT, text=True).strip()
            linker = Path(sysroot) / "lib/rustlib" / HOST / "bin/rust-lld.exe"
            if linker.is_file():
                print("No gnullvm host clang; using rust-lld from this Rust toolchain.",
                      file=sys.stderr)
                return subprocess.run(arguments, cwd=ROOT, check=True,
                                      env={**os.environ, HOST_LINKER: str(linker)})
    sys.stderr.write(result.stderr.decode("utf-8", errors="replace"))
    result.check_returncode()
    return result


def tool(name, *arguments, check=True):
    return subprocess.run([sys.executable, ROOT / "tools" / name, *arguments],
                          cwd=ROOT, check=check)


def build_locale(language, target_dir, stage, profile="channel-tx"):
    folder = stage / language
    folder.mkdir()
    features = ["channel-tx", f"locale-{language}"]
    if profile == "voice-keyer":
        # R64 voice-keyer builds use SPI3 DMA and nominal RX sweep timing. Keep the
        # channel-only legacy target and DWT telemetry independent.
        features.extend((profile, "lcd-dma", "rf-thumb"))
    cargo_build(["cargo", "build", "--release", "--locked", "--offline",
                 "--target-dir", target_dir, "--target", TARGET, "-p", "uv98-diag-firmware",
                 "--features", ",".join(features)])
    linked = target_dir / TARGET / "release/uv98-diag-firmware"
    report = folder / "flash-budget.json"
    check = tool("check_flash_budget.py", linked, "--language", language,
                 "--profile", profile, "--report", report, check=False)
    if not report.exists():
        check.check_returncode()
        raise ValueError(f"{language}: missing Flash budget report")
    budget = json.loads(report.read_text(encoding="utf-8"))
    if budget["status"] == "below_minimum" and check.returncode == 1:
        return budget
    check.check_returncode()
    if budget["status"] != "passed" or not budget["release_gate_applied"]:
        raise ValueError(f"{language}: release budget was not verified")
    image = folder / "image"
    tool("export_diagnostic_image.py", linked, image)
    layout = json.loads((image / "image-layout.json").read_text(encoding="utf-8"))
    if any(layout[key] != budget[key] for key in ("elf_sha256", "bin_sha256")):
        raise ValueError(f"{language}: budget and exported files differ")
    elf = image / f"UV98-diag-{VERSION}.elf"
    tool("check_diag_preinit.py", elf, "--report", image / "early-machine-code-check.json")
    tool("check_device_profile.py", elf, "--report", image / "device-profile-check.json")
    flags = ["--check-shared-aeabi"] if profile == "voice-keyer" else []
    tool("check_diag_memmove.py", elf, *flags)
    if profile == "voice-keyer":
        for name in ("config", "clip", "stream_irq"):
            tool(f"check_voice_{name}.py", elf, "--report", image / f"voice-{name}.json")
        tool("check_voice_irq_startup.py", elf)
        tool("check_thumb_outlines.py", elf)
        tool("check_spectrum_graph.py", elf)
        tool("check_rf_thumb.py", elf)
    return budget


def build_release(destination, profile="channel-tx", source_commit=None):
    if source_commit is not None:
        identity(source_commit)
    destination = destination.resolve()
    if destination.exists():
        raise FileExistsError(f"Output directory already exists: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    # Each invocation controls its own linked ELF until all three exports finish.
    with TemporaryDirectory(prefix=".uv98-release-", dir=destination.parent) as temp:
        stage = Path(temp) / "images"
        stage.mkdir()
        tool("pack_ui_locales.py", "--check")
        budgets = {lang: build_locale(lang, Path(temp) / "target", stage, profile) for lang in LANGUAGES}
        below = [lang.upper() for lang, report in budgets.items() if report["status"] != "passed"]
        if below:
            raise ValueError("Flash reserve below minimum for " + ", ".join(below))
        summary = {"profile": profile, "languages": budgets}
        if source_commit is not None:
            summary.update(identity(source_commit))
        (stage / "flash-budget.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
        stage.rename(destination)
    print(f"Checked RU/EN/DE images: {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output_directory", type=Path, help="new directory for images and reports")
    parser.add_argument("--source-commit", help="require a clean Git checkout at this full SHA")
    parser.add_argument("--profile", choices=("channel-tx", "voice-keyer"), default="channel-tx")
    try:
        args = parser.parse_args()
        build_release(args.output_directory, args.profile, args.source_commit)
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        sys.exit(str(error))
