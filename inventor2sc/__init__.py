"""Reads Autodesk Inventor part files (.ipt) and writes SolidCraft command scripts that rebuild
the part's feature history.

    result = inventor2sc.import_part('part.ipt')
    ok, message, bbox = inventor2sc.rebuild(result['commands'], 'out/part.sc')

The reading and converting is done by the Rust tool `inventor2sc` (crates/inventor-core, crates/inventor2sc-cli);
this package only calls it. Build it first: cargo build --release"""
import json, os, re, subprocess

CLI = 'solidcraft-cli'
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class FormatError(Exception):
    """The file is not a part this importer can read."""


def tool():
    """Path of the built `inventor2sc` program."""
    path = os.environ.get('INVENTOR2SC') or os.path.join(ROOT, 'target', 'release', 'inventor2sc.exe' if os.name == 'nt' else 'inventor2sc')
    if not os.path.isfile(path):
        raise RuntimeError('the importer is not built: %s is missing. Run "cargo build --release" in %s' % (path, ROOT))
    return path


def import_part(ipt_path, year=None):
    """Decode a part and convert it. `year` overrides the release the layout is chosen for.
    Returns a dict: release, layout, health, features, commands, loss, reference (whether the
    stored solid can be carried over, or why not) and bbox_only (the bounding box of the stored
    vertices: a weak check). The full check against the stored solid is the `inventor2sc` program's
    (tools/check.py runs it)."""
    args = [tool(), '--json', os.path.abspath(ipt_path)]
    if year:
        args += ['--year', str(int(year))]
    run = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding='utf-8')
    if run.returncode != 0:
        raise FormatError(_last_line(run.stderr, run.stdout))
    return json.loads(run.stdout)


def _last_line(*texts):
    for t in texts:
        lines = [l.strip() for l in (t or '').splitlines() if l.strip()]
        if lines:
            return lines[-1]
    return 'failed without a message'


def _refused(commands, message):
    """The commands to leave out when the run stopped at one SolidCraft refuses, as (from, to)."""
    hit = _REFUSED.search(message)
    at = int(hit.group(1)) - 1 if hit else -1
    if not (0 <= at < len(commands)) or commands[at].get('command') != hit.group(2):
        return None
    name = hit.group(2)
    if name.startswith('solid.') or name.startswith('sketch.constraint.') or name == 'sketch.dimension':
        return at, at + 1
    starts = [i for i in range(at + 1) if commands[i].get('command') == 'sketch.create']
    ends = [i for i in range(at, len(commands)) if commands[i].get('command') == 'sketch.finish']
    return (starts[-1], ends[0] + 1) if starts and ends else None


MAX_REFUSED = 50
_REFUSED = re.compile(r'step (\d+) \(((?:sketch|solid)\.[a-z_.]+)\): ')


def rebuild(commands, out_sc):
    """Replay a script headless and save it as `out_sc`. Returns (ok, message, bounding box).
    A script stops at the first command SolidCraft refuses (a sketch constraint the others
    already determine, a feature it cannot build). As the `inventor2sc` program does, that command is
    left out and the script run again: a constraint or a feature alone, for anything else inside a
    sketch the whole sketch. The message then says how many commands were left out."""
    folder = os.path.dirname(os.path.abspath(out_sc))
    os.makedirs(folder, exist_ok=True)
    design = os.path.basename(out_sc)
    script = os.path.splitext(design)[0] + '.json'
    commands, rounds, left_out, untried = list(commands), 0, 0, False
    while True:
        with open(os.path.join(folder, script), 'w') as f:
            json.dump(commands, f, indent=1)
        try:
            if os.path.exists(os.path.join(folder, design)):
                os.remove(os.path.join(folder, design))
            run = subprocess.run([CLI, 'run', script, '--save', design, '--quiet'], cwd=folder, capture_output=True, text=True)
        except OSError as e:
            return False, '%s: %s' % (CLI, e), None
        if run.returncode == 0 and os.path.exists(os.path.join(folder, design)):
            break
        message = _last_line(run.stderr, run.stdout)
        span = _refused(commands, message)
        if span is not None and rounds >= MAX_REFUSED:
            # once: a refused constraint takes the later ones of its kind in its sketch with it
            name = commands[span[0]].get('command', '')
            end = next((i for i in range(span[0], len(commands)) if commands[i].get('command') == 'sketch.finish'), None)
            if untried or not name.startswith('sketch.constraint.') or end is None:
                span = None
            else:
                untried = True
                later = [i for i in range(span[1], end) if commands[i].get('command') == name]
                for i in reversed(later):
                    del commands[i]
                left_out += len(later)
        if span is None:
            return False, message, None
        left_out += span[1] - span[0]
        del commands[span[0]:span[1]]
        rounds += 1
    note = '%d commands SolidCraft refused are left out' % left_out if left_out else ''
    measured = subprocess.run([CLI, 'eval', design], cwd=folder, capture_output=True, text=True)
    try:
        bodies = json.loads(measured.stdout).get('bodies') or []
    except ValueError:
        return True, 'rebuilt, but it could not be measured: ' + _last_line(measured.stderr, measured.stdout), None
    boxes = [b['bbox'] for b in bodies if b.get('bbox')]
    if not boxes:
        return True, 'rebuilt, but it has no body', None
    return True, note, {'min': [min(b['min'][i] for b in boxes) for i in range(3)],
                      'max': [max(b['max'][i] for b in boxes) for i in range(3)]}
