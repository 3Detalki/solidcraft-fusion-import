#!/usr/bin/env python3
"""PNG copies of the charts in docs/img, for places that show no SVG (Reddit, forums, chats).

    python3 tools/svgpng.py [FILE.svg ...]     (default: every image in docs/img but the icon)

tools/record_run.py (status-fusion.svg, status-inventor.svg) and tools/progress.py (roadmap.svg) call write_svg(), which
writes the SVG and, for a chart in this repository's docs/img, renders NAME.png beside it at
twice its size, in the light theme. A hand-drawn image (systems.svg, compare-inventor.svg, social-preview.svg: the
repository's GitHub social preview, uploaded by hand in Settings; workshop-cover.svg: the cover
of the SolidCraft Workshop listing) is rendered with this command
after each edit. Rendering uses a headless Chrome or Chromium (CHROME names another);
without one the PNG is left as it was and a line on stderr says so.
"""
import os, re, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
IMG = os.path.join(ROOT, "docs", "img")
CHARTS = ("systems.svg", "status-fusion.svg", "status-inventor.svg", "compare-inventor.svg", "roadmap.svg", "social-preview.svg", "workshop-cover.svg")
SCALE = 2


def browser():
    for name in filter(None, (os.environ.get("CHROME"), "google-chrome", "chromium", "chromium-browser", "chrome")):
        path = shutil.which(name)
        if path:
            return path
    return None


def size(svg_text):
    m = re.search(r'<svg\b[^>]*?\bwidth="(\d+)"[^>]*?\bheight="(\d+)"', svg_text)
    if not m:
        raise ValueError("the SVG gives no width and height")
    return int(m[1]), int(m[2])


def render(svg_path):
    """Render svg_path to the PNG beside it. True when written."""
    chrome = browser()
    png = os.path.splitext(svg_path)[0] + ".png"
    if not chrome:
        print(f"svgpng: no Chrome or Chromium found, {os.path.relpath(png, ROOT)} not rendered", file=sys.stderr)
        return False
    w, h = size(open(svg_path, encoding="utf-8").read())
    with tempfile.TemporaryDirectory() as profile:
        tmp = os.path.join(profile, "out.png")
        subprocess.run([chrome, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run",
                        f"--user-data-dir={profile}", f"--force-device-scale-factor={SCALE}",
                        f"--window-size={w},{h}", f"--screenshot={tmp}", "file://" + os.path.abspath(svg_path)],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
        shutil.move(tmp, png)
    return True


def write_svg(path, text):
    """Write a chart; a chart of docs/img whose text changed (or that has no PNG yet) is rendered."""
    path = os.path.abspath(path)
    old = open(path, encoding="utf-8").read() if os.path.exists(path) else None
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = f"{path}.{os.getpid()}.tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(text)
    os.replace(tmp, path)
    png = os.path.splitext(path)[0] + ".png"
    if os.path.dirname(path) == IMG and (old != text or not os.path.exists(png)):
        render(path)


def main(argv):
    files = argv or [os.path.join(IMG, c) for c in CHARTS]
    ok = all([render(f) for f in files])
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
