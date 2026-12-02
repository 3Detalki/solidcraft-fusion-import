#!/usr/bin/env python3
"""The project's icon: a blue letter A, extruded, seen by an orthographic camera.

    python3 tools/icon.py

Writes docs/img/icon.svg (512 px, gradients) and its PNG, the plugin's icon
autodesk-import/icons/autodesk_import.svg (64 px, SolidCraft's icon palette, tests/test_plugin_icon.py),
puts the icon into social-preview.svg and workshop-cover.svg (and renders their PNGs), and the
favicon into the pages the release ships (tests/test_favicon.py). tools/check.py reads icon.svg itself.
"""
import base64, math, os, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import svgpng

ROOT = svgpng.ROOT

# The letter in its plane (u to the right, v up, px of the 512 icon) and its depth.
WIDTH, HEIGHT, TOP, LEG = 240, 270, 56, 58  # overall, flat top, a leg's width along u
BAR = (42, 84)  # the crossbar's bottom and top
SLOPE = (WIDTH - TOP) / 2 / HEIGHT  # u per v of a leg
DEPTH = LEG / math.hypot(1, SLOPE)  # as deep as a leg is thick, square to its sides
left = lambda v: LEG + SLOPE * v  # the inner sides of the legs
right = lambda v: WIDTH - LEG - SLOPE * v
APEX = (WIDTH - 2 * LEG) / 2 / SLOPE  # where the inner sides meet
OUTER = [(0, 0), (LEG, 0), (left(BAR[0]), BAR[0]), (right(BAR[0]), BAR[0]), (WIDTH - LEG, 0), (WIDTH, 0),
         ((WIDTH + TOP) / 2, HEIGHT), ((WIDTH - TOP) / 2, HEIGHT)]
COUNTER = [(left(BAR[1]), BAR[1]), (WIDTH / 2, APEX), (right(BAR[1]), BAR[1])]  # clockwise: the faces point into it


# An orthographic camera: turned YAW about the vertical, tilted PITCH from above. The letter's
# face is seen nearly head-on so both legs keep their width (in isometric view, 45 and 35.26
# degrees, the right leg looked a third thinner than the left).
YAW, PITCH = map(math.radians, (28, 20))
TO_VIEWER = (math.sin(YAW) * math.cos(PITCH), math.sin(PITCH), -math.cos(YAW) * math.cos(PITCH))
RIGHT = (math.cos(YAW), 0, math.sin(YAW))
UP = (-math.sin(YAW) * math.sin(PITCH), math.cos(PITCH), math.cos(YAW) * math.sin(PITCH))
dot = lambda a, b: sum(x * y for x, y in zip(a, b))


def project(u, v, z):
    return (dot((u, v, z), RIGHT), -dot((u, v, z), UP))


def clip(poly, a, b):
    """The part of the convex polygon `poly` (screen points) left of the line a->b."""
    side = lambda p: (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    out = []
    for p, q in zip(poly, poly[1:] + poly[:1]):
        sp, sq = side(p), side(q)
        if sp >= 0:
            out.append(p)
        if (sp >= 0) != (sq >= 0):
            k = sp / (sp - sq)
            out.append((p[0] + k * (q[0] - p[0]), p[1] + k * (q[1] - p[1])))
    return out


def overlap(p, q):
    """The intersection of two convex screen polygons, both counter-clockwise on screen."""
    for a, b in zip(q, q[1:] + q[:1]):
        p = clip(p, a, b)
        if len(p) < 3:
            return []
    return p


def area(poly):
    return sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(poly, poly[1:] + poly[:1])) / 2


def depth_at(face, x, y):
    """How far from the viewer the face's plane is at the screen point (x, y)."""
    a, b, d = face[0], face[1], face[-1]
    pa, pb, pd = project(*a), project(*b), project(*d)
    e1, e2 = (pb[0] - pa[0], pb[1] - pa[1]), (pd[0] - pa[0], pd[1] - pa[1])
    det = e1[0] * e2[1] - e1[1] * e2[0]
    s = ((x - pa[0]) * e2[1] - (y - pa[1]) * e2[0]) / det
    t = (e1[0] * (y - pa[1]) - e1[1] * (x - pa[0])) / det
    u, v, z = (a[i] + s * (b[i] - a[i]) + t * (d[i] - a[i]) for i in range(3))
    return -dot((u, v, z), TO_VIEWER)


def faces():
    """(kind, screen polygon) in drawing order, worked out from the solid.

    The solid is the letter extruded to DEPTH, the counter a through hole. The front face is
    nearest wherever it is (every other face lies behind it), so it comes last; faces turned
    away are left out; of two side faces that overlap on screen the farther one comes first,
    judged by their depths at a point of the overlap."""
    sides = []
    for poly in (OUTER, COUNTER):
        for (u0, v0), (u1, v1) in zip(poly, poly[1:] + poly[:1]):
            n = (v1 - v0, u0 - u1)  # outward normal of the solid (outer ring counter-clockwise, counter clockwise)
            if dot((n[0], n[1], 0), TO_VIEWER) <= 0:
                continue
            quad = [(u0, v0, 0), (u0, v0, DEPTH), (u1, v1, DEPTH), (u1, v1, 0)]
            screen = [project(*p) for p in quad]
            if area(screen) < 0:
                screen = screen[::-1]
            sides.append(("top" if n[1] > abs(n[0]) else "side", quad, screen))
    behind = {i: set() for i in range(len(sides))}  # i: the faces that must be drawn before it
    for i in range(len(sides)):
        for j in range(i + 1, len(sides)):
            o = overlap(sides[i][2], sides[j][2])
            if len(o) < 3 or abs(area(o)) < 1e-6:
                continue
            cx, cy = sum(p[0] for p in o) / len(o), sum(p[1] for p in o) / len(o)
            if depth_at(sides[i][1], cx, cy) > depth_at(sides[j][1], cx, cy):
                behind[j].add(i)
            else:
                behind[i].add(j)
    out, done = [], set()
    while len(done) < len(sides):
        ready = [i for i in behind if i not in done and behind[i] <= done]
        if not ready:
            sys.exit("icon: the side faces overlap in a cycle")
        for i in ready:
            out.append((sides[i][0], sides[i][2]))
            done.add(i)
    out.append(("front", [[project(u, v, 0) for u, v in OUTER], [project(u, v, 0) for u, v in COUNTER]]))
    return out


def fit(size, margin):
    pts = [p for _, f in faces() for ring in (f if isinstance(f[0], list) else [f]) for p in ring]
    x0, x1 = min(p[0] for p in pts), max(p[0] for p in pts)
    y0, y1 = min(p[1] for p in pts), max(p[1] for p in pts)
    k = (size - 2 * margin) / max(x1 - x0, y1 - y0)
    return lambda p: (size / 2 + (p[0] - (x0 + x1) / 2) * k, size / 2 + (p[1] - (y0 + y1) / 2) * k)


def path(rings, at, nd):
    fmt = lambda x: ("%.*f" % (nd, x)).rstrip("0").rstrip(".") if nd else str(round(x))
    return "".join("M" + "L".join("%s %s" % tuple(fmt(c) for c in at(p)) for p in ring) + "Z" for ring in rings)


def rings(f):
    return f if isinstance(f[0], list) else [f]


GRAD = ('<defs><linearGradient id="g4f95ff2f6fe6" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#4f95ff"/>'
        '<stop offset="1" stop-color="#2f6fe6"/></linearGradient><linearGradient id="g1c4cae143a8a" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#1c4cae"/><stop offset="1" stop-color="#143a8a"/></linearGradient>'
        '<linearGradient id="g2a66d81d4fb4" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a66d8"/>'
        '<stop offset="1" stop-color="#1d4fb4"/></linearGradient></defs>')


def big():
    """The inner part of the 512 px icon (also embedded in the cover images)."""
    at = fit(512, 40)
    fill = {"top": "url(#g4f95ff2f6fe6)", "side": "url(#g1c4cae143a8a)", "front": "url(#g2a66d81d4fb4)"}
    return GRAD + "".join(
        '<path d="%s" fill="%s" fill-rule="evenodd" stroke="#0b1f4a" stroke-width="5.7" stroke-linejoin="round" />'
        % (path(rings(f), at, 1), fill[kind]) for kind, f in faces())


def small():
    at = fit(64, 5)
    fill = {"top": "#b9ddf8", "side": "#236ead", "front": "#328bd3"}
    body = "".join(
        '  <path d="%s" fill="%s" fill-rule="evenodd" stroke="#34465b" stroke-width="2.55" stroke-linejoin="round" '
        'stroke-linecap="round"/>\n' % (path(rings(f), at, 2), fill[kind]) for kind, f in faces())
    return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">\n  <title>Autodesk Import</title>\n' + body + "</svg>\n"


def write(rel, text):
    with open(os.path.join(ROOT, rel), "w", encoding="utf-8", newline="") as f:
        f.write(text)


def read(rel):
    with open(os.path.join(ROOT, rel), encoding="utf-8", newline="") as f:
        return f.read()


def main():
    inner = big()
    icon = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512">'
            "<title>Autodesk Import for SolidCraft</title>" + inner + "</svg>")
    old = read("docs/img/icon.svg")
    write("docs/img/icon.svg", icon)
    svgpng.render(os.path.join(svgpng.IMG, "icon.svg"))
    write("autodesk-import/icons/autodesk_import.svg", small())
    for rel in ("docs/img/social-preview.svg", "docs/img/workshop-cover.svg"):
        text = re.sub(r'(<svg x="[^"]*" y="[^"]*" width="[^"]*" height="[^"]*" viewBox="0 0 512 512">).*?(</svg>)',
                      lambda m: m[1] + inner + m[2], read(rel), count=1, flags=re.S)
        write(rel, text)
        svgpng.render(os.path.join(ROOT, rel))
    b64 = lambda t: base64.b64encode(t.encode()).decode()
    for rel in ("batch/batch-import.sh", "batch/batch-import.cmd", "mapping/inventor-import-mapping.html"):
        text = read(rel)
        new = text.replace(b64(old), b64(icon))
        if new == text and b64(icon) not in text:
            sys.exit("icon: no favicon of the old icon in " + rel)
        write(rel, new)


if __name__ == "__main__":
    main()
