"""Faces that wind round their axis more than a turn are written to STEP in half turns
(docs/inventor/MAPPING.md "Winding faces in half turns"): the two solids of the unit tests in
crates/inventor-core/src/winding.rs, a cylinder and a cone frustum whose sides are two faces between
two helices of 2 turns (each face 2.5 turns), measured by SolidCraft against the frustum's
volume and area (needs cargo and solidcraft-cli)."""
import json, math, os, shutil, subprocess, sys, tempfile, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc


def frustum(r0, r1, h):
    volume = math.pi * h * (r0 * r0 + r0 * r1 + r1 * r1) / 3
    area = math.pi * (r0 + r1) * math.hypot(r1 - r0, h) + math.pi * (r0 * r0 + r1 * r1)
    return volume, area


@unittest.skipUnless(shutil.which('cargo') and shutil.which(autodesk2sc.CLI), 'needs cargo and solidcraft-cli')
class WindingFaces(unittest.TestCase):
    def test_half_turns_measure_as_the_frustum(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, WINDING_STEP_DIR=tmp)
            subprocess.run(['cargo', 'test', '-q', '-p', 'inventor-core', '--lib', 'write_winding_bands', '--', '--ignored'],
                           cwd=ROOT, env=env, check=True, capture_output=True)
            for name, r1 in [('cylinder', 10.0), ('cone', 6.0)]:
                path = os.path.join(tmp, name + '.step')
                with open(path) as f:
                    text = f.read()
                # 2 discs and 2 × 6 pieces, each piece its own surface
                self.assertEqual(text.count('=ADVANCED_FACE('), 14)
                self.assertEqual(text.count('=CYLINDRICAL_SURFACE(' if name == 'cylinder' else '=CONICAL_SURFACE('), 12)
                r = subprocess.run([autodesk2sc.CLI, 'eval', path], capture_output=True, text=True, cwd=tmp, timeout=120)
                self.assertEqual(r.returncode, 0, r.stderr[-500:])
                measured = json.loads(r.stdout)
                volume, area = frustum(10.0, r1, 12.0)
                self.assertEqual(measured['body_count'], 1)
                self.assertAlmostEqual(measured['total']['volume_mm3'] / volume, 1, places=9, msg=name)
                self.assertAlmostEqual(measured['total']['area_mm2'] / area, 1, places=9, msg=name)
                self.assertIsNone(measured['timeline'][0]['warning'], name)


if __name__ == '__main__':
    unittest.main()
