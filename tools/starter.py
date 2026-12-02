#!/usr/bin/env python3
"""Import and rebuild the starter parts (tests/starter.json) with the `autodesk2sc` program and print
one line each. `--record` writes the result into tests/starter.json as the expectation the tests
hold the importer to. Paths in starter.json are relative to the project folder."""
import json, os, subprocess, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc

BBOX_ONLY = 'bbox only: '


def run_part(rel, out, cache=None):
    """Release, rebuild, reference verdict (`exact`, `within tolerance`, `differs`, `none`), bounding-box check
    (`shape`, weak), feature and loss counts of one part, from the report `autodesk2sc` writes. With `cache`
    (a folder of `autodesk2sc --cache`) SolidCraft is asked only for what it has not answered there."""
    path = os.path.join(ROOT, rel)
    name = os.path.splitext(os.path.basename(rel))[0]
    run = subprocess.run([autodesk2sc.tool(), path, '-o', out] + (['--cache', cache] if cache else []), capture_output=True, text=True, encoding='utf-8', errors='replace')
    report = os.path.join(out, name + '.report.json')
    if not os.path.exists(report):
        raise autodesk2sc.FormatError(autodesk2sc._last_line(run.stderr, run.stdout))
    r = json.load(open(report, encoding='utf-8'))
    ref, rebuild, feats, loss = r.get('reference') or {}, r.get('rebuild') or {}, r['features'], r['loss']
    reference = ref.get('verdict') if ref.get('kind') == 'stored solid' and ref.get('verdict') in ('exact', 'within tolerance', 'differs') else 'none'
    shape = ref.get('bbox_only') or 'unknown'
    return {'release': r['release']['year'], 'rebuild': bool(rebuild.get('ok')), 'message': rebuild.get('message', ''),
            'reference': reference, 'differences': ref.get('differences') or ref.get('blocked') or [],
            'shape': shape[len(BBOX_ONLY):] if shape.startswith(BBOX_ONLY) else shape,
            'features': sum(feats.values()), 'features_built': sum(v for k, v in feats.items() if k != 'unsupported') - sum(l['code'] in ('feature-error', 'mirror-source') for l in loss),
            'losses': len(loss), 'loss_items': loss}


if __name__ == '__main__':
    path = os.path.join(ROOT, 'tests', 'starter.json'); spec = json.load(open(path))
    out = os.path.join(ROOT, 'out', 'starter'); os.makedirs(out, exist_ok=True)
    for p in spec['parts']:
        if not os.path.exists(os.path.join(ROOT, p['file'])):
            print('%-26s missing' % os.path.basename(p['file'])[:26]); continue
        try: r = run_part(p['file'], out)
        except Exception as e:
            print('%-26s FAILED %s: %s' % (os.path.basename(p['file'])[:26], type(e).__name__, str(e)[:90])); continue
        print('%-26s %s  rebuild %-5s reference %-16s bbox %-8s features %d/%d  losses %d  %s' % (os.path.basename(p['file'])[:26], r['release'], r['rebuild'], r['reference'], r['shape'],
              r['features_built'], r['features'], r['losses'], '; '.join(r['differences'])[:100]))
        if '-v' in sys.argv:
            for l in r['loss_items']: print('      -', l['severity'], l['subject'], '|', l['message'][:100])
        if '--record' in sys.argv:
            old = p.get('expect', {})
            p['expect'] = {'release': r['release'], 'rebuild': r['rebuild'], 'reference': r['reference'], 'shape': r['shape'], 'features_built': r['features_built'],
                           'max_losses': min(r['losses'], old.get('max_losses', r['losses']))}
    if '--record' in sys.argv: json.dump(spec, open(path, 'w'), indent=1)
