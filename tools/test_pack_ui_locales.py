"""Source lexer regression: glyph patterns must not hide real UI strings."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import pack_ui_locales as locales


class UiLexerTests(unittest.TestCase):
    def test_quoted_glyph_and_lifetime_do_not_swallow_strings_or_test_module(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            ui = root / "crates/handheld-ui"
            state = root / "crates/handheld-ui-state/src"
            state.mkdir(parents=True)
            (ui / "src").mkdir(parents=True)
            (state / "controller.rs").write_text("", encoding="utf-8")
            font = ui / "src/font.rs"
            source = r"""fn pick<'a>(ch: char, s: &'a str) -> &'a str {
    match ch { '"' => s, '\'' => "OK", _ => "\x1f000" }
}
#[cfg(test)]
mod tests { const LABEL: &str = "Тестовый {текст}"; }
"""
            with patch.object(locales, "ROOT", root), patch.object(locales, "DIRECTORY", ui / "locales"):
                font.write_text(source, encoding="utf-8")
                locales.audit_sources([["A", "B", "C"]])
                for value, error in [("Текст", "untranslated UI literal"), (r"\x1f001", "invalid message ID")]:
                    font.write_text(source.replace("OK", value), encoding="utf-8")
                    with self.assertRaisesRegex(AssertionError, error):
                        locales.audit_sources([["A", "B", "C"]])
