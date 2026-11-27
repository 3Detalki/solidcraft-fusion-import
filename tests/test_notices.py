"""THIRD-PARTY-NOTICES.md names the crates of Cargo.lock that a release is built with."""
import os
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import notices  # noqa: E402


class Notices(unittest.TestCase):
    def test_current(self):
        self.assertEqual(notices.main(['--check']), 0, 'run python3 tools/notices.py')

    def test_every_crate_has_a_licence(self):
        rows = notices.crates()
        self.assertTrue(rows)
        for name, version, licence, source in rows:
            self.assertNotEqual(licence, 'see its source', name)
            self.assertTrue(source.startswith('https://'), name)


if __name__ == '__main__':
    unittest.main()
