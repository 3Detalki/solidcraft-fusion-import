"""Every page the project writes or ships carries the project's icon (docs/img/icon.svg) as favicon."""
import base64, os, unittest

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
ICON = 'data:image/svg+xml;base64,' + base64.b64encode(open(os.path.join(ROOT, 'docs', 'img', 'icon.svg'), 'rb').read()).decode()


class Favicon(unittest.TestCase):
    def test_shipped_pages_embed_the_current_icon(self):
        for path in ('batch/batch-import.sh', 'batch/batch-import.cmd', 'mapping/inventor-import-mapping.html'):
            with self.subTest(path=path):
                self.assertIn('<link rel="icon" type="image/svg+xml" href="%s">' % ICON, open(os.path.join(ROOT, path), encoding='utf-8').read())


if __name__ == '__main__':
    unittest.main()
