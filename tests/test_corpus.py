"""tools/corpus.py fetch: an archive is checked by its sha256 and refused when a member would land
outside its folder or is a link; single files are checked by theirs; a GitHub file that raw.githubusercontent.com
refuses is asked by its blob hash. Needs 7z; no network (file:// URLs, a stand-in for the GitHub requests)."""
import hashlib, json, os, pathlib, shutil, sys, tempfile, unittest, zipfile
from unittest import mock
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools'))
import corpus


def make_zip(path, members):
    with zipfile.ZipFile(path, 'w') as z:
        for name, data, mode in members:
            info = zipfile.ZipInfo(name)
            if mode: info.external_attr = mode << 16; info.create_system = 3
            z.writestr(info, data)
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


@unittest.skipUnless(shutil.which('7z'), '7z not installed')
class Fetch(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.src, self.top = os.path.join(self.tmp, 'src'), os.path.join(self.tmp, 'files')
        os.makedirs(self.src); os.makedirs(self.top)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def source(self, name, members, **kw):
        arc = os.path.join(self.src, name + '.zip')
        sha = make_zip(arc, members)
        return dict(name=name, url=pathlib.Path(arc).as_uri(), sha256=sha, **kw)

    def test_good_archive_unpacked_and_kept(self):
        s = self.source('good', [('a/part.ipt', b'x', 0)], archive='Good Set.zip')
        self.assertTrue(corpus.fetch_source(s, self.top))
        self.assertEqual(pathlib.Path(self.top, 'good', 'a', 'part.ipt').read_bytes(), b'x')
        self.assertTrue(os.path.exists(os.path.join(self.top, 'good', 'Good Set.zip')))

    def test_wrong_sha256_refused(self):
        s = self.source('bad', [('p.ipt', b'x', 0)])
        s['sha256'] = '0' * 64
        self.assertFalse(corpus.fetch_source(s, self.top))
        self.assertFalse(os.path.exists(os.path.join(self.top, 'bad')))

    def test_member_outside_refused(self):
        s = self.source('evil', [('ok.ipt', b'x', 0), ('../escaped.ipt', b'y', 0)])
        self.assertFalse(corpus.fetch_source(s, self.top))
        self.assertFalse(os.path.exists(os.path.join(self.top, 'escaped.ipt')))
        self.assertFalse(os.path.exists(os.path.join(self.top, 'evil')))

    def test_link_refused(self):
        s = self.source('link', [('l', b'/etc/passwd', 0o120777)])
        self.assertFalse(corpus.fetch_source(s, self.top))
        self.assertFalse(os.path.exists(os.path.join(self.top, 'link')))

    def test_single_files(self):
        p = os.path.join(self.src, 'one.ipt'); pathlib.Path(p).write_bytes(b'abc')
        f = dict(path='sub/one.ipt', url=pathlib.Path(p).as_uri(), sha256=hashlib.sha256(b'abc').hexdigest())
        self.assertTrue(corpus.fetch_source(dict(name='single', files=[f]), self.top))
        self.assertTrue(os.path.exists(os.path.join(self.top, 'single', 'sub', 'one.ipt')))
        self.assertFalse(corpus.fetch_source(dict(name='single2', files=[dict(f, sha256='0' * 64)]), self.top))
        self.assertFalse(corpus.fetch_source(dict(name='single3', files=[dict(f, path='../x.ipt')]), self.top))

    def test_github_blob_when_raw_refuses(self):
        data = b'part'
        blob = hashlib.sha1(b'blob %d\0' % len(data) + data).hexdigest()
        man = os.path.join(self.tmp, 'm.json')
        pathlib.Path(man).write_text(json.dumps({'repos': [{'repo': 'o/r', 'commit': 'c', 'files': [
            {'path': 'a/x^y.ipt', 'blob': blob}]}]}))
        asked = []

        def get_url(url, headers={}):
            asked.append(url)
            if 'raw.githubusercontent.com' in url: raise OSError('404')
            return data
        with mock.patch.object(corpus, 'get_url', get_url), mock.patch.object(corpus, 'FILES', self.top):
            corpus.fetch_github(man)
        self.assertEqual(pathlib.Path(self.top, 'github', 'o__r', 'a', 'x^y.ipt').read_bytes(), data)
        self.assertEqual(asked[1], 'https://api.github.com/repos/o/r/git/blobs/' + blob)

    def test_github_lfs_file_by_sha256(self):
        data = b'design'
        src = pathlib.Path(self.src, 'd.f3z'); src.write_bytes(data)
        good = {'oid': hashlib.sha256(data).hexdigest(), 'size': len(data)}
        man = os.path.join(self.tmp, 'm.json')
        pathlib.Path(man).write_text(json.dumps({'repos': [{'repo': 'o/r', 'commit': 'c', 'files': [
            {'path': 'cad/d.f3z', 'blob': 'pointer', 'lfs': good},
            {'path': 'cad/e.f3z', 'blob': 'pointer', 'lfs': dict(good, size=99)}]}]}))
        asked = []
        real = corpus.download

        def download(url, path):
            asked.append(url)
            return real(src.as_uri(), path)
        with mock.patch.object(corpus, 'download', download):
            corpus.fetch_github(man, self.top)
        got = pathlib.Path(self.top, 'github', 'o__r', 'cad')
        self.assertEqual((got / 'd.f3z').read_bytes(), data)
        self.assertEqual(sorted(p.name for p in got.iterdir()), ['d.f3z'])
        self.assertEqual(asked[0].split('/')[2], 'media.githubusercontent.com')

    def test_unsafe_member(self):
        for p in ('/etc/x', 'C:/x', 'a/../../x', '..\\x'): self.assertTrue(corpus.unsafe_member(p), p)
        for p in ('a/b.ipt', 'a..b/c.ipt'): self.assertIsNone(corpus.unsafe_member(p), p)


if __name__ == '__main__':
    unittest.main()
