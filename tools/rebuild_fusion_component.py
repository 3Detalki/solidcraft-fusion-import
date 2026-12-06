#!/usr/bin/env python3
"""Experimental native solid-feature reconstruction from a scoped Fusion API capture.

This is a separate research path, not the installed F3D importer's automatic history path.
Sketch constraints/projections/dimensions are retained as source records, not rebuilt.
"""
import argparse
import base64
from copy import deepcopy
import json
import math
import os
import hashlib
import re
from pathlib import Path
import subprocess
import zlib

import fusion_timeline_core as core


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def archive_metadata(value):
    """Keep source records self-contained while respecting the host's 64 KiB per-key limit."""
    key = 'io.github.threedetalki.fusion_import'
    raw = json.dumps(value, ensure_ascii=False, separators=(',', ':')).encode('utf-8')
    encoded = base64.b64encode(zlib.compress(raw, 9)).decode('ascii')
    parts = [encoded[i:i + 48000] for i in range(0, len(encoded), 48000)]
    keys = [key + '.source_' + str(i) for i in range(len(parts))]
    values = {key: {'format': 2, 'status': value['status'], 'report': value['report'],
                    'source_archive': {'encoding': 'json_utf8+zlib+base64',
                                       'sha256': hashlib.sha256(raw).hexdigest(), 'parts': keys}}}
    values.update({part_key: {'data': part} for part_key, part in zip(keys, parts)})
    return values


def circular_profile_boundaries(profiles, sketch):
    """Resolve circular regions from their captured area and sketch-space bounds.

    A ring's centroid is in its hole. Select the unique outer circle instead;
    SolidCraft keeps its nested circles as holes. No body geometry is fitted.
    Other arrangements retain the normal selection path and its geometry check.
    """
    circles = []
    for curve in sketch.get('curves', []):
        if curve['type'] == 'circle':
            circles.append((curve, 'c' + str(len(circles) + 1)))
    result = []
    for profile in profiles:
        box, area = profile.get('bbox_sketch'), profile.get('area_mm2')
        if not box or area is None:
            return None
        matches = []
        for curve, name in circles:
            if curve.get('construction'):
                continue
            center, radius = curve['center'], curve['radius_mm']
            expected_box = [[center[k] - radius for k in range(2)],
                            [center[k] + radius for k in range(2)]]
            if not all(math.isclose(box[i][k], expected_box[i][k], abs_tol=1e-6, rel_tol=1e-9)
                       for i in range(2) for k in range(2)):
                continue
            concentric = [c for c, _ in circles if not c.get('construction')
                          and math.dist(c['center'], center) < 1e-7]
            if sum(math.isclose(c['radius_mm'], radius, abs_tol=1e-7) for c in concentric) != 1:
                continue
            inner = max((c['radius_mm'] for c in concentric if c['radius_mm'] < radius - 1e-7), default=0)
            if math.isclose(math.pi * (radius ** 2 - inner ** 2), area, rel_tol=1e-7, abs_tol=1e-5):
                matches.append({'curves': [name]})
        if len(matches) != 1:
            return None
        result.append(matches[0])
    return result


def build(capture, parameter_map, component, follow_base=False):
    records = [r for r in capture['timeline'] if r.get('component_name') == component]
    expected = [c for c in capture['component_records'] if c['name'] == component]
    if len(expected) != 1 or not records:
        raise ValueError('Component must resolve uniquely and have captured history.')
    operation_names = [r['name'] for r in records if r['entity'] in
                       ('Sketch', 'ExtrudeFeature', 'RectangularPatternFeature', 'MirrorFeature',
                        'FilletFeature', 'ChamferFeature', 'OffsetFacesFeature')]
    if len(operation_names) != len(set(operation_names)):
        raise ValueError('Duplicate operation names need explicit identity mapping.')
    expected = [b for b in expected[0]['bodies'] if b['solid']]
    if len(expected) != 1:
        raise ValueError('This experimental path verifies one solid body per component only.')
    parameters = {}
    for p in parameter_map.get('model_parameters', []):
        creator = p.get('created_by') or {}
        if creator.get('component_name') == component:
            key = (creator.get('timeline_index'), (p.get('role') or '').casefold())
            parameters.setdefault(key, []).append(p)
    used = {}

    def bind(index, role, fallback):
        candidates = parameters.get((index, role.casefold()), [])
        if len(candidates) == 1:
            p = candidates[0]
            used[p['name']] = p
            return p['name']
        return fallback

    def bind_captured(index, role, value):
        name = value.get('parameter_name')
        candidates = parameters.get((index, role.casefold()), [])
        if name:
            matches = [p for p in candidates if p['name'] == name]
            if len(matches) != 1:
                raise ValueError('Captured parameter does not resolve to its feature and role: ' + name)
            used[name] = matches[0]
            return name
        return bind(index, role, core.expr(value))

    commands, references, relations, profile_bindings, body_bindings = [], [], [], [], []
    single_body_seed = None
    single_body_provenance = True
    sketches = {r['name']: r['sketch'] for r in records if r['entity'] == 'Sketch'}
    context = {'sketches': set(), 'constraints': False}
    base_depth = None
    core.plane_frame = lambda sketch: sketch['frame_model_mm']
    for original in records:
        step = deepcopy(original)
        kind, index = step['entity'], step['index']
        marker = capture.get('capture', {}).get('original_marker_position')
        if step.get('within_saved_marker') is False or (isinstance(marker, int) and index >= marker):
            references.append({'index': index, 'name': step['name'], 'entity': kind,
                               'status': 'after_saved_timeline_marker_source_only'})
            continue
        if any(k.endswith('_error') for k in step):
            raise ValueError('Capture contains a read error at step ' + str(index))
        if step.get('suppressed'):
            raise ValueError('Suppressed features need explicit reconstruction support.')
        start = len(commands)
        if kind == 'Sketch':
            frame = deepcopy(step['sketch']['frame_model_mm'])
            detail = core.emit_sketch(step, commands, context)
            if detail.get('curves_skipped'):
                raise ValueError('Unsupported sketch curves: ' + str(detail))
            if follow_base and base_depth is not None:
                depth, parameter = base_depth
                if parameter not in used:
                    raise ValueError('Following base thickness requires a captured parameter owner map.')
                if (all(abs(v) < 1e-9 for v in frame['origin'][:2])
                        and math.isclose(frame['origin'][2], depth, abs_tol=1e-7)
                        and abs(frame['x_dir'][2]) < 1e-9 and abs(frame['y_dir'][2]) < 1e-9):
                    frame['origin'][2] = parameter
                    relations.append({'sketch': step['name'], 'origin_z': parameter,
                                      'status': 'explicit_extra_relation_requested'})
                else:
                    raise ValueError('Requested base-depth relationship is not applicable to this frame.')
            commands[start]['params'].update(plane=frame, name=step['name'])
        elif kind == 'ExtrudeFeature':
            if step.get('two_sided') or step.get('extent_type') not in ('0', None):
                raise ValueError('Only one-sided extrudes are verified by this path.')
            if not step.get('profiles') or any(not p.get('point') for p in step['profiles']):
                raise ValueError('Extrude has no exact captured profile selection.')
            core.emit_extrude(step, commands, context)
            params = commands[-1]['params']
            profile_sketches = {p.get('sketch') for p in step['profiles']}
            if len(profile_sketches) != 1 or None in profile_sketches:
                raise ValueError('Extrude must resolve to one captured sketch.')
            sketch_name = next(iter(profile_sketches))
            params['sketch'] = sketch_name
            boundaries = circular_profile_boundaries(step['profiles'], sketches[sketch_name])
            if boundaries:
                params['profiles'] = boundaries
                profile_bindings.append({'index': index, 'sketch': sketch_name,
                                         'selection': boundaries, 'basis': 'captured_profile_area_and_bounds'})
            if 'distance' in params:
                params['distance'] = bind(index, 'AlongDistance', params['distance'])
                if base_depth is None and step.get('operation') == '3':
                    base_depth = (step['distance']['value_mm'], params['distance'])
            if 'to' in params:
                params['to_offset'] = bind(index, 'Side1Offset', core.expr(step.get('to_offset'), '0 mm'))
            params['taper'] = bind(index, 'TaperAngle', core.expr(step.get('taper'), '0 deg'))
            params['name'] = step['name']
            if step.get('operation') == '3':
                if (single_body_seed is None and single_body_provenance and len(step['profiles']) == 1
                        and 'distance' in params):
                    single_body_seed = params
                else:
                    single_body_provenance = False
            else:
                single_body_provenance = False
        elif kind == 'RectangularPatternFeature':
            info = step['construction_inputs']
            if (not info['inputs_readable'] or info['patternDistanceType'] not in ('0', '1')
                    or info['suppressed_element_ids'] or info['isSymmetricInDirectionOne']
                    or info['isSymmetricInDirectionTwo']):
                raise ValueError('Pattern requires readable extent/spacing inputs without symmetry or suppression.')
            pattern = {'name': step['name']}
            entities = info['inputs']
            if entities and all(s.get('entity', '').endswith('Feature') for s in entities):
                for entity in entities:
                    source = next((r for r in records if r['index'] == entity.get('timeline_index')), None)
                    if source is None or source['name'] != entity['name'] or source['entity'] != entity['entity']:
                        raise ValueError('Pattern feature identity is not resolved in its component history.')
                pattern['features'] = [s['name'] for s in entities]
            elif (len(entities) == 1 and entities[0].get('entity') == 'BRepBody'
                  and entities[0].get('component_name') == component
                  and info.get('input_component_body_count') == 1
                  and single_body_provenance and single_body_seed is not None):
                name = entities[0].get('name')
                if not name:
                    raise ValueError('Body pattern has no captured body name.')
                single_body_seed['body_name'] = name
                pattern.update(bodies=[name], join=False)
                body_bindings.append({'index': index, 'source_body': name,
                                      'basis': 'single_direct_profile_body_and_captured_owner_before_pattern'})
                single_body_provenance = False
            else:
                raise ValueError('Pattern body identity is not provable from the captured feature sequence.')
            for axis, word, count_role, distance_role in [(1, 'One', 'countU', 'uSpaceDistance'),
                                                         (2, 'Two', 'CountV', 'vSpaceDistance')]:
                if axis == 2 and info['quantityTwo']['value'] == 1:
                    continue
                distance = info['distance' + word]['value_mm']
                expression = bind_captured(index, distance_role, info['distance' + word])
                if distance < 0:
                    expression = '-(' + expression + ')'
                pattern['dir' + str(axis)] = [v * (-1 if distance < 0 else 1)
                                             for v in info['direction' + word]]
                pattern['count' + str(axis)] = bind(index, count_role, info['quantity' + word]['expression'])
                extent = info['patternDistanceType'] == '0'
                pattern['distance' + str(axis)] = 'count_extent' if extent else 'count_spacing'
                pattern[('extent' if extent else 'spacing') + str(axis)] = expression
            commands.append({'command': 'solid.pattern.rectangular', 'params': pattern})
            single_body_provenance = False
        elif kind == 'MirrorFeature':
            info = step['construction_inputs']
            for entity in info['inputs']:
                source = next((r for r in records if r['index'] == entity.get('timeline_index')), None)
                if (source is None or source['name'] != entity['name']
                        or source['entity'] != entity['entity'] or not entity['entity'].endswith('Feature')):
                    raise ValueError('Mirror feature identity is not resolved in its component history.')
            plane = info['mirror_plane']
            commands.append({'command': 'solid.mirror', 'params': {
                'features': [s['name'] for s in info['inputs']],
                'plane': {'origin': plane['origin_mm'], 'normal': plane['normal']},
                'combine': info['combine'], 'name': step['name']}})
            single_body_provenance = False
        elif kind == 'FilletFeature':
            single_body_provenance = False
            sets = step.get('edge_sets')
            if not sets or any(s.get('kind') != 'ConstantRadiusFilletEdgeSet'
                               or not s.get('radius') or s.get('radius2') for s in sets):
                raise ValueError('Fillet requires captured constant-radius edge sets.')
            core.emit_fillet(step, commands, context)
            if len(commands) - start != len(sets):
                raise ValueError('Fillet edge sets were not translated one-to-one.')
            for number, (command, edge_set) in enumerate(zip(commands[start:], sets), 1):
                command['params']['radius'] = bind_captured(index, 'Radius', edge_set['radius'])
                command['params']['name'] = step['name'] if number == 1 else step['name'] + ' set ' + str(number)
        elif kind == 'OffsetFacesFeature':
            single_body_provenance = False
            core.emit_offset_faces(step, commands, context)
            commands[-1]['params']['distance'] = bind_captured(index, 'distance', step['distance'])
            commands[-1]['params']['name'] = step['name']
        elif kind == 'ChamferFeature':
            single_body_provenance = False
            sets = step.get('edge_sets')
            if not sets or any(s.get('kind') != 'EqualDistanceChamferEdgeSet'
                               or not s.get('edge_points') or not s.get('distance')
                               or s.get('distance2') or s.get('angle') for s in sets):
                raise ValueError('Chamfer requires captured equal-distance edge sets.')
            for number, edge_set in enumerate(sets, 1):
                commands.append({'command': 'solid.chamfer', 'params': {
                    'edges': edge_set['edge_points'],
                    'distance': bind_captured(index, 'Distance', edge_set['distance']),
                    'tangent_chain': False,
                    'name': step['name'] if number == 1 else step['name'] + ' set ' + str(number)}})
        elif kind in ('Occurrence', 'ConstructionPlane') or (kind == 'Feature' and 'Mesh' in step['name']):
            if kind == 'Feature':
                single_body_provenance = False
            references.append({'index': index, 'name': step['name'], 'entity': kind,
                               'status': 'source_record_only'})
        else:
            raise ValueError('Unmapped feature: ' + kind + ' / ' + step['name'])

    # Define only live feature inputs and their dependencies, not thousands of unrelated values.
    available = {p['name']: p for p in parameter_map.get('model_parameters', [])}
    available.update({p['name']: p for p in parameter_map.get('parameters', [])})
    pending = list(used.values())
    while pending:
        p = pending.pop()
        for name in re.findall(r'\b[A-Za-z_]\w*\b', p['expression']):
            if name in available and name not in used:
                used[name] = available[name]
                pending.append(available[name])
    prefix = [{'command': 'parameters.add', 'params': {
        'name': p['name'], 'expression': p['expression'], 'unit': p.get('unit') or 'none'}}
        for p in core.order_parameters(list(used.values()))]
    report = {'status': 'solid_features_rebuilt_sketch_relations_not_rebuilt',
              'component': component, 'source_records': len(records), 'source_only': references,
              'live_parameters': sorted(used), 'extra_relations': relations,
              'profile_bindings': profile_bindings,
              'body_bindings': body_bindings,
              'limitations': ['Sketch dimensions, constraints and projected-geometry dependencies are source records only.',
                              'Negative extent/spacing patterns retain their captured direction; crossing zero is unsupported.',
                              'Mesh reference geometry is not reconstructed.']}
    return prefix + commands, report, expected[0]


def verify(result, expected):
    bodies = result.get('bodies', [])
    if len(bodies) != 1 or not bodies[0]['closed']:
        raise ValueError('Reconstruction must contain one closed solid.')
    body = bodies[0]
    comparisons = [(body['volume_mm3'], expected['volume_mm3']),
                   (body['area_mm2'], expected['area_mm2'])]
    comparisons.extend(zip(body['bbox']['min'], expected['bbox_component_mm'][0]))
    comparisons.extend(zip(body['bbox']['max'], expected['bbox_component_mm'][1]))
    if not all(math.isclose(a, b, rel_tol=1e-7, abs_tol=1e-5) for a, b in comparisons):
        raise ValueError('Native geometry differs from Fusion API measurements.')


def reconstruct(capture, parameter_map, component, out, cli, follow_base_thickness=False):
    commands, report, expected = build(capture, parameter_map, component, follow_base_thickness)
    out.mkdir(parents=True, exist_ok=False)
    command_path = out / 'commands.json'
    result_path = out / 'measurement.json'
    commands.append({'command': 'document.metadata.set', 'params': {
        'values': archive_metadata({
            'format': 2, 'status': 'experimental_component_reconstruction',
            'report': report, 'source_component_history': [r for r in capture['timeline']
                                                         if r.get('component_name') == component],
            'source_parameters_not_all_driving_geometry': parameter_map.get('model_parameters', []),
            'source_user_parameters': parameter_map.get('parameters', []),
        })}})
    commands.append({'command': 'file.save', 'params': {'path': str((out / 'candidate.document.json').resolve())}})
    commands.append({'command': 'file.save', 'params': {'path': str((out / 'candidate.sc').resolve())}})
    command_path.write_text(json.dumps({'commands': commands}, ensure_ascii=False, indent=2), encoding='utf-8')
    run = subprocess.run([cli, 'eval', str(command_path.resolve()), '--json-out', str(result_path.resolve())],
                         capture_output=True, text=True, encoding='utf-8', errors='replace',
                         env=dict(os.environ, RUST_LOG='warn'), timeout=600)
    if run.returncode:
        raise RuntimeError(run.stderr or run.stdout)
    result = read(result_path)
    verify(result, expected)
    report['geometry_verified_against_fusion_api'] = True
    report['expected'] = {k: v for k, v in expected.items() if k != 'token'}
    (out / 'report.json').write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding='utf-8')
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    parser.add_argument('--parameter-map', type=Path)
    parser.add_argument('--component', required=True)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--cli', required=True)
    parser.add_argument('--follow-base-thickness', action='store_true')
    args = parser.parse_args()
    capture = read(args.capture)
    parameter_map = read(args.parameter_map) if args.parameter_map else capture
    report = reconstruct(capture, parameter_map, args.component, args.out, args.cli, args.follow_base_thickness)
    print(json.dumps({"verified": True, "live_parameters": report["live_parameters"],
                      "file": str(args.out / "candidate.sc")}, ensure_ascii=False))


if __name__ == '__main__':
    main()
