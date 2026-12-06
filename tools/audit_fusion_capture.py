#!/usr/bin/env python3
"""Read-only comparison of Fusion API component bodies with the direct reader's report.

Matching uses component identity by name and independent volume, area and bounding box.
It does not fit, move, merge, remove or select bodies for an import.
"""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path


def close(a, b, absolute=1e-5):
    return math.isclose(a, b, rel_tol=1e-7, abs_tol=absolute)


def same(expected, actual):
    return (close(expected['volume_mm3'], actual['volume'], 1e-4)
            and close(expected['area_mm2'], actual['area'], 1e-4)
            and all(close(a, b) for x, y in zip(expected['bbox_component_mm'], actual['bbox'])
                    for a, b in zip(x, y)))


def audit(capture, direct):
    names = [component['name'] for component in capture['component_records']]
    if len(names) != len(set(names)):
        raise ValueError('Duplicate component names need explicit identity mapping before geometry comparison.')
    candidates = defaultdict(list)
    for part in direct['parts']:
        for body in part.get('alone', {}).get('bodies', []):
            if body.get('error'):
                continue
            candidates[part['component']].append((part, body))
    results = []
    used = set()
    for component in capture['component_records']:
        for body in component['bodies']:
            if not body['solid']:
                continue
            matches = [(part, actual) for part, actual in candidates[component['name']]
                       if same(body, actual)]
            identifiers = [{key: part[key] for key in ('blob', 'key', 'record', 'feature')}
                           for part, _ in matches]
            if len(matches) == 1:
                used.add(matches[0][0]['feature'])
            results.append({'component': component['name'], 'body': body['name'],
                            'status': 'unique_match' if len(matches) == 1 else
                                      'ambiguous' if matches else 'unmatched',
                            'matches': identifiers})
    extras = [{key: part[key] for key in ('component', 'blob', 'key', 'record', 'feature')}
              for parts in candidates.values() for part, _ in parts if part['feature'] not in used]
    counts = {key: sum(r['status'] == key for r in results)
              for key in ('unique_match', 'ambiguous', 'unmatched')}
    return {'status': 'audit_only_no_import_selection', 'scope': 'component_space_all_solid_bodies',
            'counts': {**counts, 'api_solid_bodies': len(results),
                       'direct_candidates': sum(map(len, candidates.values())),
                       'candidates_not_uniquely_confirmed': len(extras)},
            'bodies': results, 'candidates_not_uniquely_confirmed': extras}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    parser.add_argument('direct_report', type=Path)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    result = audit(json.loads(args.capture.read_text(encoding='utf-8-sig')),
                   json.loads(args.direct_report.read_text(encoding='utf-8-sig')))
    with args.out.open('x', encoding='utf-8') as output:
        json.dump(result, output, ensure_ascii=False, indent=2)
    print(json.dumps(result['counts'], ensure_ascii=False))


if __name__ == '__main__':
    main()
