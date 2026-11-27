#!/usr/bin/env python3
"""A stand-in for `solidcraft-cli run` (tests/test_assembly_nested_time.py): every feature of the
design takes STANDIN_MS ms in the timeline, and the first `assembly.constraint.create` of a script
is refused as SolidCraft refuses one ("error: step N (...)" on stderr, `{results, error}` in the
--json-out file); with STANDIN_REFUSE=after-save only one after a `file.save` (the constraints of
sub-assemblies after the importer's checkpoint), the others are made (no joint); with
STANDIN_REFUSE=none every one is made (no joint). `file.save`
writes a document without joints. Each call is logged to STANDIN_LOG as its commands' names."""
import json, os, sys

args = sys.argv[1:]
if not args or args[0] != 'run':
    sys.exit(0)
script = json.load(open(args[1]))
doc = json.load(open(args[args.index('--in') + 1]))
out = args[args.index('--json-out') + 1]
with open(os.environ['STANDIN_LOG'], 'a') as f:
    f.write(json.dumps([c['command'] for c in script]) + '\n')
ms = float(os.environ['STANDIN_MS'])
features = doc.get('features', [])
timeline = [{'id': f.get('id'), 'name': f.get('name'), 'ms': ms, 'error': None, 'warning': None} for f in features]
after_save = os.environ.get('STANDIN_REFUSE') == 'after-save'
saved = False
results = []
for i, c in enumerate(script):
    k = c['command']
    if k == 'document.inspect': results.append({'timeline': timeline})
    elif k == 'inspect.measure': results.append({'body_count': len(features), 'bodies': []})
    elif k == 'assembly.constraint.create' and (os.environ.get('STANDIN_REFUSE') == 'none' or (after_save and not saved)): results.append({})
    elif k == 'assembly.constraint.create':
        why = 'joint origin: no planar face there'
        json.dump({'results': results, 'error': {'step': i + 1, 'command': k, 'error': why}}, open(out, 'w'))
        print('error: step %d (%s): %s' % (i + 1, k, why), file=sys.stderr)
        sys.exit(1)
    elif k == 'joint.list': results.append({'conflicts': []})
    elif k == 'file.save':
        json.dump({'assembly': {'joints': []}}, open(c['params']['path'], 'w'))
        saved = True
        results.append({})
    else: results.append({})
json.dump(results, open(out, 'w'))
