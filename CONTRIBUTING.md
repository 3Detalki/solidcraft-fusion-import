# Contributing

Thank you for helping. This project takes **Inventor parts and bug reports**, not code: all code
is written with AI coding agents under the maintainer's direction, and pull requests are open to collaborators only. Ideas and
findings are welcome in an issue.

## Giving test parts

Real parts are what moves the importer forward: every part shows which features, surfaces and
Inventor releases still fail. Parts of any kind help, simple or complex, from any Inventor
release.

Only give a part that you made yourself or that you are allowed to share (for a part made at
work, that is usually your employer's decision).

### Terms

- **Testing only (the default).** The part is used to test the importer and to measure progress.
  It is kept outside the repository (in the git-ignored `corpus/inventor/files/`), never published or
  passed on, and appears in reports and in the project's documentation at most by its file name, with
  counts, loss codes and what was found in it, never with its content. Say so in the issue if
  the file name must not appear either.
- **Fixture (only if you allow it).** You may also allow the part to be added to `tests/fixtures/`.
  It is then published with the repository under the project's licence (`MIT OR Apache-2.0`, see
  [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE)), with your name if you want credit.

Say which of the two you choose when you give the part. Without an answer, it is testing only.

### How

Open an issue with the **Import problem** template. A file attached to an issue is **public at
once**, whatever terms you choose: if the part must stay private, do not attach it, say so in the
issue, and a private way to send it will be arranged.

Files saved by Inventor contain the folder paths of the machine that saved them, and the
iProperties (author, company, ...). Check them before you share a part.

## Reporting a part that does not import well

Use the same **Import problem** template. The import report (or the `NAME.report.json` written by
`autodesk2sc`) is usually enough to start with; the part itself helps most.
