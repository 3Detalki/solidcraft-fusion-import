# Contributing

Thank you for helping. This project takes **files and bug reports**, not code: all code is
written with AI coding agents under the maintainer's direction, and code from pull requests is
not merged. What a pull request or an issue offers is built here from our own reading of the
file format. Ideas and findings are welcome in an issue.

## Giving test files

Real files are what moves the importer forward: every one shows which features, surfaces and
releases still fail. Files of any kind help, simple or complex, from any release:

- **Fusion** designs (`.f3d`, `.f3z`).
- **Inventor** parts (`.ipt`) and assemblies (`.iam`). An assembly needs the files it places:
  give the assembly's folder with all its parts and sub-assemblies.

Files saved to answer one open question are worth the most: [docs/TEST-FILES-WANTED.md](docs/TEST-FILES-WANTED.md)
lists them, each with its steps.

Only give a file that you made yourself or that you are allowed to share (for a file made at
work, that is usually your employer's decision).

### Terms

- **Testing only (the default).** The file is used to test the importer and to measure progress.
  It is kept outside the repository (in the git-ignored `corpus/inventor/files/` or
  `corpus/fusion/files/`), never published or passed on, and appears in reports and in the
  project's documentation at most by its file name, with counts, loss codes and what was found
  in it, never with its content. Say so in the issue if the file name must not appear either.
- **Fixture (only if you allow it).** You may also allow the file to be added to `tests/fixtures/`.
  It is then published with the repository under the project's licence (`MIT OR Apache-2.0`, see
  [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE)), with your name if you want credit.

Say which of the two you choose when you give the file. Without an answer, it is testing only.

### How

Open an issue with the **Import problem** template. GitHub does not take `.ipt`, `.iam` or `.f3d`
as attachments: put the files in a `.zip` first. A file attached to an issue is **public at
once**, whatever terms you choose: if it must stay private, do not attach it, say so in the
issue, and a private way to send it will be arranged.

CAD files carry more than the shape: Inventor files hold the folder paths of the machine that
saved them and the iProperties (author, company, ...); both systems keep the names of components,
bodies and the files a design links to. Check them before you share a file.

## Reporting a file that does not import well

Use the same **Import problem** template. The import report (or the `NAME.report.json` written by
`autodesk2sc`) is usually enough to start with; the file itself helps most.
