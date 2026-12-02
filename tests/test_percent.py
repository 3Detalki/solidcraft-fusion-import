"""The percentage sample of tools/check.py: the same files every time."""
import os, sys, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import check


class Percent(unittest.TestCase):
    FILES = [os.path.join(ROOT, 'corpus', 'inventor', 'files', 'set%d' % (k % 7), 'part %d.ipt' % k) for k in range(4000)]

    def take(self, percent, seed='1', files=None):
        return [f for f in (files or self.FILES) if check.in_percent(f, percent, seed)]

    def test_the_same_files_every_time_and_about_the_share(self):
        ten = self.take(10)
        self.assertEqual(ten, self.take(10))
        self.assertTrue(340 <= len(ten) <= 460, len(ten))
        self.assertEqual(self.take(100), self.FILES)

    def test_a_larger_share_holds_the_smaller(self):
        self.assertLessEqual(set(self.take(5)), set(self.take(10)))
        self.assertLessEqual(set(self.take(10)), set(self.take(50)))

    def test_new_files_move_no_other(self):
        more = self.FILES + [os.path.join(ROOT, 'corpus', 'inventor', 'files', 'new', 'n%d.ipt' % k) for k in range(500)]
        self.assertEqual([f for f in self.take(10, files=more) if f in set(self.FILES)], self.take(10))

    def test_a_relative_path_is_judged_as_the_absolute_one(self):
        f = self.FILES[3]
        here = os.getcwd()
        try:
            os.chdir(ROOT)
            self.assertEqual(check.in_percent(os.path.relpath(f, ROOT), 37), check.in_percent(f, 37))
        finally:
            os.chdir(here)

    def test_another_seed_is_another_draw(self):
        self.assertNotEqual(self.take(10), self.take(10, seed='2'))


if __name__ == '__main__':
    unittest.main()
