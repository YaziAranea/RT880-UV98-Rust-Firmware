"""Package a completed offline diagnostic build, preserving old outputs."""
import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import re
import struct
import subprocess
import tomllib
import zipfile

import check_elf
from export_diagnostic_image import VERSION, export
from flash_budget import MINIMUM, measure
from pack_ui_locales import LANGUAGES, verify_image

ROOT = Path(__file__).resolve().parent.parent
RELEASE_SYMBOL = b"UV98_RELEASE_POLICY"
RX_CANDIDATE_POLICY = (0x108, 0, 0xFFFFFFFF, 0x52584331)
UPPER_EXO_TRIAL_POLICY = (0x108, 1, 0xFFFFFFFF, 0x45584F31)
CHANNEL_TX_POLICY = (0x108, 1, 0x16, 0x464D5431)
TRIAL_FEATURE = "upper-exo-tx-trial"
CHANNEL_TX_FEATURE = "channel-tx"
PA5_FEATURE = "pa5-audio"
PA5_DEPENDENCIES = ["uv98-handheld-app/pa5-audio", "uv98-boot-log/pa5-audio"]
LOCALE_FEATURES = {f"locale-{code}": [f"uv98-handheld-ui/locale-{code}"] for code in LANGUAGES}
VOICE_FEATURE = "voice-keyer"
VOICE_DEPS = ["dep:uv98-voice-clip", "uv98-radio-runtime/voice-keyer", "uv98-handheld-app/voice-keyer"]
CHANNEL_PROFILES = ("channel-tx", VOICE_FEATURE)
PRIVATE_FIXTURE = "crates/calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
CAPTURE_NAMES = ("capture_boot_log.py", "test_capture_boot_log.py", "verify_boot_log_emulation.py",
                 "BOOT-LOG-CAPTURE-RU.txt")
DOC_NAMES = (("DIAGNOSTIC-IMAGE-RU.txt", "README-RU.txt"),
             ("RECOVERY-PREPARATION-RU.txt", "RECOVERY-PREPARATION-RU.txt"))
PROFILES = {
    VOICE_FEATURE: ((0x108, 1, 0x16, 0x564B3033), [CHANNEL_TX_FEATURE, VOICE_FEATURE], "manual FM TX with configurable voice-key delay"),
    "rx": (RX_CANDIDATE_POLICY, [], "RX candidate"),
    "upper-exo-trial": (UPPER_EXO_TRIAL_POLICY, [TRIAL_FEATURE], "upper EXO trial"),
    "channel-tx": (CHANNEL_TX_POLICY, [CHANNEL_TX_FEATURE], "FM channel/VFO TX"),
    "pa5-audio": (RX_CANDIDATE_POLICY, [PA5_FEATURE], "manual PA5 RX-only audio capture"),
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def release_policy(data, layout, expected=RX_CANDIDATE_POLICY):
    """Read the actual allocated ELF object, not a coincidental byte pattern.

    This verifies the embedded release declaration. It is not a control-flow
    proof of every RF instruction or evidence of a physical receive/TX test.
    """
    header = check_elf.ELF_HEADER.unpack_from(data)
    sections = [check_elf.SECTION_HEADER.unpack_from(data, header[6] + i * header[11])
                for i in range(header[12])]
    found = []
    for section in sections:
        if section[1] != 2:  # SHT_SYMTAB
            continue
        if section[9] != 16 or section[5] % 16 or not 0 < section[6] < len(sections):
            raise ValueError("Invalid release policy symbol table")
        strings = sections[section[6]]
        if strings[1] != check_elf.SHT_STRTAB:
            raise ValueError("Invalid release policy string table")
        names = data[strings[4]:strings[4] + strings[5]]
        for offset in range(section[4], section[4] + section[5], 16):
            name, address, size, info, _, index = struct.unpack_from("<IIIBBH", data, offset)
            end = names.find(b"\0", name)
            if not 0 <= name <= end < len(names):
                raise ValueError("Invalid release policy symbol name")
            if names[name:end] != RELEASE_SYMBOL:
                continue
            if not 0 < index < len(sections) or size != 16 or info & 15 != 1 or address % 4:
                raise ValueError("Release policy must be one sized aligned ELF object")
            owner = sections[index]
            if (owner[1] != check_elf.SHT_PROGBITS or not owner[2] & check_elf.SHF_ALLOC
                    or not check_elf.contained(address, size, owner[3], owner[3] + owner[5])):
                raise ValueError("Release policy is not in an allocated file-backed section")
            mappings = [segment for segment in layout["load_segments"]
                        if check_elf.contained(address, size,
                            int(segment["virtual_address"], 16),
                            int(segment["virtual_address"], 16) + segment["file_bytes"])]
            if len(mappings) != 1:
                raise ValueError("Release policy does not have one file-backed load mapping")
            segment = mappings[0]
            source = segment["file_offset"] + address - int(segment["virtual_address"], 16)
            if source != owner[4] + address - owner[3]:
                raise ValueError("Release policy section/load mapping differs")
            raw = data[source:source + size]
            words = struct.unpack("<4I", raw)
            if words != expected:
                label = next((item[2] for item in PROFILES.values() if item[0] == expected),
                             "release profile")
                raise ValueError(f"Expected {label}: linked release policy differs from selected profile")
            found.append({"symbol": RELEASE_SYMBOL.decode(), "address": f"0x{address:08X}",
                          "words": [f"0x{word:08X}" for word in words],
                          "sha256": hashlib.sha256(raw).hexdigest()})
    if len(found) != 1:
        raise ValueError("Expected exactly one linked UV98_RELEASE_POLICY object")
    return found[0]


def validate_source(text, manifest, profile):
    """Check explicit source declarations, not Rust control-flow reachability."""
    # Do not satisfy a source assertion using an ordinary commented-out guard.
    # Preserve quoted strings while removing ordinary Rust comments.
    code = re.sub(r'("(?:\\.|[^"\\])*")|//[^\r\n]*|/\*.*?\*/',
                  lambda match: match[1] or " ", text, flags=re.S)
    declarations = re.findall(r'^\s*const\s+LIVE_TX\s*:\s*bool\s*=\s*([^;]+);', code, re.M)
    expression = re.sub(r"\s+", "", declarations[0]) if len(declarations) == 1 else None
    old_gate = 'cfg!(feature="upper-exo-tx-trial")'
    dual_gates = {
        'cfg!(any(feature="upper-exo-tx-trial",feature="channel-tx"))',
        'cfg!(any(feature="channel-tx",feature="upper-exo-tx-trial"))',
    }
    # rustfmt may retain trailing commas inside multiline cfg! predicates.
    expression = expression.replace(",)", ")") if expression else expression
    dual = expression in dual_gates
    if not (dual or expression == old_gate and profile not in CHANNEL_PROFILES
            or expression == "false" and profile == "rx"):
        raise ValueError("Packaged source must set LIVE_TX=false or use the selected explicit TX feature")
    features = manifest.get("features", {}).copy()
    if VOICE_FEATURE in features:
        compact = re.sub(r"\s+", "", code).replace(",)", ")")
        guard = '#[cfg(all(feature="voice-keyer",not(feature="channel-tx")))]compile_error!('
        if features.pop(VOICE_FEATURE) != VOICE_DEPS or guard not in compact:
            raise ValueError("Voice playback requires its exact dependencies and explicit channel-tx guard")
    elif profile == VOICE_FEATURE:
        raise ValueError("Missing voice-keyer feature")
    if PA5_FEATURE in features:
        if features.pop(PA5_FEATURE) != PA5_DEPENDENCIES:
            raise ValueError("PA5 diagnostic feature dependencies must remain exact")
        compact = re.sub(r"\s+", "", code).replace(",)", ")")
        guard = '#[cfg(all(feature="pa5-audio",any(feature="channel-tx",feature="upper-exo-tx-trial")))]compile_error!('
        if guard not in compact:
            raise ValueError("PA5 audio must explicitly exclude both TX features")
    elif profile == "pa5-audio":
        raise ValueError("PA5 capture requires the explicit diagnostic feature")
    locales = {feature: features.pop(feature) for feature in LOCALE_FEATURES if feature in features}
    if locales and locales != LOCALE_FEATURES:
        raise ValueError("Firmware locale feature declarations must forward only the matching catalog")
    expected = {"default": [], TRIAL_FEATURE: [], CHANNEL_TX_FEATURE: []}
    legacy = {"default": [], TRIAL_FEATURE: []}
    # Disabled diagnostics-only features are allowed; TX/default aliases remain
    # exact, and validate_inputs still checks the actual selected build features.
    diagnostic = {**expected, "verbose-faults": []}
    if features not in (expected, diagnostic, {**diagnostic, "verbose-runtime": []}) and not (not dual and features in ({"default": []}, legacy)):
        raise ValueError("Firmware feature declarations must be exact, empty, and RX by default")
    if expression == old_gate and TRIAL_FEATURE not in features:
        raise ValueError("Trial feature declaration is missing")
    if dual:
        compact = re.sub(r"\s+", "", code).replace(",)", ")")
        exclusions = (
            '#[cfg(all(feature="upper-exo-tx-trial",feature="channel-tx"))]compile_error!(',
            '#[cfg(all(feature="channel-tx",feature="upper-exo-tx-trial"))]compile_error!(',
        )
        if not any(exclusion in compact for exclusion in exclusions):
            raise ValueError("Both TX features must be rejected by an explicit compile_error")
    # Guard tokens must be calls in source, not quoted descriptions. These
    # checks deliberately remain narrower than a full control-flow proof.
    calls = re.sub(r'"(?:\\.|[^"\\])*"', '""', code)
    if profile == "upper-exo-trial" and any(not re.search(pattern, calls) for pattern in (
            r"\btx_trial\s*::\s*permits\s*\(",
            r"\btx_trial\s*::\s*record_permitted\s*\(",
            r"\btx_trial\s*::\s*hold_within_limit\s*\(")):
        raise ValueError("Trial source must retain the allowlist and hold deadline")
    if profile in CHANNEL_PROFILES:
        # R56 avoids copying the two Views. Its check compares a fresh
        # authorization with the exact token held for this transmission.
        compact_calls = re.sub(r"\s+", "", calls)
        same_authorization = (
            "tx_authorization.is_some_and(|a|{"
            "tx_policy::authorize_target(&view,target,*p,raw_ptt)==Ok(a)})"
        )
        if (not re.search(r"\btx_policy\s*::\s*authorize_target\s*\(", calls)
                or not re.search(r"\btx_policy\s*::\s*hold_within_limit\s*\(", calls)
                or not (re.search(r"\.\s*still_held_target\s*\(", calls)
                        or same_authorization in compact_calls)):
            raise ValueError("Channel TX source must retain authorization, held-context checks, and hold deadline")
    lower = re.findall(r'^\s*const\s+LOWER_PTT_ENABLED\s*:\s*bool\s*=\s*([^;]+);', code, re.M)
    lower_gate = re.sub(r"\s+", "", lower[0]) if len(lower) == 1 else None
    legacy_lower = re.findall(r"^const LOWER_PTT_CODE:\s*Option<u8>\s*=\s*(\w+)\s*;", code, re.M) == ["None"]
    if lower_gate != 'cfg!(feature="channel-tx")' and not (legacy_lower and profile not in CHANNEL_PROFILES):
        raise ValueError("Lower PTT must be gated exclusively by channel-tx")
    if profile in CHANNEL_PROFILES and not re.search(r"\bptt\s*::\s*lower_pressed\s*\(", calls):
        raise ValueError("Lower PTT requires isolated ADC window checking")
    if profile in CHANNEL_PROFILES and not re.search(r"\bptt\s*::\s*side_idle\s*\(", calls):
        raise ValueError("PTT release requires isolated idle ADC checking")



def validate_inputs(folder, root, profile="rx"):
    """Validate immutable build evidence before creating package files."""
    if profile not in PROFILES:
        raise ValueError("Unknown candidate profile")
    trial = profile == "upper-exo-trial"
    channel_tx = profile in CHANNEL_PROFILES
    expected_policy, expected_features, _ = PROFILES[profile]
    verification = json.loads((folder / "verification.json").read_text(encoding="utf-8-sig"))
    layout = json.loads((folder / "image/image-layout.json").read_text())
    early = json.loads((folder / "image/early-machine-code-check.json").read_text())
    decoded = json.loads((folder / "boot-log-emulation-decode/integration.json").read_text())
    if verification["status"] != "passed" or early["passed"] is not True:
        raise ValueError("Expected successful build and linked-instruction checks")
    if any(verification.get(key) is not False for key in
           ("device_accessed", "flash_performed", "hardware_qualified")):
        raise ValueError("Expected explicit offline verification scope")
    if verification.get("preserved_inputs_unchanged") is not True:
        raise ValueError("Expected preserved input verification")
    binary, elf = folder / f"image/UV98-diag-{VERSION}.bin", folder / f"image/UV98-diag-{VERSION}.elf"
    elf_data, bin_data = elf.read_bytes(), binary.read_bytes()
    expected_image, expected_layout = export(elf_data)
    if bin_data != expected_image or layout != expected_layout:
        raise ValueError("BIN/layout differs from checked ELF re-export")
    if digest(binary) != layout["bin_sha256"] or digest(elf) != layout["elf_sha256"]:
        raise ValueError("Image changed after export")
    if early["elf_sha256"] != digest(elf):
        raise ValueError("Instruction audit does not belong to the packaged ELF")
    if decoded["passed"] is not True or decoded["source_elf_sha256"] != digest(elf) or decoded["source_report_sha256"] != digest(folder / "image/early-machine-code-check.json"):
        raise ValueError("Host decoder integration does not belong to the packaged audit/ELF")
    policy = release_policy(elf_data, layout["layout"], expected_policy)
    source = root / "firmware-diagnostic/src/main.rs"
    text = source.read_text(encoding="utf-8-sig")
    firmware_manifest = root / "firmware-diagnostic/Cargo.toml"
    declarations = tomllib.loads(firmware_manifest.read_text(encoding="utf-8-sig"))
    validate_source(text, declarations, profile)
    firmware_language = verification.get("firmware_language")
    if LOCALE_FEATURES.keys() <= declarations.get("features", {}).keys():
        if firmware_language not in LANGUAGES:
            raise ValueError("Expected the selected firmware language in build evidence")
        expected_features = expected_features + [f"locale-{firmware_language}"]
        verify_image(bin_data, firmware_language, root / "crates/handheld-ui/locales")
    elif firmware_language is not None:
        raise ValueError("Unexpected firmware language for this source revision")
    if verification.get("firmware_features", []) != expected_features:
        raise ValueError("Build feature evidence differs from the selected candidate profile")

    flash_budget = None
    if channel_tx:
        flash_budget = measure(expected_layout, firmware_language, profile)
        if flash_budget["status"] != "passed":
            raise ValueError(f"Flash budget below minimum: {flash_budget['remaining_flash_bytes']} "
                             f"bytes before settings journal, required {MINIMUM}")

    if not (root / "DIAGNOSTIC-IMAGE-RU.txt").read_text(encoding="utf-8-sig").startswith(f"UV98 Rust {VERSION}"):
        raise ValueError("Diagnostic README version is stale")
    calibration = root / "crates/calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
    calibration_data = calibration.read_bytes()
    if len(calibration_data) != 4096 or digest(calibration) != verification.get("preserved_calibration_sha256"):
        raise ValueError("Preserved calibration fixture does not match build verification")
    if calibration_data in bin_data:
        raise ValueError("Full private calibration block unexpectedly embedded in BIN")
    return {"live_tx_enabled": trial or channel_tx,
            "physical_sidekey_mapping": ("upper_PB6_lower_PC2_isolated_2300_2600" if channel_tx else "upper_PB6_only_lower_unmapped" if trial else "pending_live_adc_observation"),
            "candidate_scope": ("upper PTT A / CH002 EXO Rep / LOW / 5s maximum; no live RF acceptance"
                                if trial else "explicit PTT / FM channel and VFO / A-B and reverse / power codes 0..2 / calibrated plans and traced stock routes / 30s maximum; no live RF acceptance"
                                if channel_tx else "offline RX/AM radio candidate; no live RF acceptance"),
            "profile": profile,
            "firmware_language": firmware_language,
            "trial_restrictions": ({"channel_one_based": 2, "slot": "A", "frequency_hz": 432975000,
                                    "tx_ctcss_hz": 77.0, "power_code": 0, "max_hold_ms": 5000}
                                   if trial else None),
            "channel_tx_constraints": ({"modulation": "FM", "max_hold_ms": 30000,
                                        "power_codes": [0, 1, 2], "explicit_ptt_required": True,
                                        "calibrated_plan_required": True,
                                        "lower_physical_ptt_mapped": True,
                                        "lower_adc_window": [2300, 2600],
                                        "mapping_evidence": "RT880_V2_ladder_and_recorded_adc; live_R37_acceptance_pending"}
                                       if channel_tx else None),
            "compiled_features": ["FM_RX", "AM_RX", "channel_and_vfo_scan", "A_B_selection",
                                  "zones", "key_shortcuts"] + (["FM_TX_UPPER_EXO_LIMITED"] if trial else
                                                              ["FM_TX_CHANNEL_VFO", "LONG_DIGIT_VOICE_CLIP"] if profile == VOICE_FEATURE else
                                                              ["FM_TX_CHANNEL_VFO"] if channel_tx else
                                                              ["PA5_MANUAL_PCM_RX_ONLY"] if profile == "pa5-audio" else []),
            "linked_release_policy": policy,
            "flash_budget": flash_budget,
            "source_main_sha256": digest(source),
            "source_firmware_manifest_sha256": digest(firmware_manifest),
            "validation_scope": "linked release declaration, feature evidence/declarations and source assertions; not full TX reachability proof",
            "hardware_qualified": False, "live_test_performed": False}


def committed_source_archive(folder, root, elf_data):
    verification = json.loads((folder / "verification.json").read_text(encoding="utf-8-sig"))
    commit = verification.get("source_commit")
    if not isinstance(commit, str) or not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", commit):
        raise ValueError("Public package needs source provenance from a clean Git build")
    elf_sha256 = hashlib.sha256(elf_data).hexdigest()
    if elf_sha256 != verification.get("source_elf_sha256"):
        raise ValueError("ELF differs from build source provenance")

    def git(*args):
        try:
            return subprocess.check_output(
                ["git", "--no-optional-locks", "-C", str(root), *args], stderr=subprocess.PIPE)
        except (OSError, subprocess.CalledProcessError) as error:
            raise ValueError("Public source provenance requires the original Git checkout") from error

    if git("rev-parse", "--show-prefix").strip():
        raise ValueError("Public source provenance requires the Git checkout root")
    if git("rev-parse", "HEAD").decode("ascii").strip() != commit:
        raise ValueError("Current Git source commit differs from the diagnostic build")
    if git("status", "--porcelain=v1", "--untracked-files=no"):
        raise ValueError("Public source has tracked changes since the diagnostic build")

    required = {name for name, _ in DOC_NAMES} | {f"tools/boot-log/{name}" for name in CAPTURE_NAMES}
    contents = {}
    source_data = BytesIO()
    with zipfile.ZipFile(BytesIO(git("archive", "--format=zip", commit))) as committed:
        with zipfile.ZipFile(source_data, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as output:
            for entry in committed.infolist():
                name = entry.filename
                if entry.is_dir() or name == PRIVATE_FIXTURE:
                    continue
                data = committed.read(entry)
                output.writestr(entry, data)
                if name in required:
                    contents[name] = data
    if contents.keys() != required:
        raise ValueError("Committed source lacks the public documentation or capture helpers")
    with zipfile.ZipFile(source_data) as output:
        if output.testzip() is not None:
            raise ValueError("Public source ZIP readback failed")
        count = len(output.namelist())
    provenance = {"commit": commit, "elf_sha256": elf_sha256,
                  "scope": "local build report, not a signed or reproducible build attestation"}
    return source_data.getvalue(), contents, count, provenance


def package_public(folder, root, runtime):
    # Re-export only the BIN and machine-readable layout. The debug ELF, map,
    # transcripts, simulation and private verification JSON stay in the build.
    elf_data = (folder / f"image/UV98-diag-{VERSION}.elf").read_bytes()
    source, committed, count, provenance = committed_source_archive(folder, root, elf_data)
    binary, layout = export(elf_data)
    files = {
        f"image/UV98-diag-{VERSION}.bin": binary,
        "image/image-layout.json": (json.dumps(layout, indent=2) + "\n").encode(),
        "source.zip": source,
    }
    files.update((dest, committed[src]) for src, dest in DOC_NAMES)
    files.update((f"capture/{name}", committed[f"tools/boot-log/{name}"]) for name in CAPTURE_NAMES)
    manifest = {"kind": "offline_diagnostic_image_package", "version": VERSION,
                "device_accessed": False, "flash_performed": False, "hardware_qualified": False,
                "runtime": runtime,
                "full_calibration_block_embedded_in_bin": False,
                "private_calibration_fixture_included": False,
                "source_provenance": provenance,
                "source_files": count,
                "files": [{"path": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
                          for name, data in sorted(files.items())]}
    files["manifest.json"] = (json.dumps(manifest, indent=2) + "\n").encode()
    output = Path(str(folder) + ".zip")
    checksum_path = output.with_suffix(".zip.sha256")
    generated = [(folder / name, data) for name, data in files.items() if not name.startswith("image/")]
    for path in [output, checksum_path, folder / "capture", *(path for path, _ in generated)]:
        if path.exists():
            raise FileExistsError(path)
    (folder / "capture").mkdir()
    for path, data in generated:
        with path.open("xb") as stream:
            stream.write(data)
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name, data in sorted(files.items()):
            archive.writestr(name, data)
    with zipfile.ZipFile(output) as archive:
        if archive.testzip() is not None or any(archive.read(name) != data for name, data in files.items()):
            raise ValueError("Public package ZIP readback failed")
    with checksum_path.open("x", encoding="ascii") as stream:
        stream.write(f"{digest(output)}  {output.name}\n")
    return {"zip": str(output), "bytes": output.stat().st_size, "sha256": digest(output),
            "source_files": count, "device_accessed": False, "flash_performed": False}


def package(folder, root=ROOT, profile="rx", exclude_private_fixture=False):
    folder, root = folder.resolve(), root.resolve()
    runtime = validate_inputs(folder, root, profile)
    if exclude_private_fixture:
        return package_public(folder, root, runtime)
    source_files = [p for name in ("crates", "apps", "firmware", "firmware-diagnostic", "firmware-uart-probe",
                    "tools", "research", "reference", ".cargo", "docs", ".github")
                    for p in (root / name).rglob("*")
                    if p.is_file() and "__pycache__" not in p.parts and p.suffix != ".pyc"]
    source_files += [p for p in root.iterdir() if p.is_file() and
                     (p.suffix in (".toml", ".lock", ".ps1", ".txt", ".md") or p.name in (".gitignore", ".gitattributes", "LICENSE"))]
    capture_source = root / "tools/boot-log"
    if not capture_source.is_dir():
        capture_source = root.parent / "live-hardware"
    with zipfile.ZipFile(folder / "source.zip", "x", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(set(source_files)):
            archive.write(path, path.relative_to(root).as_posix())
        for name in CAPTURE_NAMES:
            if capture_source / name not in source_files:
                archive.write(capture_source / name, "tools/boot-log/" + name)
    with zipfile.ZipFile(folder / "source.zip") as archive:
        if archive.testzip() is not None:
            raise ValueError("Source ZIP readback failed")
    for source, name in DOC_NAMES:
        with (folder / name).open("xb") as stream:
            stream.write((root / source).read_bytes())
    capture = folder / "capture"
    capture.mkdir(exist_ok=False)
    for name in CAPTURE_NAMES:
        source = capture_source / name
        with (capture / name).open("xb") as stream:
            stream.write(source.read_bytes())
    manifest = {"kind": "offline_diagnostic_image_package", "version": VERSION,
                "device_accessed": False, "flash_performed": False, "hardware_qualified": False,
                "runtime": runtime,
                "full_calibration_block_embedded_in_bin": False,
                "private_calibration_fixture_included": True,
                "source_files": len(set(source_files)) + sum(capture_source / name not in source_files for name in CAPTURE_NAMES),
                "files": [{"path": p.relative_to(folder).as_posix(), "bytes": p.stat().st_size,
                           "sha256": digest(p)} for p in sorted(folder.rglob("*")) if p.is_file()]}
    with (folder / "manifest.json").open("x", encoding="utf-8") as stream:
        json.dump(manifest, stream, indent=2)
        stream.write("\n")
    output = Path(str(folder) + ".zip")
    with zipfile.ZipFile(output, "x", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(folder.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(folder).as_posix())
    with zipfile.ZipFile(output) as archive:
        if archive.testzip() is not None:
            raise ValueError("Package ZIP readback failed")
        for entry in manifest["files"]:
            if hashlib.sha256(archive.read(entry["path"])).hexdigest() != entry["sha256"]:
                raise ValueError(f"Packaged file changed: {entry['path']}")
    checksum = f"{digest(output)}  {output.name}\n"
    with output.with_suffix(".zip.sha256").open("x", encoding="ascii") as stream:
        stream.write(checksum)
    return {"zip": str(output), "bytes": output.stat().st_size,
                      "sha256": digest(output), "source_files": manifest["source_files"],
                      "device_accessed": False, "flash_performed": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build_directory", type=Path)
    parser.add_argument("--profile", choices=tuple(PROFILES), default="rx")
    parser.add_argument("--exclude-private-fixture", action="store_true",
                        help="package only approved public files from a clean, verified Git build")
    args = parser.parse_args()
    print(json.dumps(package(args.build_directory, profile=args.profile,
                             exclude_private_fixture=args.exclude_private_fixture), indent=2))


if __name__ == "__main__":
    main()
