"""tools/run_tests.py: a failing test and a module that does not load fail the run and are named;
a class with `setUpClass` runs in one process (on a tests folder of this test's own)."""
import os, subprocess, sys, tempfile, unittest
RUNNER = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools', 'run_tests.py')

GOOD = '''import os, unittest
class Alone(unittest.TestCase):
    def test_a(self): pass
    def test_b(self): self.skipTest('not today')
class Together(unittest.TestCase):
    @classmethod
    def setUpClass(cls): cls.pid = os.getpid()
    def test_c(self): self.assertEqual(self.pid, os.getpid())
    def test_d(self): self.assertEqual(self.pid, os.getpid())
'''
BAD = '''import unittest
class Broken(unittest.TestCase):
    def test_e(self): self.assertEqual(1, 2, 'one is not two')
'''


def run(files):
    with tempfile.TemporaryDirectory() as tmp:
        for name, text in files.items():
            with open(os.path.join(tmp, name), 'w') as f: f.write(text)
        ran = subprocess.run([sys.executable, RUNNER, '--tests', tmp, '--jobs', '2'], capture_output=True, text=True)
    return ran.returncode, ran.stdout + ran.stderr


class Runner(unittest.TestCase):
    def test_all_pass(self):
        code, said = run({'test_good.py': GOOD})
        self.assertEqual(code, 0, said)
        self.assertIn('OK: ran 4 tests', said)
        self.assertIn('0 failed, 1 skipped', said)

    def test_a_failure_and_a_module_that_does_not_load_fail_the_run(self):
        code, said = run({'test_good.py': GOOD, 'test_bad.py': BAD, 'test_gone.py': 'import no_such_module_here\n'})
        self.assertEqual(code, 1, said)
        self.assertIn('FAILED: test_bad.Broken.test_e', said)
        self.assertIn('one is not two', said)
        self.assertIn('FAILED: test_gone', said)
        self.assertIn('no_such_module_here', said)
        self.assertIn('2 failed', said)


if __name__ == '__main__':
    unittest.main()
