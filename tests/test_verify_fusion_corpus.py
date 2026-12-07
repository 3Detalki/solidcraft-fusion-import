from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from verify_fusion_corpus import coverage


class HistoryCoverage(unittest.TestCase):
    def result(self, native, solids, losses):
        return [{'loss_report': {'details': {'history': {
            'components_history': native, 'components_solids': solids,
            'loss': losses, 'components': []}}}}, {}, {'body_count': 1}]

    def test_closed_body_does_not_count_as_native_history(self):
        row = coverage(self.result(0, 1, []))
        self.assertEqual(row['bodies'], 1)
        self.assertFalse(row['all_components_have_history'])
        self.assertFalse(row['complete_history_reported'])

    def test_fixed_sketch_loss_prevents_a_complete_history_claim(self):
        row = coverage(self.result(1, 0, [{'code': 'sketch-fixed'}]))
        self.assertTrue(row['all_components_have_history'])
        self.assertFalse(row['complete_history_reported'])
        self.assertFalse(row['edit_equivalence_verified'])


if __name__ == '__main__':
    unittest.main()
