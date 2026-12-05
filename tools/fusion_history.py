#!/usr/bin/env python3
"""What a Fusion design's streams say about its history, as docs/fusion/FORMAT.md "The history" reads it:
the features in order, the parameters, each sketch's placement, points, lines and circles, each
extrude's header, and each extrude's profile (outlines and regions as loops of curve pieces).

    python3 -I tools/fusion_history.py FILE.f3d [--features] [--parameters] [--sketches] [--extrudes] [--profiles]

Without a choice it prints all five. For studying the bytes only: the importer reads none of this.
A record this reader cannot follow is printed as `unread` with its reason, never left out.
"""
import os
import re
import struct
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fusion_design import Design, design_folder, s8, s16, u32, u64  # noqa: E402

FEATURES, PARAMETER, ITEM = '2F4C1849', '7A6A3D31', 'D91D429C'
SKETCH_FEATURE, EXTRUDE, PLACEMENT, BODY_RECORD = '8DA771B7', 'DD405BC2', '7B6C3C2D', 'D26351F0'
POINT, LINE, CIRCLE = 'C2CEDAE7', 'DCA267ED', 'F0130424'
PROFILE, SELECTION, PIECES, SKETCH = '2CA5A1CD', '4BD53E5A', '0D57BD2F', '44A64366'
FACES_PROFILE, SPLINE, ELLIPSE = '5662F619', 'D82E012F', 'FF23079A'
OPERATIONS = {4: 'new body', 1: 'join', 2: 'cut', 3: '3 (not proved)'}
ATTRIBUTE = b'IntrinsicMetaTypeuint64'
# Parameter object: (bytes in front of the comment, bytes after the expression, extra text) by class version.
PARAMETER_LAYOUT = {5: (3, 5, 0), 6: (7, 5, 0), 7: (8, 9, 1), 8: (8, 10, 1), 9: (12, 10, 1), 10: (12, 11, 1)}
# Extrude: bytes in front of (operation, sides, c) by class version, when the header's second byte is 0;
# four more when it is 1.
EXTRUDE_LEAD = {5: 3, 6: 4, 7: 4, 8: 5}


def f64s(d, p, n):
    return struct.unpack_from('<%dd' % n, d, p)


def versions(D):
    return {g[:8]: v for g, b, v, m, ids in D.meta['classes']}


def after_attributes(d):
    return d.rfind(ATTRIBUTE) + len(ATTRIBUTE) + 8


def feature_list(D):
    """The features in order: the one list (2F4C1849) that holds any."""
    for i in D.of(FEATURES):
        d = D.obj[i]
        _, p = s8(d, 15)
        _, _, p = D.ref(d, p + 2)
        n = u32(d, p)
        p += 4
        out = []
        for _ in range(n):
            f, _, p = D.ref(d, p)
            out.append(f)
        if out:
            return out
    return []


def feature_name(d):
    """(kind name, number, the user's name) from `ff ff ff ff`-free search: the s16 kind name is the last
    s16 followed by a u64 number and an s16."""
    best = None
    for p in range(19, len(d) - 16):
        n = u32(d, p)
        if not 3 <= n <= 40 or p + 4 + 2 * n + 12 > len(d):
            continue
        raw = d[p + 4:p + 4 + 2 * n]
        try:
            text = raw.decode('utf-16-le')
        except UnicodeDecodeError:
            continue
        if not all(c.isalpha() or c == ' ' for c in text):
            continue
        q = p + 4 + 2 * n
        number = u64(d, q)
        m = u32(d, q + 8)
        if number < 100000 and q + 12 + 2 * m <= len(d):
            try:
                best = (text, number, d[q + 12:q + 12 + 2 * m].decode('utf-16-le'))
            except UnicodeDecodeError:
                pass
    return best


def parameter(D, d, layout):
    lead, mid, extra = layout
    _, p = s8(d, 15)
    p += lead
    comment, p = s16(d, p)
    number = u32(d, p)
    p += 4
    item, _, p = D.ref(d, p)
    expression, p = s16(d, p)
    p += mid
    role, p = s16(d, p)
    if extra:
        _, p = s16(d, p)
    unit, p = s16(d, p)
    name, p = s16(d, p)
    value = f64s(d, p, 1)[0]
    p += 9
    _, _, p = D.ref(d, p)
    if p != len(d) or not name:
        raise ValueError('layout does not end at the object end')
    return dict(name=name, expression=expression, value=value, unit=unit, role=role, comment=comment,
                number=number, item=item)


def parameters(D):
    layout = PARAMETER_LAYOUT.get(versions(D).get(PARAMETER))
    for i in D.of(PARAMETER):
        try:
            if layout is None:
                raise ValueError('class version %s' % versions(D).get(PARAMETER))
            yield i, parameter(D, D.obj[i], layout)
        except Exception as e:  # a layout not in the table
            yield i, dict(unread=repr(e))


def placement(D, feature):
    """The 16 f64 of the sketch's placement (row-major), None when the object holds none (the identity)."""
    for r in D.refs(feature):
        if D.cls.get(r, '').startswith(PLACEMENT):
            d = D.obj[r]
            for p in range(19, min(len(d) - 128, 90)):
                m = f64s(d, p, 16)
                if m[12:16] == (0, 0, 0, 1) and all(
                        abs(sum(m[4 * k + a] * m[4 * k + b] for k in range(3)) - (a == b)) < 1e-9
                        for a in range(3) for b in range(3)):
                    return m
    return None


def point(D, d):
    p = after_attributes(d)
    _, _, p = D.ref(d, p)
    return f64s(d, p + 8, 3)


def line(D, d, version):
    p = after_attributes(d)
    n = 12 if version >= 2 else 9
    v = f64s(d, p, n)
    p += 8 * n
    end, _, p = D.ref(d, p)
    start, _, p = D.ref(d, p)
    return v, start, end


def circle(D, d):
    p = after_attributes(d)
    v = f64s(d, p, 12)
    centre, _, p = D.ref(d, p + 96)
    return v, centre


def extrude(D, i, roles, version):
    d = D.obj[i]
    first = None
    for p in range(19, min(len(d) - 11, 240)):
        if d[p] == 1:
            try:
                t, _, _ = D.ref(d, p)
            except Exception:
                continue
            if t and D.cls.get(t, '').startswith(ITEM):
                first = p
                break
    out = dict(header=d[19:first].hex() if first else None,
               parameters=[roles[r] for r in dict.fromkeys(D.refs(i)) if r in roles],
               body_records=sum(1 for b in D.of(BODY_RECORD) if i in D.refs(b)))
    lead = EXTRUDE_LEAD.get(version) if first else None
    if lead is not None and d[20] in (0, 1):
        lead += 4 * d[20]
        a, b, c = struct.unpack_from('<III', d, 19 + lead)
        if 1 <= a <= 4 and 1 <= b <= 3 and c <= 2:
            out['operation'], out['sides'], out['c'] = a, b, c
        for end in (2, 1):
            v = f64s(d, first - end - 24, 3)
            if abs(sum(x * x for x in v) - 1) < 1e-9:
                out['direction'] = v
                break
    if first and out.get('sides') == 3:
        # The reference 34 bytes behind the header stands again 69 behind it; the u32 12 bytes after that.
        q = d.find(d[first + 34:first + 45], first + 45)
        if q > 0 and q + 16 <= len(d):
            m = u32(d, q + 12)
            out['symmetric'] = {1: 'the distance is the whole length',
                                2: 'the distance is each side'}.get(m, 'unread: %d' % m)
    return out


def curve_id(d):
    """An entity's `crv_primary_id`, None when it has none."""
    p = d.find(b'crv_primary_id')
    p = d.find(ATTRIBUTE, p) if p >= 0 else -1
    return u64(d, p + len(ATTRIBUTE)) if p >= 0 else None


def selection_sketch(d):
    """The object id of the sketch a profile's selection names: the number that ends its s16 of digits."""
    for m in re.finditer(rb'(?s)(.)\x00\x00\x00((?:[0-9_]\x00)+)', d):
        if 2 * m.group(1)[0] == len(m.group(2)):
            return int(m.group(2).decode('utf-16-le').split('_')[-1])
    return None


def pieces(D, d):
    """A pieces object -> (selection, entries, bytes left); an entry = (outline, regions); an outline or a
    region = [(outer flag, [(kind, curve, secondary, sense, piece, pieces)])]."""
    _, p = s8(d, 15)
    assert d[p:p + 2] == b'\0\0', d[p:p + 2].hex()
    sel, _, p = D.ref(d, p + 2)

    def loops_at(p):
        n = u32(d, p)
        p += 4
        loops = []
        for _ in range(n):
            k = u32(d, p)
            p += 4
            assert k < 100000, k
            recs = []
            for _ in range(k):
                kind, cid, sec, sense, piece, count, zero = struct.unpack_from('<IQQIIIQ', d, p)
                assert kind < 16 and zero == 0 and sense in (0, 1) and 1 <= piece <= count, (
                    kind, sense, piece, count, zero)
                recs.append((kind, cid, sec, sense, piece, count))
                p += 40
            assert d[p] in (0, 1), d[p]
            loops.append((d[p], recs))
            p += 1
        return loops, p

    entries = []
    n = u32(d, p)
    p += 4
    for _ in range(n):
        outline, p = loops_at(p)
        m = u32(d, p)
        p += 4
        regions = []
        for _ in range(m):
            r, p = loops_at(p)
            regions.append(r)
        entries.append((outline, regions))
    return sel, entries, len(d) - p


def profiles(D, extrude_id):
    """Print the profile of one extrude."""
    curves = {}
    for g, word in ((LINE, 'line'), (CIRCLE, 'circle'), (SPLINE, 'spline'), (ELLIPSE, 'ellipse')):
        for i in D.of(g):
            c = curve_id(D.obj[i])
            if c is not None:
                curves[(D.last_ref(D.obj[i]), c)] = '%s %d' % (word, i)
    own = list(dict.fromkeys(D.refs(extrude_id)))
    faces = [r for r in own if D.cls.get(r, '').startswith(FACES_PROFILE)]
    if faces:
        print('    profile of faces %s: unread' % faces)
    for p in [r for r in own if D.cls.get(r, '').startswith(PROFILE)]:
        for s in [r for r in dict.fromkeys(D.refs(p)) if D.cls.get(r, '').startswith(SELECTION)]:
            sk = selection_sketch(D.obj[s])
            known = D.cls.get(sk, '').startswith(SKETCH)
            for q in [r for r in dict.fromkeys(D.refs(s)) if D.cls.get(r, '').startswith(PIECES)]:
                try:
                    _, entries, left = pieces(D, D.obj[q])
                except Exception as e:
                    print('    pieces %d unread: %r' % (q, e))
                    continue
                print('    pieces %d of sketch %s%s: %d entries%s' % (
                    q, sk, '' if known else ' (not a sketch object)', len(entries),
                    '' if left == 19 else ', %d bytes left (19 expected)' % left))
                for n, (outline, regions) in enumerate(entries):
                    for what, loops in [('outline', outline)] + [('region %d' % k, r) for k, r in enumerate(regions)]:
                        print('      entry %d %s, %d loops' % (n, what, len(loops)))
                        for flag, recs in loops:
                            print('        %s' % ('outer' if flag else 'hole'))
                            for kind, cid, sec, sense, piece, count in recs:
                                print('          curve %-6d %-16s piece %d of %d %s%s%s' % (
                                    cid, curves.get((sk, cid), 'not in the sketch'), piece, count,
                                    'along' if sense else 'against',
                                    '' if kind == 3 else ' kind %d' % kind, ' secondary %d' % sec if sec else ''))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    want = {a[2:] for a in sys.argv[1:] if a.startswith('--')} or {'features', 'parameters', 'sketches', 'extrudes', 'profiles'}
    if len(args) != 1:
        sys.exit(__doc__)
    zf = zipfile.ZipFile(args[0])
    folder = design_folder(zf)
    if not folder:
        sys.exit('no design folder')
    D = Design(zf, folder)
    V = versions(D)
    print('stream version %s, %d objects' % (D.stream, len(D.obj)))
    feats = feature_list(D)
    if 'features' in want:
        print('\nfeatures (%d)' % len(feats))
        for n, f in enumerate(feats):
            g = D.cls.get(f, '?')[:8]
            print('  %3d  %-9s v%-2s object %-8d %s' % (n, g, V.get(g), f, feature_name(D.obj[f])))
    roles = {}
    rows = list(parameters(D))
    for i, r in rows:
        if r.get('item') is not None:
            roles[r['item']] = (r['role'], r['expression'], r['value'])
    if 'parameters' in want:
        print('\nparameters (%d, class version %s)' % (len(rows), V.get(PARAMETER)))
        for i, r in rows:
            if 'unread' in r:
                print('  object %d unread: %s' % (i, r['unread']))
            else:
                print('  %-22s = %-28r value %-22r unit %-5r role %-22r item %s%s' % (
                    r['name'], r['expression'], r['value'], r['unit'], r['role'], r['item'],
                    '  comment %r' % r['comment'] if r['comment'] else ''))
    if 'sketches' in want:
        print('\nsketches')
        for f in D.of(SKETCH_FEATURE):
            m = placement(D, f)
            print('  sketch feature %d placement %s' % (f, 'identity (none stored)' if m is None else
                                                      'origin %s x %s y %s' % ((m[3], m[7], m[11]), (m[0], m[4], m[8]), (m[1], m[5], m[9]))))
        print('  entities of all sketches of the design (cm, sketch coordinates)')
        for i in D.of(POINT):
            try:
                print('  point  %-8d %s' % (i, point(D, D.obj[i])))
            except Exception as e:
                print('  point  %-8d unread: %r' % (i, e))
        for i in D.of(LINE):
            try:
                v, s, e = line(D, D.obj[i], V[LINE])
                print('  line   %-8d start %s vector %s points %s -> %s' % (i, v[0:3], v[3:6], s, e))
            except Exception as e:
                print('  line   %-8d unread: %r' % (i, e))
        for i in D.of(CIRCLE):
            try:
                v, c = circle(D, D.obj[i])
                print('  circle %-8d centre %s normal %s reference %s radius %r from %r to %r centre point %s' % (
                    i, v[0:3], v[3:6], v[6:9], v[9], v[10], v[11], c))
            except Exception as e:
                print('  circle %-8d unread: %r' % (i, e))
    if 'extrudes' in want:
        print('\nextrudes (class version %s)' % V.get(EXTRUDE))
        for i in D.of(EXTRUDE):
            e = extrude(D, i, roles, V.get(EXTRUDE))
            if 'operation' in e:
                e['operation'] = OPERATIONS[e['operation']]
            print('  extrude %d %s' % (i, e))
    if 'profiles' in want:
        print('\nprofiles (a piece: the curve cut by the other curves of its loop, numbered along it; '
              'material to the right)')
        for i in D.of(EXTRUDE):
            print('  extrude %d%s' % (i, '' if i in feats else ' (not in the feature list)'))
            profiles(D, i)


if __name__ == '__main__':
    main()
