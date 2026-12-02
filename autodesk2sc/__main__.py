"""python3 -m autodesk2sc part.ipt [-o OUTDIR] [--no-run] [--emit script|document]

Runs the Rust tool `autodesk2sc` with the same arguments."""
import subprocess, sys

import autodesk2sc


def main(argv=None):
    try:
        program = autodesk2sc.tool()
    except RuntimeError as e:
        print(e, file=sys.stderr)
        return 1
    return subprocess.run([program] + list(sys.argv[1:] if argv is None else argv)).returncode


if __name__ == '__main__':
    sys.exit(main())
