#!/usr/bin/env python3
"""python3 -I tools/fusion_design.py FILE.f3d|FILE.f3z [--objects]

Prints what the design streams of a Fusion design say about its structure
(docs/fusion/FORMAT.md "The design streams"): the components with their names and the blobs
that hold their bodies, the occurrences with their component, the component they are placed
in and their transform, and the other designs it refers to. `--objects` lists every object
with its class instead. A study tool: read-only, nothing of it is the importer."""
import io, json, re, struct, sys, zipfile

COMPONENT = 'E03784ED-5E19-4E14-B9F2-3B07017018CD'
OCCURRENCE = 'CE2913AA-CFE0-4F04-9102-24424ED3BCFA'
OCCURRENCES_OF = '904F885E-D859-4755-A7EF-6EBED8732FAD'
OCC_BASE = 'D4CBC599-0FFB-4D32-BF14-A7F0AFA25013'
CONTAINER = 'CD57BC48-50EC-47DC-975A-FB6DEA72F4DA'
BLOB_HISTORY = '74CA4562'   # names a .smbh; the GUID's first group, as the corpus has one class
BLOB_MODEL = '40DCC3F4'     # names a .smb
BODY = 'D3937028-C20C-4E65-B010-94AD418A5C20'


def u32(d, p): return struct.unpack_from('<I', d, p)[0]
def u64(d, p): return struct.unpack_from('<Q', d, p)[0]


def s8(d, p):
    n = u32(d, p); assert n < 4096, n
    return d[p + 4:p + 4 + n].decode('latin1'), p + 4 + n


def s16(d, p):
    n = u32(d, p); assert n < 65536, n
    return d[p + 4:p + 4 + 2 * n].decode('utf-16le'), p + 4 + 2 * n


def parse_meta(b):
    """MetaStream.dat -> header, classes, roots, index, second index, next id, external designs."""
    name, p = s8(b, 0); a = u32(b, p); guid, p = s16(b, p + 4)
    if b[p:p + 4] == b'\xd2\x04\0\0': stream = u32(b, p + 4); build = b[p + 8:p + 16].hex(); p += 16
    else: build = b[p:p + 4].hex(); stream = u32(b, p + 4); p += 8
    name2, p = s8(b, p); module, p = s8(b, p); p += 8
    n = u32(b, p); p += 4; classes = []
    for _ in range(n):
        g, p = s8(b, p); base, p = s8(b, p); ver = u32(b, p); mod, p = s8(b, p + 4); c = u32(b, p)
        classes.append((g.upper(), base.upper(), ver, mod, list(struct.unpack_from('<%dQ' % c, b, p + 4)))); p += 4 + 8 * c
    n = u32(b, p); roots = list(struct.unpack_from('<%dQ' % n, b, p + 4)); p += 4 + 8 * n
    n = u32(b, p); index = [struct.unpack_from('<QQ', b, p + 4 + 16 * k) for k in range(n)]; p += 4 + 16 * n
    n = u32(b, p); second = [struct.unpack_from('<QQ', b, p + 4 + 16 * k) for k in range(n)]; p += 4 + 16 * n
    next_id = u64(b, p); p += 8
    ext = []
    if p + 4 <= len(b):
        n = u32(b, p); p += 4
        for _ in range(n):
            key = u64(b, p); g1, p = s16(b, p + 8); g2, p = s16(b, p); urn, p = s16(b, p); g3, p = s16(b, p)
            ext.append((key, g1, g2, urn, g3, u32(b, p))); p += 4
    return dict(name=name, stream=stream, build=build, classes=classes, roots=roots, index=index,
                second=second, next_id=next_id, externals=ext, rest=len(b) - p)


class Design:
    def __init__(self, zf, folder):
        self.zf, self.folder = zf, folder
        self.meta = parse_meta(zf.read(folder + '/MetaStream.dat'))
        b = self.bulk = zf.read(folder + '/BulkStream.dat')
        self.stream = self.meta['stream']
        self.cls = {}; self.version = {}
        for g, base, ver, mod, ids in self.meta['classes']:
            self.version[g] = ver
            for i in ids: self.cls[i] = g
        offs = sorted(o for _, o in self.meta['index']) + [len(b)]
        nxt = {o: offs[k + 1] for k, o in enumerate(offs[:-1])}
        self.obj = {i: b[o:nxt[o]] for i, o in self.meta['index']}

    def of(self, guid): return [i for i in sorted(self.obj) if self.cls.get(i, '').startswith(guid)]

    def ref(self, d, p):
        """A reference at p -> (id, key of the other design or None, next)."""
        if d[p] == 0: return None, None, p + 1
        assert d[p] == 1, d[p]
        i = u64(d, p + 1); q = p + 9
        if self.stream == 3:                     # the class of the target follows as text
            g, q = s8(d, q); assert len(g) == 36 and d[q:q + 2] == b'\0\0'; return i, None, q + 2
        if d[q] == 1:                            # an object of another design
            key = u64(d, q + 1); assert d[q + 9] == 0
            g, q = s8(d, q + 10); assert len(g) == 36 and d[q] == 0; return i, key, q + 1
        assert d[q:q + 2] == b'\0\0', d[q:q + 2].hex(); return i, None, q + 2

    def last_ref(self, d):
        """The reference an object ends with (its owner)."""
        for back in (11, 51, 60):
            p = len(d) - back
            if p > 15 and d[p] == 1:
                try:
                    i, key, q = self.ref(d, p)
                    if q == len(d): return i
                except (AssertionError, struct.error): pass
        return None

    def occurrence(self, i):
        d = self.obj[i]
        name, p = s8(d, 15); assert d[p] == 1
        n = u32(d, p + 1); assert 1 <= n <= 4, n; p += 5
        for _ in range(n): comp, key, p = self.ref(d, p)
        a, r = len(d), None                      # the component again, in front of the transform
        while r is None:
            a = d.rfind(b'\x01' + struct.pack('<Q', comp), p, a); assert a >= 0
            try: r = self.ref(d, a)
            except (AssertionError, struct.error): pass
        q = r[2]; identity = d[q]; q += 1; assert identity in (0, 1)
        m = None
        if not identity: m = struct.unpack_from('<16d', d, q); q += 128
        shown, q = s16(d, q); other, q = s16(d, q); assert d[q] == 0
        parent, _, q = self.ref(d, q + 1)
        return dict(name=name, component=comp, design=key, matrix=m, shown=shown, other=other,
                    parent=parent, left=len(d) - q)

    def component_name(self, i):
        d = self.obj[i]
        end = len(d) - 2
        if len(d) > 12 and d[-11] == 1 and d[-2:] == b'\0\0' and d[-12] == 0: end = len(d) - 12
        for n in range(0, 400):
            p = end - 2 * n - 4
            if p < 19: break
            if u32(d, p) == n:
                try: return d[p + 4:end].decode('utf-16le')
                except UnicodeDecodeError: pass
        return None

    def blob(self, i):
        """An object that names a blob -> file name, [(body identifier in the blob, body object)], container."""
        d = self.obj[i]
        name, p = s8(d, 15); assert d[p:p + 2] == b'\0\0'; p += 2
        if self.cls[i].startswith(BLOB_MODEL): _, _, p = self.ref(d, p)
        n = u32(d, p); p += 4; assert n < 100000
        pairs = [struct.unpack_from('<QQ', d, p + 16 * k) for k in range(n)]; p += 16 * n
        cont, _, p = self.ref(d, p); assert d[p] == 0
        fn, p = s16(d, p + 1); assert p == len(d)
        return dict(file=fn, bodies=pairs, container=cont)

    def refs(self, i):
        d = self.obj[i]
        return [u64(d, m.start() + 1) for m in re.finditer(rb'(?=\x01.{8})', d, re.S) if u64(d, m.start() + 1) in self.obj]


def design_folder(zf):
    f = sorted(n[:-len('/MetaStream.dat')] for n in zf.namelist() if n.endswith('/MetaStream.dat'))
    a = [x for x in f if '[Active]' in x.split('/')[0] and x.endswith(('/Design1', '/FusionDesignSegmentType1'))
         and x.split('/')[0].startswith('FusionAssetName')]
    return a[0] if a else None


def show(zf, title, objects):
    f = design_folder(zf)
    if not f: print(title, ': no design folder'); return
    D = Design(zf, f); m = D.meta
    print('%s: %s, stream version %d, %d classes, %d objects' % (title, f, D.stream, len(m['classes']), len(D.obj)))
    if objects:
        for i in sorted(D.obj):
            d = D.obj[i]; g = D.cls.get(i, '')
            print(' %d  %s v%s  %d bytes  %s' % (i, g, D.version.get(g), len(d), s8(d, 15)[0]))
        return
    owner = {}
    for c in D.of(CONTAINER): owner[c] = D.last_ref(D.obj[c])
    blobs = {}
    for i in D.of(BLOB_HISTORY) + D.of(BLOB_MODEL):
        try: x = D.blob(i)
        except (AssertionError, struct.error, UnicodeDecodeError): print(' object %d: blob object not read' % i); continue
        if x['file']: blobs.setdefault(owner.get(x['container']), []).append(x)
    lists = {l: D.last_ref(D.obj[l]) for l in D.of(OCCURRENCES_OF)}
    for c in D.of(COMPONENT):
        print(' component %d %r' % (c, D.component_name(c)))
        for x in blobs.get(c, []):
            print('   %s  bodies %s' % (x['file'], ', '.join('%d: object %d' % p for p in x['bodies']) or 'none listed'))
    for o in D.of(OCCURRENCE):
        try: x = D.occurrence(o)
        except (AssertionError, struct.error, UnicodeDecodeError): print(' occurrence %d: not read' % o); continue
        t = 'identity' if not x['matrix'] else ' '.join('%.6g' % v for v in x['matrix'][:12])
        where = 'root' if x['parent'] is None else 'in component %s' % lists.get(x['parent'])
        what = 'component %d' % x['component'] if x['design'] is None else 'design %016x (%s) object %d' % (x['design'], x['other'], x['component'])
        print(' occurrence %d %s of %s, %s, %s%s' % (o, x['name'], what, where, t, ' shown as %r' % x['shown'] if x['shown'] else ''))
    for e in m['externals']: print(' other design %016x  %s  %s' % (e[0], e[1], e[3]))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    objects = '--objects' in sys.argv
    zf = zipfile.ZipFile(args[0])
    if args[0].lower().endswith('.f3z'):
        root = json.loads(zf.read('Manifest.json')).get('root') if 'Manifest.json' in zf.namelist() else None
        for n in sorted(zf.namelist(), key=lambda n: n != root):
            if n.endswith('.f3d'): show(zipfile.ZipFile(io.BytesIO(zf.read(n))), n + (' (root)' if n == root else ''), objects)
    else: show(zf, args[0].split('/')[-1], objects)


if __name__ == '__main__':
    main()
