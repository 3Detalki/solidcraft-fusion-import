import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from verify_fusion_plugin import verification_summary


class PackagedPluginVerification(unittest.TestCase):
    def results(self):
        return [
            {'errors': 0, 'loss_report': {'details': {'history': {
                'components_history': 2, 'outcome': 'partly'}}}},
            {'params': [{'name': 'depth', 'value': 2, 'error': None}]},
            {'body_count': 2, 'bodies': [{'closed': True}, {'closed': True}]},
        ]

    def test_closed_solids_do_not_hide_lost_history(self):
        results = self.results()
        self.assertTrue(verification_summary(results, 2, 2)['passed'])
        results[0]['loss_report']['details']['history']['components_history'] = 0
        summary = verification_summary(results, 2, 2)
        self.assertFalse(summary['passed'])
        self.assertTrue(summary['checks']['all_solids_closed'])
        self.assertFalse(summary['checks']['history_baseline_preserved'])

    def test_parameter_errors_duplicate_names_and_wrong_body_counts_fail(self):
        for kind in ['error', 'duplicate', 'body_count']:
            with self.subTest(kind=kind):
                results = self.results()
                if kind == 'error':
                    results[1]['params'][0]['error'] = 'undefined parameter'
                elif kind == 'duplicate':
                    results[1]['params'].append(copy.deepcopy(results[1]['params'][0]))
                else:
                    results[2]['body_count'] = 3
                self.assertFalse(verification_summary(results, 2, 2)['passed'])

    def test_final_rebuild_error_fails_even_when_importer_report_says_success(self):
        results = self.results()
        results[1]['timeline'] = [{'id': 1027, 'error': 'lost face attachment'}]
        summary = verification_summary(results, 2, 2)
        self.assertTrue(summary['checks']['no_import_errors'])
        self.assertFalse(summary['checks']['no_timeline_errors'])
        self.assertFalse(summary['passed'])

    def test_new_histories_cannot_mask_a_previously_accepted_component_regression(self):
        baseline = self.results()
        baseline[0]['loss_report']['details']['history']['components'] = [
            {'component': 10, 'outcome': 'history'}, {'component': 20, 'outcome': 'history'}]
        results = copy.deepcopy(baseline)
        components = results[0]['loss_report']['details']['history']['components']
        components[1]['outcome'] = 'solids'
        components.append({'component': 30, 'outcome': 'history'})
        summary = verification_summary(results, 2, 2, baseline)
        self.assertTrue(summary['checks']['history_baseline_preserved'])
        self.assertFalse(summary['checks']['previous_histories_preserved'])
        self.assertFalse(summary['passed'])
        components[1]['outcome'] = 'history'
        self.assertTrue(verification_summary(results, 2, 2, baseline)['passed'])


if __name__ == '__main__':
    unittest.main()
