#!/usr/bin/env python3
"""Fetch the test corpus, and check the importer on all of it.

usage: tools/corpus.py fetch [NAME...]  download and unpack the archives listed in corpus/inventor/sources.json
                                        (checked by sha256 when given; an archive with a member outside
                                        its folder or a link is refused), and the GitHub projects listed
                                        in corpus/inventor/github.json; with NAMEs only those sources (github: the
                                        GitHub projects)
       tools/corpus.py fetch-github MANIFEST
                                        only the GitHub projects of MANIFEST (a draft of corpus/inventor/github.json)
       tools/corpus.py run [DIR...] [--sample N | --percent P [--seed S]] [--jobs J] [--pictures] [--no-cache] [--retry-timeouts | --only-timeouts]
                                        tools/check.py on every .ipt under corpus/inventor/files (and DIR...):
                                        the same verdicts and report (out/check-report.md and .html)
                                        (--only-timeouts: only the parts that ran out of time in the last
                                        report, with few jobs, e.g. --jobs 2; see tools/check.py)
                                        and every .iam after the parts, each kind counted and reported apart
                                        (--no-assemblies: parts only, --only-assemblies: only them,
                                        --assembly-sample N, --plugin, --plugin-history: see tools/check.py)

Corpus files are third-party data. They stay in corpus/inventor/files (git-ignored) and are never
committed or redistributed; corpus/inventor/sources.json records where each set comes from."""
import hashlib, json, os, subprocess, sys, urllib.request
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
FILES = os.path.join(ROOT, 'corpus', 'inventor', 'files')


def download(url, path):
    """Stream `url` into `path`; its sha256."""
    h = hashlib.sha256()
    req = urllib.request.Request(url, headers={'User-Agent': 'autodesk2sc-corpus'})
    with urllib.request.urlopen(req) as r, open(path, 'wb') as f:
        while chunk := r.read(1 << 20): f.write(chunk); h.update(chunk)
    return h.hexdigest()


def unsafe_member(path):
    """Why an archive member path could land outside its folder, or None."""
    p = path.replace('\\', '/')
    if p.startswith('/') or (len(p) > 1 and p[1] == ':'): return 'absolute path'
    if '..' in p.split('/'): return 'parent folder'
    return None


def check_archive(arc):
    """The archive's members that are unsafe to unpack (path outside the folder, links), as listed by 7z."""
    out = subprocess.run(['7z', 'l', '-slt', '-ba', arc], check=True, capture_output=True, text=True,
                         errors='replace').stdout
    bad, path = [], None
    for line in out.splitlines():
        if line.startswith('Path = '):
            path = line[7:]
            if why := unsafe_member(path): bad.append((path, why))
        elif line.startswith('Attributes = ') and path is not None:
            mode = line[13:].split()[-1] if line[13:].split() else ''
            if mode.startswith('l'): bad.append((path, 'symbolic link'))
        elif line.startswith('Symbolic Link = ') and line[16:].strip() and path is not None:
            bad.append((path, 'symbolic link'))
    return bad


def fetch_source(s, top=FILES):
    """One entry of corpus/inventor/sources.json into top/NAME: an archive (`url`, checked against `sha256`
    when given, refused when a member would land outside the folder or is a link, unpacked by 7z
    and kept beside its contents) or single files (`files`: path, url, sha256 each).
    False when it was refused (the folder is removed again)."""
    import shutil, urllib.parse
    dest = os.path.join(top, s['name'])
    if os.path.isdir(dest) or not (s.get('url') or s.get('files')): return True
    os.makedirs(dest)
    try:
        if s.get('url'):
            name = s.get('archive') or urllib.parse.unquote(os.path.basename(urllib.parse.urlparse(s['url']).path))
            if unsafe_member(name) or '/' in name: raise ValueError('archive name %r' % name)
            arc = os.path.join(dest, name)
            print('fetching', s['url'], flush=True)
            got = download(s['url'], arc)
            print('  sha256', got, flush=True)
            if s.get('sha256') and got != s['sha256']: raise ValueError('sha256 %s, expected %s' % (got, s['sha256']))
            if bad := check_archive(arc): raise ValueError('unsafe members: %s' % bad[:5])
            subprocess.run(['7z', 'x', '-y', '-o' + dest, arc], check=True, stdout=subprocess.DEVNULL)
        for f in s.get('files', []):
            if why := unsafe_member(f['path']): raise ValueError('%s: %s' % (f['path'], why))
            p = os.path.join(dest, f['path'])
            os.makedirs(os.path.dirname(p), exist_ok=True)
            got = download(f['url'], p + '.part')
            if got != f['sha256']: raise ValueError('%s: sha256 %s, expected %s' % (f['path'], got, f['sha256']))
            os.replace(p + '.part', p)
        real = os.path.realpath(dest)
        for d, ds, fs in os.walk(dest):
            for x in ds + fs:
                q = os.path.join(d, x)
                if os.path.islink(q) or not os.path.realpath(q).startswith(real + os.sep):
                    raise ValueError('%s lands outside the folder or is a link' % q)
    except (ValueError, OSError, subprocess.CalledProcessError) as e:
        print('  refused', s['name'], e, flush=True)
        shutil.rmtree(dest)
        return False
    return True


def fetch(names=()):
    """Every source of corpus/inventor/sources.json not yet in corpus/inventor/files, then the GitHub projects;
    with `names`, only those sources (`github` for the GitHub projects)."""
    for s in json.load(open(os.path.join(ROOT, 'corpus', 'inventor', 'sources.json')))['sources']:
        if not names or s['name'] in names: fetch_source(s)
    if not names or 'github' in names: fetch_github()


def get_url(url, headers={}):
    req = urllib.request.Request(url, headers={'User-Agent': 'autodesk2sc-corpus', **headers})
    with urllib.request.urlopen(req, timeout=120) as resp: return resp.read()


def fetch_github(manifest=os.path.join(ROOT, 'corpus', 'inventor', 'github.json')):
    """The files in corpus/inventor/github.json, each at the commit recorded there and checked by its git blob hash:
    the parts the check measures (`files`) and the rest of each project (`project`: assemblies, drawings
    and the parts they use), so that assemblies and drawings find their parts."""
    import urllib.parse
    from concurrent.futures import ThreadPoolExecutor
    todo = [(r, f) for r in json.load(open(manifest))['repos'] for f in r['files'] + r.get('project', [])]

    def get(job):
        r, f = job
        dest = os.path.join(FILES, 'github', r['repo'].replace('/', '__'), f['path'])
        if os.path.exists(dest): return
        url = 'https://raw.githubusercontent.com/%s/%s/%s' % (r['repo'], r['commit'], urllib.parse.quote(f['path']))
        try:
            data = get_url(url)
        except OSError as e:
            # raw.githubusercontent.com answers 404 for some names (a '^' in the path): the blob by its hash
            try:
                data = get_url('https://api.github.com/repos/%s/git/blobs/%s' % (r['repo'], f['blob']),
                               {'Accept': 'application/vnd.github.raw'})
            except OSError:
                print('  missing', url, e, flush=True); return
        if hashlib.sha1(b'blob %d\0' % len(data) + data).hexdigest() != f['blob']:
            print('  changed', url, flush=True); return
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        open(dest + '.part', 'wb').write(data)
        os.replace(dest + '.part', dest)
    with ThreadPoolExecutor(8) as ex: list(ex.map(get, todo))

def run(argv):
    sys.path.insert(0, os.path.join(ROOT, 'tools'))
    import check
    # parts and assemblies, each kind counted on its own (the parts' numbers stay comparable with
    # the runs before, which measured parts only)
    check.main([FILES] + list(argv))


if __name__ == '__main__':
    if len(sys.argv) > 1 and sys.argv[1] == 'fetch': fetch(sys.argv[2:])
    elif len(sys.argv) > 2 and sys.argv[1] == 'fetch-github': fetch_github(sys.argv[2])
    elif len(sys.argv) > 1 and sys.argv[1] == 'run': run(sys.argv[2:])
    else: sys.exit(__doc__)
