#!/usr/bin/env python3
"""Run the Python tests several at a time: the same tests as `python3 -m unittest discover tests`,
whose time is spent waiting for `solidcraft-cli`.

usage: tools/run_tests.py [--jobs J] [-k PATTERN] [--tests DIR]

Each unit runs in a process of its own: a test class that prepares something for all its tests
(`setUpClass`, `setUpModule`) as one, every other test alone. The output of a unit that fails
is printed; the last line counts the tests. Exit status 1 when a test fails or did not run.

  --jobs J    units at a time (default 6)
  -k PATTERN  only the tests whose id holds PATTERN
  --tests DIR the folder of the tests (default tests/)"""
import json, os, subprocess, sys, time, unittest
from concurrent.futures import ThreadPoolExecutor
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MARK = '##unit '


def tests_of(folder):
    """Every test found in `folder`, as discovery gives them."""
    found, todo = [], [unittest.defaultTestLoader.discover(folder)]
    while todo:
        for item in todo.pop():
            if isinstance(item, unittest.TestSuite): todo.append(item)
            else: found.append(item)
    return sorted(found, key=lambda t: t.id())


def units(tests):
    """The tests in units of one process each, as {name: [id, ...]}."""
    out = {}
    for case in tests:
        kind, name = type(case), case.id()
        if kind.__name__ == '_FailedTest': name = case._testMethodName     # a module that does not load: its unit says why
        together = kind.setUpClass.__func__ is not unittest.TestCase.setUpClass.__func__ or hasattr(sys.modules.get(kind.__module__), 'setUpModule')
        out.setdefault(name.rsplit('.', 1)[0] if together else name, []).append(name)
    return out


def run_unit(folder, ids):
    """Inside a unit's process: run its tests and print the counts as the last line."""
    sys.path.insert(0, folder)
    r = unittest.TextTestRunner(stream=sys.stdout).run(unittest.defaultTestLoader.loadTestsFromNames(ids))
    print(MARK + json.dumps({'ran': r.testsRun, 'failed': len(r.failures) + len(r.errors) + len(r.unexpectedSuccesses), 'skipped': len(r.skipped)}))


def start(folder, name, ids):
    """Run a unit in its own process: (name, seconds, counts, output). A unit that does not
    get to its counts, or runs fewer tests than it holds, has failed."""
    began = time.time()
    run = subprocess.run([sys.executable, os.path.abspath(__file__), '--tests', folder, '--unit'] + ids,
                         stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors='replace')
    last = run.stdout.rstrip('\n').rpartition('\n')[2]
    counts = json.loads(last[len(MARK):]) if last.startswith(MARK) else {'ran': 0, 'failed': 1, 'skipped': 0}
    if counts['ran'] != len(ids): counts['failed'] = max(counts['failed'], 1)
    return name, time.time() - began, counts, run.stdout


def main(args):
    jobs, folder, pattern = 6, os.path.join(ROOT, 'tests'), ''
    while args:
        a = args.pop(0)
        if a == '--unit': return run_unit(folder, args)
        elif a == '--jobs' and args: jobs = int(args.pop(0))
        elif a == '--tests' and args: folder = os.path.abspath(args.pop(0))
        elif a == '-k' and args: pattern = args.pop(0)
        else:
            print(__doc__); return 2
    began = time.time()
    todo = units([t for t in tests_of(folder) if pattern in t.id()])
    with ThreadPoolExecutor(jobs) as pool:
        done = list(pool.map(lambda name: start(folder, name, todo[name]), todo))
    for name, _, counts, text in done:
        if counts['failed']: print('=' * 70 + '\nFAILED: %s\n%s' % (name, text.rstrip()))
    ran, failed, skipped = (sum(d[2][k] for d in done) for k in ('ran', 'failed', 'skipped'))
    print('slowest: ' + ', '.join('%s %.0f s' % d[:2] for d in sorted(done, key=lambda d: -d[1])[:5]))
    print('%s: ran %d tests in %.0f s, %d at a time: %d failed, %d skipped' % ('FAILED' if failed or not ran else 'OK', ran, time.time() - began, jobs, failed, skipped))
    return 1 if failed or not ran else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
