"""Cross-platform build of the installable Fusion Import component."""
import json
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--package-only', action='store_true', help='Repackage an already built component after asset-only changes.')
    args = parser.parse_args()
    env = dict(os.environ, RUST_LOG='warn')
    if not args.package_only:
        subprocess.run(['cargo', 'build', '--locked', '--release', '--target',
                        'wasm32-unknown-unknown', '-p', 'autodesk-plugin'], cwd=ROOT, check=True, env=env)
    package = ROOT / 'fusion-import'
    manifest = json.loads((package / 'plugin.json').read_text(encoding='utf-8'))
    out = ROOT / 'dist'
    out.mkdir(exist_ok=True)
    target = out / ('fusion-import-' + manifest['version'] + '.zip')
    with tempfile.TemporaryDirectory(prefix='fusion-import-build-') as tmp:
        stage = Path(tmp) / manifest['id']
        shutil.copytree(package, stage)
        subprocess.run(['wasm-tools', 'component', 'new',
                        str(ROOT / 'target/wasm32-unknown-unknown/release/autodesk_plugin.wasm'),
                        '-o', str(stage / manifest['runtime']['module'])], check=True, env=env)
        for name in ('LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE-FORK.md', 'THIRD-PARTY-NOTICES.md'):
            shutil.copy2(ROOT / name, stage / name)
        # Publish a complete archive only when compilation and wrapping succeeded.
        pending = Path(tmp) / target.name
        with zipfile.ZipFile(pending, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
            for path in sorted(stage.rglob('*')):
                if path.is_file():
                    archive.write(path, path.relative_to(stage.parent))
        shutil.copy2(pending, target)
    print(target)


if __name__ == '__main__':
    main()
