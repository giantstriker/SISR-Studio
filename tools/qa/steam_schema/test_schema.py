"""Local, deterministic regression checks. No Steam installation required."""

import copy
import csv
import json
import tempfile
import unittest
from pathlib import Path

import audit
import build
import client
import command_forms
import compare
import inventory
import native
import vdf
import view


class TestVdf(unittest.TestCase):
    def layout(self, second='150', label='original'):
        return vdf.parse(
            'controller_mappings { // duplicate groups\n'
            'group { settings { k 0 } } group { settings { k 1 k ' + second + ' } '
            'inputs { button_a { bindings { binding "' + label + '" } } } } }'
        )

    def test_duplicate_records_have_separate_paths(self):
        a, b = self.layout(), self.layout('300')
        result = vdf.delta(a, b)
        self.assertTrue(result['one_numeric_setting_only'])
        self.assertEqual(
            result['changes'],
            [
                {
                    'path': 'controller_mappings[0]/group[1]/settings[0]/k[1]',
                    'key': 'k',
                    'old': '150',
                    'new': '300',
                }
            ],
        )

    def test_insert_reset_and_no_leak(self):
        a, b = self.layout(), self.layout('300', 'sensitive')
        result = vdf.delta(a, b)
        self.assertNotIn('sensitive', json.dumps(result))
        self.assertFalse(result['one_numeric_setting_only'])
        self.assertEqual(result['other_changed_leaves'], 1)
        left = vdf.parse('controller_mappings {group{settings{}}}')
        right = vdf.parse('controller_mappings {group {settings{gyro_to_joystick_out_min 150}}}')
        self.assertEqual(vdf.delta(left, right)['changes'][0]['new'], '150')
        self.assertIsNone(vdf.delta(right, left)['changes'][0]['new'])
        self.assertEqual(vdf.delta(left, left)['changes'], [])

    def test_quoted_text_and_malformed_structure(self):
        self.assertEqual(vdf.value(vdf.parse(r'key "abc\" // 123"'), 'key'), 'abc" // 123')
        for fragment in ('}', '', 'k {', 'k "broken', 'k { missing }', 'x {' * 70 + '}' * 70):
            with self.assertRaises(ValueError):
                vdf.root(vdf.parse(fragment))
        with self.assertRaises(ValueError):
            vdf.root(vdf.parse('controller_mappings {} controller_mappings {}'))


class DirectoryTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.root = Path(tmp.name)
        self.addCleanup(tmp.cleanup)

    def save(self, name, value):
        file = self.root / name
        file.write_text(json.dumps(value), 'utf-8')
        return file


class TestInput(DirectoryTest):
    def test_cache_keeps_sentinels_and_build_identity(self):
        row = [31, 1, 5, 16, -1, 71, 0, -1, 10]
        version = '11.36.18.21'
        data = {'version': version, 'columns': native.COLUMNS, 'rows': [row, row]}
        file = self.save('cache.json', data)
        self.assertEqual(native.read_cache(file, version), {tuple(row)})
        with self.assertRaises(ValueError):
            native.read_cache(file, '11.36.18.22')
        for bad in [[True] + row[1:], row + [0], row[:2] + [-2] + row[3:], row[:-1] + [2**31]]:
            data['rows'] = [bad]
            with self.assertRaises(ValueError):
                native.read_cache(self.save('bad.json', data), version)

    def test_csv_join_and_unknown_origin(self):
        file = self.root / 'user.csv'
        rows = {(31, 1, 5, 16, -1, 71, 0, 0, 0), (31, 1, 5, 16, 1, 71, 0, 0, 0)}
        file.write_text(','.join(native.HEADER) + '\n5,16,71,0,0,0\n13,1,71,0,0,0\n', 'utf-8-sig')
        sampled, log = native.observations(rows, [file, file])
        self.assertEqual(len(sampled), 3)
        self.assertIn((-1, -1, 13, 1, -1, 71, 0, 0, 0), sampled)
        self.assertEqual(log, {'archive_rows': 2, 'matched': 1, 'archive_only': 1, 'current_only': 0})
        file.write_text(','.join(native.HEADER) + '\n"+1",2,3,4,5,6\n', 'utf8')
        with self.assertRaises(ValueError):
            native.read_legacy(file)

    def test_fresh_destination_and_safe_csv(self):
        steam = self.root / 'steam'
        steam.mkdir()
        with self.assertRaises(ValueError):
            build.destination(steam, steam / 'userdata' / 'audit')
        with self.assertRaises(FileExistsError):
            build.destination(steam, self.root)
        b = inventory.Bundle(self.root / 'new')
        self.assertEqual(b.root, build.destination(steam, b.root))
        with self.assertRaises(ValueError):
            b.location('../other')
        b.csv('test.csv', [{'formula': '  =1', 'count': -1}])
        with (b.root / 'test.csv').open(encoding='utf-8-sig') as fp:
            self.assertEqual(list(csv.DictReader(fp)), [{'formula': "'  =1", 'count': '-1'}])

    def test_resource_scanner_handles_commas_and_quotes_without_execution(self):
        text = r'{data:["x,}","y"],cond:fn(2,{text:"z\""})},other'
        last = client.matching(text, 0)
        self.assertEqual(text[last:], '},other')
        self.assertEqual(list(client.split(text)), [text[: last + 1], 'other'])
        with self.assertRaises(ValueError):
            client.matching('[1,{word:"}]"', 0)


class TestControls(DirectoryTest):
    def make(self, valid=True, wrong_mode=False):
        field = {
            'condition': None,
            'en': 'Control',
            'zh': '测试',
            'key': 'test',
            'kind': 'number',
            'mode': 'move',
            'range': ['0', '10'],
            'raw_range': [0, 100],
            'source': 'joystick',
            'tests': 3,
            'unit': '%',
        }
        record = {
            'key': 'test',
            'mode': 'move' if not wrong_mode else 'wrong',
            'source': 'joystick',
            'condition': None,
            'label': '测试',
            'result': {'control': valid, 'verified_values': [0, 50, 100]},
        }
        route = {
            'ms_enabled': False,
            'fields': [record],
            'sources': [],
            'mask_pages': [],
            'menus': {},
            'cursor': [],
            'commands': [],
            'retained': {},
        }
        self.save('studio-control-routes.json', route)
        self.save('studio-layout-fields.json', {'fields': [field]})
        return audit.Studio(self.root)

    def test_wrong_context_never_matches(self):
        good = self.make()
        self.assertEqual(good.check('joystick', 'move', 'test')[0], 'disk')
        self.assertEqual(good.check('gyro', 'move', 'test')[0], 'gap')
        self.assertEqual(good.check('joystick', 'camera', 'test')[0], 'gap')
        self.assertEqual(self.make(False).check('joystick', 'move', 'test')[0], 'failed')
        with self.assertRaises(ValueError):
            self.make(wrong_mode=True)

    def test_raw_evidence_does_not_invent_unknown_keys(self):
        st = self.make()
        tables = {
            'sources': {3: 'joystick'},
            'settings': {1: 'test', 72: 'layer'},
            'modes': {1: 'move'},
            'activators': {},
        }
        rows = [(31, 1, 3, 1, -1, k, 0, 200, 300) for k in [1, 71, 72]]
        runtime = audit.lookup_counts(rows, tables, [], st)
        self.assertEqual([r['status'] for r in runtime], ['disk', 'unknown', 'excluded'])
        self.assertEqual(runtime[0]['notes'], ['default-outside', 'range'])
        self.assertIsNone(runtime[1]['key'])
        self.assertFalse(any(x['verified_in_steam'] for x in runtime))

    def test_matrix_separates_conditional_and_existing_menus(self):
        v = {'sources': {4: 'button_diamond', 8: 'left_bumper'}, 'modes': {1: 'dpad', 11: 'touch_menu'}}
        ui = {
            'sources': {},
            'modes': {11: {'zh': '创建触摸菜单'}},
            'context': {'regular': {4: [1], 8: [1]}},
            'shared_menu_sources': {
                'review': False,
                'ids': [4],
                'restricted_source': 10,
                'only_mode': 11,
            },
        }
        pairs = audit.matrix(v, ui, {'entries': []}, [], self.make())
        states = {(t['source_id'], t['mode_id']): t for t in pairs}
        self.assertEqual(states[4, 1]['status'], 'gap')
        self.assertEqual(states[8, 1]['status'], 'deferred')
        self.assertEqual(states[4, 11]['mode_zh'], '引用已有触摸菜单')

    def test_detects_missing_enums_and_display_difference(self):
        d = {
            'scope': 'mode',
            'setting_id': 1,
            'mode_id': 1,
            'display': [0, 1],
            'sources': [3],
            'kind': 'number',
            'choices': [{'value': 0}],
            'choices_by_device': {'default': [{'value': 6}]},
        }
        v = {'settings': {1: 'test'}, 'modes': {1: 'move'}}
        pairs = [{'mode_id': 1, 'source_id': i, 'source': 'joystick', 'comparable': True} for i in (3, 4)]
        rows = list(audit.facets(d, v, {}, self.make(), pairs))
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]['missing_choices'], [6])
        self.assertEqual(set(rows[0]['checks']), {'enum', 'display'})

    def test_command_parameters_must_be_present(self):
        st = self.make()
        st.cmd[('controller_action', 'change_player_number')] = [[]]
        v = {'action': {31: 'change_player_number', 25: 'add_layer', 43: 'empty_sub_command'}}
        ui = {'targets': [], 'commands': [{'id': i, 'flags': []} for i in v['action']]}
        self.assertEqual(
            [q['status'] for q in audit.command_rows(v, ui, st)], ['partial', 'excluded', 'placeholder']
        )
        st.cmd[('controller_action', 'change_player_number')] = [[str(i)] for i in range(1, 5)]
        self.assertEqual(audit.command_rows(v, ui, st)[0]['status'], 'pass')

    def test_raw_ranges_keep_each_source_and_activator(self):
        st = self.make()
        tables = {
            'sources': {3: 'joystick'},
            'settings': {1: 'test'},
            'modes': {1: 'move'},
            'activators': {6: 'double_press'},
        }
        samples = [(31, 1, 3, 1, -1, 1, 0, 100, 50), (31, 1, 3, 1, 6, 1, 0, 70, 40)]
        runtime = audit.lookup_counts(samples, tables, [], st)
        field = audit.setting_database(tables, [], runtime, st)[0]
        self.assertEqual(
            [
                (o['activation_id'], o['maximum'], o['default'])
                for o in field['raw_observations_by_context']
            ],
            [(-1, 100, 50), (6, 70, 40)],
        )
        self.assertEqual(field['studio_scales'][0]['range'], ['0', '10'])
        self.assertEqual(field['local_resets'], 0)
        self.assertTrue(field['preserve_if_absent'])
        self.assertFalse(field['verified_in_steam'])


class TestCommandForms(unittest.TestCase):
    def test_mouse_return_keeps_three_states(self):
        values = [['-5', '32'], ['-5', '32', '0'], ['-5', '32', '1']]
        self.assertTrue(command_forms.valid_variants(3, values))
        for pos in range(3):
            self.assertFalse(command_forms.valid_variants(3, values[:pos] + values[pos + 1 :]))
        self.assertFalse(command_forms.valid_variants(3, values[:-1] + [['1', '2', 'abc']]))
        self.assertFalse(command_forms.valid_variants(36, values[1:]))

    def test_camera_and_light_are_not_keywords_only(self):
        for k, good, bad in [
            (37, (180, 100, 135), (180, 101, 135)),
            (38, (-360, 1000), (-361, 1000)),
            (39, (12, 100, 1), (7, 100, 1)),
            (39, (4, 10, 0), (4, 10, 3)),
            (23, (255, 0, 170, 100, 255, 1), (256, 0, 170, 100, 255, 1)),
        ]:
            with self.subTest(k=k):
                self.assertTrue(command_forms.valid_variants(k, [list(map(str, good))]))
                self.assertFalse(command_forms.valid_variants(k, [[], list(map(str, bad))]))

    def test_dialog_defaults_are_not_vdf_defaults(self):
        label = 'ControllerBinding_DotsPer360CalibrationSpin_SpinAngle'
        text = '#' + label + '\x60),min:-360,max:360,step:1,resetValue:180,bottomSeparator:!0'
        forms = command_forms.parse(text, {'zh-CN': {label: '角度'}, 'en-US': {label: 'Angle'}})
        spin, duration = forms[38]
        self.assertEqual((spin['zh'], spin['bounds'], spin['dialog_default']), ('角度', [-360, 360], 180))
        self.assertNotIn('default', spin)
        self.assertTrue(duration['review'])
        self.assertIsNone(forms[3][-1]['dialog_default'])
        self.assertIsNone(forms[23][1]['bounds'])

    def test_changed_controls_require_review(self):
        incomplete = command_forms.parse('', {'zh-CN': {}, 'en-US': {}})
        ui = {'targets': [], 'commands': [{'id': 31, 'flags': []}], 'command_forms': incomplete}
        studio = type(
            'Studio',
            (),
            {
                'special_disk': True,
                'cmd': {('controller_action', 'change_player_number'): [[str(i)] for i in range(1, 5)]},
            },
        )()
        row = audit.command_rows({'action': {31: 'change_player_number'}}, ui, studio)[0]
        self.assertEqual(row['status'], 'review')
        self.assertFalse(row['verified_in_steam'])


class TestCompare(unittest.TestCase):
    def test_removing_a_device_sample_does_not_remove_unknown_studio_controls(self):
        row = {
            'type': 31,
            'style': 1,
            'source_id': 5,
            'mode_id': 16,
            'activation_id': -1,
            'setting_id': 71,
            'minimum': 0,
            'maximum': 0,
            'default': 0,
        }
        unknown = {'setting_id': 71, 'known_vdf': False, 'variants': [], 'status': 'unknown'}
        ui = {'descriptors': [], 'matrix': [], 'commands': []}
        names = {'settings': {}}
        a = compare.snapshot('v1', names, dict(**ui, runtime=[row], settings=[unknown]))
        b = compare.snapshot('v1', names, dict(**ui, runtime=[], settings=[]))
        self.assertEqual(
            [x[:3] for x in compare.differences(a, b)], [['runtime', '31/1/5/16/-1/71', 'not_resampled']]
        )
        self.assertEqual([x[2] for x in compare.differences(b, a)], ['observed'])

    def test_static_and_runtime_changes_are_distinct(self):
        a = {
            'format': 1,
            'version': 'v1',
            'tables': {
                'runtime': {'a': [[0, 80, 0]], 'b': [[0, 1, 0]]},
                'definitions': {'a': {'zh': 'before', 'when': [1], 'choices': [1]}, 'z': {'name': 'old'}},
            },
        }
        b = copy.deepcopy(a)
        b['tables']['runtime'] = {'a': [[1, 100, 25]], 'c': [[0, 1, 1]]}
        b['tables']['definitions'] = {
            'a': {'zh': 'after', 'when': [2], 'choices': [2]},
            'x': {'name': 'new'},
        }
        self.assertEqual(compare.differences(a, a), [])
        rows = compare.differences(a, b)
        self.assertEqual(
            {r[2] for r in rows if r[0] == 'runtime'},
            {'max', 'min', 'default', 'not_resampled', 'observed'},
        )
        self.assertEqual(
            {r[2] for r in rows if r[0] == 'definitions'}, {'zh', 'when', 'choices', 'added', 'removed'}
        )

    def test_nonselector_types_are_separate(self):
        words = {'keyboard': {4: 'A'}, 'mouse': {}, 'gamepad': {13: 'STEAM'}, 'action': {}}
        data = {'commands': [{'category': 'keyboard', 'id': 4}]}
        rows = view.review_extras(words, data)
        self.assertEqual([x['token'] for x in rows], ['STEAM'])


if __name__ == '__main__':
    unittest.main()
