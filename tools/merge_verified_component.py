"""Stage a verified single-component feature history inside an imported assembly.

Experimental preparation tool, not the installed plugin. The staged assembly must
be opened, measured and edited in SolidCraft before being accepted.
"""
import argparse
from copy import deepcopy
import json
from pathlib import Path
import re
import zipfile


def read(path):
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as source:
            document = json.loads(source.read('document.json'))
            for feature in document.get('features', []):
                blob = feature.pop('step_blob', None)
                if blob is not None:
                    feature['step'] = source.read(blob).decode('utf-8')
            return document
    return json.loads(path.read_text(encoding='utf-8-sig'))


def object_ids(value):
    if isinstance(value, dict):
        if isinstance(value.get('id'), int):
            yield value['id']
        for child in value.values():
            yield from object_ids(child)
    elif isinstance(value, list):
        for child in value:
            yield from object_ids(child)


def merge(assembly, native, report, component):
    if report.get('component') != component or not report.get('geometry_verified_against_fusion_api'):
        raise ValueError('A successful geometry verification for this component is required.')
    components = [c for c in assembly.get('components', []) if c['name'] == component]
    if len(components) != 1 or native.get('components') or native.get('occurrences'):
        raise ValueError('Require a unique target and a standalone native component.')
    owner = components[0]['id']
    positions = [i for i, f in enumerate(assembly['features']) if f.get('component') == owner]
    if len(positions) != 1 or assembly['features'][positions[0]]['type'] != 'import':
        raise ValueError('Only a component with one imported solid feature can be replaced.')
    allowed = {'sketch', 'extrude', 'pattern', 'mirror', 'fillet'}
    if any(f['type'] not in allowed for f in native['features']):
        raise ValueError('Feature reference remapping is not implemented for this history.')
    existing = {p['name'] for p in assembly.get('params', [])}
    if existing.intersection(p['name'] for p in native.get('params', [])):
        raise ValueError('Parameter names collide; automatic renaming would change dependencies.')
    aliases = {name for feature in assembly['features'] for name in feature.get('param_names', [])}
    if aliases.intersection(p['name'] for p in native.get('params', [])):
        raise ValueError('Incoming parameters collide with assembly model parameter aliases.')
    offset = max(object_ids(assembly), default=0) + 1
    mapping = {f['id']: f['id'] + offset for f in native['features']}

    def topology(value):
        if isinstance(value, str):
            return re.sub(r'\bF(\d+):', lambda m: 'F' + str(mapping[int(m[1])]) + ':', value)
        if isinstance(value, list):
            return [topology(v) for v in value]
        if isinstance(value, dict):
            return {k: topology(v) for k, v in value.items()}
        return value

    features = []
    for original in native['features']:
        feature = topology(original)
        feature['id'] = mapping[original['id']]
        feature['component'] = owner
        if isinstance(feature.get('sketch'), int):
            feature['sketch'] = mapping[feature['sketch']]
        if 'features' in feature:
            feature['features'] = [mapping[i] for i in feature['features']]
        features.append(feature)
    result = deepcopy(assembly)
    at = positions[0]
    result['features'][at:at + 1] = features
    result.setdefault('params', []).extend(deepcopy(native.get('params', [])))
    metadata = result.setdefault('metadata', {})
    incoming = deepcopy(native.get('metadata', {}))
    root = 'io.github.threedetalki.fusion_import'
    if root in metadata and incoming.get(root) != metadata[root]:
        # Preserve the assembly source archive and the component's independent
        # archive. Rewrite chunk references together with their metadata keys.
        namespace = root + '.component_' + str(owner)
        def namespaced(value):
            if isinstance(value, str) and (value == root or value.startswith(root + '.')):
                return namespace + value[len(root):]
            if isinstance(value, list):
                return [namespaced(v) for v in value]
            if isinstance(value, dict):
                return {k: namespaced(v) for k, v in value.items()}
            return value
        incoming = {(namespace + key[len(root):] if key == root or key.startswith(root + '.') else key):
                    namespaced(value) for key, value in incoming.items()}
    for key, value in incoming.items():
        if key in metadata and metadata[key] != value:
            raise ValueError('Source metadata would be overwritten: ' + key)
        metadata[key] = deepcopy(value)
    result['next_id'] = max(object_ids(result), default=0) + 1
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('assembly', type=Path)
    parser.add_argument('native', type=Path)
    parser.add_argument('--report', type=Path, required=True)
    parser.add_argument('--component', required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = merge(read(args.assembly), read(args.native), read(args.report), args.component)
    with args.out.open('x', encoding='utf-8') as target:
        json.dump(result, target, ensure_ascii=False, indent=1)
    print('Candidate written; assembly geometry and parameter edits still require verification.')


if __name__ == '__main__':
    main()
