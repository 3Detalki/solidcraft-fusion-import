"""tools/progress.py reads the check log, edits the roadmap and writes the page (no SolidCraft, no git)."""
import contextlib, datetime, io, json, os, re, sys, tempfile, unittest
from unittest import mock
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools'))
import progress

RUNS = [
    {'run': 1, 'date': '2026-11-20', 'change': 'first run', 'parts': 10, 'exact': 2, 'differs': 6, 'no_reference': 2},
    {'run': 2, 'date': '2026-11-21', 'time': '19:39', 'change': 'holes & <slots>', 'parts': 20, 'exact': 8, 'within_tolerance': 1,
     'import_only': 3, 'no_solid': 2, 'differs': 4, 'no_reference': 1, 'other': 1, 'plugin': {'history': 9}},
]
ROADMAP = {'milestones': [
    {'title': 'Parts', 'goal': 'every part', 'note': None, 'steps': [
        {'text': 'Holes', 'state': 'done'}, {'text': 'Loft feature', 'state': 'in progress'}]},
    {'title': 'Assemblies', 'goal': 'parts in place', 'note': 'needs <input_folder>', 'steps': [
        {'text': 'Occurrences', 'state': 'not started'}, {'text': 'Joints', 'state': 'not started'}]},
]}
NOW = datetime.datetime(2026, 11, 20, 10, 30)


class Progress(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); d = self.tmp.name
        self.data, self.roadmap, self.log = (os.path.join(d, n) for n in ('results.json', 'roadmap.json', 'check-run.log'))
        json.dump(RUNS, open(self.data, 'w')); json.dump(ROADMAP, open(self.roadmap, 'w'))
        # Fusion's recorded runs are the test's own: none, so the tile is the one before a first run
        self.fusion_data, progress.record_run.FUSION_DATA = progress.record_run.FUSION_DATA, os.path.join(d, 'results-fusion.json')
        self.addCleanup(setattr, progress.record_run, 'FUSION_DATA', self.fusion_data)
        old = [{'part': 'a/one.ipt', 'result': 'DIFFERS'}, {'part': 'b.ipt', 'result': 'NO REFERENCE', 'file': '/x/b.ipt'}, {'part': 'a/two (2).ipt', 'result': 'EXACT'},
               {'part': 'c.ipt', 'result': 'DIFFERS'}]
        json.dump(old, open(os.path.join(d, 'check-report.prev.json'), 'w'))
        open(self.log, 'w').write('# check: 4 parts, 2 jobs, limit 300 s, started 2026-11-20T10:00:00\n'
                                  'EXACT          2022   a/one.ipt\n'
                                  'WITHIN TOLERANCE 2022   a/two (2).ipt  (area +0.1%)\n'
                                  'TIMEOUT        ?      b.ipt  (no result after 300 s (killed))\n')

    def tearDown(self):
        self.tmp.cleanup()

    def page(self):
        progress.write(self.tmp.name, self.data, self.roadmap, git=False, now=NOW)
        return open(os.path.join(self.tmp.name, 'progress.html')).read()

    def cli(self, *args):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
            progress.main(['--out', self.tmp.name, '--data', self.data, '--roadmap', self.roadmap, *args])
        return err.getvalue()

    def test_log_changes_and_forecast(self):
        total, start, new, finished = progress.read_log(self.log)
        self.assertEqual((total, finished), (4, False))
        self.assertEqual(new, {'a/one.ipt': 'EXACT', 'a/two (2).ipt': 'WITHIN TOLERANCE', 'b.ipt': 'TIMEOUT'})
        s = progress.run_state(self.tmp.name, NOW)
        self.assertEqual((s['done'], s['gained'], s['lost'], s['before']), (3, 1, 1, 1))
        self.assertAlmostEqual(s['left'], 600)
        self.assertIn('3 of 4 parts (75.0 %), about 10m left', progress.run_text(s))
        open(self.log, 'a').write('DIFFERS        2022   c.ipt  (volume +1%)\n\nreport: out/check-report.html, out/check-report.md\n')
        s = progress.run_state(self.tmp.name, NOW)
        self.assertTrue(s['finished'])
        self.assertIn('exact: 1 before, now 1 of 4', progress.run_text(s))

    def test_page(self):
        text = self.page()
        self.assertIn('70.0 %', text)                          # correct, 14 of 20
        self.assertIn('<h1>Autodesk import</h1>', text)        # one page for every system
        self.assertIn('Fusion designs', text)                  # no run yet: a tile without a share
        self.assertIn('<h2>Fusion designs (.f3d, .f3z)</h2><p class="big">–</p>', text)
        for tab in ('overview', 'inventor', 'fusion', 'roadmap', 'runs'):      # a tab for each system
            self.assertIn(f'<div class="tab" id="{tab}">', text)
        self.assertIn('8 of 20 parts', text)                   # exact: the big number
        self.assertIn('70.0 % <span class="dim aside">14 parts</span>', text)   # open correctly: a fact
        self.assertIn('45.0 %', text)                          # the plugin gives the history
        self.assertIn('holes &amp; &lt;slots&gt;', text)
        self.assertIn('needs &lt;input_folder&gt;', text)
        self.assertIn('Inventor check running: 3 of 4 parts', text)
        self.assertIn('<li class="milestone in-progress">', text)
        self.assertIn('http-equiv="refresh"', text)
        self.assertLess(text.index('<td>2</td>'), text.index('<td>1</td>'))   # newest run first
        self.assertIn('Failed (timeout, error, rebuild failed)', text)     # b.ipt, not linked while the run goes on
        self.assertNotIn('check-report.html#', text)
        self.assertIn('<button class="copy" data-path="/x/b.ipt">Copy path</button>', text)   # copyable all the same
        open(self.log, 'a').write('DIFFERS        2022   c.ipt\n\nreport: out/check-report.html, out/check-report.md\n')
        json.dump([{'part': 'a/one.ipt', 'file': '/x/my parts/a/one.ipt'}], open(os.path.join(self.tmp.name, 'check-report.json'), 'w'))
        text = self.page()
        self.assertIn('<button class="copy" data-path="/x/my parts/a/one.ipt">Copy path</button>', text)
        self.assertIn('<a class="name" href="check-report.html#%s"><span class="dir">a/</span><b>one.ipt</b></a>' % progress.anchor('a/one.ipt'), text)   # became exact
        self.assertIn('exact, now within tolerance', text)                    # worse
        self.assertNotIn('file://', text)
        self.assertEqual(re.findall(r'https?://', text), [])

    def test_roadmap_edits(self):
        self.cli('--step', 'loft', 'done')
        self.cli('--step', 'JOINTS', 'started')
        self.cli('--add-step', 'assem', 'A check for assemblies')
        rm = json.load(open(self.roadmap))
        self.assertEqual([(s['text'], s['state']) for s in rm['milestones'][1]['steps']],
                         [('Occurrences', 'not started'), ('Joints', 'in progress'), ('A check for assemblies', 'not started')])
        self.assertEqual(rm['milestones'][0]['steps'][1]['state'], 'done')
        self.assertEqual(progress.milestone_state(rm['milestones'][0]), 'done')

    def test_done_milestone_stays_closed(self):
        self.cli('--step', 'loft', 'done')
        before = open(self.roadmap).read()
        with self.assertRaises(SystemExit):
            self.cli('--add-step', 'parts', 'Sheet metal')
        self.assertEqual(open(self.roadmap).read(), before)

    def test_ambiguous_step_changes_nothing(self):
        before = open(self.roadmap).read()
        for args in (('--step', 'o', 'done'), ('--step', 'nothing like it', 'done'), ('--step', 'holes', 'half'),
                     ('--add-step', 'xyz', 'new')):
            with self.assertRaises(SystemExit):
                self.cli(*args)
        self.assertEqual(open(self.roadmap).read(), before)

    def test_broken_roadmap_keeps_the_page(self):
        open(self.roadmap, 'w').write('{"milestones": [')
        text = self.page()
        self.assertIn('The roadmap cannot be shown', text)
        self.assertIn('70.0 %', text)

    def test_repository_roadmap_loads(self):
        self.assertTrue(progress.load_roadmap()['milestones'])

    def test_edit_draws_the_chart(self):
        self.cli('--step', 'loft', 'done')
        svg = open(os.path.join(self.tmp.name, 'img', 'roadmap.svg')).read()
        self.assertIn('aria-label="Roadmap: 1 Parts: done; 2 Assemblies: next"', svg)
        md = open(os.path.join(self.tmp.name, 'ROADMAP.md')).read()
        self.assertIn('## 2. Assemblies', md)
        self.assertIn('- ⬜ Joints', md)
        self.assertIn('> needs <input_folder>', md)

    def test_readme_block_is_written_between_its_markers(self):
        docs = os.path.join(self.tmp.name, 'repo', 'docs'); os.makedirs(docs)
        roadmap = os.path.join(docs, 'roadmap.json')
        json.dump(dict(ROADMAP, readme_link='All of it: [here]{link}.'), open(roadmap, 'w'))
        readme = os.path.join(self.tmp.name, 'repo', 'README.md')
        open(readme, 'w').write('# x\n\n<!-- roadmap: generated -->\nold\n<!-- /roadmap -->\n\n## After\n')
        with contextlib.redirect_stdout(io.StringIO()):
            progress.main(['--out', self.tmp.name, '--data', self.data, '--roadmap', roadmap, '--roadmap-chart'])
        text = open(readme).read()
        self.assertNotIn('old', text)
        self.assertIn('alt="Roadmap: 1 Parts: 1 of 2 steps; 2 Assemblies: next"', text)
        self.assertIn('All of it: [here](docs/ROADMAP.md).\n<!-- /roadmap -->\n\n## After\n', text)
        self.assertTrue(os.path.exists(os.path.join(docs, 'ROADMAP.md')) and os.path.exists(os.path.join(docs, 'img', 'roadmap.svg')))

    def test_repository_views_follow_the_roadmap(self):
        views = progress.roadmap_views(progress.load_roadmap(), progress.ROADMAP)
        self.assertEqual(len(views), 3)                                    # picture, detailed page, README
        for path, text in views.items():
            with open(path, encoding='utf-8') as f:
                self.assertEqual(f.read(), text, f'{path} is not drawn from docs/roadmap.json: python3 tools/progress.py --roadmap-chart')


ASSEMBLY_BLOCK = {'assemblies': 8, 'exact': 4, 'incomplete': 2, 'differs': 0, 'no_reference': 1, 'timeout': 1, 'error': 0,
                  'occurrences': {'read': 90, 'placed': 70, 'suppressed': 2, 'left_out': 18, 'left_out_by_reason': {'part-not-found': 18}},
                  'bodies': {'expected': 70, 'measured': 50, 'placement_only': 20, 'not_compared': 0},
                  'constraints': {'read': 10, 'written': 6, 'refused': 1, 'not_imported': 3}, 'plugin': {'exact': 3}}


class Kinds(unittest.TestCase):
    """Parts and assemblies apart: progress and forecast per kind, the last run's numbers and the
    history of each; runs without assemblies stay as they were."""
    setUp, tearDown, page = Progress.setUp, Progress.tearDown, Progress.page

    def test_runs_show_the_time_they_were_recorded(self):
        html = progress.runs_card(RUNS)
        self.assertIn('<td>11-21 <span class="dim">19:39</span></td>', html)
        self.assertIn('<td>11-20</td>', html)            # an old run without a time: the date alone

    def test_fusion_log_and_tile(self):
        folder = os.path.join(self.tmp.name, 'fusion')
        os.makedirs(folder)
        open(os.path.join(folder, 'check-fusion.log'), 'w').write(
            '# fusion check: 4 files, 6 jobs, limit 300 s, started 2026-11-20T11:50:00\n'
            'SOLIDS        a.f3d\nNO SOLID      b.f3z!1.f3d\nNO REFERENCE  b.f3z!2.f3d  (SolidCraft turns faces of the stored solid over)\n')
        s = progress.fusion_state(self.tmp.name, NOW)
        self.assertEqual((s['files'], s['done'], s['total'], s['finished']), ((4, 2), 3, 6, False))      # 3 designs in 2 of 4 files: 6 to expect
        self.assertEqual(dict(s['counts']), {'SOLIDS': 1, 'NO SOLID': 1, 'NO REFERENCE': 1})
        self.assertIn('Fusion check running: 3 of 6 designs', progress.fusion_text(s))
        with open(os.path.join(folder, 'check-fusion.log'), 'a') as f: f.write('# designs: 9\n')      # the run knows its designs once the archives are unpacked
        self.assertEqual(progress.fusion_state(self.tmp.name, NOW)['total'], 9)
        self.assertIn('Fusion check running: 3 of 9 designs (.f3d, .f3z)', self.page())
        json.dump([{'run': 1, 'date': '2026-11-20', 'commit': 'abc', 'change': 'first', 'designs': 4, 'files': 3, 'solids': 3, 'no_solid': 1, 'bodies': 7}],
                  open(progress.record_run.FUSION_DATA, 'w'))
        text = self.page()
        self.assertIn('<h2>Fusion designs (.f3d, .f3z)</h2><p class="big">75.0 %</p><p class="what">all solids read: 3 of 4 designs</p>', text)
        self.assertIn('<h2>Fusion designs (.f3d, .f3z) by run</h2>', text)
        self.assertIn('<h2>Fusion files (.f3d, .f3z)</h2><p class="big">–</p><p class="what">not opened by a recorded run yet', text)
        # the second stage: the files written as designs and opened, live and recorded
        with open(os.path.join(folder, 'check-fusion.log'), 'a') as f:
            f.write('# opened as designs: 2 files\nopened: DESIGN EXACT a.f3d\nopened: DESIGN INCOMPLETE b.f3z  (2 left out: body-not-read)\n')
        s = progress.fusion_state(self.tmp.name, NOW)
        self.assertEqual((s['finished'], s['opened']['done'], s['opened']['total'], dict(s['opened']['counts'])),
                         (True, 2, 2, {'DESIGN EXACT': 1, 'DESIGN INCOMPLETE': 1}))
        self.assertIn('opened as designs: 2 of 2 files (running): design exact 1, design incomplete 1', progress.fusion_text(s))
        self.assertIn('Fusion check running: 2 of 2 files opened as designs', self.page())
        run = {'run': 2, 'date': '2026-11-21', 'commit': 'abc', 'change': 'opened', 'designs': 4, 'files': 3, 'solids': 3, 'no_solid': 1, 'bodies': 7,
               'opened': {'files': 3, 'exact': 2, 'incomplete': 1, 'bodies': {'distinct': 6, 'places': 7}, 'occurrences': {'read': 5, 'placed': 5}}}
        json.dump([run], open(progress.record_run.FUSION_DATA, 'w'))
        text = self.page()
        # two tiles, as Inventor's: the files opened exact, the designs with all their solids
        self.assertIn('<h2>Fusion files (.f3d, .f3z)</h2><p class="big">66.7 %</p><p class="what">open exact, every body in place: 2 of 3 files</p>', text)
        self.assertIn('<h2>Fusion designs (.f3d, .f3z)</h2><p class="big">75.0 %</p><p class="what">all solids read: 3 of 4 designs</p>', text)
        self.assertIn('<dt>Bodies in the designs</dt><dd>6 <span class="dim">in 7 places</span></dd>', text)
        self.assertNotIn('Fusion files opened as designs</h2>', text)
        self.assertNotIn('Plugin exact</dt>', text)             # no run measured the plugin: nothing said of it
        self.assertNotIn('Not in the plugin yet', text)
        # the third stage: each file through the installed plugin, live and recorded, counted apart
        self.assertNotIn('plugin', s)
        with open(os.path.join(folder, 'check-fusion.log'), 'a') as f:
            f.write('# through the plugin: /x/autodesk-import.zip installed in /x/plugins\nplugin: PLUGIN EXACT      a.f3d\n'
                    'plugin: REFUSED           b.f3z  (the design is beyond the plugin\'s limits)\n')
        s = progress.fusion_state(self.tmp.name, NOW)
        self.assertEqual((s['plugin']['done'], s['plugin']['total'], dict(s['plugin']['counts'])), (2, 2, {'PLUGIN EXACT': 1, 'REFUSED': 1}))
        self.assertEqual(dict(s['opened']['counts']), {'DESIGN EXACT': 1, 'DESIGN INCOMPLETE': 1})
        self.assertIn('through the plugin: 2 of 2 files (running): plugin exact 1, refused 1', progress.fusion_text(s))
        self.assertIn('Fusion check running: 2 of 2 files through the plugin', self.page())
        json.dump([run, dict(run, run=3, plugin={'files': 3, 'exact': 1, 'incomplete': 1, 'refused': 1})], open(progress.record_run.FUSION_DATA, 'w'))
        text = self.page()
        self.assertIn('<dt>Plugin exact</dt><dd>33.3 % <span class="dim aside">1 of 3 files</span></dd>', text)
        self.assertIn('<th>Opened exact</th><th>Solids</th><th>Plugin exact</th>', text)
        self.assertIn('<td class="up">66.7 %</td><td>75.0 %</td><td>33.3 %</td>', text)      # run 3: opened exact, solids, plugin exact
        self.assertIn('<td class="up">66.7 %</td><td>75.0 %</td><td>–</td>', text)           # run 2 had no plugin stage
        self.assertIn('<circle cx="90.00%" cy="', text)             # the runs have a chart, as Inventor's
        self.assertIn('class="plugin"><title>run 3: plugin exact 33.3 %</title>', text)
        self.assertNotIn('run 2: plugin exact', text)               # a run without the stage leaves a gap
        with mock.patch.object(progress.record_run, 'fusion_release', return_value=False):
            self.assertIn('no history yet; in the plugin from the next release', self.page())
        with mock.patch.object(progress.record_run, 'fusion_release', return_value='v0.3.0'):
            self.assertIn('no history yet; in the plugin since v0.3.0', self.page())

    def test_page_without_an_assembly_run(self):
        text = self.page()
        self.assertIn('No run has measured the assemblies yet', text)
        self.assertNotIn('exact, every part in place', text)
        self.assertIn('<h2>Inventor parts (.ipt)</h2><p class="big">40.0 %</p><p class="what">exact, the history equals the stored solid: 8 of 20 parts', text)

    def test_a_first_check_in_a_folder_of_its_own(self):
        os.remove(os.path.join(self.tmp.name, 'check-report.prev.json'))      # no run before to compare with
        self.assertIn('Inventor check running: 3 of 4 parts', self.page())

    def test_a_run_with_assemblies(self):
        json.dump(RUNS + [dict(RUNS[1], run=3, date='2026-11-22', change='assemblies too', assemblies=ASSEMBLY_BLOCK)], open(self.data, 'w'))
        # the parts' log announces 4 assemblies after them; the last assemblies' check took 100 s for 8
        lines = open(self.log).read().splitlines(True)
        lines[0] = lines[0].replace('4 parts,', '4 parts (then 4 assemblies),')
        open(self.log, 'w').write(''.join(lines))
        json.dump({'seconds': 100, 'assemblies': 8}, open(os.path.join(self.tmp.name, 'check-assemblies.run.json'), 'w'))
        open(os.path.join(self.tmp.name, 'check-assemblies.log'), 'w').write(
            '# assemblies: 8, 8 jobs, limit 300 s, started 2026-11-19T09:00:00\nASSEMBLY EXACT          3 s  old.iam\n\nreport: x\n')
        got = progress.states(self.tmp.name, NOW)
        self.assertTrue(got['assemblies']['waiting'])                 # the log of the check before is not this run's
        self.assertAlmostEqual(got['assemblies']['left'], 50)
        self.assertAlmostEqual(progress.whole_left(got), 650)        # 600 s of parts, then the assemblies
        text = progress.runs_text(got)
        self.assertIn('Assemblies (.iam): 4 to check after the parts, about 1m', text)
        self.assertIn('whole run: about 11m left', text)
        page = self.page()
        self.assertIn('Assemblies (.iam): 4 to check after the parts', page)
        self.assertIn('the whole run (every kind): about 11m left', page)
        self.assertIn('exact, every part in place: 4 of 8 assemblies', page)
        self.assertIn('<td class="up">50.0 %</td><td>25.0 %</td><td>70 of 90</td><td>37.5 %</td>', page)   # the assemblies' history
        # the parts are done, the assemblies run: their own count and forecast, against their run before
        open(self.log, 'a').write('DIFFERS        2022   c.ipt\n\nreport: out/check-report.html, out/check-report.md\n')
        json.dump([{'assembly': 'x/a.iam', 'file': '/x/a.iam', 'result': 'ASSEMBLY INCOMPLETE'}, {'assembly': 'b.iam', 'result': 'ASSEMBLY EXACT'},
                   {'assembly': 'c.iam', 'result': 'ASSEMBLY EXACT'}, {'assembly': 'd.iam', 'result': 'NO REFERENCE'}],
                  open(os.path.join(self.tmp.name, 'check-assemblies.prev.json'), 'w'))
        open(os.path.join(self.tmp.name, 'check-assemblies.log'), 'w').write(
            '# assemblies: 4, 8 jobs, limit 300 s, started 2026-11-20T10:20:00\n'
            'ASSEMBLY EXACT          3 s  x/a.iam\nTIMEOUT               300 s  b.iam  (no result within 300 s)\n')
        got = progress.states(self.tmp.name, NOW)
        a = got['assemblies']
        self.assertEqual((a['done'], a['total'], a['gained'], a['lost'], a['before'], a['forecast']), (2, 4, 1, 1, 2, 2))
        self.assertAlmostEqual(a['left'], 600)
        self.assertIn('Assemblies (.iam) check running: 2 of 4 assemblies (50.0 %)', progress.run_text(a))
        self.assertIn('assembly exact: 2 before, forecast 2 of 4', progress.run_text(a))
        page = self.page()
        self.assertIn('Inventor check running: 2 of 4 assemblies', page)
        self.assertIn('Assemblies (.iam) to look at', page)
        self.assertIn('<button class="copy" data-path="/x/a.iam">Copy path</button>', page)
        self.assertIn('assembly incomplete, now assembly exact', page)

    # the open issues on the overview: GitHub's answer is a stub, kept in issues.json of the test's folder
    ISSUES = [{'number': 5, 'title': 'Loft <b>fails</b> & "more"', 'url': 'https://github.com/o/r/issues/5', 'author': {'login': 'ann<i>'},
               'createdAt': '2026-11-18T09:30:00Z', 'updatedAt': '2026-11-19T09:30:00Z', 'comments': [{}, {}], 'labels': [{'name': 'bug<'}]},
              {'number': 6, 'title': 'Elsewhere', 'url': 'javascript:alert(1)', 'author': None, 'createdAt': None, 'comments': 1, 'labels': None}]

    def shown(self, fetch, minutes=0):
        now = NOW + datetime.timedelta(minutes=minutes)
        progress.write(self.tmp.name, self.data, self.roadmap, git=False, now=now, issues=fetch)
        text = open(os.path.join(self.tmp.name, 'progress.html')).read()
        return text[text.index('<div class="tab" id="overview">'):text.index('<div class="system ')]     # above the systems

    def test_shown_and_escaped(self):
        text = self.shown(lambda: self.ISSUES)
        self.assertIn('<section class="issues"><header><h2>2 open issues</h2>', text)
        self.assertIn('<a href="https://github.com/o/r/issues/5" target="_blank" rel="noopener noreferrer">Loft &lt;b&gt;fails&lt;/b&gt; &amp; &quot;more&quot;</a>', text)
        self.assertIn('<span class="tag">bug&lt;</span>', text)
        self.assertRegex(text, r'ann&lt;i&gt;</span><span class="aside">2d ago</span><span class="aside">2 comments')
        self.assertIn('<b>#6</b><span class="msg">Elsewhere</span><span class="dim"><span class="aside">1 comment</span></span>', text)     # not GitHub's address: no link
        self.assertNotIn('javascript', text)
        self.assertNotIn('<b>fails', text)
        with contextlib.redirect_stdout(io.StringIO()) as out, mock.patch.object(progress, 'gh_issues', lambda: self.fail('asked again')), \
                mock.patch.object(progress, 'commits_today', lambda: []), mock.patch.object(progress.datetime, 'datetime', mock.Mock(wraps=datetime.datetime, now=lambda: NOW)):
            progress.main(['--out', self.tmp.name, '--data', self.data, '--roadmap', self.roadmap])
        self.assertIn('open issues: 2 (#5 Loft <b>fails</b> & "more", #6 Elsewhere)\n', out.getvalue())

    def test_none(self):
        text = self.shown(lambda: [])
        self.assertIn('<p class="dim reports issues-line">No open issues</p>', text)
        self.assertNotIn('<section class="issues">', text)
        self.assertEqual(progress.issues_text(progress.open_issues(self.tmp.name, NOW, None)), 'open issues: 0')
        self.assertNotIn('issues', self.page().split('<div class="system ')[0].split('id="overview">')[1])    # nothing asked: nothing shown

    def test_cache_and_failure(self):
        asked = []
        def fetch(answer):
            return lambda: (asked.append(1), answer)[1]
        self.assertIn('could not be read from GitHub', self.shown(fetch(None)))        # no answer and nothing kept
        self.assertIn('could not be read', progress.issues_text(progress.open_issues(self.tmp.name, NOW, None)))
        self.shown(fetch(self.ISSUES))                                                     # a failure is not asked again within the minute
        self.assertEqual(len(asked), 1)
        self.assertIn('2 open issues', self.shown(fetch(self.ISSUES), 2))
        self.assertIn('2 open issues', self.shown(fetch([]), 2.5))                    # fresh: the kept answer
        self.assertEqual(len(asked), 2)
        text = self.shown(fetch(None), 4)                                             # GitHub fails: the kept list
        self.assertIn('2 open issues', text)
        self.assertNotIn('could not be asked', text)
        text = self.shown(fetch(None), 20)                                            # and its age once it is old
        self.assertIn('2 open issues</h2><span class="dim">as of 18m ago, GitHub could not be asked</span>', text)
        self.assertEqual(len(asked), 4)
        def broken(): raise RuntimeError('gh')
        self.assertIn('2 open issues', self.shown(broken, 30))                        # nothing escapes
        open(os.path.join(self.tmp.name, 'issues.json'), 'w').write('{"fetched": "x"')
        self.assertIn('No open issues', self.shown(fetch([]), 31))                    # a broken file is asked again

    def test_gh(self):
        ok = mock.Mock(returncode=0, stdout=json.dumps(self.ISSUES))
        with mock.patch.object(progress.subprocess, 'run', return_value=ok) as run:
            self.assertEqual(progress.gh_issues(), self.ISSUES)
        self.assertEqual(run.call_args[0][0][:3], ['gh', 'issue', 'list'])
        self.assertEqual(run.call_args[1]['timeout'], 10)
        for bad in (mock.Mock(returncode=1, stdout=''), mock.Mock(returncode=0, stdout='not json')):
            with mock.patch.object(progress.subprocess, 'run', return_value=bad):
                self.assertIsNone(progress.gh_issues())
        for x in (FileNotFoundError('gh'), progress.subprocess.TimeoutExpired('gh', 10)):
            with mock.patch.object(progress.subprocess, 'run', side_effect=x):
                self.assertIsNone(progress.gh_issues())


if __name__ == '__main__':
    unittest.main()
