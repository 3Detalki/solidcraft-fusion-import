import math
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from rebuild_fusion_component import build, circular_profile_boundaries, reconstruct, read


class CapturedProfileTests(unittest.TestCase):
    def test_annulus_centroid_in_hole_selects_outer_boundary(self):
        sketch = {'curves': [
            {'type': 'circle', 'center': [0, 0], 'radius_mm': 1, 'construction': True},
            {'type': 'circle', 'center': [0, 0], 'radius_mm': 3},
            {'type': 'circle', 'center': [0, 0], 'radius_mm': 6}]}
        profile = {'point': [0, 0], 'area_mm2': 27 * math.pi,
                   'bbox_sketch': [[-6, -6, 0], [6, 6, 0]]}
        self.assertEqual(circular_profile_boundaries([profile], sketch), [{'curves': ['c3']}])

    def test_coincident_outer_circles_are_ambiguous(self):
        sketch = {'curves': [{'type': 'circle', 'center': [0, 0], 'radius_mm': 6}] * 2}
        profile = {'area_mm2': 36 * math.pi, 'bbox_sketch': [[-6, -6, 0], [6, 6, 0]]}
        self.assertIsNone(circular_profile_boundaries([profile], sketch))

    def test_off_center_hole_is_not_mistaken_for_a_concentric_region(self):
        sketch = {'curves': [{'type': 'circle', 'center': [0, 0], 'radius_mm': 6},
                             {'type': 'circle', 'center': [1, 0], 'radius_mm': 3}]}
        profile = {'area_mm2': 27 * math.pi, 'bbox_sketch': [[-6, -6, 0], [6, 6, 0]]}
        self.assertIsNone(circular_profile_boundaries([profile], sketch))


class FeatureParameterIdentityTests(unittest.TestCase):
    def source(self, wrong_owner=False):
        sets, parameters = [], []
        for index, name in enumerate(['bevel_front', 'bevel_rear']):
            sets.append({'kind': 'EqualDistanceChamferEdgeSet', 'edge_points': [[index, 0, 0]],
                         'distance': {'parameter_name': name, 'expression': str(index + 1) + ' mm'}})
            parameters.append({'name': name, 'expression': str(index + 1) + ' mm', 'unit': 'mm',
                               'role': 'Distance', 'created_by': {'component_name': 'Part',
                                   'timeline_index': 99 if wrong_owner and index else 10}})
        capture = {'timeline': [{'entity': 'ChamferFeature', 'index': 10, 'name': 'Bevel',
                                 'component_name': 'Part', 'edge_sets': sets}],
                   'component_records': [{'name': 'Part', 'bodies': [{'solid': True}]}]}
        return capture, {'model_parameters': parameters}

    def test_same_role_parameters_keep_distinct_source_identities(self):
        capture, parameters = self.source()
        commands, report, _ = build(capture, parameters, 'Part')
        chamfers = [c['params'] for c in commands if c['command'] == 'solid.chamfer']
        self.assertEqual([c['distance'] for c in chamfers], ['bevel_front', 'bevel_rear'])
        self.assertEqual(report['live_parameters'], ['bevel_front', 'bevel_rear'])

    def test_parameter_of_another_feature_is_never_bound_by_value(self):
        capture, parameters = self.source(wrong_owner=True)
        with self.assertRaisesRegex(ValueError, 'does not resolve'):
            build(capture, parameters, 'Part')


class PatternRebuildTests(unittest.TestCase):
    @unittest.skipUnless(os.environ.get('SOLIDCRAFT_CLI'), 'Set SOLIDCRAFT_CLI for native geometry verification.')
    def test_body_pattern_is_copied_as_bodies_then_joined_by_later_feature(self):
        def sketch(index, name, width):
            corners = [[0, 0], [width, 0], [width, 2], [0, 2]]
            return {'index': index, 'entity': 'Sketch', 'name': name, 'component_name': 'Bracket',
                    'sketch': {'name': name, 'frame_model_mm': {'origin': [0, 0, 0],
                               'x_dir': [1, 0, 0], 'y_dir': [0, 1, 0]}, 'curves': [
                        {'type': 'line', 'start': p, 'end': corners[(i + 1) % 4]}
                        for i, p in enumerate(corners)]}}
        def extrusion(index, name, profile, operation, distance, point):
            return {'index': index, 'entity': 'ExtrudeFeature', 'name': name, 'component_name': 'Bracket',
                    'operation': operation, 'extent_type': '0',
                    'distance': {'expression': str(distance) + ' mm', 'value_mm': distance},
                    'profiles': [{'sketch': profile, 'point': point}]}
        timeline = [sketch(0, 'Boss sketch', 2), extrusion(1, 'Boss', 'Boss sketch', '3', 2, [1, 1]),
                    {'index': 2, 'entity': 'RectangularPatternFeature', 'name': 'Bodies',
                     'component_name': 'Bracket', 'construction_inputs': {
                         'inputs_readable': True, 'patternDistanceType': '1',
                         'inputs': [{'entity': 'BRepBody', 'name': 'Custom seed', 'component_name': 'Bracket'}],
                         'input_component_body_count': 1,
                         'suppressed_element_ids': [], 'isSymmetricInDirectionOne': False,
                         'isSymmetricInDirectionTwo': False,
                         'quantityOne': {'value': 3, 'expression': '3'},
                         'quantityTwo': {'value': 1, 'expression': '1'},
                         'distanceOne': {'parameter_name': 'gap', 'expression': '4 mm', 'value_mm': 4},
                         'directionOne': [1, 0, 0]}},
                    sketch(3, 'Bridge sketch', 10), extrusion(4, 'Bridge', 'Bridge sketch', '0', 1, [5, 1])]
        parameters = [{'name': name, 'expression': expression, 'unit': unit, 'role': role,
                       'created_by': {'component_name': 'Bracket', 'timeline_index': index}}
                      for index, role, name, expression, unit in [
                          (1, 'AlongDistance', 'boss_depth', '2 mm', 'mm'),
                          (2, 'countU', 'copies', '3', ''), (2, 'uSpaceDistance', 'gap', '4 mm', 'mm'),
                          (4, 'AlongDistance', 'bridge_depth', '1 mm', 'mm')]]
        capture = {'timeline': timeline, 'component_records': [{'name': 'Bracket', 'bodies': [{
            'solid': True, 'volume_mm3': 32, 'area_mm2': 88,
            'bbox_component_mm': [[0, 0, 0], [10, 2, 2]]}]}]}
        cli = os.environ['SOLIDCRAFT_CLI']
        with tempfile.TemporaryDirectory(prefix='fusion-body-pattern-test-') as directory:
            folder = Path(directory) / 'result'
            report = reconstruct(capture, {'model_parameters': parameters}, 'Bracket', folder, cli)
            self.assertEqual(report['body_bindings'][0]['source_body'], 'Custom seed')
            output = folder / 'edited.json'
            changed = subprocess.run([cli, 'eval', str(folder / 'candidate.sc'), '--param', 'gap=5mm',
                                      '--json-out', str(output), '--quiet'],
                                     env=dict(os.environ, RUST_LOG='warn'), capture_output=True, timeout=120)
            self.assertEqual(changed.returncode, 0, changed.stderr)
            bodies = read(output)['bodies']
            self.assertEqual(len(bodies), 1)
            self.assertTrue(bodies[0]['closed'])
            self.assertAlmostEqual(bodies[0]['volume_mm3'], 36, places=6)
            self.assertAlmostEqual(bodies[0]['area_mm2'], 100, places=6)

    @unittest.skipUnless(os.environ.get('SOLIDCRAFT_CLI'), 'Set SOLIDCRAFT_CLI for native geometry verification.')
    def test_two_direction_spacing_pattern_and_live_copy_count(self):
        frame = {'origin': [0, 0, 0], 'x_dir': [1, 0, 0], 'y_dir': [0, 1, 0]}
        corners = [[0, 0], [20, 0], [20, 20], [0, 20]]
        rectangle = [{'type': 'line', 'start': point, 'end': corners[(i + 1) % 4]}
                     for i, point in enumerate(corners)]
        timeline = [
            {'index': 0, 'entity': 'Sketch', 'name': 'Base sketch',
             'sketch': {'name': 'Base sketch', 'frame_model_mm': frame, 'curves': rectangle}},
            {'index': 1, 'entity': 'ExtrudeFeature', 'name': 'Base', 'operation': '3',
             'extent_type': '0', 'distance': {'expression': '2 mm', 'value_mm': 2},
             'profiles': [{'sketch': 'Base sketch', 'point': [10, 10]}]},
            {'index': 2, 'entity': 'Sketch', 'name': 'Hole sketch',
             'sketch': {'name': 'Hole sketch', 'frame_model_mm': dict(frame, origin=[0, 0, 2]),
                        'curves': [{'type': 'circle', 'center': [2, 2], 'radius_mm': 1}]}},
            {'index': 3, 'entity': 'ExtrudeFeature', 'name': 'Hole', 'operation': '1',
             'extent_type': '0', 'distance': {'expression': '-2 mm', 'value_mm': -2},
             'profiles': [{'sketch': 'Hole sketch', 'point': [2, 2], 'area_mm2': math.pi,
                           'bbox_sketch': [[1, 1, 0], [3, 3, 0]]}]},
            {'index': 4, 'entity': 'RectangularPatternFeature', 'name': 'Grid',
             'construction_inputs': {'inputs_readable': True, 'patternDistanceType': '1',
                 'inputs': [{'name': 'Hole', 'entity': 'ExtrudeFeature', 'timeline_index': 3}],
                 'suppressed_element_ids': [],
                 'isSymmetricInDirectionOne': False, 'isSymmetricInDirectionTwo': False,
                 'quantityOne': {'value': 3, 'expression': '3'},
                 'quantityTwo': {'value': 2, 'expression': '2'},
                 'directionOne': [1, 0, 0], 'directionTwo': [0, -1, 0],
                 'distanceOne': {'parameter_name': 'gap_x', 'expression': '5 mm', 'value_mm': 5},
                 'distanceTwo': {'parameter_name': 'gap_y', 'expression': '-7 mm', 'value_mm': -7}}}]
        for feature in timeline:
            feature['component_name'] = 'Plate'
        parameters = []
        for index, role, name, expression, unit in [
                (1, 'AlongDistance', 'depth', '2 mm', 'mm'),
                (3, 'AlongDistance', 'cut_depth', '-2 mm', 'mm'),
                (4, 'countU', 'count_x', '3', ''), (4, 'CountV', 'count_y', '2', ''),
                (4, 'uSpaceDistance', 'gap_x', '5 mm', 'mm'),
                (4, 'vSpaceDistance', 'gap_y', '-7 mm', 'mm')]:
            parameters.append({'name': name, 'expression': expression, 'unit': unit, 'role': role,
                               'created_by': {'component_name': 'Plate', 'timeline_index': index}})
        capture = {'timeline': timeline, 'component_records': [{'name': 'Plate', 'bodies': [{
            'solid': True, 'volume_mm3': 800 - 12 * math.pi, 'area_mm2': 960 + 12 * math.pi,
            'bbox_component_mm': [[0, 0, 0], [20, 20, 2]]}]}]}
        cli = os.environ['SOLIDCRAFT_CLI']
        with tempfile.TemporaryDirectory(prefix='fusion-pattern-test-') as directory:
            folder = Path(directory) / 'result'
            report = reconstruct(capture, {'model_parameters': parameters}, 'Plate', folder, cli)
            self.assertTrue(report['geometry_verified_against_fusion_api'])
            output = folder / 'edited.json'
            changed = subprocess.run([cli, 'eval', str(folder / 'candidate.sc'), '--param',
                                      'count_x=4', '--json-out', str(output), '--quiet'],
                                     env=dict(os.environ, RUST_LOG='warn'), capture_output=True, timeout=120)
            self.assertEqual(changed.returncode, 0, changed.stderr)
            body = read(output)['bodies'][0]
            self.assertTrue(body['closed'])
            self.assertAlmostEqual(body['volume_mm3'], 800 - 16 * math.pi, places=6)
            self.assertAlmostEqual(body['area_mm2'], 960 + 16 * math.pi, places=6)


if __name__ == '__main__':
    unittest.main()
