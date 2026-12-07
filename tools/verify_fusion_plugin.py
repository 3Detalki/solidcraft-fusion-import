"""Exercise the actual packaged plugin on a local model, without editing open designs."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def verification_summary(results, min_history_components=None, expected_bodies=None, baseline_results=None):
    opened, inspected, measured = results
    history = opened['loss_report']['details']['history']
    parameters = inspected['params']
    bodies = measured['bodies']
    count = measured['body_count']
    native = history['components_history']
    checks = {
        'no_import_errors': opened.get('errors') == 0,
        'no_timeline_errors': all(not f.get('error') for f in inspected.get('timeline', [])),
        'all_solids_closed': len(bodies) == count and all(b.get('closed') is True for b in bodies),
        'parameters_evaluated': all(p.get('error') in (None, '') and p.get('value') is not None for p in parameters),
        'parameter_names_unique': len({p['name'] for p in parameters}) == len(parameters),
    }
    if min_history_components is not None:
        checks['history_baseline_preserved'] = native >= min_history_components
    if expected_bodies is not None:
        checks['body_count_matches_reference'] = count == expected_bodies
    if baseline_results is not None:
        previous = baseline_results[0]['loss_report']['details']['history']['components']
        wanted = {c['component'] for c in previous if c['outcome'] == 'history'}
        kept = {c['component'] for c in history['components'] if c['outcome'] == 'history'}
        checks['previous_histories_preserved'] = wanted <= kept
    return {'passed': all(checks.values()), 'checks': checks, 'bodies': count,
            'components_with_native_history': native,
            'parameters': len(parameters), 'history_outcome': history['outcome']}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model', type=Path)
    root = Path(__file__).resolve().parents[1]
    version = json.loads((root / 'fusion-import/plugin.json').read_text(encoding='utf-8'))['version']
    parser.add_argument('--package', type=Path, default=root / 'dist' / ('fusion-import-' + version + '.zip'))
    parser.add_argument('--cli', default=shutil.which('solidcraft-cli'))
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--strict', action='store_true')
    parser.add_argument('--min-history-components', type=int,
                        help='Reject a regression below this independently verified history count.')
    parser.add_argument('--expected-bodies', type=int,
                        help='Compare the placed solid count with an independent reference.')
    parser.add_argument('--baseline-results', type=Path,
                        help='An earlier results.json for this same source model; every previously accepted component must retain history.')
    args = parser.parse_args()
    if not args.cli:
        parser.error('Pass --cli with the SolidCraft CLI path.')
    model, package, out = args.model.resolve(), args.package.resolve(), args.out.resolve()
    if not model.is_file() or not package.is_file():
        parser.error('Both model and package must exist.')
    # Refuse to replace any result from an earlier run.
    out.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, RUST_LOG='warn')
    with tempfile.TemporaryDirectory(prefix='fusion-import-verify-') as tmp:
        base = [args.cli, '--plugins-dir', str(Path(tmp) / 'plugins'), '--keep-plugin-approvals']

        def call(command, params):
            result = subprocess.run(base + ['exec', command, json.dumps(params)],
                                    capture_output=True, encoding='utf-8', errors='replace', env=env)
            if result.returncode:
                raise RuntimeError(result.stderr or result.stdout)
            return json.loads(result.stdout)

        review = call('plugin.install', {'path': str(package), 'dry_run': True})
        call('plugin.install', {'path': str(package), 'approval': review['approval'],
                               'archive': review['archive'], 'approve': {}})
        script = [
            {'command': 'file.import', 'params': {
                'path': str(model), 'format': 'fusion-import.open-fusion',
                'options': {'content': 'checked', 'status_colors': False, 'require_complete': args.strict},
            }},
            {'command': 'document.inspect', 'params': {'measure': False, 'sketches': False, 'bodies': 'names', 'timeline': 'summary'}},
            {'command': 'inspect.measure', 'params': {'summary': True}},
        ]
        script_path = out / 'verify.json'
        script_path.write_text(json.dumps(script), encoding='utf-8')
        # Keep the failed document and replies for diagnosis; the summary still rejects
        # every import or timeline error, including errors discovered on final rebuild.
        result = subprocess.run(base + ['run', str(script_path), '--results', '--allow-errors', '--json-out',
                                       str(out / 'results.json'), '--save', str(out / (model.stem + '.sc')), '--quiet'],
                                capture_output=True, encoding='utf-8', errors='replace', env=env)
        (out / 'verification.log').write_text(result.stdout + '\n' + result.stderr, encoding='utf-8')
        if result.returncode:
            raise RuntimeError('Plugin import failed. See ' + str(out / 'verification.log'))
        results = json.loads((out / 'results.json').read_text(encoding='utf-8-sig'))
        baseline = json.loads(args.baseline_results.read_text(encoding='utf-8-sig')) if args.baseline_results else None
        summary = verification_summary(results, args.min_history_components, args.expected_bodies, baseline)
        (out / 'verification-summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
        if not summary['passed']:
            raise RuntimeError('Plugin verification failed: ' + ', '.join(k for k, v in summary['checks'].items() if not v))
        print('Packaged plugin imported and measured the model; results: ' + str(out))


if __name__ == '__main__':
    main()
