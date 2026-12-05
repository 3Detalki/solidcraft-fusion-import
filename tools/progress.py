#!/usr/bin/env python3
"""The project's progress: out/progress.html, and a few lines on the terminal.

    python3 tools/progress.py                 # write the page, print how far a corpus run is
    python3 tools/progress.py --open          # the same, and show the page in the browser
    python3 tools/progress.py --watch         # write the page every 30 s until Ctrl+C
    python3 tools/progress.py --step TEXT done|started|todo    # a roadmap step's state
    python3 tools/progress.py --add-step MILESTONE TEXT        # a new step, not started

Nothing has to be kept up to date for the page: it is built from files that exist anyway.
- docs/results.json (tools/record_run.py): the recorded runs, headline, chart, table.
- out/check-run.log (tools/check.py): a running or the last corpus check, compared part by part
  with the report of the run before (out/check-report.prev.json); out/check-assemblies.log and
  .prev.json the same for the assemblies, which a run checks after the parts. Each kind of file
  (tools/check.py KINDS) has its own progress, counts and forecast, never one total; the time
  left of a run reckons with the assemblies still to come (from the last assemblies' check).
- docs/roadmap.json: the milestones in the order they are delivered, each with its steps (its
  state follows from them). A milestone is something usable when it is done, and a done one stays
  closed: new work goes into a later milestone (--add-step refuses a done one). Change it with
  --step and --add-step: TEXT and MILESTONE are case-insensitive pieces that must name exactly one
  (else the candidates are listed and nothing changes). Everything public about the roadmap
  is drawn from that one file at each edit (--roadmap-chart after a hand edit): the picture
  docs/img/roadmap.svg, the detailed docs/ROADMAP.md and the README's block between
  <!-- roadmap: ... --> and <!-- /roadmap -->; a milestone's "short" is its
  name there.
- out/check-report.html (tools/check.py): every part of the last check; the page lists the parts
  that failed, got worse or became exact, each linked to its entry there.
- git log: the last 10 commits.
- GitHub (`gh issue list` in this checkout): the open issues, at the top of the overview. The
  answer is kept in out/issues.json and asked again when it is older than a minute; when GitHub
  cannot be asked the kept list is shown with its age.
tools/check.py rewrites the page while it runs, and tools/record_run.py after recording a run, so
an open tab (it reloads every 30 s) stays current without anyone calling this script. The page is
one file with inline CSS and SVG and no network; its scripts copy paths, switch the runs
charts (the last runs or all, in every runs card at once) and reload the page. Each system has a tile for each kind of its files on the overview and a chart and table of its runs. The tabs are #overview, one for each system (#inventor, #fusion), #roadmap and #runs; the page reloads itself (RELOAD_JS) and keeps the open tab."""
import argparse, collections, datetime, html, json, os, re, subprocess, sys, time, webbrowser

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import record_run                          # the verdict groups and the share format
import svgpng                              # the PNG beside each chart of docs/img
from check import VERDICTS, KIND, anchor, copy_button, COPY_JS, COPY_CSS, THEME, FAVICON

ROOT = record_run.ROOT
DATA = record_run.DATA
OUT = os.path.join(ROOT, 'out')
ROADMAP = os.path.join(ROOT, 'docs', 'roadmap.json')
REFRESH = 30
STATES = {'done': 'done', 'started': 'in progress', 'todo': 'not started'}
GROUP = {key: verdicts for key, _name, verdicts, *_ in record_run.GROUPS}
CORRECT = GROUP['good']
FAILED = ('REBUILD FAILED', 'TIMEOUT', 'ERROR')
RANK = {'EXACT': 0, 'WITHIN TOLERANCE': 1, 'IMPORT ONLY': 1, 'NO SOLID': 1, 'DIFFERS': 2, 'NO REFERENCE': 3,
        'REBUILD FAILED': 4, 'TIMEOUT': 4, 'ERROR': 4}
RANKS = {'parts': RANK, 'assemblies': {'ASSEMBLY EXACT': 0, 'ASSEMBLY INCOMPLETE': 1, 'NO REFERENCE': 2, 'ASSEMBLY DIFFERS': 3, 'TIMEOUT': 4, 'ERROR': 4}}
SHOWN = 10                                  # parts per list on the page; the rest are in the report
share = record_run.share
e = html.escape


# --- the corpus check's log ------------------------------------------------------------------

def read_log(path, kind=KIND['parts']):
    """(total or None, start or None, {part: verdict}, finished) from the log of a kind of file."""
    total = start = None; new = {}; finished = False
    for line in open(path, encoding='utf-8', errors='replace'):
        if line.startswith(('# check: ', '# assemblies: ')):
            words = line.split()
            total = int(words[2].rstrip(','))
            start = datetime.datetime.fromisoformat(words[words.index('started') + 1])
        elif line.startswith('report: '):
            finished = True
        else:
            v = next((v for v in kind['verdicts'] if line.startswith(v + ' ')), None)
            if v:
                part = line[len(v):].split(None, kind['fields'])[kind['fields']]      # the release (the seconds) go first
                new[part.split('  (')[0].strip()] = v
    return total, start, new, finished


def announced(path):
    """The number of assemblies the parts' log says come after the parts (0 when none)."""
    try: head = open(path, encoding='utf-8', errors='replace').readline()
    except OSError: return 0
    words = head.split()
    return int(words[words.index('(then') + 1]) if '(then' in words else 0


def clock(s):
    """A time left: whole minutes below an hour ('5m'), else hours and minutes ('1h18m')."""
    m = max(1, round(s / 60))
    return '%dm' % m if m < 60 else '%dh%02dm' % (m // 60, m % 60)


def run_state(out=OUT, now=None, kind=KIND['parts']):
    """What the check log of a kind of file says, or None when there is no log."""
    log = os.path.join(out, kind['log'])
    if not os.path.exists(log):
        return None
    now = now or datetime.datetime.now()
    total, start, new, finished = read_log(log, kind)
    old = {}; paths = {}                    # a part's path is the same in every run: copyable while it runs
    for name in (kind['report'] + '.prev.json',) + (() if total or finished else (kind['report'] + '.json',)):
        path = os.path.join(out, name)
        if os.path.exists(path):
            try:
                rows = json.load(open(path, encoding='utf-8'))
            except (OSError, ValueError):       # being written by the check: the next page has it
                continue
            old = {r[kind['name']]: r['result'] for r in rows}
            paths = {r[kind['name']]: r['file'] for r in rows if r.get('file')}; break
    done = len(new)
    exact = kind['exact']
    s = {'total': total or len(old) or done, 'done': done, 'finished': finished, 'counts': collections.Counter(new.values()),
         'ended': datetime.datetime.fromtimestamp(os.path.getmtime(log)), 'left': None, 'moves': collections.Counter(), 'gained': 0, 'lost': 0,
         'before': None, 'forecast': None, 'new': new, 'out': out, 'paths': paths, 'kind': kind, 'start': start, 'waiting': False,
         'changed': [(p, old[p], new[p]) for p in new if p in old and old[p] != new[p]]}
    if start and done and not finished:
        spent = (now - start).total_seconds()
        s['left'] = spent / done * (s['total'] - done)
    both = [p for p in new if p in old]
    if both:
        s['moves'] = collections.Counter((a, b) for _, a, b in s['changed'])
        s['gained'] = sum(n for (a, b), n in s['moves'].items() if b == exact)
        s['lost'] = sum(n for (a, b), n in s['moves'].items() if a == exact)
        if len(old) == s['total']:
            s['before'] = sum(v == exact for v in old.values())
            s['forecast'] = round(s['before'] + (s['gained'] - s['lost']) * (1 if finished else len(old) / len(both)))
    return s


def states(out=OUT, now=None):
    """{kind's key: its state} of the last or running check. The assemblies' log counts when it
    belongs to the parts' run (started after it) or is newer (--only-assemblies); while a run
    still has its announced assemblies to come, their state is `waiting`, with the time the last
    assemblies' check took for as many (check-assemblies.run.json)."""
    now = now or datetime.datetime.now()
    parts, asm = run_state(out, now), run_state(out, now, KIND['assemblies'])
    got = {'parts': parts} if parts else {}
    coming = announced(os.path.join(out, KIND['parts']['log'])) if parts else 0
    old = asm and parts and not (asm['start'] and parts['start'] and asm['start'] >= parts['start'])      # of a check before this run
    if coming and (not asm or old):
        took = None
        try:
            was = json.load(open(os.path.join(out, KIND['assemblies']['report'] + '.run.json'), encoding='utf-8'))
            took = was['seconds'] * coming / was['assemblies'] if was.get('seconds') and was.get('assemblies') else None
        except (OSError, ValueError, KeyError):
            pass
        got['assemblies'] = {'total': coming, 'done': 0, 'finished': False, 'counts': collections.Counter(), 'left': took, 'moves': collections.Counter(), 'gained': 0,
                             'lost': 0, 'before': None, 'forecast': None, 'new': {}, 'out': out, 'paths': {}, 'changed': [],
                             'kind': KIND['assemblies'], 'waiting': True, 'ended': parts['ended'], 'start': None}
    elif asm:
        got['assemblies'] = asm
    return got


def whole_left(got):
    """The time left of the whole run: every kind's still to come (None when one is not known)."""
    left = [s['left'] for s in got.values() if not s['finished']]
    return sum(left) if left and None not in left else None


def runs_text(got):
    """The check of every kind, for the terminal."""
    if not got:
        return 'no corpus check log'
    lines = [run_text(s) for s in got.values()]
    if len([s for s in got.values() if not s['finished']]) > 1 and whole_left(got) is not None:
        lines.append('whole run: about %s left' % clock(whole_left(got)))
    return '\n'.join(lines)


def run_text(s):
    """The check of one kind of file in a few lines for the terminal."""
    if not s:
        return 'no corpus check log'
    n, t, kind = s['done'], s['total'], s.get('kind', KIND['parts'])
    if s.get('waiting'):
        return '%s: %d to check after the parts%s' % (kind['title'], t, ', about %s (the last assemblies\' check)' % clock(s['left']) if s['left'] is not None else '')
    lines = ['%scheck %s: %d of %d %s (%.1f %%)' % ('' if kind['key'] == 'parts' else kind['title'] + ' ', 'finished' if s['finished'] else 'running', n, t, kind['noun'], 100 * n / t if t else 0)
             + (', about %s left' % clock(s['left']) if s['left'] is not None else '')]
    lines.append('  ' + ', '.join('%s %d' % (v.lower(), s['counts'][v]) for v in kind['verdicts'] if s['counts'][v]))
    if s['moves']:
        lines.append('  against the run before: %d became exact, %d no longer exact' % (s['gained'], s['lost']))
    if s['forecast'] is not None:
        lines.append('  %s: %d before, %s %d of %d' % (kind['exact'].lower(), s['before'], 'now' if s['finished'] else 'forecast', s['forecast'], t))
    return '\n'.join(lines)


# --- the roadmap -----------------------------------------------------------------------------

class RoadmapError(Exception):
    pass


def load_roadmap(path=ROADMAP):
    try:
        rm = json.load(open(path, encoding='utf-8'))
    except OSError as x:
        raise RoadmapError(f'cannot read {path}: {x.strerror or x}')
    except ValueError as x:
        raise RoadmapError(f'{path} is not valid JSON: {x}')
    if not isinstance(rm, dict) or not isinstance(rm.get('milestones'), list):
        raise RoadmapError(f'{path} has no list "milestones"')
    for ms in rm['milestones']:
        if not (isinstance(ms, dict) and isinstance(ms.get('title'), str) and isinstance(ms.get('steps'), list)):
            raise RoadmapError(f'{path}: every milestone needs a "title" and a list "steps"')
        for step in ms['steps']:
            if not (isinstance(step, dict) and isinstance(step.get('text'), str) and step.get('state') in STATES.values()):
                raise RoadmapError(f'{path}: milestone "{ms["title"]}" has a step without "text" or with another state '
                                   f'than {", ".join(STATES.values())}')
    return rm


def milestone_state(milestone):
    states = [s['state'] for s in milestone['steps']]
    if states and all(s == 'done' for s in states):
        return 'done'
    return 'in progress' if any(s != 'not started' for s in states) else 'not started'


GOOD = '#0ca30c'                            # the green of docs/img/status-*.svg and compare-inventor.svg


def wrap(text, width):
    lines = []
    for w in text.split():
        if lines and len(lines[-1]) + 1 + len(w) <= width:
            lines[-1] += ' ' + w
        else:
            lines.append(w)
    return lines


def summary(rm):
    """(short name, where it stands) of each milestone: done, "N of M steps", next (the first
    not started) or later."""
    ms = rm['milestones']
    states = [milestone_state(m) for m in ms]
    upcoming = next((i for i, st in enumerate(states) if st == 'not started'), None)
    out = []
    for i, (m, st) in enumerate(zip(ms, states)):
        if st == 'done':
            where = 'done'
        elif st == 'in progress':
            where = f'{sum(s["state"] == "done" for s in m["steps"])} of {len(m["steps"])} steps'
        else:
            where = 'next' if i == upcoming else 'later'
        out.append((m.get('short') or m['title'], where))
    return out


def summary_text(rm):
    """The roadmap in one line: the picture's aria-label and the README's alt text."""
    return 'Roadmap: ' + '; '.join(f'{i} {name}: {where}' for i, (name, where) in enumerate(summary(rm), 1))


def roadmap_svg(rm):
    """The roadmap for the README, drawn from docs/roadmap.json alone: one node per milestone
    in order (its "short" name, else its title), done / in progress (with the share of its steps
    done) / next / later; the look of docs/img/status-inventor.svg."""
    ms = rm['milestones']
    W, PAD, R, top = 760, 24, 13, 36
    col = (W - 2 * PAD) / max(len(ms), 1)
    states = [milestone_state(m) for m in ms]
    labels = [wrap(m.get('short') or m['title'], int(col / 7.6)) for m in ms]
    cy, ty = 100, 100 + R + 22
    H = ty + 18 * max(map(len, labels), default=1) + 34
    day = datetime.date.fromisoformat(rm['updated'][:10]).strftime('%-d %B %Y') if rm.get('updated') else ''
    sub = [where for _, where in summary(rm)].__getitem__
    aria = summary_text(rm)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" role="img" aria-label="{e(aria)}">',
           '<style>',
           f'svg{{--bg:#fcfcfb;--ink:#0b0b0b;--ink2:#52514e;--line:rgba(11,11,11,.10);--todo:rgba(11,11,11,.28);--good:{GOOD};--good-t:#fff}}',
           f'@media (prefers-color-scheme:dark){{svg{{--bg:#1a1a19;--ink:#f0efec;--ink2:#c3c2b7;--line:rgba(255,255,255,.10);--todo:rgba(255,255,255,.30);--good:{GOOD};--good-t:#fff}}}}',
           "text{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;fill:var(--ink)}",
           '.s{fill:var(--ink2);font-size:13px}',
           '</style>',
           f'<rect x="0.5" y="0.5" width="{W - 1}" height="{H - 1}" rx="8" fill="var(--bg)" stroke="var(--line)"/>',
           f'<text x="{PAD}" y="{top}" font-size="20" font-weight="700" letter-spacing="-.2">Roadmap</text>',
           f'<text x="{W - PAD}" y="{top}" class="s" text-anchor="end">{e(day)}</text>',
           f'<line x1="{PAD}" y1="{top + 18}" x2="{W - PAD}" y2="{top + 18}" stroke="var(--line)"/>']
    xs = [PAD + col * (i + .5) for i in range(len(ms))]
    for i in range(len(ms) - 1):            # the track: green as far as the work has come
        reached = states[i] == 'done' and states[i + 1] != 'not started'
        out.append(f'<line x1="{xs[i] + R + 4:.1f}" y1="{cy}" x2="{xs[i + 1] - R - 4:.1f}" y2="{cy}" '
                   f'stroke="var(--{"good" if reached else "line"})" stroke-width="2"/>')
    ring = 2 * 3.14159265 * R
    for i, (x, st) in enumerate(zip(xs, states)):
        if st == 'done':
            out.append(f'<circle cx="{x:.1f}" cy="{cy}" r="{R}" fill="var(--good)"/>'
                       f'<path d="M{x - 5.5:.1f} {cy + .5} l3.8 3.8 l7.2 -7.6" fill="none" stroke="var(--good-t)" '
                       'stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>')
        else:
            n = len(ms[i]['steps'])
            share = sum(s['state'] == 'done' for s in ms[i]['steps']) / n if n else 0
            out.append(f'<circle cx="{x:.1f}" cy="{cy}" r="{R}" fill="var(--bg)" stroke="var(--todo)" stroke-width="2"/>')
            if st == 'in progress':
                out.append(f'<circle cx="{x:.1f}" cy="{cy}" r="{R}" fill="none" stroke="var(--good)" stroke-width="2.5" '
                           f'stroke-dasharray="{ring * max(share, .04):.1f} {ring:.1f}" transform="rotate(-90 {x:.1f} {cy})"/>')
            num = '' if st == 'in progress' else ' class="s"'
            out.append(f'<text x="{x:.1f}" y="{cy + 4.5}" font-size="12.5" font-weight="700" text-anchor="middle"{num}>{i + 1}</text>')
        weight = '600' if st != 'not started' else '500'
        for j, line in enumerate(labels[i]):
            out.append(f'<text x="{x:.1f}" y="{ty + 18 * j}" font-size="14" font-weight="{weight}" text-anchor="middle">{e(line)}</text>')
        now = ' style="fill:var(--good)"' if st == 'in progress' else ''
        out.append(f'<text x="{x:.1f}" y="{ty + 18 * len(labels[i]) + 4}" class="s" text-anchor="middle"{now}>{sub(i)}</text>')
    out.append('</svg>\n')
    return '\n'.join(out)


def roadmap_md(rm):
    """The detailed roadmap the README links to, drawn from docs/roadmap.json alone: every
    milestone with its goal and its steps."""
    mark = {'done': '✅', 'in progress': '🔄', 'not started': '⬜'}
    ms = rm['milestones']
    states = [milestone_state(m) for m in ms]
    out = ['# Roadmap', '', f'<!-- {GENERATED}; edit that file, not this one. -->', '']
    if rm.get('intro'):
        out += [rm['intro'], '']
    out += [' · '.join(f'{v} {k}' for k, v in mark.items()), '']
    if rm.get('updated'):
        out += [f'Last changed {datetime.date.fromisoformat(rm["updated"][:10]).strftime("%-d %B %Y")}.', '']
    for i, (m, st) in enumerate(zip(ms, states), 1):
        done = sum(s['state'] == 'done' for s in m['steps'])
        out += [f'## {i}. {m["title"]}', '', f'**{st.capitalize()}**, {done} of {len(m["steps"])} steps done.', '']
        if m.get('goal'):
            out += [m['goal'], '']
        out += [f'- {mark[s["state"]]} {s["text"]}' for s in m['steps']] + ['']
        if m.get('note'):
            out += [f'> {m["note"]}', '']
    return '\n'.join(out).rstrip('\n') + '\n'


GENERATED = 'Written by tools/progress.py from docs/roadmap.json'
README_BLOCK = re.compile(r'(<!-- roadmap:[^\n]*-->\n).*?(<!-- /roadmap -->)', re.S)


def readme_block(rm):
    """The README's roadmap: the picture (its alt text the one-line summary), linked to the
    detailed page, and the roadmap's "readme_link" sentence with the same link."""
    out = ['<p align="center">',
           f'  <a href="docs/ROADMAP.md"><img src="docs/img/roadmap.svg" alt="{e(summary_text(rm))}" width="760"></a>',
           '</p>']
    if rm.get('readme_link'):
        out += ['', rm['readme_link'].replace('{link}', '(docs/ROADMAP.md)')]
    return '\n'.join(out) + '\n'


def roadmap_views(rm, roadmap_path):
    """{path: text} of everything drawn from the roadmap: img/roadmap.svg and ROADMAP.md beside it,
    and the README one folder up when it has the markers <!-- roadmap: ... --> <!-- /roadmap -->."""
    docs = os.path.dirname(os.path.abspath(roadmap_path))
    views = {os.path.join(docs, 'img', 'roadmap.svg'): roadmap_svg(rm), os.path.join(docs, 'ROADMAP.md'): roadmap_md(rm)}
    readme = os.path.join(os.path.dirname(docs), 'README.md')
    if os.path.exists(readme):
        text = open(readme, encoding='utf-8').read()
        if README_BLOCK.search(text):
            views[readme] = README_BLOCK.sub(lambda m: m[1] + readme_block(rm) + m[2], text, count=1)
    return views


def write_roadmap_views(rm, roadmap_path):
    for target, text in roadmap_views(rm, roadmap_path).items():
        if target.endswith('.svg'):
            svgpng.write_svg(target, text)                 # and docs/img/roadmap.png beside it
            continue
        os.makedirs(os.path.dirname(target), exist_ok=True)
        tmp = f'{target}.{os.getpid()}.tmp'
        with open(tmp, 'w', encoding='utf-8') as f:
            f.write(text)
        os.replace(tmp, target)


def one(items, text, what):
    """The one item whose name contains text (case-insensitive; an equal name wins)."""
    t = text.casefold()
    hits = [i for i in items if i[0].casefold() == t] or [i for i in items if t in i[0].casefold()]
    if len(hits) != 1:
        raise RoadmapError(f'"{text}" matches {len(hits)} {what}s; ' + ('candidates' if hits else f'the {what}s') + ':\n  '
                           + '\n  '.join(n for n, _ in hits or items))
    return hits[0][1]


def edit_roadmap(path, step=None, add=None):
    """Set a step's state (step = (TEXT, done|started|todo)) or add one (add = (MILESTONE, TEXT)); all or nothing.
    A done milestone stays closed: a step added to it is refused."""
    rm = load_roadmap(path)
    if step:
        one([(s['text'], s) for ms in rm['milestones'] for s in ms['steps']], step[0], 'step')['state'] = STATES[step[1]]
    if add:
        ms = one([(ms['title'], ms) for ms in rm['milestones']], add[0], 'milestone')
        if milestone_state(ms) == 'done':
            raise RoadmapError(f'milestone "{ms["title"]}" is done and stays closed: add the step to a later milestone '
                               'or write a new one into docs/roadmap.json')
        ms['steps'].append({'text': add[1], 'state': 'not started'})
    rm['updated'] = datetime.date.today().isoformat()
    rm.pop('updated_run', None)
    tmp = f'{path}.{os.getpid()}.tmp'
    with open(tmp, 'w', encoding='utf-8') as f:
        json.dump(rm, f, indent=2, ensure_ascii=False); f.write('\n')
    os.replace(tmp, path)
    write_roadmap_views(rm, path)              # the README's roadmap follows every edit


# --- the page --------------------------------------------------------------------------------
# Dark, one column of cards. Colour carries meaning only: each verdict has one colour everywhere
# (greens and blue: correct; amber: the exact solid without its history, or an assembly with parts
# left out; violet: not checked; red: failed or wrong), green and red for better and worse.

def count(run, keys):
    return sum(run.get(k, 0) for k in keys)


def pct(n, total):
    return 100 * n / total if total else 0.0


COLOUR = {'EXACT': '--exact', 'WITHIN TOLERANCE': '--tol', 'IMPORT ONLY': '--import', 'NO SOLID': '--nosolid',
          'DIFFERS': '--differs', 'NO REFERENCE': '--noref', 'REBUILD FAILED': '--failed', 'TIMEOUT': '--failed', 'ERROR': '--failed',
          'ASSEMBLY EXACT': '--exact', 'ASSEMBLY INCOMPLETE': '--differs', 'ASSEMBLY DIFFERS': '--wrong'}
SEGMENTS = [('exact', 'Exact', '--exact'), ('within_tolerance', 'Within tolerance', '--tol'),
            ('import_only', 'Import only', '--import'),             # greens: done (a part without history is done as its solid)
            ('differs', 'Differs', '--differs'), ('no_reference', 'No reference', '--noref'),      # to improve
            ('no_solid', 'No solid', '--nosolid'), ('other', 'Failed', '--failed')]               # grey: nothing to import; failed: timeout, error, rebuild failed
ASSEMBLY_SEGMENTS = [('exact', 'Exact', '--exact'), ('incomplete', 'Incomplete', '--differs'), ('differs', 'Differs', '--wrong'),
                     ('no_reference', 'No reference', '--noref'), (('timeout', 'error'), 'Failed', '--failed')]


def segments(src, table):
    """A tile's bar: (label, colour, count) of each entry of the table that counts; an entry of
    several keys (timeout and error: 'Failed') adds them up."""
    out = []
    for k, label, var in table:
        v = sum(src.get(x, 0) for x in (k if isinstance(k, tuple) else (k,)))
        if v:
            out.append((label, var, v))
    return out


def dot(var):
    return f'<i class="dot" style="--c:var({var})"></i>'


def kpi(title, big, what, segs, n, noun, facts):
    """One kind's tile: the share, what it counts, the bar of every verdict group and its legend,
    and a row of facts ([(label, value)])."""
    bar = ''.join(f'<span style="flex:{v};--c:var({var})" title="{label}: {v:,} {noun}"></span>' for label, var, v in segs)
    legend = ''.join(f'<li>{dot(var)}<span>{label}</span><b>{v:,}</b><em>{share(v, n)}</em></li>' for label, var, v in segs)
    dl = ''.join(f'<div><dt>{k}</dt><dd>{v}</dd></div>' for k, v in facts)
    return (f'<section class="kpi"><h2>{e(title)}</h2><p class="big">{big}</p><p class="what">{what}</p>'
            f'<div class="bar">{bar}</div><ul class="legend">{legend}</ul><dl class="facts">{dl}</dl></section>')


REFUSED = {'feature-refused', 'constraint-refused', 'sketch-refused'}
NOBODY, IMPORTER, HOST = 'Nobody: the file', 'The importer', 'SolidCraft, or what the importer hands it'
GROUPS = [('Improve this plugin', ('The importer', 'The importer, or nobody'), 'the importer does not read or write it yet'),
          ('Improve SolidCraft', (HOST,), 'SolidCraft refuses, cannot measure or does not finish what the importer hands it; a few may still be the importer writing it badly'),
          ('Nothing to improve', (NOBODY, 'Nobody: the set of files'), 'the file holds no more, or is missing or damaged')]


def who(r):
    """Who has to act for a part of the report that is not exact: (verdict, who, why). The first
    rule that holds; a refusal by SolidCraft may still come from what the importer wrote, so that
    row names both."""
    v, codes = r['result'], set(r.get('loss_codes') or ())
    if v == 'TIMEOUT': return late(r)
    if v == 'IMPORT ONLY': return v, NOBODY, 'holds a finished body and no history; the solid is the whole part'
    if v == 'NO SOLID':
        if not sum((r.get('features') or {}).values()): return v, NOBODY, 'holds no feature and no body: sketches and parameters at most'
        return v, IMPORTER, 'holds surfaces or other features that make no solid; surfaces are not imported yet'
    if v == 'DIFFERS':
        if codes & REFUSED: return v, HOST, 'SolidCraft refused a feature, sketch or constraint as written'
        if 'feature-kind' in codes: return v, IMPORTER, 'a feature kind is not written yet'
        return v, IMPORTER, 'a feature, sketch or constraint is not carried over fully'
    if v == 'NO REFERENCE':
        if any(b.startswith('SolidCraft') for b in r.get('blocked') or ()): return v, HOST, 'SolidCraft does not read the stored solid as a closed solid'
        return v, IMPORTER, 'the stored solid is not read yet'
    return v, IMPORTER, 'the import ended with an error'


def late(r):
    """Who has to act for a TIMEOUT row: SolidCraft; why: out of time, or a process ended by a
    signal (check_assembly.is_ended)."""
    if any(' was ended by ' in t for t in (r.get('differences') or []) + (r.get('reasons') or [])):
        return 'TIMEOUT', HOST, 'no result: a process was ended by a signal (out of memory at the run\'s cap?)'
    return 'TIMEOUT', HOST, 'not finished within the time limit'


MISSING = 'Nobody: the set of files'


def who_assembly(r):
    """Who has to act for an assembly that is not exact: (verdict, who, why). Of several reasons the
    one somebody can act on comes first: the importer's, SolidCraft's, then the files'."""
    v, left, text = r['result'], set(r.get('left_out') or ()), ' '.join(r.get('differences') or ())
    if v == 'ERROR':
        return (v, NOBODY, 'cannot be read: damaged, or older than the releases read') if 'cannot be read' in text else (v, IMPORTER, 'the import ended with an error')
    if v == 'TIMEOUT': return late(r)
    if v == 'ASSEMBLY DIFFERS':
        return (v, HOST, 'SolidCraft did not open the design') if 'did not open' in text else (v, IMPORTER, 'a body is not where its part and placement put it')
    t = r.get('totals') or {}
    if v == 'NO REFERENCE' and not left and t.get('occurrences', 0) <= t.get('bead_standins', 0):      # an empty weldment has the stand-in of its beads only
        return v, NOBODY, 'places no part'
    if left - {'part-no-solid', 'part-not-found', 'part-solid-refused'}: return v, IMPORTER, 'an occurrence, a weld or a file inside the file is not placed'
    if 'part-solid-refused' in left: return v, HOST, "SolidCraft refused a part's stored solid"
    if 'could not measure' in text: return v, HOST, 'SolidCraft could not measure a part alone'
    if 'part-no-solid' in left: return v, 'The importer, or nobody', 'a part holds no solid: surfaces, not imported yet, or nothing'
    if 'part-not-found' in left: return v, MISSING, 'a part file is not beside or below the assembly'
    return v, IMPORTER, 'nothing placed could be compared' if v == 'NO REFERENCE' else 'not every body was compared'


WHO = {'parts': ('check-report.json', ('EXACT', 'WITHIN TOLERANCE'), who, 'Parts', 'with their history',
                 ['IMPORT ONLY', 'NO SOLID', 'DIFFERS', 'NO REFERENCE', 'TIMEOUT', 'ERROR', 'REBUILD FAILED']),
       'assemblies': ('check-assemblies.json', ('ASSEMBLY EXACT',), who_assembly, 'Assemblies', 'exact',
                      ['ASSEMBLY INCOMPLETE', 'ASSEMBLY DIFFERS', 'NO REFERENCE', 'TIMEOUT', 'ERROR'])}


def who_card(out=OUT, kind='parts'):
    """What stands between the files of the last finished check and exact, and who has to act."""
    name, good, rule, title, goal, order = WHO[kind]
    try:
        rows = json.load(open(os.path.join(out, name), encoding='utf-8'))
    except (OSError, ValueError):
        return ''
    rows = rows.get('designs') if isinstance(rows, dict) else rows
    if not rows or any('result' not in r for r in rows):
        return ''
    done = sum(1 for r in rows if r['result'] in good)
    got = {}
    for r in rows:
        if r['result'] not in good:
            k = rule(r)
            got[k] = got.get(k, 0) + 1
    label = lambda v: v.replace('ASSEMBLY ', '').capitalize()
    body = ''
    for name, members, note in GROUPS:                  # one block per side that can act, its sum first
        mine = sorted(((k, n) for k, n in got.items() if k[1] in members), key=lambda kv: -kv[1])
        if not mine: continue
        total = sum(n for _, n in mine)
        body += f'<tr class="group"><td class="what" colspan="2"><b>{e(name)}</b> <span class="dim">{e(note)}</span></td><td><b>{total:,}</b></td><td><b>{share(total, len(rows))}</b></td></tr>'
        body += ''.join(f'<tr><td class="what verdict">{dot(COLOUR.get(v, "--failed"))}{e(label(v))}</td><td class="what">{e(why)}</td><td>{n:,}</td><td>{share(n, len(rows))}</td></tr>'
                        for (v, w, why), n in mine)
    return (f'<section><details class="fold" id="who-{kind}"><summary><h2>{title}: what to improve, and where</h2><span class="dim">the last finished check: {len(rows):,}, {done:,} {goal}</span></summary>'
            f'<table class="who"><tr><th class="what">Verdict</th><th class="what">Why</th><th>{title}</th><th></th></tr>{body}</table></details></section>')


def headline(runs):
    last = runs[-1]; n = last['parts']; c = count(last, CORRECT)
    segs = segments(last, SEGMENTS)
    x = last.get('exact', 0)
    facts = [('Run', f'{last["run"]} <span class="dim aside">{last["date"]}</span>'),
             ('History exact', f'{share(x, n)} <span class="dim aside">{x:,} parts</span>')]
    if 'plugin' in last:
        facts.append(('Plugin gives the history', share(last['plugin']['history'], n)))
    # the big number counts as Fusion's does: the part opens as the solid the file stores, with its history or without
    return kpi('Inventor ' + KIND['parts']['title'].lower(), share(c, n), f'open correctly, solid or history: {c:,} of {n:,} parts', segs, n, 'parts', facts)


def assemblies_headline(runs):
    """The assemblies of the latest run that measured them: their own share, count and bar, apart
    from the parts' (a placeholder before the first such run)."""
    last = next((r for r in reversed(runs) if 'assemblies' in r), None)
    if not last:
        return (f'<section class="kpi empty"><h2>{e("Inventor " + KIND["assemblies"]["title"].lower())}</h2><p class="big">–</p>'
                '<p class="what">not measured by a recorded run yet</p></section>')
    b = last['assemblies']; n = b['assemblies']
    segs = segments(b, ASSEMBLY_SEGMENTS)
    o = b['occurrences']
    facts = [('Run', f'{last["run"]} <span class="dim aside">{last["date"]}</span>'),
             ('Occurrences placed', f'{o["placed"]:,} <span class="dim">of {o["read"]:,}</span>')]
    if 'plugin' in b:
        facts.append(('Plugin exact', share(b['plugin']['exact'], n)))
    return kpi('Inventor ' + KIND['assemblies']['title'].lower(), share(b['exact'], n), f'exact, every part in place: {b["exact"]:,} of {n:,} assemblies',
               segs, n, 'assemblies', facts)


FUSION_FILES = os.path.join(ROOT, 'corpus', 'fusion', 'files')


FUSION_SEGMENTS = [('solids', 'Solids', '--exact'), ('incomplete', 'Incomplete', '--differs'), ('no_reference', 'No reference', '--noref'),
                   ('no_solid', 'No solid', '--nosolid'), (('timeout', 'error'), 'Failed', '--failed')]
# Fusion as a kind of file of the page, beside check.KINDS: its check is tools/check_fusion.py,
# counted in designs, with a log and a report of its own below OUT/fusion.
FUSION = {'key': 'fusion', 'title': 'Fusion designs (.f3d, .f3z)', 'noun': 'designs', 'ext': '.f3d, .f3z', 'report': 'fusion/check-fusion',
          'page': 'fusion/check-fusion.md', 'log': 'fusion/check-fusion.log', 'verdicts': [v for _k, v in record_run.FUSION_VERDICTS],
          'exact': 'SOLIDS', 'failed': ('TIMEOUT', 'ERROR')}
# The check's second stage: each file written as a design and opened, counted in files.
FUSION_OPENED = {'key': 'fusion-opened', 'title': 'Fusion files opened as designs', 'noun': 'files opened as designs', 'ext': '.f3d, .f3z',
                 'report': 'fusion/check-fusion', 'page': 'fusion/check-fusion.md', 'log': 'fusion/check-fusion.log',
                 'verdicts': [v for _k, v in record_run.FUSION_OPENED], 'exact': 'DESIGN EXACT', 'failed': ('TIMEOUT', 'ERROR')}
# The check's third stage (--plugin): each file imported through the installed plugin, counted in files.
FUSION_PLUGIN = {'key': 'fusion-plugin', 'title': 'Fusion files through the plugin', 'noun': 'files through the plugin', 'ext': '.f3d, .f3z',
                 'report': 'fusion/check-fusion', 'page': 'fusion/check-fusion.md', 'log': 'fusion/check-fusion.log',
                 'verdicts': [v for _k, v in record_run.FUSION_PLUGIN], 'exact': 'PLUGIN EXACT', 'failed': ('TIMEOUT', 'ERROR')}
COLOUR.update({'PLUGIN EXACT': '--exact', 'PLUGIN INCOMPLETE': '--differs', 'PLUGIN UNCHECKED': '--tol', 'PLUGIN DIFFERS': '--failed', 'REFUSED': '--noref'})
RANKS['fusion-plugin'] = {'PLUGIN EXACT': 0, 'NO SOLID': 1, 'PLUGIN INCOMPLETE': 2, 'PLUGIN UNCHECKED': 3, 'NO REFERENCE': 4, 'REFUSED': 4, 'PLUGIN DIFFERS': 5, 'TIMEOUT': 6, 'ERROR': 6}
COLOUR.update({'SOLIDS': '--exact', 'INCOMPLETE': '--differs', 'DESIGN EXACT': '--exact', 'DESIGN INCOMPLETE': '--differs', 'DESIGN DIFFERS': '--failed'})
RANKS['fusion-opened'] = {'DESIGN EXACT': 0, 'NO SOLID': 1, 'DESIGN INCOMPLETE': 2, 'NO REFERENCE': 3, 'DESIGN DIFFERS': 4, 'TIMEOUT': 5, 'ERROR': 5}
RANKS['fusion'] = {'SOLIDS': 0, 'NO SOLID': 1, 'INCOMPLETE': 2, 'NO REFERENCE': 3, 'TIMEOUT': 4, 'ERROR': 4}


def fusion_state(out=OUT, now=None, files=FUSION_FILES):
    """What the log of the Fusion check says (tools/check_fusion.py), in the shape run_state()
    gives for a kind of Inventor file, counted in designs: None when there is no log. The run
    says how many designs it holds once its archives are unpacked (`# designs: N`); until then
    the designs to come are reckoned from the files to come (`files`: total and done)."""
    log = os.path.join(out, FUSION['log'])
    try: lines = open(log, encoding='utf-8', errors='replace').read().splitlines()
    except OSError: return None
    now = now or datetime.datetime.now()
    total = start = known = stage = None; new = {}; opened = {}; through = None; finished = False
    verdicts = sorted(FUSION['verdicts'], key=len, reverse=True)      # NO SOLID is not a SOLIDS
    for line in lines:
        if line.startswith('# fusion check: '):
            words = line.split()
            total = int(words[3])
            start = datetime.datetime.fromisoformat(words[words.index('started') + 1])
        elif line.startswith('# designs: '):
            known = int(line.split()[2])
        elif line.startswith('# opened as designs: '):
            stage = [int(line.split()[4]), datetime.datetime.fromtimestamp(os.path.getmtime(log))]
        elif line.startswith('# through the plugin: '):
            through = {}
        elif line.startswith('plugin: '):
            v = next((v for v in sorted(FUSION_PLUGIN['verdicts'], key=len, reverse=True) if line[8:].startswith(v + ' ') or line[8:] == v), None)
            if v: through = dict(through or {}, **{line[8 + len(v):].split('  (')[0].strip(): v})
        elif line.startswith('opened: '):
            v = next((v for v in sorted(FUSION_OPENED['verdicts'], key=len, reverse=True) if line[8:].startswith(v + ' ')), None)
            if v: opened[line[8 + len(v):].split('  (')[0].strip()] = v
        elif line.startswith('report: '):
            finished = True
        else:
            v = next((v for v in verdicts if line.startswith(v + ' ')), None)
            if v:
                new[line[len(v):].split('  (')[0].strip()] = v
    old = {}
    for name in ('.prev.json',) + (() if total or finished else ('.json',)):
        try: rows = json.load(open(os.path.join(out, FUSION['report'] + name), encoding='utf-8'))['designs']
        except (OSError, ValueError, KeyError, TypeError): continue
        old = {r['file'] + ('!' + r['design'] if r['design'] else ''): r['result'] for r in rows}; break
    done_files = len({k.split('!')[0] for k in new})
    done = len(new)
    # designs to come: as many for each file to come as for each file done
    designs = done if finished or not total or not done_files else max(done, round(done * total / done_files))
    if known and not finished: designs = max(done, known)      # the run said how many it holds
    s = {'total': designs or len(old), 'done': done, 'finished': finished, 'counts': collections.Counter(new.values()),
         'ended': datetime.datetime.fromtimestamp(os.path.getmtime(log)), 'left': None, 'moves': collections.Counter(), 'gained': 0, 'lost': 0,
         'before': None, 'forecast': None, 'new': new, 'out': out, 'kind': FUSION, 'start': start, 'waiting': False,
         'paths': {k: os.path.join(files, k.split('!')[0]) for k in new}, 'files': (total, done_files),
         'changed': [(k, old[k], new[k]) for k in new if k in old and old[k] != new[k]]}
    if start and done_files and total and not finished:
        s['left'] = (now - start).total_seconds() / done_files * (total - done_files)
    if start and known and done and not finished:
        s['left'] = (now - start).total_seconds() / done * (known - done)
    if stage:                                 # the designs are done: the files are being opened
        s['finished'] = True
        s['opened'] = {'total': stage[0], 'done': len(opened), 'finished': finished, 'counts': collections.Counter(opened.values()),
                       'ended': s['ended'], 'left': None, 'moves': collections.Counter(), 'gained': 0, 'lost': 0, 'before': None, 'forecast': None,
                       'new': opened, 'out': out, 'kind': FUSION_OPENED, 'start': start, 'waiting': False, 'changed': [],
                       'paths': {k: os.path.join(files, k) for k in opened}}
        if through is not None:               # the run has the third stage: each file through the plugin, counted apart
            s['plugin'] = dict(s['opened'], done=len(through), counts=collections.Counter(through.values()), new=through, kind=FUSION_PLUGIN,
                               moves=collections.Counter(), paths={k: os.path.join(files, k) for k in through})
    both = [k for k in new if k in old]
    if both:
        s['moves'] = collections.Counter((a, b) for _, a, b in s['changed'])
        s['gained'] = sum(n for (a, b), n in s['moves'].items() if b == 'SOLIDS')
        s['lost'] = sum(n for (a, b), n in s['moves'].items() if a == 'SOLIDS')
        s['before'] = sum(v == 'SOLIDS' for v in old.values())
        s['forecast'] = round(s['before'] + (s['gained'] - s['lost']) * (1 if finished else len(old) / len(both)))
    return s


def fusion_text(s):
    """The Fusion check in a few lines for the terminal ('' when there is no log)."""
    if not s:
        return ''
    counts = ', '.join('%s %d' % (v.lower(), s['counts'][v]) for v in FUSION['verdicts'] if s['counts'][v])
    total, done = s['files']
    head = ('Fusion check finished: %d designs in %d files' % (s['done'], done) if s['finished'] else
            'Fusion check running: %d of %s designs%s' % (s['done'], s['total'] or '?', ', about %s left' % clock(s['left']) if s['left'] else ''))
    lines = [head, '  designs: %s' % (counts or 'none yet')]
    if s['before'] is not None:
        lines.append('  against the run before: %d became solids, %d no longer solids' % (s['gained'], s['lost']))
    o = s.get('opened')
    if o:
        lines.append('  opened as designs: %d of %d files%s: %s' % (o['done'], o['total'], '' if o['finished'] else ' (running)',
                     ', '.join('%s %d' % (v.lower(), o['counts'][v]) for v in FUSION_OPENED['verdicts'] if o['counts'][v]) or 'none yet'))
    p = s.get('plugin')
    if p:
        lines.append('  through the plugin: %d of %d files%s: %s' % (p['done'], p['total'], '' if p['finished'] else ' (running)',
                     ', '.join('%s %d' % (v.lower(), p['counts'][v]) for v in FUSION_PLUGIN['verdicts'] if p['counts'][v]) or 'none yet'))
    return '\n'.join(lines)


def who_fusion(r):
    """Who has to act for a design that is not SOLIDS: (verdict, who, why)."""
    v, reasons = r['result'], ' '.join(r.get('reasons') or ())
    if v == 'NO SOLID': return v, NOBODY, 'holds no solid body: sketches, surfaces, or only other designs'
    if v == 'INCOMPLETE': return v, IMPORTER, 'a solid body is not carried over by the reader yet'
    if v == 'NO REFERENCE':
        if 'SolidCraft' in reasons: return v, HOST, 'SolidCraft does not read a solid as it was written'
        return v, IMPORTER, 'a solid blob is not read yet'
    if v == 'TIMEOUT': return late(r)
    return (v, NOBODY, 'cannot be read: damaged, or no archive') if 'cannot be read' in reasons or 'ZIP' in reasons or 'archive' in reasons else (v, IMPORTER, 'the check ended with an error')


WHO['fusion'] = ('fusion/check-fusion.json', ('SOLIDS',), who_fusion, 'Fusion designs', 'with all their solids',
                 ['NO SOLID', 'INCOMPLETE', 'NO REFERENCE', 'TIMEOUT', 'ERROR'])


def fusion_headline(rm, files=FUSION_FILES):
    """Fusion's two tiles, as Inventor's parts and assemblies: the files (the share that opens
    exact, every body in place, from the latest recorded run that opened them) and the designs
    (the share whose solids are all read and read by SolidCraft as written, latest run of
    docs/results-fusion.json). Where the roadmap's milestone stands goes with the files. A dash
    in each before the first run."""
    runs = record_run.fusion_runs()
    ms = next((m for m in rm['milestones'] if m['title'].startswith('Fusion')), None) if isinstance(rm, dict) else None
    road = [('Roadmap', f'{sum(s["state"] == "done" for s in ms["steps"])} <span class="dim">of {len(ms["steps"])} steps</span>')] if ms else []
    def empty(title, what, facts):
        dl = ''.join(f'<div><dt>{k}</dt><dd>{v}</dd></div>' for k, v in facts)
        return (f'<section class="kpi empty"><h2>{e(title)}</h2><p class="big">–</p>'
                f'<p class="what">{what}</p>{f"<dl class=facts>{dl}</dl>" if dl else ""}</section>')
    files_title = 'Fusion files (.f3d, .f3z)'
    if not runs:
        n = sum(f.lower().endswith(('.f3d', '.f3z')) and not f.startswith('._') for _d, _s, fs in os.walk(files) for f in fs)
        corpus = [('Corpus', f'{n:,} <span class="dim">files</span>')] if n else []
        return (empty(files_title, 'not opened by a recorded run yet', road + corpus)
                + empty(FUSION['title'], 'not measured by a recorded run yet', []))
    r = runs[-1]; d = r['designs']
    run = ('Run', f'{r["run"]} <span class="dim aside">{r["date"]}</span>')
    o = next((x for x in reversed(runs) if x.get('opened')), None)
    if o:
        f = o['opened']['files']
        segs = segments(o['opened'], OPENED_SEGMENTS)
        facts = [('Run', f'{o["run"]} <span class="dim aside">{o["date"]}</span>'),
                 ('Occurrences placed', f'{o["opened"]["occurrences"]["placed"]:,} <span class="dim">of {o["opened"]["occurrences"]["read"]:,}</span>')]
        p = next((x for x in reversed(runs) if x.get('plugin')), None)      # the latest run with the plugin stage, counted apart
        if p:
            facts.append(('Plugin exact', f'{share(p["plugin"]["exact"], p["plugin"]["files"])} <span class="dim aside">{p["plugin"]["exact"]:,} of {p["plugin"]["files"]:,} files'
                                          f'{"" if p is o else ", run %d" % p["run"]}</span>'))
        files_tile = kpi(files_title, share(o['opened']['exact'], f), f'open exact, every body in place: {o["opened"]["exact"]:,} of {f:,} files',
                         segs, f, 'files', facts + road)
    else:
        files_tile = empty(files_title, 'not opened by a recorded run yet: the designs\' solids are read, they do not open yet', road)
    facts = [run, ('Solid bodies', f'{r["bodies"]:,}')]
    if r.get('opened'):
        facts.append(('Bodies in the designs', f'{r["opened"]["bodies"]["distinct"]:,} <span class="dim">in {r["opened"]["bodies"]["places"]:,} places</span>'))
    segs = segments(r, FUSION_SEGMENTS)
    return files_tile + kpi(FUSION['title'], share(r['solids'], d), f'all solids read: {r["solids"]:,} of {d:,} designs',
                            segs, d, 'designs', facts)


OPENED_SEGMENTS = [('exact', 'Exact', '--exact'), ('incomplete', 'Incomplete', '--differs'), ('differs', 'Differs', '--failed'),
                   ('no_reference', 'No reference', '--noref'), ('no_solid', 'No solid', '--nosolid'), (('timeout', 'error'), 'Failed', '--failed')]


def status(run, now):
    """The badge in the page's head: a check running, or when the last one ended."""
    going = [s for s in run.values() if not s['finished'] and not s.get('waiting')]
    if going:
        s = going[0]; whole = whole_left(run)
        left = f'<span class="aside">{clock(whole)} left</span>' if whole is not None else f'<span class="aside">{clock(s["left"])} left</span>' if s['left'] is not None else ''
        return f'<span class="status live"><i></i>Checking {s["kind"]["noun"]} {pct(s["done"], s["total"]):.0f} %{left}</span>'
    if run:
        ended = max(s['ended'] for s in run.values())
        return f'<span class="status"><i></i>Idle<span class="aside">last check {ended:%d %b %H:%M}</span></span>'
    return ''


def short(v):
    """A verdict in a check's card, whose title names the kind already: 'assembly exact' is 'exact'."""
    v = v.lower()
    return next((v[len(k):] for k in ('assembly ', 'design ', 'plugin ') if v.startswith(k)), v)


def run_card(s, now, whole=None):
    """The check of one kind of file: how far (the bar coloured by the verdicts so far), the counts,
    against the run before. `whole`: the time left of the whole run when more than this kind is
    still to come."""
    if not s or (s['finished'] and (now - s['ended']).total_seconds() > 12 * 3600):
        return ''
    n, t, kind = s['done'], s['total'], s.get('kind', KIND['parts'])
    what = f'{kind["noun"]} ({kind["ext"]})'
    if s.get('waiting'):
        when = (f'about {clock(s["left"])}, as long as the last assemblies\' check took for as many' if s['left'] is not None
                else 'no earlier assemblies\' check to reckon with')
        return (f'<section class="run queued"><header><h2>{e(kind["title"])}: {t:,} to check after the parts</h2>'
                f'<span class="eta dim">queued</span></header><p class="dim">{when}</p></section>')
    system = 'Fusion' if kind['key'].startswith('fusion') else 'Inventor'      # each system's check is its own
    head = (f'{system} check running: {n:,} of {t:,} {what}' if not s['finished']
            else f'Last {system} check finished {s["ended"]:%H:%M}: {n:,} {what}')
    eta = (f'<span class="eta"><span class="state-live">In progress</span><b>{clock(s["left"])}</b> left</span>' if s['left'] is not None and not s['finished']
           else f'<span class="eta dim">{pct(n, t):.1f} %</span>')
    meter = ''.join(f'<span style="width:{pct(s["counts"][v], t):.3f}%;--c:var({COLOUR[v]})" title="{e(short(v))}: {s["counts"][v]:,}"></span>'
                    for v in kind['verdicts'] if s['counts'][v])
    chips = ''.join(f'<li>{dot(COLOUR[v])}{e(short(v))} <b>{s["counts"][v]:,}</b></li>' for v in kind['verdicts'] if s['counts'][v])
    rank = RANKS[kind['key']]
    exact = short(kind['exact'])
    moves = ''
    if s['moves']:
        rows = ''.join(f'<li class="{"up" if rank[b] < rank[a] else "down" if rank[b] > rank[a] else ""}">'
                       f'<span>{dot(COLOUR[a])}{e(short(a))}</span><span class="arrow">{ARROW}</span><span>{dot(COLOUR[b])}{e(short(b))}</span><b>{k:,}</b></li>'
                       for (a, b), k in s['moves'].most_common(8))
        fc = (f'<span class="dim">{exact} {s["before"]:,} before, {"now" if s["finished"] else "forecast"} <b>{s["forecast"]:,}</b></span>'
              if s['forecast'] is not None else '')
        pills = ((f'<span class="pill up">+{s["gained"]} became {exact}</span>' if s['gained'] else '')
                 + (f'<span class="pill down">−{s["lost"]} no longer {exact}</span>' if s['lost'] else '')
                 or f'<span class="dim">no file became or stopped being {exact}</span>')
        moves = f'<div class="against"><h3>Against the run before</h3>{pills}{fc}</div><ul class="moves">{rows}</ul>'
    rest = f'<p class="dim whole">the whole run (every kind): about {clock(whole)} left</p>' if whole is not None else ''
    return (f'<section class="run sys-{system.lower()}{"" if s["finished"] else " live"}"><header><h2>{logo(system)}{head}</h2>{eta}</header>'
            f'<div class="meter">{meter}</div><ul class="chips">{chips}</ul>{moves}{rest}</section>')


def part_list(title, parts, links, paths, colour='--dim'):
    """One list of (part, text); a part in links ({part: path}, the finished run's report) links to
    its entry in check-report.html, one in paths has a button that copies its full path."""
    if not parts:
        return ''
    def item(p, t):
        folder, name = os.path.split(p)
        label = f'<span class="dir">{e(folder + "/") if folder else ""}</span><b>{e(name)}</b>'
        label = f'<a class="name" href="check-report.html#{anchor(p)}">{label}</a>' if p in links else f'<span class="name">{label}</span>'
        return f'<li>{label}<span class="tag">{e(t)}</span>{copy_button(paths[p]) if p in paths else "<span></span>"}</li>'
    li = ''.join(item(p, t) for p, t in parts[:SHOWN])
    more = f'<li class="more">and {len(parts) - SHOWN:,} more in the <a href="check-report.html">check report</a></li>' if len(parts) > SHOWN else ''
    return f'<h3>{dot(colour)}{title} <span class="count">{len(parts):,}</span></h3><ul class="parts">{li}{more}</ul>'


def parts_card(s):
    """The parts (or the files of another kind) to look at in the last check: failed, worse than
    the run before, newly exact. Only parts link to their entry in the check report."""
    if not s or s.get('waiting'):
        return ''
    kind = s.get('kind', KIND['parts'])
    if kind['key'] != 'parts':
        rank, exact = RANKS[kind['key']], kind['exact']
        failed = sorted((p, v.lower()) for p, v in s['new'].items() if v in kind['failed'])
        worse = sorted((p, f'{a.lower()}, now {b.lower()}') for p, a, b in s['changed'] if rank[b] > rank[a] and b not in kind['failed'])
        better = sorted((p, f'{a.lower()}, now {exact.lower()}') for p, a, b in s['changed'] if b == exact)
        body = (part_list('Failed (timeout, error)', failed, {}, s['paths'], '--failed')
                + part_list('Worse than the run before', worse, {}, s['paths'], '--differs')
                + part_list(f'Became {exact.lower()}', better, {}, s['paths'], '--exact'))
        page = kind.get('page', kind['report'] + '.html')
        return (f'<section><h2>{e(kind["title"])} to look at</h2><p class="dim">Every one is in '
                f'<a href="{page}">{page}</a>.</p>{body or "<p class=dim>none</p>"}</section>')
    files = {}                              # the report belongs to this run only once it is written
    if s['finished']:
        try:
            files = {r['part']: r['file'] for r in json.load(open(os.path.join(s['out'], 'check-report.json'), encoding='utf-8'))}
        except (OSError, ValueError, KeyError):
            pass
    failed = sorted((p, v.lower()) for p, v in s['new'].items() if v in FAILED)
    worse = sorted((p, f'{a.lower()}, now {b.lower()}') for p, a, b in s['changed'] if RANK[b] > RANK[a] and b not in FAILED)
    better = sorted((p, f'{a.lower()}, now exact') for p, a, b in s['changed'] if b == 'EXACT')
    paths = {**s.get('paths', {}), **files}
    body = (part_list('Failed (timeout, error, rebuild failed)', failed, files, paths, '--failed')
            + part_list('Worse than the run before', worse, files, paths, '--differs')
            + part_list('Became exact', better, files, paths, '--exact'))
    copy = '<b>Copy path</b> puts its full path on the clipboard for File &gt; Open.'
    where = (f'Click a part for its entry in the <a href="check-report.html">check report</a>. {copy}' if files
             else f'The check report with every part is written when the run ends; these are the parts so far. {copy}')
    return f'<section><h2>Parts to look at</h2><p class="dim">{where}</p>{body or "<p class=dim>none</p>"}</section>'


def roadmap_card(rm):
    if not isinstance(rm, dict):
        return f'<section><h2>Roadmap</h2><p class="down">The roadmap cannot be shown: {e(str(rm))}</p></section>'
    items = []
    for i, st in enumerate(rm['milestones'], 1):
        state = milestone_state(st)
        steps = ''.join(f'<li class="{s["state"].replace(" ", "-")}">{e(s["text"])}</li>' for s in st['steps'])
        note = f'<p class="note">{e(st["note"])}</p>' if st.get('note') else ''
        done, total = sum(s['state'] == 'done' for s in st['steps']), len(st['steps'])
        items.append(f'<li class="milestone {state.replace(" ", "-")}"><header><span class="num">{i}</span><h3>{e(st["title"])}</h3>'
                     f'<span class="state">{state}</span><span class="frac">{done}/{total}</span>'
                     f'<span class="mini"><span style="width:{pct(done, total):.0f}%"></span></span></header>'
                     f'<p class="dim">{e(st.get("goal") or "")}</p><ul class="steps">{steps}</ul>{note}</li>')
    return f'<section><h2>Roadmap</h2><ol class="milestones">{"".join(reversed(items))}</ol></section>'      # the last milestone first, 1 at the bottom


CHART_RUNS = 15                             # the chart shows the latest runs, zoomed to their range


def chart(runs, lines=None, what='Correct and exact share', H=260, size=lambda r: r['parts']):
    """Correct % (green) and exact % (grey) over runs, the scale zoomed to their range so that small
    steps show; x in % of the width (a few % kept free for the labels), y in pixels. `lines`: other
    lines, as (class, name, values) (the assemblies' chart). A run measured on another number of
    files than the run before it (`size`) has a dashed line with that change: the corpus changed
    there, so the shares on its two sides are of different sets."""
    TOP, BOTTOM = 12, 20
    plot = H - TOP - BOTTOM
    lines = lines or [('correct', 'correct', [pct(count(r, CORRECT), r['parts']) for r in runs]), ('exact', 'exact', [pct(r.get('exact', 0), r['parts']) for r in runs])]
    values = [v for _, _, vs in lines for v in vs if v is not None]
    span = max(values) - min(values)
    if span < 2: values = values + [max(values) + 1, min(values) - 1]      # one run or a flat line: a scale all the same
    step = next(st for st in (1, 2, 5, 10, 20) if span / st <= 8)
    lo, hi = (min(values) // step) * step, (max(values) // step + 1) * step
    y = lambda p: TOP + plot * (hi - p) / (hi - lo)
    xs = [45.0] if len(runs) == 1 else [3 + 87 * i / (len(runs) - 1) for i in range(len(runs))]
    out = [f'<svg class="chart" width="100%" height="{H}" role="img" aria-label="{what} over the last {len(runs)} runs">']
    p = lo
    while p <= hi:
        out.append(f'<line x1="0" x2="91%" y1="{y(p):.1f}" y2="{y(p):.1f}" class="grid"/><text x="0" y="{y(p) - 3:.1f}">{p:g} %</text>')
        p += step
    for i in range(1, len(runs)):
        d = size(runs[i]) - size(runs[i - 1])
        if d:
            low = i > 1 and size(runs[i - 1]) != size(runs[i - 2])      # the run before has a label too: this one a line lower
            out.append(f'<line x1="{xs[i]:.2f}%" x2="{xs[i]:.2f}%" y1="{TOP}" y2="{H - BOTTOM}" class="mark"><title>run {runs[i]["run"]}: corpus {size(runs[i - 1]):,} to {size(runs[i]):,} files</title></line>'
                       f'<text x="{xs[i]:.2f}%" y="{TOP + 8 if low else TOP - 3}" text-anchor="{'start' if low else 'middle'}" dx="{3 if low else 0}" class="mark">{d:+,}</text>')
    every = -(-len(runs) // 18)                        # at most 18 run numbers under the axis
    for i, r in enumerate(runs):
        if (len(runs) - 1 - i) % every == 0:
            out.append(f'<text x="{xs[i]:.2f}%" y="{H - 4}" text-anchor="middle">{r["run"]}</text>')
    for cls, name, vs in lines:                       # a run that did not measure a line leaves a gap in it
        pts = [(x, y(v), r, v) for x, r, v in zip(xs, runs, vs) if v is not None]
        if not pts: continue
        out += [f'<line x1="{a[0]:.2f}%" y1="{a[1]:.1f}" x2="{b[0]:.2f}%" y2="{b[1]:.1f}" class="{cls}"/>'      # a polyline takes no %: segments
                for a, b in zip(pts, pts[1:]) if runs.index(b[2]) == runs.index(a[2]) + 1]
        out += [f'<circle cx="{x:.2f}%" cy="{yy:.1f}" r="3" class="{cls}"><title>run {r["run"]}: {name} {v:.1f} %</title></circle>' for x, yy, r, v in pts]
        out.append(f'<text x="{pts[-1][0] + 1.5:.2f}%" y="{pts[-1][1] + 4:.1f}" class="{cls} end">{pts[-1][3]:.1f} %</text>')
    out.append('</svg>')
    return '\n'.join(out)


def key(*items):
    """A chart's key: (class, name)."""
    return '<span class="key">' + ''.join(f'<span class="{c}"><i></i>{n}</span>' for c, n in items) + '</span>'


def when(r):
    """A run's date and the time it was recorded: '11-24 <span class=dim>19:39</span>' (runs 1 to 3: the date)."""
    return r['date'][5:] + (f' <span class="dim">{r["time"]}</span>' if r.get('time') else '')


def took(seconds):
    """How long a run's check took ('49m', '1h18m'), a dash when the run did not record it."""
    return clock(seconds) if seconds else '<span class="dim">–</span>'


def switch(n):
    """The buttons of a runs card: the last CHART_RUNS runs or all n (RUNS_JS); none for fewer."""
    return (f'<span class="switch"><button data-show="last">Last {CHART_RUNS}</button><button data-show="all">All {n}</button></span>'
            if n > CHART_RUNS else '')


def old(i):
    """A table row's class: rows past the last CHART_RUNS runs show only with All."""
    return '' if i < CHART_RUNS else ' class=old'


def charts(runs, *args):
    """The chart of the last CHART_RUNS runs and the one of all, the switch shows one."""
    return f'<div class="only-last">{chart(runs[-CHART_RUNS:], *args)}</div><div class="only-all">{chart(runs, *args)}</div>'


def runs_card(runs):
    """The chart and the table, of the last CHART_RUNS runs or of all; the buttons switch (RUNS_JS)."""
    rows = ''.join(f'<tr{old(i)}><td>{r["run"]}</td><td>{when(r)}</td><td>{r["parts"]:,}</td><td>{took(r.get("seconds"))}</td>'
                   f'<td class="up">{share(count(r, CORRECT), r["parts"])}</td><td>{share(r.get("exact", 0), r["parts"])}</td>'
                   f'<td class="what" title="{e(r["change"])}">{e(r["change"])}</td></tr>' for i, r in enumerate(reversed(runs)))
    return (f'<section class="runs last"><header><h2>{e(KIND["parts"]["title"])} by run</h2>{key(("correct", "correct"), ("exact", "exact"), ("mark", "files added"))}{switch(len(runs))}</header>'
            f'{charts(runs)}'
            f'<div class="fold"><table><tr><th>Run</th><th>Date</th><th>Parts</th><th>Duration</th><th>Correct</th><th>Exact</th><th class="what">What changed</th></tr>'
            f'{rows}</table>{more(len(runs))}</div></section>{assemblies_card(runs)}')


def assemblies_card(runs):
    """The assemblies by run, apart from the parts: exact % (green) and incomplete % (grey) of the
    runs that measured them, and their table."""
    done = [r for r in runs if 'assemblies' in r]
    head = f'<header><h2>{e(KIND["assemblies"]["title"])} by run</h2>{key(("correct", "exact"), ("exact", "incomplete"), ("mark", "files added"))}{switch(len(done))}</header>'
    if not done:
        return f'<section>{head}<p class="dim">No run has measured the assemblies yet: runs 1 to 41 measured parts only.</p></section>'
    b = lambda r: r['assemblies']
    lines = [('correct', 'exact', [pct(b(r)['exact'], b(r)['assemblies']) for r in done]),
             ('exact', 'incomplete', [pct(b(r)['incomplete'], b(r)['assemblies']) for r in done])]
    rows = ''.join(f'<tr{old(i)}><td>{r["run"]}</td><td>{when(r)}</td><td>{b(r)["assemblies"]:,}</td><td>{took(b(r).get("seconds"))}</td>'
                   f'<td class="up">{share(b(r)["exact"], b(r)["assemblies"])}</td><td>{share(b(r)["incomplete"], b(r)["assemblies"])}</td>'
                   f'<td>{b(r)["occurrences"]["placed"]:,} of {b(r)["occurrences"]["read"]:,}</td>'
                   f'<td>{share(b(r)["plugin"]["exact"], b(r)["assemblies"]) if "plugin" in b(r) else "–"}</td></tr>' for i, r in enumerate(reversed(done)))
    return (f'<section class="runs last">{head}{charts(done, lines, "Assemblies exact and incomplete", 180, lambda r: r["assemblies"]["assemblies"])}'
            f'<div class="fold"><table><tr><th>Run</th><th>Date</th><th>Assemblies</th><th>Duration</th><th>Exact</th><th>Incomplete</th><th>Occurrences placed</th><th>Plugin exact</th></tr>'
            f'{rows}</table>{more(len(done))}</div><p class="dim">Runs without a row measured parts only. Duration: the check of this kind of file in the full run, without the pass over its timeouts; short when the answers of SolidCraft come from the cache.</p></section>')


# The last runs or all of them, in every runs card at once; the choice is kept across the page's
# reloads (local storage only).
FOLD_ROWS = 4      # a runs table shows its last runs; the rest open on the user's click


def more(n):
    """The button under a runs table that opens or folds the runs past the last FOLD_ROWS."""
    return (f'<button class="more"><span class="closed">Show more</span><span class="opened">Show fewer</span></button>'
            if n > FOLD_ROWS else '')


RUNS_JS = """(()=>{const cs=document.querySelectorAll('section.runs');
const set=v=>{cs.forEach(c=>{c.classList.toggle('last',v==='last');c.classList.toggle('all',v==='all')});document.querySelectorAll('.switch button').forEach(b=>b.classList.toggle('on',b.dataset.show===v));try{localStorage.setItem('progress:runs',v)}catch(_){}};
document.querySelectorAll('.switch button').forEach(b=>b.addEventListener('click',()=>set(b.dataset.show)));
let v='last';try{v=localStorage.getItem('progress:runs')||'last'}catch(_){}set(v);
const fs=document.querySelectorAll('.fold');const open=o=>{fs.forEach(f=>f.classList.toggle('open',o));try{localStorage.setItem('progress:fold',o?'1':'')}catch(_){}};
document.querySelectorAll('.fold .more').forEach(b=>b.addEventListener('click',()=>open(!b.parentElement.classList.contains('open'))));
try{open(localStorage.getItem('progress:fold')==='1')}catch(_){}})();"""


# The page reloads itself every REFRESH s (a file:// page cannot fetch itself, so a whole reload):
# the open tab and the scroll position are kept (session storage), and a reload it made itself is
# shown by a short toast; a thin line at the top runs down to the next reload.
# A folded card (closed at first) stays as the reader left it over the page's reloads.
FOLD_JS = """document.querySelectorAll('details.fold').forEach(d=>{const k='progress:fold:'+d.id;try{d.open=localStorage.getItem(k)==='1'}catch(_){}
d.addEventListener('toggle',()=>{try{localStorage.setItem(k,d.open?'1':'0')}catch(_){}})});"""


RELOAD_JS = """(()=>{const K='progress:view';let v={};try{v=JSON.parse(sessionStorage.getItem(K)||'{}')}catch(_){}
const tabs=['overview','inventor','fusion','roadmap','runs'],h=location.hash.slice(1);
if(!tabs.includes(h)&&tabs.includes(v.tab))location.replace('#'+v.tab);
if(v.auto){requestAnimationFrame(()=>scrollTo(0,v.y||0));const t=document.getElementById('toast');t.classList.add('show');setTimeout(()=>t.classList.remove('show'),2600)}
let auto=false;const save=()=>{try{sessionStorage.setItem(K,JSON.stringify({tab:location.hash.slice(1)||'overview',y:scrollY,auto}))}catch(_){}};
addEventListener('hashchange',save);addEventListener('pagehide',save);
const go=()=>{auto=true;location.reload()};
setTimeout(()=>document.hidden?addEventListener('visibilitychange',go,{once:true}):go(),REFRESH*1000)})();"""


def last_commits():
    try:
        out = subprocess.run(['git', '-C', ROOT, 'log', '--format=%h %ad %s', '--date=format:%Y-%m-%dT%H:%M', '-10'],
                             capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return []
    return out.stdout.splitlines() if out.returncode == 0 else []


# --- the open issues -------------------------------------------------------------------------

ISSUES_MAX_AGE = 60                         # seconds an answer of GitHub is used before it is asked again
ISSUES_STALE = 300                          # an older list is marked with its age
ISSUES_CMD = ['gh', 'issue', 'list', '--state', 'open', '--json', 'number,title,url,author,createdAt,updatedAt,comments,labels', '--limit', '50']


def gh_issues():
    """The open issues of this checkout's repository as `gh` gives them, None when it cannot
    (no gh, no network, not signed in, no answer in 10 s)."""
    try:
        got = subprocess.run(ISSUES_CMD, cwd=ROOT, capture_output=True, text=True, timeout=10, stdin=subprocess.DEVNULL)
        return json.loads(got.stdout) if got.returncode == 0 else None
    except (OSError, subprocess.SubprocessError, ValueError):
        return None


def open_issues(out=OUT, now=None, fetch=gh_issues):
    """{'issues': the list or None (never read), 'age': seconds since GitHub gave it}. GitHub is
    asked (`fetch`; None: never) when out/issues.json is older than ISSUES_MAX_AGE, and after a
    failure not before that time has passed again; a failure keeps the list of before."""
    try:
        t = (now or datetime.datetime.now()).timestamp()
        path = os.path.join(out, 'issues.json')
        try:
            kept = json.load(open(path, encoding='utf-8'))
            kept = {'fetched': float(kept['fetched']), 'tried': float(kept.get('tried') or 0),
                    'issues': [i for i in kept['issues'] if isinstance(i, dict)] if isinstance(kept['issues'], list) else None}
        except (OSError, ValueError, KeyError, TypeError):
            kept = {'fetched': 0.0, 'tried': 0.0, 'issues': None}
        last = max(kept['fetched'], kept['tried'])
        if fetch and not 0 <= t - last < ISSUES_MAX_AGE:
            try:
                got = fetch()
            except Exception:
                got = None
            if isinstance(got, list):
                kept = {'fetched': t, 'tried': t, 'issues': [i for i in got if isinstance(i, dict)]}
            else:
                kept['tried'] = t
            try:
                os.makedirs(out, exist_ok=True)
                tmp = f'{path}.{os.getpid()}.tmp'
                with open(tmp, 'w', encoding='utf-8') as f:
                    json.dump(kept, f)
                os.replace(tmp, path)
            except OSError:
                pass
        return {'issues': kept['issues'], 'age': max(0.0, t - kept['fetched']) if kept['issues'] is not None else None}
    except Exception:                          # the issues never cost the page
        return {'issues': None, 'age': None}


def text_of(value, key=None):
    """A field of GitHub's answer as text, whatever it holds."""
    if key is not None:
        value = value.get(key) if isinstance(value, dict) else None
    return value if isinstance(value, str) else '' if value is None else str(value)


def issue_age(created, now):
    """'5m', '3h', '12d' since an ISO time of GitHub; '' when it is none."""
    try:
        s = now.timestamp() - datetime.datetime.fromisoformat(created.replace('Z', '+00:00')).timestamp()
    except (AttributeError, ValueError, TypeError):
        return ''
    s = max(0, s)
    return f'{int(s // 60)}m' if s < 3600 else f'{int(s // 3600)}h' if s < 86400 else f'{int(s // 86400)}d'


def issue_comments(i):
    c = i.get('comments')
    return len(c) if isinstance(c, list) else c if isinstance(c, int) else 0


def issue_row(i, now):
    """An issue as a row: number, title (a link when the address is GitHub's), labels, who, age, comments."""
    url, title = text_of(i, 'url'), e(text_of(i, 'title')) or '<span class="dim">no title</span>'
    name = f'<a href="{e(url)}" target="_blank" rel="noopener noreferrer">{title}</a>' if url.startswith('https://github.com/') else title
    labels = ''.join(f' <span class="tag">{e(text_of(l, "name"))}</span>' for l in (i.get('labels') if isinstance(i.get('labels'), list) else []) if text_of(l, 'name'))
    n = issue_comments(i)
    age = issue_age(i.get('createdAt'), now)
    facts = ''.join(f'<span class="aside">{x}</span>' for x in (e(text_of(i.get('author'), 'login')), f'{age} ago' if age else '', f'{n} comment{"" if n == 1 else "s"}') if x)
    return f'<li><b>#{e(text_of(i, "number"))}</b><span class="msg">{name}{labels}</span><span class="dim">{facts}</span></li>'


def issues_card(state, now):
    """The open issues at the top of the overview: a card that draws the eye when there are any,
    one quiet line when there are none or they could not be read. `state`: open_issues(), None: nothing."""
    try:
        if state is None:
            return ''
        issues, age = state['issues'], state['age']
        if issues is None:
            return '<p class="dim reports issues-line">Open issues: could not be read from GitHub (<code>gh issue list</code>).</p>'
        old = f'as of {clock(age)} ago, GitHub could not be asked' if age >= ISSUES_STALE else ''
        if not issues:
            return f'<p class="dim reports issues-line">No open issues{f" ({old})" if old else ""}</p>'
        rows = ''.join(issue_row(i, now) for i in issues)
        return (f'<section class="issues"><header><h2>{len(issues)} open issue{"" if len(issues) == 1 else "s"}</h2>'
                f'<span class="dim">{old or "GitHub"}</span></header><ul class="issue-list">{rows}</ul></section>')
    except Exception:
        return '<p class="dim reports issues-line">Open issues: could not be shown.</p>'


def issues_text(state):
    """The terminal's line: 'open issues: 2 (#5 title…, #6 title…)'."""
    try:
        issues = state['issues']
        if issues is None:
            return 'open issues: could not be read from GitHub'
        def short(i):
            t = text_of(i, 'title')
            return f'#{text_of(i, "number")} {t[:40].rstrip() + "…" if len(t) > 40 else t}'
        more = f', and {len(issues) - 3} more' if len(issues) > 3 else ''
        old = f', as of {clock(state["age"])} ago' if state['age'] >= ISSUES_STALE else ''
        return f'open issues: {len(issues)}' + (f' ({", ".join(short(i) for i in issues[:3])}{more})' if issues else '') + old
    except Exception:
        return 'open issues: could not be shown'


COMMIT_TYPES = ('feat', 'fix', 'docs', 'test', 'refactor', 'chore', 'perf')


def commit_row(line):
    """'hash YYYY-MM-DDTHH:MM type(scope): subject' as a row: the type coloured, the scope dim;
    the time alone for a commit of today, the day for an older one."""
    h, t, subject = (line.split(' ', 2) + ['', ''])[:3]
    try:
        when = datetime.datetime.strptime(t, '%Y-%m-%dT%H:%M')
        t = f'{when:%H:%M}' if when.date() == datetime.datetime.now().date() else f'{when:%b} {when.day}'
    except ValueError:
        pass
    m = re.match(r'(\w+)(?:\(([^)]*)\))?!?:\s*(.*)', subject)
    kind, scope, text = (m.group(1), m.group(2) or '', m.group(3)) if m else ('', '', subject)
    cls = kind if kind in COMMIT_TYPES else 'other'
    badge = f'<span class="type {cls}">{e(kind)}</span>' if kind else '<span></span>'
    return (f'<li><code>{e(h)}</code><time>{e(t)}</time>{badge}'
            f'<span class="msg">{f"<span class=scope>{e(scope)}</span> " if scope else ""}{e(text)}</span></li>')


CSS = THEME + """
main{max-width:920px;margin:0 auto;padding:28px 20px 40px}
h1{font-size:1.05rem;font-weight:650;margin:0;letter-spacing:-.01em}
h2{font-size:.78rem;font-weight:600;margin:0;text-transform:uppercase;letter-spacing:.06em;color:var(--dim)}
h3{font-size:.9rem;font-weight:600;margin:0}
p{margin:4px 0}.dim{color:var(--dim);font-weight:normal}.up{color:var(--up)}.down{color:var(--down)}
section{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:16px 18px;margin-top:14px}
details.fold>summary{display:flex;align-items:baseline;gap:12px;cursor:pointer;list-style:none}details.fold>summary::-webkit-details-marker{display:none}details.fold>summary h2{flex:1}details.fold>summary h2::before{content:'';display:inline-block;width:5px;height:5px;margin:0 10px 2px 1px;border:solid var(--faint);border-width:0 1.5px 1.5px 0;transform:rotate(-45deg);transition:transform .15s}details.fold[open]>summary h2::before{transform:rotate(45deg)}
section>header{display:flex;align-items:baseline;gap:12px;margin-bottom:10px}section>header h2{flex:1}
.dot{display:inline-block;width:8px;height:8px;border-radius:50%;background:var(--c);margin-right:7px;flex:none}
/* the head: one bar that stays at the top, the title, the tabs and the state of the checks */
.top{position:sticky;top:0;z-index:10;display:flex;align-items:center;gap:28px;margin:-28px 0 6px;padding:14px 0 0;background:var(--bg);border-bottom:1px solid var(--line)}
.top h1{font-size:1rem;padding-bottom:12px}
nav{display:flex;gap:22px;flex:1}
nav a{padding:0 0 11px;color:var(--dim);font-size:.88rem;border-bottom:2px solid transparent}nav a:hover{color:var(--ink);text-decoration:none}
.status{display:inline-flex;align-items:center;gap:7px;font-size:.8rem;color:var(--dim);padding-bottom:12px;white-space:nowrap}
.status i{width:7px;height:7px;border-radius:50%;background:var(--faint)}
.status.live{color:var(--ink)}.status.live i{background:var(--accent);box-shadow:0 0 0 0 var(--accent);animation:pulse 2s infinite}
@keyframes pulse{0%{box-shadow:0 0 0 0 rgba(61,220,132,.6)}70%{box-shadow:0 0 0 7px rgba(61,220,132,0)}100%{box-shadow:0 0 0 0 rgba(61,220,132,0)}}
@media (max-width:700px){.top{flex-wrap:wrap;row-gap:4px}nav{order:3;flex-basis:100%}}
.tab{display:none;scroll-margin-top:100vh}.tab:target,main:not(:has(.tab:target)) #overview{display:block}
main:has(#overview:target) nav a[href="#overview"],main:has(#inventor:target) nav a[href="#inventor"],main:has(#fusion:target) nav a[href="#fusion"],
main:has(#roadmap:target) nav a[href="#roadmap"],main:has(#runs:target) nav a[href="#runs"],
main:not(:has(.tab:target)) nav a[href="#overview"]{color:var(--ink);font-weight:600;border-bottom-color:var(--accent)}
/* the two kinds side by side */
.kpis{display:grid;grid-template-columns:repeat(auto-fit,minmax(340px,1fr));gap:14px}
.system{margin-top:22px}.system>header{display:flex;align-items:baseline;gap:12px}.system>header h2{font-size:1.05rem;letter-spacing:0;text-transform:none;color:var(--ink)}
.system>header a{margin-left:auto;font-size:.8rem}.reports{margin-top:14px;font-size:.82rem}.kpis section{margin-top:14px}
@media (max-width:760px){.kpis{grid-template-columns:1fr}}
.kpi .big{font-size:3rem;font-weight:700;line-height:1;margin:14px 0 4px;color:var(--exact);letter-spacing:-.03em}
.kpi.empty .big{color:var(--faint)}
.kpi .what{color:var(--dim);font-size:.82rem}
.bar{display:flex;gap:2px;height:8px;margin:14px 0 12px;border-radius:99px;overflow:hidden}.bar span{background:var(--c)}
.legend{list-style:none;margin:0;padding:0;font-size:.8rem;display:grid;grid-template-columns:1fr 1fr;gap:3px 18px}
.legend li{display:flex;align-items:center;color:var(--dim)}.legend span{flex:1}
.legend b{color:var(--ink);font-weight:500;margin-right:8px}.legend em{font-style:normal;color:var(--ink);min-width:3.6em;text-align:right}
.facts{display:flex;flex-wrap:wrap;gap:6px 24px;margin:14px 0 0;padding-top:12px;border-top:1px solid var(--line)}
.facts dt{font-size:.7rem;color:var(--faint);text-transform:uppercase;letter-spacing:.05em}.facts dd{margin:0;font-weight:600}
/* a check */
.run h2{text-transform:none;letter-spacing:0;font-size:.92rem;color:var(--ink)}
.run.live{border-color:#1f3a2b}
.eta{font-size:.85rem;color:var(--dim);white-space:nowrap}.eta b{color:var(--ink);font-size:1.1rem}
.meter{display:flex;height:10px;border-radius:99px;background:var(--raise);overflow:hidden}.meter span{background:var(--c)}
.chips{list-style:none;display:flex;flex-wrap:wrap;gap:4px 16px;margin:10px 0 0;padding:0;font-size:.8rem;color:var(--dim)}
.chips li{display:flex;align-items:center}.chips b{color:var(--ink);font-weight:600;margin-left:5px}
.against{display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin-top:14px;padding-top:12px;border-top:1px solid var(--line);font-size:.82rem}
.against h3{font-size:.82rem;margin-right:4px}
.pill{border-radius:99px;padding:1px 10px;font-weight:600;font-size:.78rem}
.pill.up{background:rgba(61,220,132,.12)}.pill.down{background:rgba(240,96,90,.12)}.pill.zero{color:var(--faint);background:var(--raise)}
.moves{list-style:none;margin:8px 0 0;padding:0;font-size:.8rem}
.moves li{display:grid;grid-template-columns:minmax(0,14em) 1.5em minmax(0,14em) auto;align-items:center;padding:2px 0;color:var(--dim)}
.moves li span{display:flex;align-items:center}.moves .arrow{color:var(--faint);justify-content:center}
.moves b{text-align:right;color:var(--ink)}.moves li.up b{color:var(--up)}.moves li.down b{color:var(--down)}
.whole{margin-top:10px;font-size:.8rem}
.queued{padding:12px 18px}.queued header{margin:0}.queued h2{color:var(--dim)}.queued p{font-size:.8rem}
/* commits */
.commits{list-style:none;margin:0;padding:0;font-size:.82rem}
.commits li{display:grid;grid-template-columns:4.6em 3.6em 4.6em 1fr;gap:10px;align-items:baseline;padding:5px 0;border-top:1px solid var(--line)}
.commits li:first-child{border-top:0}
.commits code{font:.78rem ui-monospace,monospace;color:var(--faint)}.commits time{color:var(--dim);font-size:.78rem}
.type{font-size:.7rem;font-weight:600;text-align:center;border-radius:4px;padding:0 6px;color:var(--c,var(--dim));background:color-mix(in srgb,var(--c,var(--dim)) 14%,transparent)}
.type.feat{--c:var(--exact)}.type.fix{--c:var(--differs)}.type.docs{--c:var(--import)}.type.test{--c:var(--noref)}.type.perf{--c:var(--tol)}
.scope{color:var(--dim)}.msg{overflow-wrap:anywhere}
/* open issues */
section.issues{border-color:var(--note);box-shadow:inset 3px 0 0 var(--note)}section.issues h2{color:var(--note);font-size:.9rem}
.issue-list{list-style:none;margin:0;padding:0;font-size:.88rem}
.issue-list li{display:grid;grid-template-columns:3.2em 1fr auto;gap:10px;align-items:baseline;padding:6px 0;border-top:1px solid var(--line)}
.issue-list li:first-child{border-top:0}.issue-list b{color:var(--note)}.issue-list a{color:var(--ink);font-weight:600}
.issue-list .dim{font-size:.78rem;white-space:nowrap}.issues-line{margin-top:14px}
/* roadmap */
.milestones{list-style:none;margin:0;padding:0}
.milestone{padding:14px 0;border-top:1px solid var(--line)}.milestone:first-child{border-top:0;padding-top:0}
.milestone header{display:flex;align-items:center;gap:10px}.milestone h3{flex:1;font-size:.95rem}
.num{width:22px;height:22px;border-radius:50%;display:grid;place-items:center;font-size:.72rem;font-weight:700;background:var(--raise);color:var(--dim)}
.milestone.done .num{background:var(--exact);color:#06210f}.milestone.in-progress .num{background:transparent;box-shadow:inset 0 0 0 2px var(--accent);color:var(--accent)}
.state{font-size:.7rem;text-transform:uppercase;letter-spacing:.05em;color:var(--faint)}.milestone.in-progress .state{color:var(--accent)}
.frac{font-size:.78rem;color:var(--dim);min-width:2.6em;text-align:right}
.mini{width:70px;height:4px;border-radius:99px;background:var(--raise);overflow:hidden}.mini span{display:block;height:100%;background:var(--exact)}
.milestone>p{margin-left:32px;font-size:.82rem}.milestone.not-started h3{color:var(--dim)}
.steps{list-style:none;margin:6px 0 0 32px;padding:0;font-size:.82rem;color:var(--faint)}
.steps li{padding:2px 0 2px 20px;position:relative}.steps li::before{content:"";position:absolute;left:2px;top:.6em;width:7px;height:7px;border-radius:50%;box-shadow:inset 0 0 0 1.5px var(--faint)}
.steps li.done{color:var(--dim)}.steps li.done::before{box-shadow:none;background:var(--exact)}
.steps li.in-progress{color:var(--ink);font-weight:500}.steps li.in-progress::before{background:var(--accent);box-shadow:0 0 0 3px rgba(61,220,132,.2)}
.note{color:var(--note);font-size:.8rem;margin-left:32px!important}
/* runs */
.key{display:flex;gap:12px;font-size:.78rem;color:var(--dim)}.key i{display:inline-block;width:12px;height:2px;margin:0 6px 3px 0;vertical-align:middle}
.key .correct i{background:var(--up)}.key .exact i{background:var(--dim)}.key .plugin i{background:var(--plugin)}.key .mark i{width:0;height:11px;margin-bottom:1px;border-left:1px dashed var(--faint)}
.chart{display:block;overflow:visible}.chart text{fill:var(--faint);font-size:10px}.chart .grid{stroke:var(--line)}.chart line.mark{stroke:var(--faint);stroke-dasharray:3 3}
.chart .correct{stroke:var(--up);stroke-width:2;fill:var(--up)}.chart .exact{stroke:var(--dim);stroke-width:1.5;fill:var(--dim)}
:root{--plugin:#5aa9f7}.chart .plugin{stroke:var(--plugin);stroke-width:1.5;fill:var(--plugin)}
.chart text.end{stroke:none;font-size:11px;font-weight:600}.chart text.correct{fill:var(--up)}.chart text.exact{fill:var(--dim)}.chart text.plugin{fill:var(--plugin)}
.last .only-all,.all .only-last,.last tr.old{display:none}
.switch{display:inline-flex;background:var(--raise);border-radius:7px;padding:2px}
.switch button{font:inherit;font-size:.75rem;border:0;background:none;color:var(--dim);padding:1px 10px;border-radius:5px;cursor:pointer}
.switch button.on{background:var(--line);color:var(--ink)}
table{border-collapse:collapse;width:100%;font-size:.8rem;margin-top:12px}
th,td{padding:5px 8px;border-top:1px solid var(--line);text-align:right;vertical-align:top;white-space:nowrap}
th{color:var(--faint);font-weight:600;font-size:.7rem;text-transform:uppercase;letter-spacing:.05em;border:0}
.fold{margin-top:8px}.fold:not(.open) tr:nth-child(n+6){display:none}
.more{font:inherit;font-size:.8rem;color:var(--accent);background:none;border:0;padding:8px 8px 0;cursor:pointer}.more:hover{text-decoration:underline}
.fold.open .closed,.fold:not(.open) .opened{display:none}
tr:hover td{background:var(--raise)}.what{text-align:left;white-space:normal;color:var(--dim)}td.what{min-width:16em}.fold td.what{width:100%;max-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
table.who tr.group td{padding-top:14px;border-top:1px solid var(--faint);color:var(--ink)}table.who td.verdict{white-space:nowrap;padding-left:16px}table.who tr.group:hover td{background:none}
/* parts to look at */
section>h3{display:flex;align-items:center;margin-top:16px}.count{color:var(--faint);font-weight:500;margin-left:8px}
.parts{list-style:none;margin:6px 0 0;padding:0;font-size:.82rem}
.parts li{display:grid;grid-template-columns:1fr auto auto;gap:12px;align-items:center;padding:5px 8px;border-radius:6px}
.parts li:hover{background:var(--raise)}.parts .name{color:var(--ink);overflow-wrap:anywhere}.parts a.name:hover{text-decoration:none}
.parts .dir{color:var(--faint)}.parts b{font-weight:500}
.tag{font-size:.72rem;color:var(--dim);background:var(--raise);border-radius:4px;padding:1px 7px;white-space:nowrap}
.parts .more{display:block;color:var(--dim)}
/* reloads: the line runs down to the next one, the toast says one happened */
#tick{position:fixed;top:0;left:0;height:2px;width:100%;background:linear-gradient(90deg,transparent,var(--accent));opacity:.35;transform-origin:left;animation:tick var(--t) linear forwards}
@keyframes tick{from{transform:scaleX(1)}to{transform:scaleX(0)}}
#toast{position:fixed;right:20px;bottom:20px;display:flex;align-items:center;gap:8px;padding:8px 14px;border-radius:99px;font-size:.8rem;
background:rgba(28,31,35,.92);border:1px solid var(--line);color:var(--ink);box-shadow:0 8px 24px rgba(0,0,0,.4);backdrop-filter:blur(6px);
opacity:0;transform:translateY(8px);transition:opacity .35s ease,transform .35s ease;pointer-events:none}
#toast i{width:7px;height:7px;border-radius:50%;background:var(--accent);box-shadow:0 0 8px var(--accent)}
#toast.show{opacity:1;transform:none}
@media (prefers-reduced-motion:reduce){#tick{animation:none;display:none}#toast{transition:none}}
footer{color:var(--faint);font-size:.74rem;margin-top:24px;line-height:1.6}
/* the sober look: neutral figures, muted status colours, groups told apart by structure, not by colour */
:root{--bg:#0a0b0d;--card:#1a1d21;--raise:#252930;--line:#2e333a;--ink:#f4f4f1;--dim:#b3b7be;--faint:#868b93;
--accent:#8fb2ff;--up:#5cc795;--down:#ef726b;--note:#dcaa55;
--exact:#5cc795;--tol:#bccb63;--import:#56b4cc;--nosolid:#7a8089;--differs:#dc9a45;--noref:#9d92e0;--failed:#e7605b;--wrong:#e27a4f}
section{border-radius:8px}
.kpi .big{color:var(--ink);font-size:2.3rem;font-weight:600;letter-spacing:-.02em;margin:10px 0 2px}
h2,.run h2{text-transform:none;letter-spacing:0;font-size:.88rem;color:var(--ink)}
.tab>.activity:first-child,.tab>.activity:first-child{margin-top:18px}
.bar{height:6px;border-radius:3px;gap:1px}.meter{height:6px;border-radius:3px}
.system,.activity{margin-top:30px}
.system>header,.activity>header{display:flex;align-items:baseline;gap:12px;padding-bottom:8px;border-bottom:1px solid var(--line)}
.system>header h2,.activity>header h2{font-size:.95rem;font-weight:600;letter-spacing:0;text-transform:none;color:var(--ink)}
.activity>header{margin-bottom:0}.activity{margin-top:18px}
.system>header a{color:var(--dim)}.system>header a:hover{color:var(--ink)}
.system .kpis{gap:0;margin-top:12px;background:var(--card);border:1px solid var(--line);border-radius:8px}
.system .kpis section{margin:0;border:0;border-radius:0;background:none;padding:18px 20px}
.system .kpis section+section{border-left:1px solid var(--line)}
@media (max-width:760px){.system .kpis section+section{border-left:0;border-top:1px solid var(--line)}}
.run.live{border-color:var(--line)}.run h2{font-weight:600}
.state-live{font-size:.72rem;font-weight:600;color:var(--accent);margin-right:12px;text-transform:uppercase;letter-spacing:.06em}
.status.live i{background:var(--accent);box-shadow:none;animation:none}
.top nav a{font-weight:500}
main:not(:has(.tab:target)) nav a[href="#overview"],main:has(.tab:target) nav a{border-bottom-width:2px}
.type{background:none;padding:0;text-align:left;font-weight:500;color:var(--faint)}.type.feat,.type.fix,.type.docs,.type.test,.type.perf{color:var(--dim)}
.pill.up{background:color-mix(in srgb,var(--up) 14%,transparent)}.pill.down{background:color-mix(in srgb,var(--down) 14%,transparent)}
.milestone.done .num{color:#0f1012}
.aside{margin-left:.7em}.issue-list .aside:first-child{margin-left:0}.moves .arrow{display:flex;justify-content:center;color:var(--faint)}
/* each system's product colour, as a mark only: its initial, its tab's underline, the top edge of its panel */
:root{--inv:#f2b51b;--fus:#f26b1d}.sys-inventor{--sys:var(--inv)}.sys-fusion{--sys:var(--fus)}
.logo{display:inline-grid;place-items:center;flex:none;width:18px;height:18px;border-radius:4px;margin-right:9px;background:var(--sys);color:#1b1306;font-size:.7rem;font-weight:800;line-height:1;vertical-align:-3px}
.system>header h2,.activity>header h2,.run h2{display:flex;align-items:center}
.logo{vertical-align:middle;font-family:Inter,system-ui,sans-serif;padding-top:1px}
section.issues{border-color:var(--line);box-shadow:none}
/* flat: no outlines and square corners; areas told apart by their shade and the space between them */
section,.system .kpis,section.issues,.run.live{border:0;border-radius:0}
section{background:var(--card)}
.system .kpis{gap:3px;background:var(--bg);border-top:0}
.system .kpis section{background:var(--card);border:0!important}
.system>header,.activity>header{border-bottom:0;padding-bottom:0}
.facts,.against{border-top:0;padding-top:4px}
.bar,.meter,.bar span,.meter span{border-radius:0}
.logo,.pill,.switch,.switch button,.tag,.copy,button{border-radius:2px!important}
.commits li,.issue-list li{border-top-color:var(--raise)}section.issues h2{color:var(--ink)}.issue-list b{color:var(--dim)}
main:has(#inventor:target) nav a[href="#inventor"],main:has(#fusion:target) nav a[href="#fusion"]{border-bottom-color:var(--sys)}

"""


def fusion_runs_card():
    """Fusion's runs, its own numbering: the chart of the files opened exact (green), the designs
    with all their solids (grey) and the files exact through the plugin (blue; a run without that
    stage leaves a gap), and the table, newest first."""
    runs = record_run.fusion_runs()
    lines = [('correct', 'opened exact', [pct(r['opened']['exact'], r['opened']['files']) if r.get('opened') else None for r in runs]),
             ('exact', 'solids', [pct(r['solids'], r['designs']) for r in runs]),
             ('plugin', 'plugin exact', [pct(r['plugin']['exact'], r['plugin']['files']) if r.get('plugin') else None for r in runs])]
    head = (f'<header><h2>{e(FUSION["title"])} by run</h2>{key(("correct", "opened exact"), ("exact", "solids"), ("plugin", "plugin exact"), ("mark", "files added"))}'
            f'{switch(len(runs))}</header>')
    if not runs:
        return f'<section>{head}<p class="dim">No Fusion run recorded yet.</p></section>'
    rows = ''.join(f'<tr{old(i)}><td>{r["run"]}</td><td>{when(r)}</td><td>{r.get("files", 0):,}</td><td>{r["designs"]:,}</td><td>{took(r.get("seconds"))}</td>'
                   f'<td class="up">{share(r["opened"]["exact"], r["opened"]["files"]) if r.get("opened") else "–"}</td>'
                   f'<td>{share(r["solids"], r["designs"])}</td>'
                   f'<td>{share(r["plugin"]["exact"], r["plugin"]["files"]) if r.get("plugin") else "–"}</td>'
                   f'<td class="what" title="{e(r["change"])}">{e(r["change"])}</td></tr>' for i, r in enumerate(reversed(runs)))
    return (f'<section class="runs last">{head}{charts(runs, lines, "Fusion files opened exact, designs with all their solids, files exact through the plugin", 220, lambda r: r.get("files") or r["designs"])}'
            f'<div class="fold"><table><tr><th>Run</th><th>Date</th><th>Files</th><th>Designs</th><th>Duration</th><th>Opened exact</th><th>Solids</th><th>Plugin exact</th>'
            f'<th class="what">What changed</th></tr>{rows}</table>{more(len(runs))}</div></section>')


ARROW = ('<svg width="14" height="8" viewBox="0 0 14 8" aria-hidden="true"><path d="M0 4h12M9 1l3 3-3 3" fill="none" stroke="currentColor" stroke-width="1.3"/></svg>')


def logo(system):
    """The system's mark: its initial on its product colour."""
    return f'<span class="logo sys-{system.lower()}">{system[0]}</span>'


def system_block(name, state, link, tiles):
    """One system on the overview: its name, what a user gets from it today, and its tiles."""
    return (f'<div class="system sys-{link}"><header><h2>{logo(name)}{e(name)}</h2><span class="dim">{state}</span><a href="#{link}">Details</a></header>'
            f'<div class="kpis">{tiles}</div></div>')


def page(runs, rm, run, commits, now, out=OUT, issues=None):
    """The page, one for every system: the overview has a block for each system with a tile for
    each kind of its files, then the checks that run; each system has a tab of its own (what to
    improve and where, its check, the files to look at); the roadmap and the runs are shared
    tabs. `run`: the state of each kind of Inventor's last check ({key: state}, states());
    Fusion's check is a run of its own (fusion_state)."""
    run = run or {}
    whole = whole_left(run) if len([s for s in run.values() if not s['finished']]) > 1 else None      # more than one kind to come
    fusion = fusion_state(out, now)
    # the badge: Inventor's run when one is going, else Fusion's
    opened = (fusion or {}).get('opened')
    through = (fusion or {}).get('plugin')
    badge = run if any(not s['finished'] for s in run.values()) or not fusion else dict(run, fusion=fusion, **({'fusion-opened': opened} if opened else {}), **({'fusion-plugin': through} if through else {}))
    who_out = next(iter(run.values()))['out'] if run else out
    log = ''.join(commit_row(c) for c in commits) or '<li class="dim">none yet</li>'
    none = '<section><p class="dim">No corpus check yet.</p></section>'
    inventor_cards = ''.join(run_card(s, now, whole) for s in run.values())
    live_cards = ''.join(run_card(s, now, whole) for s in run.values() if not s['finished']) + ''.join(      # finished: the tiles say it
        run_card(s, now) for s in (fusion, opened, through) if s and not s['finished'])
    inventor_tiles = (headline(runs) + assemblies_headline(runs) if runs
                      else '<section class="kpi empty"><p class="dim">No corpus run recorded yet.</p></section>')
    overview = (system_block('Inventor', 'parts and assemblies open in the plugin', 'inventor', inventor_tiles)
                + system_block('Fusion', f'files open as their exact solids, no history yet; {record_run.fusion_plugin_words(record_run.fusion_release())}',
                               'fusion', fusion_headline(rm)))
    inventor = (''.join(who_card(who_out, k) for k in ('parts', 'assemblies')) + inventor_cards
                + (''.join(parts_card(s) for s in run.values()) or none)
                + '<p class="dim reports">Every part: <a href="check-report.html">check-report.html</a>. Every assembly: '
                  '<a href="check-assemblies.html">check-assemblies.html</a></p>')
    fusion_tab = (who_card(who_out, 'fusion') + run_card(fusion, now) + run_card(opened, now) + run_card(through, now) + (parts_card(fusion) or none) + parts_card(opened) + parts_card(through)
                  + '<p class="dim reports">Every design that is not solids, and what blocks the most designs: '
                    '<a href="fusion/check-fusion.md">fusion/check-fusion.md</a></p>')
    return f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="dark"><noscript><meta http-equiv="refresh" content="{REFRESH}"></noscript>
{FAVICON}<title>Autodesk import progress</title><style>{CSS}{COPY_CSS}</style></head>
<body><div id="tick" style="--t:{REFRESH}s"></div><div id="toast" role="status"><i></i>Updated {now:%H:%M:%S}</div><main>
<header class="top"><h1>Autodesk import</h1>
<nav><a href="#overview">Overview</a><a href="#inventor" class="sys-inventor">Inventor</a><a href="#fusion" class="sys-fusion">Fusion</a><a href="#roadmap">Roadmap</a><a href="#runs">Runs</a></nav>
{status(badge, now)}</header>
<div class="tab" id="overview">
{f'<div class="activity"><header><h2>Running now</h2></header>{live_cards}</div>' if live_cards else ''}
{issues_card(issues, now)}
{overview}
<div class="activity"><header><h2>Commits</h2><span class="dim">the last 10</span></header><section><ul class="commits">{log}</ul></section></div>
</div>
<div class="tab" id="inventor">{inventor}</div>
<div class="tab" id="fusion">{fusion_tab}</div>
<div class="tab" id="roadmap">{roadmap_card(rm)}</div>
<div class="tab" id="runs"><div class="activity sys-inventor"><header><h2>{logo('Inventor')}Inventor</h2></header>{runs_card(runs) if runs else '<section><p class="dim">No Inventor run recorded yet.</p></section>'}</div>
<div class="activity sys-fusion"><header><h2>{logo('Fusion')}Fusion</h2></header>{fusion_runs_card()}</div></div>
<footer>Each system has its own files, checks and numbers; none are added together. Inventor: correct = exact + within
tolerance + import only + no solid in the file, measured against the solid stored in each file; assemblies exact = every
occurrence placed, each body where its part and placement put it. Fusion: solids = every solid body of the design read, and
read by SolidCraft as written; opened exact = the file written as one design, every body and occurrence in it and in place;
plugin exact = the file imported through the installed plugin, every body the command line places and nothing left out, counted apart.
Written {now:%Y-%m-%d %H:%M:%S} by tools/progress.py; reloads every {REFRESH} s, keeping the open tab.</footer>
</main><script>{COPY_JS}{RUNS_JS}{FOLD_JS}{RELOAD_JS.replace('REFRESH', str(REFRESH))}</script></body></html>
"""


def write(out=OUT, data=DATA, roadmap=ROADMAP, git=True, now=None, issues=None):
    """Write the page; the state of the last check it shows (states()). `issues`: what gives the
    open issues (gh_issues with `git`, else none are shown)."""
    now = now or datetime.datetime.now()
    try:
        runs = json.load(open(data, encoding='utf-8'))
    except (OSError, ValueError):
        runs = []
    try:
        rm = load_roadmap(roadmap)
    except RoadmapError as x:
        rm = x
    run = states(out, now)
    issues = issues or (gh_issues if git else None)
    path = os.path.join(out, 'progress.html')
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = f'{path}.{os.getpid()}.tmp'          # its own: check.py and record_run.py write the page too, at the same time
    with open(tmp, 'w', encoding='utf-8') as f:
        f.write(page(runs, rm, run, last_commits() if git else [], now, out,
                     open_issues(out, now, issues) if issues else None))
    os.replace(tmp, path)                      # a reloading tab never sees half a page
    return run


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0], formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--out', default=OUT, help='the folder with the check log and the page (default out/)')
    ap.add_argument('--roadmap', default=ROADMAP)
    ap.add_argument('--data', default=DATA)
    ap.add_argument('--open', action='store_true', help='show the page in the browser')
    ap.add_argument('--watch', nargs='?', type=float, const=REFRESH, metavar='SECONDS', help='write the page again every SECONDS')
    ap.add_argument('--step', nargs=2, metavar=('TEXT', 'STATE'), help='set a roadmap step to done, started or todo')
    ap.add_argument('--roadmap-chart', action='store_true', help='write what is drawn from the roadmap again (after a hand edit of it)')
    ap.add_argument('--add-step', nargs=2, metavar=('MILESTONE', 'TEXT'), help='add a step, not started, to the end of a milestone that is not done')
    a = ap.parse_args(argv)
    if a.step and a.step[1] not in STATES:
        ap.error('STATE is one of ' + ', '.join(STATES))
    if a.step or a.add_step:
        try:
            edit_roadmap(a.roadmap, a.step, a.add_step)
        except RoadmapError as x:
            ap.error(str(x))
    if a.roadmap_chart:
        try:
            write_roadmap_views(load_roadmap(a.roadmap), a.roadmap)
        except RoadmapError as x:
            ap.error(str(x))
    out = os.path.abspath(a.out)
    print(runs_text(write(out, a.data, a.roadmap)))      # the state read once: the report of the run before is large
    if fusion_text(fusion_state(out)): print(fusion_text(fusion_state(out)))
    print(issues_text(open_issues(out, fetch=None)))       # what the page shows: the kept answer
    print(os.path.join(out, 'progress.html'))
    if a.open:
        webbrowser.open('file://' + os.path.join(out, 'progress.html'))
    try:
        while a.watch:
            time.sleep(a.watch)
            write(out, a.data, a.roadmap)
    except KeyboardInterrupt:
        pass


if __name__ == '__main__':
    main()
