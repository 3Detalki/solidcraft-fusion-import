#!/usr/bin/env python3
"""The project's icon: a blue letter A, extruded, seen in isometric view.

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
C, S = math.cos(math.radians(30)), 0.5

# The letter in its plane (u to the right, v up, px of the 512 icon) and its depth.
WIDTH, HEIGHT, TOP, LEG = 240, 270, 56, 58  # overall, flat top, a leg's width along u
BAR = (42, 84)  # the crossbar's bottom and top
DEPTH = 64
SLOPE = (WIDTH - TOP) / 2 / HEIGHT  # u per v of a leg
left = lambda v: LEG + SLOPE * v  # the inner sides of the legs
right = lambda v: WIDTH - LEG - SLOPE * v
APEX = (WIDTH - 2 * LEG) / 2 / SLOPE  # where the inner sides meet
OUTER = [(0, 0), (LEG, 0), (left(BAR[0]), BAR[0]), (right(BAR[0]), BAR[0]), (WIDTH - LEG, 0), (WIDTH, 0),
         ((WIDTH + TOP) / 2, HEIGHT), ((WIDTH - TOP) / 2, HEIGHT)]
COUNTER = [(left(BAR[1]), BAR[1]), (WIDTH / 2, APEX), (right(BAR[1]), BAR[1])]  # clockwise: the faces point into it


def project(u, v, z):
    return (u * C + z * C, u * S - v - z * S)


def faces():
    """(kind, polygon) in drawing order: the outer faces, the counter, the front.

    The counter is a blind pocket, shaded as one recess (its floor and walls drawn apart made
    too many faces in a small hole, and a through hole showed the background beside them). It goes
    after the outer faces: the face inside the notch reaches up behind it."""
    out = []

    def sides(poly, depth):
        for (u0, v0), (u1, v1) in zip(poly, poly[1:] + poly[:1]):
            n = (v1 - v0, u0 - u1)  # outward normal of a counter-clockwise edge
            if n[0] + n[1] <= 0:  # facing away from the viewer, who looks along (-1, -1, +1)
                continue
            quad = [project(u0, v0, 0), project(u0, v0, depth), project(u1, v1, depth), project(u1, v1, 0)]
            out.append(("top" if n[1] > abs(n[0]) else "side", quad))

    sides(OUTER, DEPTH)
    out.append(("pocket", [project(u, v, 0) for u, v in COUNTER]))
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
    fill = {"top": "url(#g4f95ff2f6fe6)", "side": "url(#g1c4cae143a8a)", "front": "url(#g2a66d81d4fb4)",
            "pocket": "url(#g1c4cae143a8a)"}
    return GRAD + "".join(
        '<path d="%s" fill="%s" fill-rule="evenodd" stroke="#0b1f4a" stroke-width="5.7" stroke-linejoin="round" />'
        % (path(rings(f), at, 1), fill[kind]) for kind, f in faces())


def small():
    at = fit(64, 5)
    fill = {"top": "#b9ddf8", "side": "#236ead", "front": "#328bd3", "pocket": "#236ead"}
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
