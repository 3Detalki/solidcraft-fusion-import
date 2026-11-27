"""An assembly's parts with their feature history, as the plugin gives them (docs/MAPPING.md
"Assemblies: parts with their history"; `inventor2sc PLAN.json --plan --as-plugin`, the plugin's own
code with solidcraft-cli in the place of SolidCraft). The plan holds three fixture parts:
`seitenteil` (three times, one of them in a sub-assembly that is placed twice) and `verbinder`,
whose histories give their stored solids, and `bar`, whose history does not. With the plugin's
default the first two come in with their history, parameters named after the part, and `bar`
as its stored solid; every placed body is then checked against its part's stored solid moved
by its placement, as the corpus run's assembly check does. `--exact-only` gives every part as
its solid and asks nothing about a history, `--keep-history` keeps bar's as well and says so,
and a plan with no time for the histories gives the solids and names each part. Needs the built
`inventor2sc` and solidcraft-cli (about a minute: bar's history takes SolidCraft seconds)."""
import json, os, subprocess, sys, tempfile, unittest
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT); sys.path.insert(0, os.path.join(ROOT, 'tools'))
import inventor2sc
import check_assembly

FIX = os.path.join(ROOT, 'tests', 'fixtures')
RX = [[1, 0, 0], [0, 0, -1], [0, 1, 0]]
RZ = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
PLAN = {
    'parts': {'bar': os.path.join(FIX, 'bar.ipt'), 'seit': os.path.join(FIX, 'seitenteil.ipt'), 'verb': os.path.join(FIX, 'verbinder.ipt')},
    'assemblies': [
        {'name': 'top', 'occurrences': [
            {'name': 'bar:1', 'part': 'bar', 'grounded': True},
            {'name': 'seitenteil:1', 'part': 'seit', 'translation_mm': [0, 0, 300]},
            {'name': 'seitenteil:2', 'part': 'seit', 'rotation': RX, 'translation_mm': [0, 0, 600]},
            {'name': 'sub:1', 'assembly': 1},
            {'name': 'sub:2', 'assembly': 1, 'rotation': RZ, 'translation_mm': [1000, 20, 30]}]},
        {'name': 'sub', 'occurrences': [
            {'name': 'verbinder:1', 'part': 'verb', 'translation_mm': [0, 500, 0]},
            {'name': 'seitenteil:3', 'part': 'seit', 'translation_mm': [0, 900, 100]}]}]}


def run(tmp, *flags, plan=PLAN):
    """(the importer's report, the plugin's report, the design) of the plan with `flags`."""
    path = os.path.join(tmp, 'plan.json')
    with open(path, 'w') as f:
        json.dump(plan, f)
    out = os.path.join(tmp, 'out' + ''.join(flags))
    ran = subprocess.run([inventor2sc.tool(), path, '--plan', '--as-plugin', '-o', out, *flags], capture_output=True, text=True)
    assert ran.returncode == 0, ran.stdout + ran.stderr
    loaded = []
    for name in ('plan.report.json', 'plan.plugin.json', 'plan.document.json'):
        with open(os.path.join(out, name)) as f:
            loaded.append(json.load(f))
    return loaded[0], loaded[1]['report'], loaded[2]


def item(report, code):
    return next(i for i in report['items'] if i['code'] == code)


class AssemblyHistory(unittest.TestCase):
    def test_the_default_keeps_the_histories_that_give_the_stored_solid(self):
        with tempfile.TemporaryDirectory() as tmp:
            rep, report, design = run(tmp)
            parts = {p['name']: p for p in rep['parts']}
            self.assertEqual({n: p['history']['reason'] for n, p in parts.items() if 'history' in p}, {'seitenteil': 'exact', 'verbinder': 'exact'})
            self.assertEqual(parts['bar']['no_history']['code'], 'part-history-differs')
            self.assertIn('bodies 2, stored solid has 1', parts['bar']['no_history']['why'])
            # the design: the histories' features first, each part's in its own component, the
            # one with a mirror before the other; then bar's solid
            component = {c['id']: c['name'] for c in design['components']}
            kinds = [(component[f['component']], f['type']) for f in design['features']]
            self.assertEqual(kinds[-1], ('bar', 'import'))
            self.assertEqual({c for c, _ in kinds[:-1]}, {'verbinder', 'seitenteil'})
            self.assertEqual([c for c, _ in kinds[:-1]], sorted((c for c, _ in kinds[:-1]), reverse=True))
            self.assertIn(('verbinder', 'mirror'), kinds)
            self.assertNotIn('import', [t for _, t in kinds[:-1]])
            # ids: one space, a feature's sketch is its own part's
            ids = [f['id'] for f in design['features']] + [c['id'] for c in design['components']] + [o['id'] for o in design['occurrences']]
            self.assertEqual(len(ids), len(set(ids)))
            by_id = {f['id']: f for f in design['features']}
            for f in design['features']:
                if isinstance(f.get('sketch'), int):
                    self.assertEqual((by_id[f['sketch']]['type'], by_id[f['sketch']]['component']), ('sketch', f['component']))
            # one list of parameters, each named after its part; both parts have a d0
            names = [p['name'] for p in design['params']]
            self.assertEqual(len(names), len(set(names)))
            self.assertIn('seitenteil__d0', names)
            self.assertIn('verbinder__d0', names)
            self.assertTrue(all(n.startswith(('seitenteil__', 'verbinder__')) for n in names), names)
            # the report a user reads
            self.assertIn('2 parts with their feature history, 1 as exact solids', report['summary'])
            self.assertIn('the 2 parts with their feature history build the same bodies there as alone', report['items'][0]['message'])
            said = item(report, 'assembly-part-histories')['message']
            self.assertTrue(said.startswith('2 of the 3 parts come in with their feature history, sketches and parameters, 1 as their stored solid'), said)
            self.assertIn("each part's parameters are named with the part's name in front", said)
            differs = item(report, 'part-history-differs')
            self.assertTrue(differs['message'].startswith('1 part comes in as the stored solid, without the feature history: the rebuilt history does not give the solid stored in the part: bar ('), differs['message'])
            self.assertEqual(differs['severity'], 'dropped')
            self.assertEqual([p['status'] for p in report['details']['parts']], ['exact solid', 'history', 'history'])
            # the two histories were opened beside each other once, before the whole design
            self.assertEqual((report['details']['content'], report['details']['check']['history_proofs'], report['details']['check']['history_rounds']), ('checked', 1, 0))
            self.assertEqual((rep['check']['outcome'], rep['check']['designs_opened'], rep['check']['bodies']), ('opened', 1, 7))
            # the stored solid of every part is written beside the design, for what checks it
            for p in rep['parts']:
                self.assertTrue(os.path.isfile(os.path.join(tmp, 'out', p['step'])), p['step'])

    def test_every_placed_body_is_its_parts_stored_solid_where_it_is_placed(self):
        """The corpus run's check, with the plugin's default: six of the seven bodies are built
        by a history."""
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, 'plan.json')
            with open(path, 'w') as f:
                json.dump(PLAN, f)
            checker = check_assembly.Checker(2, 600, plugin='history')
            row = check_assembly.check(1, path, [tmp], os.path.join(tmp, 'out'), checker, plan=True)
            sub = row['plugin']
            self.assertEqual((row['result'], sub['result']), ('ASSEMBLY EXACT', 'ASSEMBLY EXACT'), sub['differences'])
            self.assertEqual((sub['bodies']['expected'], sub['bodies']['measured'], sub['bodies']['of_histories']), (7, 7, 6))
            self.assertEqual(sub['histories'], {'parts': 3, 'history': 2, 'solid': {'part-history-differs': 1}})
            # without the switch the plugin's parts are their solids, as on the first route
            checker = check_assembly.Checker(2, 600, plugin=True)
            row = check_assembly.check(2, path, [tmp], os.path.join(tmp, 'out'), checker, plan=True)
            sub = row['plugin']
            self.assertEqual(sub['result'], 'ASSEMBLY EXACT', sub['differences'])
            self.assertNotIn('histories', sub)
            self.assertNotIn('of_histories', sub['bodies'])
            self.assertIn('assembly-parts-as-solids', sub['loss_codes'])

    def test_exact_only_gives_every_part_as_its_stored_solid(self):
        with tempfile.TemporaryDirectory() as tmp:
            rep, report, design = run(tmp, '--exact-only')
            self.assertEqual([f['type'] for f in design['features']], ['import'] * 3)
            self.assertEqual(design['params'], [])
            self.assertTrue(all('history' not in p and 'no_history' not in p for p in rep['parts']))
            self.assertIn('3 parts as their exact solids', report['summary'])
            self.assertIn('the import option "Feature history" is "Leave out (faster)"', item(report, 'assembly-parts-as-solids')['message'])
            self.assertEqual((report['details']['content'], report['details']['check']['history_checks_ms']), ('exact', 0))
            self.assertFalse(any(i['code'].startswith('part-history') for i in report['items']))

    def test_keep_history_keeps_the_one_that_does_not_match_and_says_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            rep, report, design = run(tmp, '--keep-history')
            parts = {p['name']: p for p in rep['parts']}
            self.assertEqual({n: p['history']['reason'] for n, p in parts.items()}, {'bar': 'kept on request', 'seitenteil': 'exact', 'verbinder': 'exact'})
            self.assertNotIn('import', [f['type'] for f in design['features']])
            kept = item(report, 'part-history-kept')
            self.assertEqual(kept['severity'], 'degraded')
            self.assertTrue(kept['message'].startswith('1 part keeps the rebuilt feature history on request, although it is not the part as Inventor stored it: bar ('), kept['message'])
            self.assertIn('3 parts with their feature history, 0 as exact solids', report['summary'])
            self.assertEqual(report['details']['content'], 'history')
            # bar's own items are counted, not listed
            self.assertIn('bar (', item(report, 'part-history-items')['message'])

    def test_no_time_for_the_histories_gives_the_solids_and_names_the_parts(self):
        with tempfile.TemporaryDirectory() as tmp:
            # 60 s are kept back for a surprise: nothing is left for a part's check
            rep, report, design = run(tmp, plan=dict(PLAN, history_ms=61000))
            self.assertEqual([f['type'] for f in design['features']], ['import'] * 3)
            self.assertEqual({p['no_history']['code'] for p in rep['parts']}, {'part-history-over-budget'})
            over = item(report, 'part-history-over-budget')
            self.assertTrue(over['message'].startswith('3 parts come in as the stored solid, without the feature history: the limits SolidCraft sets the plugin'), over['message'])
            self.assertIn('the smaller files come first', over['message'])
            self.assertIn('0 parts with their feature history, 3 as exact solids', report['summary'])
            self.assertEqual((rep['check']['outcome'], rep['check']['bodies']), ('opened', 7))


if __name__ == '__main__':
    unittest.main()
