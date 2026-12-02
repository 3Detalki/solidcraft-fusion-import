"""The batch import scripts in `batch/`.

Most cases run the script of this system (`batch-import.sh`, on Windows `batch-import.cmd`)
against a stand-in for `solidcraft-cli` (`tests/batch_standin.py`), so they take seconds and
need no SolidCraft. `RealRun` uses SolidCraft and the built plugin and is skipped without them.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WINDOWS = os.name == "nt"
SCRIPT = os.path.join(ROOT, "batch", "batch-import.cmd" if WINDOWS else "batch-import.sh")
STANDIN = os.path.join(ROOT, "tests", "batch_standin.py")
ZIP = os.path.join(ROOT, "out", "autodesk-import.zip")
FIXTURES = os.path.join(ROOT, "tests", "fixtures")


def wrapper(folder, command):
    """A one-file program that runs `command` with the arguments it gets."""
    if WINDOWS:
        path = os.path.join(folder, "solidcraft-cli.cmd")
        text = "@" + " ".join(f'"{c}"' for c in command) + " %*\r\n"
    else:
        path = os.path.join(folder, "solidcraft-cli")
        text = "#!/bin/sh\nexec " + " ".join(f"'{c}'" for c in command) + ' "$@"\n'
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(text)
    os.chmod(path, 0o755)
    return path


def batch(cli, *targets, **env):
    """Runs the script: its exit code and what it printed."""
    environment = dict(os.environ, SOLIDCRAFT_CLI=cli, BATCH_IMPORT_NO_PAUSE="1", **env)
    command = ["cmd", "/c", SCRIPT, *targets] if WINDOWS else ["sh", SCRIPT, *targets]
    run = subprocess.run(command, env=environment, capture_output=True, timeout=300)
    return run.returncode, (run.stdout + run.stderr).decode("utf-8", "replace")


def tree(folder):
    """Every file below `folder`, with `/` between the names."""
    found = []
    for here, _, files in os.walk(folder):
        for name in files:
            found.append(os.path.relpath(os.path.join(here, name), folder).replace(os.sep, "/"))
    return sorted(found)


class Standin(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="batch-test-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.cli = wrapper(self.tmp, [sys.executable, STANDIN])
        self.parts = os.path.join(self.tmp, "my parts")
        os.makedirs(self.parts)

    def part(self, *names):
        path = os.path.join(self.parts, *names)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(b"part")
        return path

    def read(self, *names):
        with open(os.path.join(self.parts, *names), encoding="utf-8") as f:
            return f.read()

    def test_a_folder(self):
        self.part("plate.ipt")
        self.part("UPPER.IPT")
        self.part("exact bracket.ipt")
        self.part("unchecked pipe.ipt")
        self.part("broken.ipt")
        self.part("sub dir", "bär & co exact.ipt")
        self.part("sub dir", "OldVersions", "plate.0001.ipt")
        self.part("notes.txt")
        code, said = batch(self.cli, self.parts)
        self.assertEqual(code, 1, said)  # one part failed
        self.assertEqual(tree(self.parts), sorted([
            "plate.ipt", "plate.sc",
            "UPPER.IPT", "UPPER.sc",
            "exact bracket.ipt", "exact bracket.sc", "exact bracket (history).sc",
            "unchecked pipe.ipt", "unchecked pipe.sc",
            "broken.ipt", "notes.txt",
            "sub dir/bär & co exact.ipt", "sub dir/bär & co exact.sc",
            "sub dir/bär & co exact (history).sc",
            "sub dir/OldVersions/plate.0001.ipt",
            "import-summary.html",
            "import-reports/plate.json", "import-reports/UPPER.json",
            "import-reports/exact bracket.json", "import-reports/exact bracket (history).json",
            "import-reports/unchecked pipe.json",
            "import-reports/sub dir/bär & co exact.json",
            "import-reports/sub dir/bär & co exact (history).json",
        ]))
        self.assertEqual(self.read("exact bracket.sc"), "exact body of exact bracket.ipt\n")
        self.assertEqual(self.read("exact bracket (history).sc"),
                         "feature history, kept on request of exact bracket.ipt\n")
        self.assertEqual(self.read("sub dir", "bär & co exact (history).sc"),
                         "feature history, kept on request of bär & co exact.ipt\n")
        self.assertIn("6 of 6 parts: 2 with history, 2 as exact solid (2 with a history file), "
                      "1 with history not checked, 1 failed, 0 skipped", said)
        self.assertIn("FAILED: Autodesk Import could not open broken.ipt", said)
        report = json.loads(self.read("import-reports", "exact bracket.json"))
        self.assertEqual(report[0]["loss_report"]["details"]["design"], "exact body")
        page = self.read("import-summary.html")
        self.assertIn("6 of 6 parts", page)
        self.assertIn("<td>exact bracket.sc, exact bracket (history).sc</td>", page)
        self.assertIn("bär &amp; co exact.ipt</td>", page)
        self.assertIn('"Fillet1" &amp; &lt;more&gt; differ', page)
        self.assertIn("not a readable compound file", page)
        self.assertIn("<td>history, not checked</td>", page)

    def test_a_second_run_skips_and_overwrites_nothing(self):
        self.part("plate.ipt")
        self.part("exact bracket.ipt")
        self.assertEqual(batch(self.cli, self.parts)[0], 0)
        with open(os.path.join(self.parts, "plate.sc"), "w", encoding="utf-8") as f:
            f.write("edited by the user\n")
        self.part("new.ipt")
        code, said = batch(self.cli, self.parts)
        self.assertEqual(code, 0, said)
        self.assertEqual(self.read("plate.sc"), "edited by the user\n")
        self.assertTrue(os.path.exists(os.path.join(self.parts, "new.sc")))
        self.assertIn("1 with history, 0 as exact solid (0 with a history file), "
                      "0 with history not checked, 0 failed, 2 skipped", said)
        self.assertIn("Its import said: Inventor 2024 part: the exact body", self.read("import-summary.html"))

    def test_an_existing_history_file_is_kept(self):
        self.part("exact bracket.ipt")
        with open(os.path.join(self.parts, "exact bracket (history).sc"), "w", encoding="utf-8") as f:
            f.write("mine\n")
        code, said = batch(self.cli, self.parts)
        self.assertEqual(code, 0, said)
        self.assertEqual(self.read("exact bracket (history).sc"), "mine\n")
        self.assertEqual(self.read("exact bracket.sc"), "exact body of exact bracket.ipt\n")
        self.assertIn("1 as exact solid (0 with a history file)", said)

    def test_single_parts(self):
        one = self.part("plate.ipt")
        two = self.part("sub", "exact.ipt")
        self.part("other.ipt")
        code, said = batch(self.cli, one, two, os.path.join(self.parts, "notes.txt"))
        self.assertEqual(code, 0, said)
        self.assertIn("2 of 2 parts", said)
        self.assertFalse(os.path.exists(os.path.join(self.parts, "other.sc")))
        self.assertTrue(os.path.exists(os.path.join(self.parts, "sub", "exact (history).sc")))
        self.assertTrue(os.path.exists(os.path.join(self.parts, "import-summary.html")))

    def test_no_plugin_stops_at_the_first_part(self):
        self.part("a.ipt")
        self.part("b.ipt")
        code, said = batch(self.cli, self.parts, STANDIN_NO_PLUGIN="1")
        self.assertEqual(code, 2, said)
        self.assertIn("The Autodesk Import plugin is not installed", said)
        self.assertIn("0 of 2 parts", said)
        self.assertNotIn("[2/2]", said)

    def test_a_part_that_takes_too_long(self):
        if not WINDOWS and not shutil.which("timeout"):
            self.skipTest("no `timeout` on this system: the script sets no limit")
        self.part("slow.ipt")
        self.part("plate.ipt")
        code, said = batch(self.cli, self.parts, BATCH_IMPORT_TIMEOUT="2")
        self.assertEqual(code, 1, said)
        self.assertIn("FAILED: stopped after 2 seconds", said)
        self.assertIn("1 with history", said)

    def test_nothing_to_do(self):
        code, said = batch(self.cli, self.parts)
        self.assertEqual(code, 1, said)
        self.assertIn("No .ipt files found", said)
        self.assertEqual(tree(self.parts), [])

    def test_no_solidcraft(self):
        self.part("a.ipt")
        code, said = batch(os.path.join(self.tmp, "nowhere", "solidcraft-cli"), self.parts)
        self.assertEqual(code, 2, said)
        self.assertIn("solidcraft-cli was not found", said)


@unittest.skipUnless(not WINDOWS and os.path.exists(ZIP) and shutil.which("solidcraft-cli"),
                     "needs solidcraft-cli and out/autodesk-import.zip (tools/package-plugin.sh)")
class RealRun(unittest.TestCase):
    def test_fixture_parts(self):
        tmp = tempfile.mkdtemp(prefix="batch-real-")
        self.addCleanup(shutil.rmtree, tmp, True)
        plugins = os.path.join(tmp, "plugins")
        os.makedirs(plugins)
        cli = wrapper(tmp, ["solidcraft-cli", "--plugins-dir", plugins])
        # approved as Install in the app approves it (input_folder: the mapping file beside
        # the part), kept for the script's runs
        install = subprocess.run([cli, "--keep-plugin-approvals", "exec", "plugin.install",
                                  json.dumps({"path": ZIP, "approve": {"input_folder": True}})],
                                 capture_output=True, text=True, timeout=120)
        self.assertEqual(install.returncode, 0, install.stderr)
        parts = os.path.join(tmp, "parts")
        os.makedirs(parts)
        for name in ("verbinder.ipt", "bar.ipt"):
            shutil.copy(os.path.join(FIXTURES, name), parts)
        # the user's mapping, read beside each part (docs/inventor/MAPPING.md "The user's mapping")
        with open(os.path.join(parts, "inventor-import.json"), "w", encoding="utf-8") as f:
            json.dump({"format": "inventor-import-mapping/1", "iproperties": {"part_number": "Designer"}}, f)
        code, said = batch(cli, parts)
        self.assertEqual(code, 0, said)
        self.assertIn("2 of 2 parts: 1 with history, 1 as exact solid (1 with a history file)", said)
        measure = subprocess.run(["solidcraft-cli", "eval", os.path.join(parts, "verbinder.sc")],
                                 capture_output=True, text=True, timeout=120)
        body = json.loads(measure.stdout)["bodies"][0]
        self.assertAlmostEqual(body["volume_mm3"], 312000.0, places=3)  # CLAUDE.md, by hand
        for name in ("bar.sc", "bar (history).sc"):
            self.assertGreater(os.path.getsize(os.path.join(parts, name)), 1000, name)
        with zipfile.ZipFile(os.path.join(parts, "verbinder.sc")) as z:
            document = json.loads(z.read(next(n for n in z.namelist() if n.endswith("document.json"))))
        self.assertEqual(document["metadata"]["part_number"], "PDM")  # its Designer


if __name__ == "__main__":
    unittest.main()
