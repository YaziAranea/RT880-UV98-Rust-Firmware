"""Offline packaging binds images, reports and mutually exclusive TX profiles."""

import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest
import zipfile

from flash_budget import BASELINE, read_baseline
import check_elf
from check_settings_journal import JOURNAL_START
from export_diagnostic_image import VERSION, export
import package_diagnostic_image as packaging
from test_check_elf import diagnostic_fixture


def policy_fixture(words=packaging.RX_CANDIDATE_POLICY):
    data = diagnostic_fixture()
    data.extend(bytes(0x600 - len(data)))
    names = b"\0.vector_table\0.text\0.data\0.shstrtab\0.release_policy\0.symtab\0.strtab\0"
    data[0x150:0x150 + len(names)] = names
    struct.pack_into("<H", data, 44, 4)  # phnum
    struct.pack_into("<H", data, 48, 8)  # shnum
    check_elf.PROGRAM_HEADER.pack_into(data, 148, 1, 0x120, 0x08002ACC,
                                     0x08002ACC, 16, 16, 4, 4)
    struct.pack_into("<4I", data, 0x120, *words)
    check_elf.SECTION_HEADER.pack_into(data, 0x200 + 4 * 40,
                                     27, 3, 0, 0, 0x150, len(names), 0, 0, 1, 0)
    symbols = b"\0" + packaging.RELEASE_SYMBOL + b"\0"
    data[0x3C0:0x3C0 + len(symbols)] = symbols
    struct.pack_into("<IIIBBH", data, 0x390, 1, 0x08002ACC, 16, 0x11, 0, 5)
    for index, fields in enumerate([
        (names.index(b".release_policy"), 1, 2, 0x08002ACC, 0x120, 16, 0, 0, 4, 0),
        (names.index(b".symtab"), 2, 0, 0, 0x380, 32, 7, 1, 4, 16),
        (names.index(b".strtab"), 3, 0, 0, 0x3C0, len(symbols), 0, 0, 1, 0),
    ], start=5):
        check_elf.SECTION_HEADER.pack_into(data, 0x200 + index * 40, *fields)
    return bytes(data)


def json_write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value) + "\n", encoding="utf-8")


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "source"
        self.folder = Path(self.temp.name) / "build"
        self.source = self.root / "firmware-diagnostic/src/main.rs"
        self.source.parent.mkdir(parents=True)
        self.source.write_text("const LIVE_TX: bool = false;\nconst LOWER_PTT_CODE: Option<u8> = None;\n")
        self.manifest = self.root / "firmware-diagnostic/Cargo.toml"
        self.manifest.write_text('[features]\ndefault = []\nupper-exo-tx-trial = []\nchannel-tx = []\n')
        (self.root / "DIAGNOSTIC-IMAGE-RU.txt").write_text(f"UV98 Rust {VERSION} RX candidate\n")
        (self.root / "RECOVERY-PREPARATION-RU.txt").write_text("fixture only\n")
        capture = self.root / "tools/boot-log"
        capture.mkdir(parents=True)
        for name in ("capture_boot_log.py", "test_capture_boot_log.py", "verify_boot_log_emulation.py", "BOOT-LOG-CAPTURE-RU.txt"):
            (capture / name).write_text("fixture only\n")
        self.calibration = self.root / "crates/calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
        self.calibration.parent.mkdir(parents=True)
        self.calibration.write_bytes(bytes(range(256)) * 16)
        json_write(self.folder / "verification.json", {
            "status": "passed", "device_accessed": False, "flash_performed": False,
            "hardware_qualified": False, "preserved_inputs_unchanged": True,
            "preserved_calibration_sha256": packaging.digest(self.calibration)})
        self.build(policy_fixture())

    def build(self, elf):
        image, report = export(elf)
        directory = self.folder / "image"
        directory.mkdir(exist_ok=True)
        (directory / f"UV98-diag-{VERSION}.elf").write_bytes(elf)
        (directory / f"UV98-diag-{VERSION}.bin").write_bytes(image)
        json_write(directory / "image-layout.json", report)
        json_write(directory / "early-machine-code-check.json", {"passed": True, "elf_sha256": report["elf_sha256"]})
        json_write(self.folder / "boot-log-emulation-decode/integration.json", {
            "passed": True, "source_elf_sha256": report["elf_sha256"],
            "source_report_sha256": packaging.digest(directory / "early-machine-code-check.json")})

    def mutate_json(self, relative, **changes):
        path = self.folder / relative
        value = json.loads(path.read_text())
        value.update(changes)
        json_write(path, value)

    def test_policy_uses_allocated_symbol_not_any_matching_bytes(self):
        runtime = packaging.validate_inputs(self.folder, self.root)
        self.assertEqual(runtime["linked_release_policy"]["address"], "0x08002ACC")
        self.assertFalse(runtime["live_tx_enabled"])
        self.assertEqual(runtime["physical_sidekey_mapping"], "pending_live_adc_observation")
        self.assertFalse(runtime["live_test_performed"])
        elf = bytearray(policy_fixture())
        # Correct declaration bytes remain in the ELF/BIN; object name is gone.
        elf[0x3C1] = ord("X")
        self.build(bytes(elf))
        with self.assertRaisesRegex(ValueError, "exactly one linked"):
            packaging.validate_inputs(self.folder, self.root)

    def test_rejects_tx_enabled_or_assigned_ptt_or_wrong_version_in_linked_marker(self):
        for words in ((0x108, 1, 0xFFFFFFFF, 0x52584331),
                      (0x108, 0, 0x16, 0x52584331),
                      (0x107, 0, 0xFFFFFFFF, 0x52584331)):
            with self.subTest(words=words):
                self.build(policy_fixture(words))
                with self.assertRaisesRegex(ValueError, "RX candidate"):
                    packaging.validate_inputs(self.folder, self.root)

    def test_rejects_nonobject_or_wrong_size_or_unallocated_policy(self):
        for offset, fmt, value in ((0x390 + 12, "<B", 0x12), (0x390 + 8, "<I", 12),
                                   (0x200 + 5 * 40 + 8, "<I", 0)):
            with self.subTest(offset=offset):
                elf = bytearray(policy_fixture())
                struct.pack_into(fmt, elf, offset, value)
                self.build(bytes(elf))
                with self.assertRaisesRegex(ValueError, "Release policy"):
                    packaging.validate_inputs(self.folder, self.root)

    def test_image_and_reports_must_belong_to_exact_export(self):
        for mutation in ("bin", "layout", "audit", "decoder"):
            with self.subTest(mutation=mutation):
                self.build(policy_fixture())
                if mutation == "bin":
                    binary = self.folder / f"image/UV98-diag-{VERSION}.bin"
                    data = bytearray(binary.read_bytes()); data[-1] = 0
                    binary.write_bytes(data)
                elif mutation == "layout":
                    self.mutate_json("image/image-layout.json", bytes_above_static_ram=12345)
                elif mutation == "audit":
                    self.mutate_json("image/early-machine-code-check.json", elf_sha256="0" * 64)
                else:
                    self.mutate_json("boot-log-emulation-decode/integration.json", source_report_sha256="0" * 64)
                with self.assertRaises(ValueError):
                    packaging.validate_inputs(self.folder, self.root)

    def test_source_and_readme_cannot_claim_other_candidate(self):
        original = self.source.read_text()
        for source in (original.replace("false", "true"), original.replace("None", "Some(0x16)")):
            self.source.write_text(source)
            with self.assertRaises(ValueError):
                packaging.validate_inputs(self.folder, self.root)
        self.source.write_text(original)
        (self.root / "DIAGNOSTIC-IMAGE-RU.txt").write_text("UV98 Rust 0.1.7\n")
        with self.assertRaisesRegex(ValueError, "README version"):
            packaging.validate_inputs(self.folder, self.root)

    def test_verification_must_be_offline_with_unchanged_preserved_inputs(self):
        original = (self.folder / "verification.json").read_text()
        for key in ("device_accessed", "flash_performed", "hardware_qualified", "preserved_inputs_unchanged"):
            (self.folder / "verification.json").write_text(original)
            self.mutate_json("verification.json", **{key: key != "preserved_inputs_unchanged"})
            with self.assertRaises(ValueError):
                packaging.validate_inputs(self.folder, self.root)
        (self.folder / "verification.json").write_text(original)
        self.calibration.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "calibration fixture"):
            packaging.validate_inputs(self.folder, self.root)

    def test_package_manifest_zip_readback_and_no_overwrite(self):
        result = packaging.package(self.folder, self.root)
        manifest = json.loads((self.folder / "manifest.json").read_text())
        self.assertEqual(manifest["version"], "0.1.8")
        self.assertFalse(manifest["hardware_qualified"])
        self.assertFalse(manifest["runtime"]["live_tx_enabled"])
        self.assertEqual(len(manifest["runtime"]["compiled_features"]), 6)
        archive_path = Path(result["zip"])
        original_hash = packaging.digest(archive_path)
        with zipfile.ZipFile(archive_path) as archive:
            for entry in manifest["files"]:
                self.assertEqual(hashlib.sha256(archive.read(entry["path"])).hexdigest(), entry["sha256"])
        with self.assertRaises(FileExistsError):
            packaging.package(self.folder, self.root)
        self.assertEqual(packaging.digest(archive_path), original_hash)

    def commit_source_tree(self):
        if not shutil.which("git"):
            self.skipTest("public packaging needs Git")

        def git(*args):
            return subprocess.check_output(
                ["git", "-C", str(self.root), "-c", "core.hooksPath=.no-hooks",
                 "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "-c", "commit.gpgsign=false", *args],
                text=True,
            ).strip()

        git("init", "--quiet")
        git("add", "-f", ".")
        git("commit", "--quiet", "-m", "Public package fixture")
        elf = self.folder / f"image/UV98-diag-{VERSION}.elf"
        self.mutate_json("verification.json", source_commit=git("rev-parse", "HEAD"),
                         source_elf_sha256=packaging.digest(elf))
        return git

    def test_public_package_uses_only_approved_outputs_and_committed_sources(self):
        git = self.commit_source_tree()
        stray_source = self.root / "tools/private-copy.txt"
        stray_source.write_text("untracked fixture data")
        for name in ("preview/report.json", "image/local-note.txt", "build-log.txt"):
            output = self.folder / name
            output.parent.mkdir(exist_ok=True)
            output.write_text("private operator data")

        result = packaging.package(self.folder, self.root, exclude_private_fixture=True)
        with zipfile.ZipFile(result["zip"]) as archive:
            names = set(archive.namelist())
            expected = {
                f"image/UV98-diag-{VERSION}.bin", "image/image-layout.json",
                "README-RU.txt", "RECOVERY-PREPARATION-RU.txt", "source.zip",
                "manifest.json",
            } | {f"capture/{p.name}" for p in (self.root / "tools/boot-log").iterdir()}
            self.assertEqual(names, expected)
            manifest = json.loads(archive.read("manifest.json"))
            self.assertFalse(manifest["private_calibration_fixture_included"])
            self.assertEqual(manifest["source_provenance"]["commit"], git("rev-parse", "HEAD"))
            for entry in manifest["files"]:
                self.assertEqual(hashlib.sha256(archive.read(entry["path"])).hexdigest(), entry["sha256"])
        with zipfile.ZipFile(self.folder / "source.zip") as archive:
            self.assertNotIn("tools/private-copy.txt", archive.namelist())
            self.assertNotIn(self.calibration.relative_to(self.root).as_posix(), archive.namelist())
        self.assertTrue(stray_source.exists())
        self.assertTrue((self.folder / "preview/report.json").exists())

    def test_public_package_rejects_missing_provenance(self):
        with self.assertRaisesRegex(ValueError, "source provenance"):
            packaging.package(self.folder, self.root, exclude_private_fixture=True)
        self.assertFalse((self.folder / "source.zip").exists())

    def test_public_package_rejects_dirty_and_post_build_commits(self):
        ptt = self.root / "crates/radio-runtime/src/ptt.rs"
        ptt.parent.mkdir(parents=True)
        ptt.write_text("original")
        git = self.commit_source_tree()
        ptt.write_text('compile_error!("changed after linking");')
        with self.assertRaisesRegex(ValueError, "tracked changes"):
            packaging.package(self.folder, self.root, exclude_private_fixture=True)
        git("add", str(ptt))
        git("commit", "--quiet", "-m", "Change after build")
        with self.assertRaisesRegex(ValueError, "source commit"):
            packaging.package(self.folder, self.root, exclude_private_fixture=True)
        self.assertFalse((self.folder / "source.zip").exists())

    def test_public_package_rejects_elf_different_from_build_provenance(self):
        self.commit_source_tree()
        self.mutate_json("verification.json", source_elf_sha256="f" * 64)
        with self.assertRaisesRegex(ValueError, "ELF.*source provenance"):
            packaging.package(self.folder, self.root, exclude_private_fixture=True)
        self.assertFalse((self.folder / "source.zip").exists())

    def test_rejected_package_creates_no_outputs(self):
        self.build(policy_fixture((0x108, 1, 0xFFFFFFFF, 0x52584331)))
        with self.assertRaises(ValueError):
            packaging.package(self.folder, self.root)
        for relative in ("manifest.json", "source.zip", "README-RU.txt", "capture"):
            self.assertFalse((self.folder / relative).exists())
        self.assertFalse(Path(str(self.folder) + ".zip").exists())

    def trial_source(self):
        self.source.write_text(
            'const LIVE_TX: bool = cfg!(feature = "upper-exo-tx-trial");\n'
            'const LOWER_PTT_CODE: Option<u8> = None;\n'
            'fn fixture_only() { tx_trial::permits(); tx_trial::record_permitted(); tx_trial::hold_within_limit(); }\n')

    def test_tx_trial_needs_explicit_profile_feature_evidence_and_linked_tag(self):
        self.trial_source()
        self.build(policy_fixture(packaging.UPPER_EXO_TRIAL_POLICY))
        with self.assertRaisesRegex(ValueError, "feature evidence"):
            packaging.validate_inputs(self.folder, self.root, "upper-exo-trial")
        self.mutate_json("verification.json", firmware_features=[packaging.TRIAL_FEATURE])
        trial = packaging.validate_inputs(self.folder, self.root, "upper-exo-trial")
        self.assertTrue(trial["live_tx_enabled"])
        self.assertEqual(trial["trial_restrictions"]["max_hold_ms"], 5000)
        with self.assertRaises(ValueError):
            packaging.validate_inputs(self.folder, self.root)  # Default never packages TX.
        self.build(policy_fixture())
        with self.assertRaisesRegex(ValueError, "upper EXO trial"):
            packaging.validate_inputs(self.folder, self.root, "upper-exo-trial")

    def test_missing_trial_guards_or_plain_true_source_cannot_be_packaged(self):
        self.build(policy_fixture(packaging.UPPER_EXO_TRIAL_POLICY))
        self.mutate_json("verification.json", firmware_features=[packaging.TRIAL_FEATURE])
        self.trial_source()
        original = self.source.read_text()
        for source in [original.replace('tx_trial::permits(', 'missing('),
                       original.replace('tx_trial::record_permitted(', 'missing('),
                       original.replace('tx_trial::hold_within_limit(', 'missing('),
                       original.replace('cfg!(feature = "upper-exo-tx-trial")', 'true')]:
            self.source.write_text(source)
            with self.assertRaises(ValueError):
                packaging.validate_inputs(self.folder, self.root, "upper-exo-trial")

    def test_feature_gated_source_still_packages_the_rx_default(self):
        self.trial_source()
        result = packaging.validate_inputs(self.folder, self.root)
        self.assertFalse(result["live_tx_enabled"])
        self.assertIsNone(result["trial_restrictions"])
        with self.assertRaisesRegex(ValueError, "Unknown candidate"):
            packaging.validate_inputs(self.folder, self.root, "unrestricted-tx")

    def channel_source(self):
        self.source.write_text(
            '#[cfg(all(\n feature = "upper-exo-tx-trial",\n feature = "channel-tx",\n))]\n'
            'compile_error!("Select exactly one TX profile");\n'
            'const LIVE_TX: bool = cfg!(any(\n feature = "upper-exo-tx-trial",\n'
            ' feature = "channel-tx",\n));\n'
            'const LOWER_PTT_ENABLED: bool = cfg!(feature = "channel-tx");\n'
            'fn fixture_only() { ptt::lower_pressed(); ptt::side_idle(); tx_policy::authorize_target(); tx_policy::hold_within_limit(); '
            'auth.still_held_target(); tx_trial::permits(); tx_trial::record_permitted(); '
            'tx_trial::hold_within_limit(); }\n')

    def prepare_channel(self):
        self.channel_source()
        self.build(policy_fixture(packaging.CHANNEL_TX_POLICY))
        self.mutate_json("verification.json", firmware_features=[packaging.CHANNEL_TX_FEATURE])

    def test_channel_profile_has_distinct_linked_tag_and_no_historical_trial_allowlist(self):
        self.prepare_channel()
        runtime = packaging.validate_inputs(self.folder, self.root, "channel-tx")
        self.assertTrue(runtime["live_tx_enabled"])
        self.assertIsNone(runtime["trial_restrictions"])
        self.assertEqual(runtime["linked_release_policy"]["words"],
                         ["0x00000108", "0x00000001", "0x00000016", "0x464D5431"])
        self.assertEqual(runtime["channel_tx_constraints"]["max_hold_ms"], 30000)
        self.assertEqual(runtime["channel_tx_constraints"]["power_codes"], [0, 1, 2])
        self.assertEqual(runtime["compiled_features"][-1], "FM_TX_CHANNEL_VFO")
        self.assertTrue(runtime["channel_tx_constraints"]["lower_physical_ptt_mapped"])
        self.assertFalse(runtime["hardware_qualified"])
        self.assertFalse(runtime["live_test_performed"])
        self.assertIn("not full TX reachability proof", runtime["validation_scope"])
        self.assertNotIn("CH002", runtime["candidate_scope"])

    def test_channel_gate_recomputes_headroom_and_rejects_package_before_creating_outputs(self):
        self.prepare_channel()
        for remaining in (4096, 4095):
            elf = bytearray(policy_fixture(packaging.CHANNEL_TX_POLICY))
            struct.pack_into("<I", elf, 116 + 12, JOURNAL_START - remaining - 4)
            self.build(elf)
            if remaining == 4096:
                report = packaging.validate_inputs(self.folder, self.root, "channel-tx")["flash_budget"]
                self.assertEqual(report["remaining_flash_bytes"], remaining)
                self.assertEqual(report["status"], "passed")
                self.assertNotIn("flash_cost_vs_baseline_bytes", report)
                json_write(self.folder / "flash-budget.json", report)
            else:
                with self.assertRaisesRegex(ValueError, "4095 bytes before settings journal"):
                    packaging.package(self.folder, self.root, "channel-tx")
                self.assertFalse((self.folder / "manifest.json").exists())
                self.assertFalse((self.folder / "source.zip").exists())
                self.assertFalse(Path(str(self.folder) + ".zip").exists())

    def test_each_profile_rejects_other_compiled_tags_and_feature_sets(self):
        self.channel_source()
        self.source.write_text(self.source.read_text() +
            '#[cfg(all(feature="pa5-audio",any(feature="channel-tx",feature="upper-exo-tx-trial")))]compile_error!("RX only");\n')
        self.manifest.write_text(self.manifest.read_text() +
            'pa5-audio = ["uv98-handheld-app/pa5-audio", "uv98-boot-log/pa5-audio"]\n')
        self.source.write_text(self.source.read_text() +
            '#[cfg(all(feature="voice-keyer",not(feature="channel-tx")))]compile_error!("manual TX required");\n')
        self.manifest.write_text(self.manifest.read_text() +
            'voice-keyer = ' + json.dumps(packaging.VOICE_DEPS) + '\n')
        for profile, (words, features, _) in packaging.PROFILES.items():
            with self.subTest(profile=profile):
                self.build(policy_fixture(words))
                self.mutate_json("verification.json", firmware_features=features)
                packaging.validate_inputs(self.folder, self.root, profile)
                for wrong in [[], [packaging.TRIAL_FEATURE], [packaging.CHANNEL_TX_FEATURE], [packaging.PA5_FEATURE],
                              [packaging.VOICE_FEATURE], [packaging.CHANNEL_TX_FEATURE, packaging.VOICE_FEATURE],
                              [packaging.TRIAL_FEATURE, packaging.CHANNEL_TX_FEATURE],
                              [packaging.CHANNEL_TX_FEATURE, packaging.CHANNEL_TX_FEATURE]]:
                    if wrong == features:
                        continue
                    self.mutate_json("verification.json", firmware_features=wrong)
                    with self.assertRaisesRegex(ValueError, "feature evidence"):
                        packaging.validate_inputs(self.folder, self.root, profile)
                self.mutate_json("verification.json", firmware_features=features)
                for other_words, _, _ in packaging.PROFILES.values():
                    if other_words == words:
                        continue
                    self.build(policy_fixture(other_words))
                    with self.assertRaisesRegex(ValueError, "linked release policy differs"):
                        packaging.validate_inputs(self.folder, self.root, profile)

    def test_channel_source_requires_live_feature_gate_mutual_exclusion_and_real_guard_tokens(self):
        self.prepare_channel()
        original = self.source.read_text()
        gate = 'cfg!(any(\n feature = "upper-exo-tx-trial",\n feature = "channel-tx",\n))'
        sources = [original.replace(gate, "true"),
                   original.replace(gate, gate + " || true"),
                   original.replace('compile_error!("Select exactly one TX profile");', ""),
                   original + "\nconst LIVE_TX: bool = true;\n"]
        for guard in ("tx_policy::authorize_target()", "tx_policy::hold_within_limit()", "auth.still_held_target()", "ptt::lower_pressed()", "ptt::side_idle()"):
            sources += [original.replace(guard, "missing()"),
                        original.replace(guard, "/* " + guard + " */"),
                        original.replace(guard, '"' + guard + '"')]
        for source in sources:
            with self.subTest(source=source):
                self.source.write_text(source)
                with self.assertRaises(ValueError):
                    packaging.validate_inputs(self.folder, self.root, "channel-tx")

    def test_borrowed_target_guard_compares_with_the_live_authorization(self):
        self.prepare_channel()
        guard = "tx_authorization.is_some_and(|a| { tx_policy::authorize_target(&view, target, *p, raw_ptt) == Ok(a) })"
        source = self.source.read_text().replace("auth.still_held_target()", guard)
        self.source.write_text(source)
        packaging.validate_inputs(self.folder, self.root, "channel-tx")
        for change in (guard.replace("== Ok(a)", ".is_ok()"),
                       guard.replace("raw_ptt", "old_ptt"), "/* " + guard + " */"):
            self.source.write_text(source.replace(guard, change))
            with self.assertRaisesRegex(ValueError, "held-context"):
                packaging.validate_inputs(self.folder, self.root, "channel-tx")

    def test_tx_feature_declarations_cannot_enable_defaults_aliases_or_dependencies(self):
        self.prepare_channel()
        original = self.manifest.read_text()
        for invalid in (original.replace('default = []', 'default = ["channel-tx"]'),
                        original.replace('channel-tx = []', 'channel-tx = ["upper-exo-tx-trial"]'),
                        original.replace('channel-tx = []\n', ''),
                        original + 'tx-alias = ["channel-tx"]\n'):
            with self.subTest(manifest=invalid):
                self.manifest.write_text(invalid)
                with self.assertRaisesRegex(ValueError, "feature declarations"):
                    packaging.validate_inputs(self.folder, self.root, "channel-tx")

    def test_disabled_diagnostics_do_not_change_tx_policy(self):
        self.prepare_channel()
        original = self.manifest.read_text()
        for diagnostics in ('verbose-faults = []\n',
                            'verbose-faults = []\nverbose-runtime = []\n'):
            with self.subTest(diagnostics=diagnostics):
                valid = original + diagnostics
                self.manifest.write_text(valid)
                packaging.validate_inputs(self.folder, self.root, "channel-tx")
                for feature in ('verbose-faults', 'verbose-runtime'):
                    if feature not in diagnostics:
                        continue
                    for invalid in (
                            valid.replace(f'{feature} = []', f'{feature} = ["channel-tx"]'),
                            valid.replace('default = []', f'default = ["{feature}"]')):
                        self.manifest.write_text(invalid)
                        with self.assertRaisesRegex(ValueError, "feature declarations"):
                            packaging.validate_inputs(self.folder, self.root, "channel-tx")
                self.manifest.write_text(valid)
                self.mutate_json("verification.json", firmware_features=[
                    packaging.CHANNEL_TX_FEATURE, "verbose-runtime"])
                with self.assertRaisesRegex(ValueError, "feature evidence"):
                    packaging.validate_inputs(self.folder, self.root, "channel-tx")
                self.mutate_json("verification.json", firmware_features=[packaging.CHANNEL_TX_FEATURE])

    def test_locale_evidence_must_match_single_linked_catalog_and_exact_forwarding(self):
        directory = self.root / "crates/handheld-ui/locales"
        directory.mkdir(parents=True)
        catalogs = {code: f"packed-catalog-{code}".encode() for code in packaging.LANGUAGES}
        for code, catalog in catalogs.items():
            (directory / f"messages-{code}.bin").write_bytes(catalog)
        valid = self.manifest.read_text() + "\n".join(
            f'{feature} = ["{dependencies[0]}"]'
            for feature, dependencies in packaging.LOCALE_FEATURES.items()
        ) + "\n"
        self.manifest.write_text(valid)

        def build_with_catalogs(*codes, policy=packaging.RX_CANDIDATE_POLICY):
            elf = bytearray(policy_fixture(policy))
            catalog_data = b"".join(catalogs[code] for code in codes)
            elf.extend(catalog_data)
            struct.pack_into("<H", elf, 44, 5)
            struct.pack_into("<H", elf, 48, 9)
            check_elf.PROGRAM_HEADER.pack_into(elf, 180, 1, 0x600, 0x08003000, 0x08003000,
                                              len(catalog_data), len(catalog_data), 4, 4)
            check_elf.SECTION_HEADER.pack_into(elf, 0x200 + 8 * 40, 15, 1, 2, 0x08003000,
                                              0x600, len(catalog_data), 0, 0, 4, 0)
            self.build(bytes(elf))

        for code in packaging.LANGUAGES:
            with self.subTest(code=code):
                build_with_catalogs(code)
                self.mutate_json("verification.json", firmware_language=code, firmware_features=[f"locale-{code}"])
                runtime = packaging.validate_inputs(self.folder, self.root)
                self.assertEqual(runtime["firmware_language"], code)

        build_with_catalogs("en", "de")
        with self.assertRaisesRegex(ValueError, "only the de UI catalog"):
            packaging.validate_inputs(self.folder, self.root)
        build_with_catalogs("en")
        with self.assertRaisesRegex(ValueError, "only the de UI catalog"):
            packaging.validate_inputs(self.folder, self.root)
        build_with_catalogs("de")
        self.mutate_json("verification.json", firmware_features=["locale-de", "locale-en"])
        with self.assertRaisesRegex(ValueError, "feature evidence"):
            packaging.validate_inputs(self.folder, self.root)
        self.mutate_json("verification.json", firmware_features=["locale-de"], firmware_language=None)
        with self.assertRaisesRegex(ValueError, "firmware language"):
            packaging.validate_inputs(self.folder, self.root)
        self.manifest.write_text(valid.replace('["uv98-handheld-ui/locale-de"]', '["channel-tx"]'))
        with self.assertRaisesRegex(ValueError, "locale feature declarations"):
            packaging.validate_inputs(self.folder, self.root)

        self.channel_source()
        self.manifest.write_text(valid)
        build_with_catalogs("en", policy=packaging.CHANNEL_TX_POLICY)
        self.mutate_json("verification.json", firmware_language="en",
                         firmware_features=[packaging.CHANNEL_TX_FEATURE, "locale-en"])
        budget = packaging.validate_inputs(self.folder, self.root, "channel-tx")["flash_budget"]
        reference = read_baseline(BASELINE)["remaining_flash_bytes"]["en"]
        self.assertEqual(budget["baseline_remaining_flash_bytes"], reference)
        self.assertEqual(budget["flash_cost_vs_baseline_bytes"], reference - budget["remaining_flash_bytes"])

    def test_channel_package_retains_no_overwrite_and_private_calibration_exclusion(self):
        self.prepare_channel()
        elf = bytearray(policy_fixture(packaging.CHANNEL_TX_POLICY))
        private = self.calibration.read_bytes()
        elf.extend(private)
        struct.pack_into("<H", elf, 44, 5)
        struct.pack_into("<H", elf, 48, 9)
        check_elf.PROGRAM_HEADER.pack_into(elf, 180, 1, 0x600, 0x08003000,
                                         0x08003000, len(private), len(private), 4, 4)
        check_elf.SECTION_HEADER.pack_into(elf, 0x200 + 8 * 40,
                                         15, 1, 2, 0x08003000, 0x600, len(private), 0, 0, 4, 0)
        self.build(bytes(elf))
        with self.assertRaisesRegex(ValueError, "private calibration block"):
            packaging.package(self.folder, self.root, "channel-tx")
        self.assertFalse((self.folder / "source.zip").exists())
        self.assertEqual(self.calibration.read_bytes(), private)
        self.build(policy_fixture(packaging.CHANNEL_TX_POLICY))
        result = packaging.package(self.folder, self.root, "channel-tx")
        archive = Path(result["zip"])
        before = packaging.digest(archive)
        with self.assertRaises(FileExistsError):
            packaging.package(self.folder, self.root, "channel-tx")
        self.assertEqual(packaging.digest(archive), before)
        self.assertEqual(self.calibration.read_bytes(), private)


if __name__ == "__main__":
    unittest.main()
