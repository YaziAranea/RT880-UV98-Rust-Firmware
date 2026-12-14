"""Regression for the linked R65 post-watchdog landing block."""
import unittest

from check_voice_irq_startup import capstone, gain_continuation


class GainContinuationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        code = bytes.fromhex(
            "ddf8dc041023d0e90001c1f30742202a4ff0100238bf0a0c"
            "c00708bf1a46ddf8f81491f89e0a012818bf1a4681f8a921"
        )
        decoder = capstone.Cs(capstone.CS_ARCH_ARM,
                              capstone.CS_MODE_THUMB | capstone.CS_MODE_MCLASS)
        cls.block = [(i.mnemonic, i.op_str) for i in decoder.disasm(code, 0)]

    def test_linked_instructions_at_shared_normal_entry(self):
        self.assertEqual(len(self.block), 17)
        self.assertTrue(gain_continuation(self.block))

    def test_partial_perturbed_or_shifted_blocks_are_not_landmarks(self):
        for index, (mnemonic, operands) in enumerate(self.block):
            with self.subTest(index=index):
                self.assertFalse(gain_continuation(self.block[:index]))
                for replacement in (("nop", ""), (mnemonic, operands + ", #1")):
                    changed = self.block.copy()
                    changed[index] = replacement
                    self.assertFalse(gain_continuation(changed))
        self.assertFalse(gain_continuation([("nop", "")] + self.block))

    def test_same_looking_load_with_changed_bound_or_wrong_source_is_rejected(self):
        for index, operands in ((4, "r2, #0x21"), (9, "ne"), (11, "r1, [sp, #0x4dc]"),
                                (15, "r2, r1"), (16, "r2, [r1, #0x1aa]")):
            with self.subTest(index=index):
                changed = self.block.copy()
                changed[index] = (changed[index][0], operands)
                self.assertFalse(gain_continuation(changed))
