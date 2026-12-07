"""Run the packaged importer on pinned independent models; keep geometry and history coverage separate."""
import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import zipfile


def coverage(results):
    opened, inspected, measured = results
    history = opened['loss_report']['details']['history']
    native = history.get('components_history', 0)
    total = native + history.get('components_solids', 0)
    losses = {loss['code'] for loss in history.get('loss', []) if loss['code'] != 'parameter-renamed'}
    return {
        'bodies': measured.get('body_count', 0),
        'native_components': native,
        'solid_components': total,
        'all_components_have_history': total > 0 and native == total,
        'history_losses': sorted(losses),
        'complete_history_reported': total > 0 and native == total and not losses,
        # Initial shape checks do not establish equivalence of arbitrary edits.
        'edit_equivalence_verified': False,
        'blockers': sorted({c.get('reason', '') + ': ' + c.get('what', '')
                            for c in history.get('components', []) if c.get('outcome') != 'history'}),
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--manifest', type=Path, required=True)
    p.add_argument('--models', type=Path, default=Path('corpus/fusion/files'))
    p.add_argument('--package', type=Path, required=True)
    p.add_argument('--cli', required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--jobs', type=int, default=2)
    p.add_argument('--timeout', type=float, default=120)
    args = p.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    repos = json.loads(args.manifest.read_text(encoding='utf-8'))['repos']
    cases = [(r, f) for r in repos for f in r['files']]

    def run(index, repo, file):
        path = args.models / 'github' / repo['repo'].replace('/', '__') / file['path']
        tag = f'{index:02d}'
        result_dir = out / tag
        row = {'repo': repo['repo'], 'commit': repo['commit'], 'file': file['path'],
               'reference': file.get('lfs', {}).get('oid', file.get('blob'))}
        if not path.is_file():
            return dict(row, status='missing')
        row['bytes'] = path.stat().st_size
        command = [sys.executable, str(Path(__file__).with_name('verify_fusion_plugin.py')),
                   str(path.resolve()), '--package', str(args.package.resolve()), '--cli', args.cli,
                   '--out', str(result_dir), '--strict']
        started = time.monotonic()
        with (out / (tag + '.runner.log')).open('w', encoding='utf-8') as log:
            process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT,
                                       start_new_session=os.name != 'nt')
            try:
                code = process.wait(timeout=args.timeout)
            except subprocess.TimeoutExpired:
                if os.name == 'nt':
                    subprocess.run(['taskkill', '/PID', str(process.pid), '/T', '/F'],
                                   stdout=log, stderr=subprocess.STDOUT, check=False)
                else:
                    import signal
                    os.killpg(process.pid, signal.SIGKILL)
                process.wait()
                return dict(row, status='timeout', seconds=round(time.monotonic() - started, 2))
        row.update(status='checked' if code == 0 else 'failed', seconds=round(time.monotonic() - started, 2))
        results = result_dir / 'results.json'
        if results.is_file():
            row.update(coverage(json.loads(results.read_text(encoding='utf-8-sig'))))
        summary = result_dir / 'verification-summary.json'
        row['geometry_check_passed'] = (summary.exists() and json.loads(summary.read_text())['passed']
                                        and row.get('bodies', 0) > 0)
        saved = result_dir / (path.stem + '.sc')
        if saved.is_file():
            with zipfile.ZipFile(saved) as archive:
                document = json.loads(archive.read('document.json'))
            row['native_feature_types'] = sorted({f['type'] for f in document['features'] if f['type'] != 'import'})
        return row

    rows = []
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        futures = [pool.submit(run, index, repo, file) for index, (repo, file) in enumerate(cases)]
        for future in as_completed(futures):
            row = future.result()
            rows.append(row)
            (out / 'results.json').write_text(json.dumps(rows, ensure_ascii=False, indent=2), encoding='utf-8')
            print(row['repo'], row['status'], 'history', row.get('native_components', '?'),
                  '/', row.get('solid_components', '?'), flush=True)
    summary = {
        'files': len(rows), 'repositories': len({r['repo'] for r in rows}),
        'geometry_checked': sum(r.get('geometry_check_passed', False) for r in rows),
        'some_native_history': sum(r.get('native_components', 0) > 0 for r in rows),
        'all_components_have_history': sum(r.get('all_components_have_history', False) for r in rows),
        'complete_history_reported': sum(r.get('complete_history_reported', False) for r in rows),
        'edit_equivalence_verified': 0,
        'failed': sum(r['status'] == 'failed' for r in rows),
        'missing': sum(r['status'] == 'missing' for r in rows),
        'timeouts': sum(r['status'] == 'timeout' for r in rows),
    }
    (out / 'summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
    print(json.dumps(summary), flush=True)
    if summary['geometry_checked'] != summary['files']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
