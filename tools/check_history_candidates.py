"""Compare reconstructed single-extrude components with measured stored solids and perturb their driving length."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import math
import os
from pathlib import Path
import re
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('inventory', type=Path)
    parser.add_argument('reference_report', type=Path)
    parser.add_argument('--cli', required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    records = json.loads(args.inventory.read_text(encoding='utf-8'))['components']
    stored = json.loads(args.reference_report.read_text(encoding='utf-8'))
    env = dict(os.environ, RUST_LOG='warn')

    def evaluate(path, destination, parameter=None):
        cmd = [args.cli, 'eval', str(path), '--json-out', str(destination), '--quiet']
        if parameter:
            cmd += ['--param', parameter]
        result = subprocess.run(cmd, capture_output=True, encoding='utf-8', errors='replace', env=env)
        if result.returncode:
            raise RuntimeError((result.stderr or result.stdout)[-2000:])
        return json.loads(destination.read_text(encoding='utf-8-sig'))

    def check(record):
        path = Path(record['document'])
        row = {'name': record['name'], 'id': record['id'], 'status': 'failed'}
        try:
            doc = json.loads(path.read_text(encoding='utf-8'))
            originals = [b for p in stored['parts'] if p['component'] == record['name']
                         for b in (p.get('alone') or {}).get('bodies', [])]
            measured = evaluate(path, args.out / (str(record['id']) + '.baseline.json'))
            bodies = measured.get('bodies', [])
            row['body_count'] = len(bodies)
            same = len(bodies) == len(originals) and bool(originals)
            for a, b in zip(sorted(originals, key=lambda x: x['volume']), sorted(bodies, key=lambda x: x.get('volume_mm3', 0))):
                same &= math.isclose(a['volume'], b.get('volume_mm3', 0), rel_tol=1e-5, abs_tol=1e-3)
                same &= math.isclose(a['area'], b.get('area_mm2', 0), rel_tol=1e-5, abs_tol=1e-3)
                oldbox = a['bbox']
                newbox = [b.get('bbox', {}).get('min', []), b.get('bbox', {}).get('max', [])]
                same &= all(len(x) == len(y) and all(abs(u-v) <= 1e-3 for u, v in zip(x, y)) for x, y in zip(oldbox, newbox))
                oldcenter, newcenter = a['center'], b.get('center_of_mass', [])
                same &= len(oldcenter) == len(newcenter) == 3 and all(abs(u-v) <= 1e-3 for u, v in zip(oldcenter, newcenter))
            row['matches_stored_geometry'] = bool(same)
            extrudes = [f for f in doc['features'] if f['type'] == 'extrude']
            if len(extrudes) != 1:
                raise RuntimeError('The proportional length perturbation check requires one extrude.')
            expression = extrudes[0]['extent']['distance']
            used = set(re.findall(r'\b[A-Za-z_]\w*\b', expression))
            parameter = next((p for p in reversed(doc['params']) if p['name'] in used), None)
            if parameter is None:
                raise RuntimeError('No driving parameter in the extrude expression.')
            change = parameter['name'] + '=(' + parameter['expr'] + ')*1.1'
            changed = evaluate(path, args.out / (str(record['id']) + '.changed.json'), change)
            ratio = changed['total']['volume_mm3'] / measured['total']['volume_mm3']
            row.update(parameter=parameter['name'], volume_ratio=ratio,
                       rebuilds=math.isclose(ratio, 1.1, rel_tol=1e-5))
            row['status'] = 'checked' if same and row['rebuilds'] else 'differs'
        except Exception as error:
            row['error'] = str(error)
        return row

    candidates = [r for r in records if r['status'] == 'candidate']
    with ThreadPoolExecutor(max_workers=2) as pool:
        rows = list(pool.map(check, candidates))
    result = {'components': rows}
    (args.out / 'checks.json').write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf-8')
    print(json.dumps({'candidates': len(rows), 'checked': sum(r['status'] == 'checked' for r in rows)}, ensure_ascii=False))
    return 0 if rows and all(r['status'] == 'checked' for r in rows) else 1


if __name__ == '__main__':
    raise SystemExit(main())
