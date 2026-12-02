"""Joints written into an assembly's design (docs/inventor/MAPPING.md "Assemblies: writing joints"), from a
plan made by hand with the fixture part `bar.ipt` (no Inventor assembly made for the project
exists): one joint of each kind (rigid, rotational, slider, cylindrical, planar, ball), each with
the second bar placed where its frame stands as the joint asks of it; limits that are carried
(both in use, the joint between them), limits that are not (one of the two in use; the joint
outside them) and a stored slide that is not where the parts stand, each named; one joint whose
frames do not coincide (left out) and one whose two sides are the same occurrence, which
SolidCraft refuses. The design must hold the eight as SolidCraft's joints with no conflict, and
every occurrence must stand where the plan puts it.
Needs the built `autodesk2sc` and solidcraft-cli (seconds)."""
import json, math, os, subprocess, sys, tempfile, unittest, zipfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc

FIX = os.path.join(ROOT, 'tests', 'fixtures')
# bar.ipt: a plate between z -15 and 15 with a hole at (250, 96.98)
HOLE = [250, 96.98334190946949]
X, Y, Z = [1, 0, 0], [0, 1, 0], [0, 0, 1]
# the frames in the part: at the hole's centre on the top face, z out of it; on the bottom face
TOP = {'origin': HOLE + [15], 'z': Z, 'x': X}
BOTTOM = {'origin': HOLE + [-15], 'z': [0, 0, -1], 'x': X}


def add(a, b, k=1.0): return [p + k * q for p, q in zip(a, b)]
def cross(a, b): return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
def dot(a, b): return sum(p * q for p, q in zip(a, b))


def about(axis, deg, v):
    """v turned by deg about the unit vector axis."""
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    return add(add([c * p for p in v], cross(axis, v), s), axis, dot(axis, v) * (1 - c))


def asked(base, at, turn=0.0, flipped=False):
    """Where side 1's frame stands when side 2's is `base`: its origin at `at` in base's axes, its
    x turned by `turn` degrees from base's about base's z, its z as base's or against it."""
    x, z = base['x'], base['z']
    y = cross(z, x)
    origin = add(add(add(base['origin'], x, at[0]), y, at[1]), z, at[2])
    return {'origin': origin, 'x': about(z, turn, x), 'z': [-v for v in z] if flipped else z}


def columns(f): return [f['x'], cross(f['z'], f['x']), f['z']]


def placed(name, own, world, **more):
    """The occurrence of a bar whose frame `own` (in the part) stands at `world`."""
    o, w = columns(own), columns(world)
    r = [[sum(w[k][i] * o[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    t = [world['origin'][i] - dot(r[i], own['origin']) for i in range(3)]
    return dict({'name': name, 'part': 'bar', 'rotation': r, 'translation_mm': t}, **more)


def away(f, by): return dict(f, origin=add(f['origin'], by))
def side(path, frame): return {'occurrence': path, 'frame': frame}


# every second bar stands 1000 mm further along y, so that no two touch: the joints' frames are
# those of bar:1 moved with them (side 2 is then bar:1's top frame moved, given on the part
# `base:N`, a bar that stands there)
def row(n): return [0, 1000.0 * n, 0]


def pair(n, kind, name, at, turn=0.0, flipped=False, **more):
    """The two occurrences and the joint of row n: `base:n` moved along y, `bar:n` placed where
    its bottom frame stands as the joint asks."""
    base = away(TOP, row(n))
    occurrences = [{'name': 'base:%d' % n, 'part': 'bar', 'translation_mm': row(n)},
                   placed('bar:%d' % n, BOTTOM, asked(base, at, turn, flipped))]
    j = dict({'kind': kind, 'name': name, 'flipped': flipped,
              'sides': [side(['bar:%d' % n], BOTTOM), side(['base:%d' % n], TOP)]}, **more)
    return occurrences, j


ROWS = [
    # the frames equal but for the gap along z
    pair(1, 'rigid', 'Rigid:1', [0, 0, 5], gap_mm=5),
    # flipped, turned 40 degrees; the limits (start and end in no order) hold it
    pair(2, 'rotational', 'Rotational:1', [0, 0, 0], 40, True, angle_deg=40, angle_limits_deg=[90, -10]),
    # slides along the frames' x: 12 mm along, 3 mm gap along z
    pair(3, 'slider', 'Slider:1', [12, 0, 3], gap_mm=3, slide_mm=12, slide_limits_mm=[0, 50]),
    # turned 25 degrees and 7 mm along the axis; the file says 9 mm, and only one limit is in use
    pair(4, 'cylindrical', 'Cylindrical:1', [0, 0, 7], 25, True, angle_deg=25, slide_mm=9,
         slide_limits_mm=[0, 20], slide_limits_mm_in_use=[True, False]),
    # anywhere in the plane, turned
    pair(5, 'planar', 'Planar:1', [30, -20, 0], 15),
    # the frames do not coincide: turned 10 degrees
    pair(7, 'rigid', 'Rigid:2', [0, 0, 0], 10),
]
OCCURRENCES = [o for occurrences, _ in ROWS for o in occurrences]
JOINTS = [j for _, j in ROWS]
# a second joint on the bars of row 2: its limits do not hold the angle they stand at
JOINTS.append({'kind': 'rotational', 'name': 'Rotational:2', 'flipped': True, 'angle_deg': 40, 'angle_limits_deg': [50, 90],
               'sides': [side(['bar:2'], BOTTOM), side(['base:2'], TOP)]})
# a ball joint to a bar inside a sub-assembly: one point, the bar turned any way
BALL = {'origin': add(TOP['origin'], row(6)), 'x': about(Z, 20, about(X, 35, X)), 'z': about(Z, 20, about(X, 35, Z))}
OCCURRENCES += [{'name': 'base:6', 'part': 'bar', 'translation_mm': row(6)}, {'name': 'sub:1', 'assembly': 1, 'translation_mm': [0, 0, 0]}]
JOINTS.append({'kind': 'ball', 'name': 'Ball:1', 'sides': [side(['sub:1', 'bar:6'], BOTTOM), side(['base:6'], TOP)]})
# both sides on one occurrence: SolidCraft refuses it
JOINTS.append({'kind': 'rigid', 'name': 'Rigid:3', 'sides': [side(['base:1'], TOP), side(['base:1'], TOP)]})

PLAN = {
    'parts': {'bar': os.path.join(FIX, 'bar.ipt')},
    'assemblies': [
        {'name': 'top', 'occurrences': [{'name': 'bar:0', 'part': 'bar', 'grounded': True, 'translation_mm': [0, -1000, 0]}] + OCCURRENCES},
        {'name': 'sub', 'occurrences': [placed('bar:6', BOTTOM, BALL)]}],
    'constraints': JOINTS}

WRITTEN = ['Ball:1', 'Cylindrical:1', 'Planar:1', 'Rigid:1', 'Rotational:1', 'Rotational:2', 'Slider:1']


class Joints(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        plan = os.path.join(cls.tmp.name, 'plan.json')
        with open(plan, 'w') as f: json.dump(PLAN, f)
        cls.out = os.path.join(cls.tmp.name, 'out')
        cls.ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', cls.out], capture_output=True, text=True)
        with open(os.path.join(cls.out, 'plan.report.json')) as f: cls.report = json.load(f)
        with open(os.path.join(cls.out, 'plan.document.json')) as f: cls.doc = json.load(f)

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def test_the_joints_that_hold_are_written(self):
        self.assertEqual(self.ran.returncode, 0, self.ran.stdout + self.ran.stderr)
        c = self.report['totals']['constraints']
        self.assertEqual((c['read'], c['written']), (9, 7), c)
        self.assertEqual(c['written_by_rule'], {'ball': 1, 'cylindrical': 1, 'planar': 1, 'revolute': 2, 'rigid': 1, 'slider': 1})
        self.assertEqual(c['left_out'], {'assembly-constraint-not-satisfied': 1, 'assembly-constraint-refused': 1})
        by = {j['name']: j for j in self.doc['assembly']['joints']}
        self.assertEqual(sorted(by), WRITTEN)
        self.assertEqual({n: j['kind'] for n, j in by.items()},
                         {'Ball:1': 'ball', 'Cylindrical:1': 'cylindrical', 'Planar:1': 'planar', 'Rigid:1': 'rigid',
                          'Rotational:1': 'revolute', 'Rotational:2': 'revolute', 'Slider:1': 'slider'})

    def test_the_values_are_those_the_parts_stand_at(self):
        by = {j['name']: j for j in self.doc['assembly']['joints']}
        self.assertAlmostEqual(math.degrees(by['Rotational:1']['values'][0]), 40, delta=1e-6)
        self.assertAlmostEqual(by['Slider:1']['values'][0], 12, delta=1e-6)
        angle, slide = by['Cylindrical:1']['values']
        self.assertAlmostEqual(math.degrees(angle), 25, delta=1e-6)
        self.assertAlmostEqual(slide, 7, delta=1e-6)        # where the bar stands, not the file's 9
        x, y, turn = by['Planar:1']['values']
        self.assertAlmostEqual(x, 30, delta=1e-6)
        self.assertAlmostEqual(y, -20, delta=1e-6)
        self.assertAlmostEqual(math.degrees(turn), 15, delta=1e-6)

    def test_limits_are_carried_where_both_are_in_use_and_hold(self):
        by = {j['name']: j for j in self.doc['assembly']['joints']}
        low, high = by['Rotational:1']['limits'][0]
        self.assertAlmostEqual(math.degrees(low), -10, delta=1e-9)
        self.assertAlmostEqual(math.degrees(high), 90, delta=1e-9)
        self.assertEqual(by['Slider:1']['limits'][0], [0.0, 50.0])
        for name in ('Rotational:2', 'Cylindrical:1'):
            self.assertFalse(any(by[name].get('limits') or []), by[name])

    def test_what_is_left_out_or_not_kept_is_named(self):
        items = {}
        for l in self.report['loss']: items.setdefault(l['code'], []).append(l['message'])
        self.assertIn('Rigid:2', ' '.join(items['assembly-constraint-not-satisfied']))
        self.assertIn('Rigid:3', ' '.join(items['assembly-constraint-refused']))
        limits = ' '.join(items['assembly-joint-limits'])
        self.assertIn('Rotational:2', limits)       # stands outside them
        self.assertIn('Cylindrical:1', limits)      # one of the two in use
        self.assertIn('only one end is in use in the file, and a SolidCraft limit needs both a minimum and a maximum', limits)
        told = [d['detail'] for d in self.report['totals']['constraints']['details']
                if d['code'] == 'assembly-joint-limits' and d['name'] == 'Cylindrical:1']
        self.assertEqual(told, ["minimum 0.0000 mm in use (the file's start); its end 20.0000 mm is not in use; the joint stands at 7.0000 mm"])
        self.assertNotIn('Rotational:1', limits)
        self.assertNotIn('Slider:1', limits)
        value = ' '.join(items['assembly-joint-value'])
        self.assertIn('Cylindrical:1', value)
        self.assertNotIn('Rotational:1', value)
        self.assertIn('9 joints read, 7 written as SolidCraft constraints and joints', ' '.join(items['assembly-constraints']))
        self.assertIn('two different occurrences', ' '.join(items['assembly-constraint-refused']))

    def test_nothing_moves_when_the_design_is_opened(self):
        self.assertTrue(self.report['rebuild']['ok'], self.report['rebuild'])
        with zipfile.ZipFile(os.path.join(self.out, 'plan.sc')) as z:
            saved = json.loads(z.read('document.json'))
        self.assertEqual(len(saved['assembly']['joints']), 7)
        before = {o['id']: o['transform'] for o in self.doc['occurrences']}
        for o in saved['occurrences']:
            for row, want in zip(o['transform'], before[o['id']]):
                for a, b in zip(row, want):
                    self.assertAlmostEqual(a, b, delta=1e-9, msg=o['name'])

    def test_solidcraft_finds_no_conflict(self):
        script = os.path.join(self.tmp.name, 'list.json')
        with open(script, 'w') as f: json.dump([{'command': 'joint.list', 'params': {'quiet': True}}], f)
        run = subprocess.run(['solidcraft-cli', 'run', script, '--in', os.path.join(self.out, 'plan.document.json'), '--results'],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        listed = json.loads(run.stdout)[0]
        self.assertEqual((listed['conflicts'], listed['errors']), ([], []))


def variants():
    """Every kind aligned and flipped, with gaps, turns and slides of both signs."""
    rows = []
    for flipped in (False, True):
        for sign in (1, -1):
            for kind, at, turn, more in [
                    ('rigid', [0, 0, 5 * sign], 0, dict(gap_mm=5 * sign)),
                    ('rotational', [0, 0, 4 * sign], 35 * sign, dict(gap_mm=4 * sign, angle_deg=35 * sign)),
                    ('slider', [12 * sign, 0, 3 * sign], 0, dict(gap_mm=3 * sign, slide_mm=12 * sign)),
                    ('cylindrical', [0, 0, 7 * sign], 25 * sign, dict(angle_deg=25 * sign, slide_mm=7 * sign)),
                    ('planar', [30 * sign, -20, 6 * sign], 15 * sign, dict(gap_mm=6 * sign)),
                    ('ball', [0, 0, 0], 50 * sign, {})]:
                name = '%s %s %+d' % (kind, 'flipped' if flipped else 'aligned', sign)
                rows.append(pair(len(rows) + 1, kind, name, at, turn, flipped, **more))
    return rows


class EveryKindBothWays(unittest.TestCase):
    """SolidCraft measures a joint's gap, angle and slide as the file does, whichever way the
    frames look at each other and whatever the sign: it finds each joint to hold and solves the
    very values the plan was made from."""

    def test_solidcraft_solves_the_values_of_the_file(self):
        rows = variants()
        asked = {j['name']: j for _, j in rows}
        plan = {'parts': PLAN['parts'], 'assemblies': [{'name': 'top', 'occurrences': [o for both, _ in rows for o in both]}],
                'constraints': list(asked.values())}
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, 'plan.json'), 'w') as f: json.dump(plan, f)
            ran = subprocess.run([autodesk2sc.tool(), os.path.join(tmp, 'plan.json'), '--plan', '-o', os.path.join(tmp, 'out')], capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            with open(os.path.join(tmp, 'out', 'plan.report.json')) as f: report = json.load(f)
            with open(os.path.join(tmp, 'out', 'plan.document.json')) as f: doc = json.load(f)
        c = report['totals']['constraints']
        self.assertEqual((c['read'], c['written'], c['left_out']), (24, 24, {}), c)
        self.assertNotIn('joint_notes', c)
        for j in doc['assembly']['joints']:
            want, kind, values = asked[j['name']], j['kind'], j['values']
            # flipped in the file is SolidCraft's plain joint; a slider is always asked with equal frames
            self.assertEqual(bool(j.get('flip')), kind == 'slider' or not want['flipped'], j['name'])
            if kind in ('rigid', 'revolute', 'planar'):
                self.assertAlmostEqual(j['offset'], want['gap_mm'], delta=1e-9, msg=j['name'])
            if kind == 'slider':
                self.assertAlmostEqual(j['offset_xy'][0], want['gap_mm'], delta=1e-9, msg=j['name'])
                self.assertAlmostEqual(values[0], want['slide_mm'], delta=1e-6, msg=j['name'])
            if kind in ('revolute', 'cylindrical'):
                self.assertAlmostEqual(math.degrees(values[0]), want['angle_deg'], delta=1e-6, msg=j['name'])
            if kind == 'cylindrical':
                self.assertAlmostEqual(values[1], want['slide_mm'], delta=1e-6, msg=j['name'])


def same(a, b, path=''):
    """Where two saved joints differ (ids aside; numbers within 1e-9, angles a whole turn apart alike)."""
    if isinstance(a, dict) and isinstance(b, dict):
        return [d for k in set(a) | set(b) if k != 'id' for d in same(a.get(k), b.get(k), path + '.' + k)]
    if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        return [d for i, (x, y) in enumerate(zip(a, b)) for d in same(x, y, '%s[%d]' % (path, i))]
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        off = abs(a - b)
        return [] if off < 1e-9 or abs(off - 2 * math.pi) < 1e-9 else [(path, a, b)]
    return [] if a == b else [(path, a, b)]


class ThePluginsRoute(unittest.TestCase):
    """The plugin cannot make a joint through SolidCraft (`evaluate` opens and measures only), so
    `autodesk2sc --as-plugin` writes each joint as SolidCraft saves it and proves it on a stand-in
    design (docs/inventor/MAPPING.md "Assemblies: joints in the plugin"): the joints must be the very ones
    SolidCraft saves on the command line, for every kind both ways, and the design must open
    without a conflict."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        rows = variants()
        both = {'parts': PLAN['parts'], 'assemblies': [{'name': 'top', 'occurrences': PLAN['assemblies'][0]['occurrences'] + [
            dict(o, name='v' + o['name'], translation_mm=add(o.get('translation_mm', [0, 0, 0]), [0, 0, 5000])) for os_, _ in rows for o in os_]},
            PLAN['assemblies'][1]], 'constraints': PLAN['constraints']}
        # the variants stand 5000 mm higher and are named v...: their sides follow
        both['constraints'] = PLAN['constraints'] + [dict(j, sides=[dict(s, occurrence=['v' + s['occurrence'][0]]) for s in j['sides']]) for _, j in rows]
        cls.out = {}
        with open(os.path.join(cls.tmp.name, 'plan.json'), 'w') as f: json.dump(both, f)
        for route, more in (('cli', []), ('plugin', ['--as-plugin'])):
            out = os.path.join(cls.tmp.name, route)
            ran = subprocess.run([autodesk2sc.tool(), os.path.join(cls.tmp.name, 'plan.json'), '--plan', '-o', out] + more, capture_output=True, text=True)
            assert ran.returncode == 0, ran.stdout + ran.stderr
            with open(os.path.join(out, 'plan.report.json')) as f: report = json.load(f)
            with open(os.path.join(out, 'plan.document.json')) as f: doc = json.load(f)
            cls.out[route] = (report, doc, out)

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def test_the_joints_are_those_solidcraft_saves(self):
        cli = {j['name']: j for j in self.out['cli'][1]['assembly']['joints']}
        plugin = {j['name']: j for j in self.out['plugin'][1]['assembly']['joints']}
        self.assertEqual(sorted(plugin), sorted(cli))
        self.assertEqual(len(plugin), 31)
        for name, j in plugin.items():
            self.assertEqual(same(j, cli[name]), [], name)

    def test_what_is_left_out_is_named_as_on_the_command_line(self):
        c = self.out['plugin'][0]['totals']['constraints']
        self.assertEqual((c['read'], c['written']), (33, 31), c)
        self.assertEqual(c['left_out'], {'assembly-constraint-not-satisfied': 1, 'assembly-constraint-refused': 1})
        items = {}
        for l in self.out['plugin'][0]['loss']: items.setdefault(l['code'], []).append(l['message'])
        self.assertIn('Rigid:2', ' '.join(items['assembly-constraint-not-satisfied']))
        self.assertIn('Rigid:3', ' '.join(items['assembly-constraint-refused']))
        self.assertIn('two different occurrences', ' '.join(items['assembly-constraint-refused']))
        with open(os.path.join(self.out['plugin'][2], 'plan.plugin.json')) as f: given = json.load(f)
        self.assertEqual(given['gives'], 'assembly')
        self.assertTrue(given['report']['details']['check']['joints_proof_opened'])

    def test_solidcraft_finds_no_conflict_in_the_plugins_design(self):
        doc = self.out['plugin'][1]
        self.assertEqual(len(doc['assembly']['rigid_groups']), 1)
        script = os.path.join(self.tmp.name, 'list.json')
        with open(script, 'w') as f: json.dump([{'command': 'joint.list', 'params': {'quiet': True}}], f)
        run = subprocess.run(['solidcraft-cli', 'run', script, '--in', os.path.join(self.out['plugin'][2], 'plan.document.json'), '--results'],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        listed = json.loads(run.stdout)[0]
        self.assertEqual((listed['conflicts'], listed['errors']), ([], []))


if __name__ == '__main__':
    unittest.main()
