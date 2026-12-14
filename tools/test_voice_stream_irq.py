"""The streamer probe must not infer iterator seeds from a mixed ABI."""
import unittest

from unicorn import arm_const as arm

from check_voice_stream_irq import interleaved_tail


class InterleavedSpillTests(unittest.TestCase):
    def test_legacy_pair_and_split_stores_keep_the_same_registers(self):
        for split_pair in (False, True):
            self.assertEqual(
                interleaved_tail("sb, [r0, #0xe5c]", "r1, {r5, r8, fp}", split_pair),
                (0xe5c, arm.UC_ARM_REG_R8, arm.UC_ARM_REG_R9),
            )

    def test_r65_split_stores_swap_both_words(self):
        self.assertEqual(
            interleaved_tail("r8, [r0, #0xe5c]", "r1, {r5, sb, fp}", True),
            (0xe5c, arm.UC_ARM_REG_R9, arm.UC_ARM_REG_R8),
        )

    def test_mixed_or_unobserved_register_layouts_are_rejected(self):
        for final, middle, split in (
            ("sb, [r0, #0xe5c]", "r1, {r5, sb, fp}", True),
            ("r8, [r0, #0xe5c]", "r1, {r5, r8, fp}", True),
            ("r8, [r0, #0xe5c]", "r1, {r5, sb, fp}", False),
            ("r8, [r0, #0xe5c]", "r1, {r5, sl, fp}", True),
            ("r8, [r0, #0xe5c]", "r0, {r5, sb, fp}", True),
            ("r8, [r1, #0xe5c]", "r1, {r5, sb, fp}", True),
        ):
            with self.subTest(final=final, middle=middle, split=split):
                with self.assertRaisesRegex(AssertionError, "iterator spill registers"):
                    interleaved_tail(final, middle, split)
