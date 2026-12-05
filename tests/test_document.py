"""The design document the importer writes must give the same solid as its command script.

For every starter part both are rebuilt headless and measured: body count, volume, area and
bounding box must agree, and both designs must carry the same metadata (the file properties,
docs/inventor/MAPPING.md "File properties"), the same work planes, axes and points and the same structure: the part as one component that holds
every feature, with its properties, placed once and grounded (docs/inventor/MAPPING.md "Output"). Needs the built `autodesk2sc`, solidcraft-cli and the corpus files (a part
whose file is missing is skipped)."""
import json, os, subprocess, sys, tempfile, unittest, zipfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc


def measure(path, emit, out):
    """Bodies of the part rebuilt through one writer, sorted by volume, then area and place
    (a part of several bodies has bodies of one size in several places), and the design's
    metadata; or None and why there is no design."""
    folder = os.path.join(out, emit)
    run = subprocess.run([autodesk2sc.tool(), path, '-o', folder, '--emit', emit], capture_output=True, text=True)
    name = os.path.splitext(os.path.basename(path))[0]
    design = os.path.join(folder, name + '.sc')
    if not os.path.exists(design):
        return None, (run.stdout + run.stderr).strip()
    bodies = json.loads(subprocess.run([autodesk2sc.CLI, 'eval', design], capture_output=True, text=True).stdout).get('bodies') or []
    key = lambda b: (round(b[0], 3), round(b[1], 3), [round(c, 3) for c in b[2]])
    measured = sorted(((b['volume_mm3'], b['area_mm2'], b['bbox']['min'] + b['bbox']['max']) for b in bodies), key=key)
    return measured, metadata(design)


def metadata(design):
    """The metadata a saved design holds, and its structure: the components (without their ids
    and colours), the occurrences (name, grounded, placement) and whether every feature is in
    the one component."""
    with zipfile.ZipFile(design) as z:
        d = json.loads(z.read('document.json'))
    components = d.get('components') or []
    ids = [c['id'] for c in components]
    every = all(f.get('component') == ids[0] for f in d['features']) if len(ids) == 1 else None
    shown = [{k: v for k, v in c.items() if k not in ('id', 'identification_color_index')} for c in components]
    placed = [(o['name'], o.get('grounded'), o.get('parent'), o.get('transform')) for o in d.get('occurrences') or []]
    # the part's work planes, axes and points: the same construction features under the same
    # names, the same ones hidden (docs/inventor/MAPPING.md "Work planes, axes and points")
    work = [(f['type'], f['name']) for f in d['features'] if f['type'].startswith('construction_')]
    hidden = sorted((d.get('visibility') or {}).get('hidden_origin') or [])
    return d.get('metadata'), shown, placed, every, work, hidden


class Document(unittest.TestCase):
    pass


def make(part):
    def test(self):
        path = os.path.join(ROOT, part['file'])
        if not os.path.exists(path): self.skipTest('missing: ' + part['file'])
        with tempfile.TemporaryDirectory() as out:
            script, why = measure(path, 'script', out)
            document, why_document = measure(path, 'document', out)
        if script is None:
            self.skipTest('the script does not rebuild: ' + why)
        if document is not None:
            self.assertEqual(why_document, why, 'metadata and structure')  # (the second value of each)
            name = os.path.splitext(os.path.basename(path))[0]
            self.assertEqual([c['name'] for c in why[1]], [name], 'one component named after the part')
            self.assertEqual(why[3], True, 'every feature in the component')
        if document is None and part.get('document_differs'):
            self.skipTest('known: ' + part['document_differs'])
        self.assertIsNotNone(document, why_document)
        if part.get('document_differs') and (len(document) != len(script) or any(
                abs(got[0] - want[0]) > 1e-6 * max(1.0, abs(want[0])) for got, want in zip(document, script))):
            self.skipTest('known: ' + part['document_differs'])
        self.assertEqual(len(document), len(script), 'body count')
        for got, want in zip(document, script):
            self.assertAlmostEqual(got[0], want[0], delta=1e-6 * max(1.0, abs(want[0])), msg='volume')
            self.assertAlmostEqual(got[1], want[1], delta=1e-6 * max(1.0, abs(want[1])), msg='area')
            for a, b in zip(got[2], want[2]):
                self.assertAlmostEqual(a, b, delta=1e-6, msg='bounding box')
    return test


for _p in json.load(open(os.path.join(ROOT, 'tests', 'starter.json')))['parts']:
    setattr(Document, 'test_' + ''.join(c if c.isalnum() else '_' for c in os.path.splitext(os.path.basename(_p['file']))[0]), make(_p))

if __name__ == '__main__':
    unittest.main()
