"""Exercise the actual packaged plugin on a local model, without editing open designs."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model', type=Path)
    parser.add_argument('--package', type=Path, default=Path('dist/fusion-import-0.1.0.zip'))
    parser.add_argument('--cli', default=shutil.which('solidcraft-cli'))
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--strict', action='store_true')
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
        result = subprocess.run(base + ['run', str(script_path), '--results', '--json-out',
                                       str(out / 'results.json'), '--save', str(out / (model.stem + '.sc')), '--quiet'],
                                capture_output=True, encoding='utf-8', errors='replace', env=env)
        (out / 'verification.log').write_text(result.stdout + '\n' + result.stderr, encoding='utf-8')
        if result.returncode:
            raise RuntimeError('Plugin import failed. See ' + str(out / 'verification.log'))
        print('Packaged plugin imported and measured the model; results: ' + str(out))


if __name__ == '__main__':
    main()
