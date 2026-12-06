"""Verify reconstruction of every component in a Fusion API capture.

Research harness for the common feature translator, not an F3D importer. Each
component is attempted independently; a rejected history never replaces a solid.
Results are checkpointed after each component, including every rejection reason.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess

from rebuild_fusion_component import read, reconstruct
from fusion_timeline_core import Skip


def run(capture, parameters, out, cli):
    out.mkdir(parents=True, exist_ok=False)
    names = Counter(c['name'] for c in capture['component_records'])
    captured = {r.get('component_name') for r in capture['timeline']}
    rows = []
    for index, component in enumerate(capture['component_records']):
        name = component['name']
        row = {'index': index, 'component': name, 'status': 'rejected'}
        if names[name] != 1:
            row['reason'] = 'Duplicate component names require identity mapping.'
        elif not component['bodies']:
            row.update(status='assembly_container', reason='No body; assembly relations are not reconstructed by this harness.')
        elif name not in captured:
            row['reason'] = 'Component history is absent from the capture.'
        else:
            folder = out / ('component-' + str(index))
            try:
                report = reconstruct(capture, parameters, name, folder, cli)
                row.update(status='geometry_verified', live_parameters=report['live_parameters'],
                           document=str(folder / 'candidate.document.json'),
                           file=str(folder / 'candidate.sc'),
                           limitations=report['limitations'])
            except (ValueError, RuntimeError, OSError, subprocess.SubprocessError, Skip) as error:
                row['reason'] = str(error).strip()
        rows.append(row)
        result = {'scope': 'captured_components',
                  'complete_timeline': capture.get('capture', {}).get('complete_timeline', False),
                  'geometry_verification_is_not_a_parameter_edit_test': True,
                  'completed': len(rows), 'total': len(capture['component_records']),
                  'counts': dict(Counter(r['status'] for r in rows)), 'components': rows}
        temporary = out / 'progress.pending.json'
        temporary.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf-8')
        temporary.replace(out / 'progress.json')
        print(json.dumps({k: row[k] for k in ('index', 'component', 'status')}, ensure_ascii=False), flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    parser.add_argument('--parameter-map', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--cli', required=True)
    args = parser.parse_args()
    capture = read(args.capture)
    result = run(capture, read(args.parameter_map) if args.parameter_map else capture, args.out, args.cli)
    print(json.dumps(result['counts']))


if __name__ == '__main__':
    main()
