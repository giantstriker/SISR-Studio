"""Offline regression tests for the package and UI checks. No EXEs are run."""
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

qa = runpy.run_path(str(Path(__file__).with_name('verify-portable.py')))
ui = qa['ui']
shipping = qa['release_checks']


def fixture_log():
    rows = ['Studio layout settings PASS', 'VDF 8 directional bindings + byte-exact undo PASS',
            'System/camera 19 commands + six activators + four mapping panels + byte-exact undo PASS',
            'Extended delays + limits + manual recovery + undo + stale selection PASS',
            'SDL queue + KBM-only + Steam slot + quick PASS',
            'Output replay 6 models x 3 physical skins + short tap + keyboard + mouse PASS',
            'All 8 bindings active and undo PASS']
    for size, draft in [('1400x880 scale=1', 'false'), ('1400x880 scale=1', 'true'),
                        ('1120x720 scale=1.25', 'false')]:
        for skin in range(3):
            for game in ('true', 'false'):
                rows.append(f'{size} skin={skin} game={game} draft={draft} '
                            'clicks=60 rejected=28 highlight_samples=30 PASS')
                rows.append('analog_samples=10 angles + travel + L3/R3 + recenter PASS')
        rows.append('gyro unavailable -> available -> disconnected: 3 skins PASS')
    return '\n'.join(rows)


class PortableChecks(unittest.TestCase):
    def test_versioned_pairs_take_priority_over_older_and_unversioned_files(self):
        select = shipping['release_names']
        with tempfile.TemporaryDirectory() as tmp, patch.dict(select.__globals__, {'root': Path(tmp)}):
            d = Path(tmp)
            for name in (shipping['ZIP'], shipping['SETUP']):
                (d/name).touch()
            for version in ('2.0.0-beta', '2.0.0-rc.2', '2.0.0'):
                (d/'Cargo.toml').write_text(f'[package]\nversion = "{version}"\n', 'utf-8')
                prefix = f'SISR-Studio-{version}-'
                files = (prefix+'Portable-win-x64.zip', prefix+'Setup-win-x64.exe')
                for name in files:
                    (d/name).touch()
                self.assertEqual(select(d), files)

    def test_an_incomplete_release_never_borrows_another_versions_installer(self):
        select = shipping['release_names']
        with tempfile.TemporaryDirectory() as tmp, patch.dict(select.__globals__, {'root': Path(tmp)}):
            d = Path(tmp)
            (d/'Cargo.toml').write_text('[package]\nversion = "3.0.0"\n', 'utf-8')
            (d/shipping['SETUP']).touch()
            (d/shipping['ZIP']).touch()
            self.assertEqual(select(d), (shipping['ZIP'], shipping['SETUP']))
            (d/'SISR-Studio-3.0.0-Portable-win-x64.zip').touch()
            self.assertEqual(select(d)[1], 'SISR-Studio-3.0.0-Setup-win-x64.exe')
            (d/'Cargo.toml').write_text('[package]\nversion = "4.0.0"\n', 'utf-8')
            with self.assertRaisesRegex(ValueError, 'Multiple Studio releases'):
                select(d)

    def test_renamed_setup_cannot_pass_as_a_different_version(self):
        check = shipping['check_payload']
        name = 'SISR-Studio-2.0.0-Setup-win-x64.exe'
        stub = name.encode('utf-16-le')
        payload = b'ZIP'
        setup = stub + payload + b'SISRPAYL' + len(stub).to_bytes(8, 'little')
        with patch.dict(check.__globals__, {'pe_check': lambda data: {'architecture': 'x64'}}):
            self.assertEqual(check(setup, payload, original_name=name), shipping['digest'](payload))
            with self.assertRaisesRegex(ValueError, 'original filename'):
                check(setup, payload, original_name=name.replace('2.0.0', '3.0.0'))

    def test_missing_ps_face_does_not_pass_with_only_a_prefix(self):
        with Image.new('RGB', (1400,880), '#4a391a') as image:
            image.paste('white', (425, 828, 439, 838))
            with self.assertRaisesRegex(AssertionError, 'output glyph'):
                qa['check_face_glyphs'](image, 5)
            for i in range(4):
                image.paste('white', (444+82*i, 830, 447+82*i, 834))
            qa['check_face_glyphs'](image, 5)
            with self.assertRaisesRegex(AssertionError, 'physical glyph'):
                qa['check_face_glyphs'](image, 2)
            for i in range(4):
                image.paste('white', (343+58*i, 793, 346+58*i, 797))
            qa['check_face_glyphs'](image, 2)

    def test_omitted_art_requires_the_exact_original_bytes(self):
        check = shipping['check_asset']
        with tempfile.TemporaryDirectory() as tmp, patch.dict(check.__globals__, {'root': Path(tmp)}):
            for name in shipping['LEGACY_ASSETS']:
                with self.assertRaisesRegex(ValueError, 'Unverified'):
                    check(name, b'changed')
            with self.assertRaisesRegex(ValueError, 'Unknown'):
                check('assets/unknown.png', b'changed')
            source = Path(tmp)/'assets/ps.png'
            source.parent.mkdir()
            source.write_bytes(b'author revision')
            check('assets/ps.png', b'author revision')
            with self.assertRaisesRegex(ValueError, 'Stale'):
                check('assets/ps.png', b'old')

    def test_unexpected_staging_directory_and_hardlink_are_rejected_before_zip(self):
        check = shipping['check_stage']
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            stage = base/'stage'
            (stage/'Data').mkdir(parents=True)
            file = stage/'Data/user.vdf'
            file.touch()
            with self.assertRaisesRegex(ValueError, 'Unexpected portable entry'):
                check(stage)
            file.unlink()
            (stage/'extra').mkdir()
            with self.assertRaisesRegex(ValueError, 'Unexpected portable entry'):
                check(stage)
            (stage/'extra').rmdir()
            original = base/'another.exe'
            original.touch()
            import os
            os.link(original,stage/'Uninstall.exe')
            with self.assertRaisesRegex(ValueError, 'Unexpected portable entry'):
                check(stage)

    def test_setup_and_uninstall_share_the_portable_manifest(self):
        check = shipping['check_install_manifest']
        check()
        with patch.dict(check.__globals__, {'PORTABLE': shipping['PORTABLE'] | {'extra.exe'}}):
            with self.assertRaisesRegex(ValueError, 'Installer file list'):
                check()

    def test_driver_and_relay_binaries_are_required(self):
        names = sorted(shipping['PORTABLE'])
        check = shipping['check_members']
        check(names + ['Data/'])
        for removed in ('Uninstall.exe', 'GIH.Switch.exe', 'GIH.Mapped.exe',
                        'Drivers/HidHide-1.5.230-x64.exe', 'Engine/StudioPads.dll',
                        'templates/keyboard-mouse-fps.vdf'):
            with self.subTest(removed=removed), self.assertRaises(ValueError):
                check([n for n in names if n != removed])

    def test_reject_duplicates_local_settings_and_legacy_only_entries(self):
        check = shipping['check_members']
        for extra in ('sisr studio.EXE', 'Data/settings.json', 'sisr.exe', '../outside/'):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                check([*shipping['PORTABLE'], extra])

    def test_setup_footer_is_not_sufficient_proof(self):
        payload = b'example ZIP'
        footer = b'SISRPAYL' + (64).to_bytes(8, 'little')
        with self.assertRaisesRegex(ValueError, 'payload'):
            shipping['check_payload'](bytes(64) + b'changed ZIP' + footer, payload)

    def test_staged_installer_must_embed_the_matching_digest_in_its_stub(self):
        check = shipping['check_payload']
        payload = b'example ZIP'
        digest = shipping['digest'](payload)
        footer = b'SISRPAYL' + (64).to_bytes(8, 'little')
        with patch.dict(check.__globals__, {'pe_check': lambda data: {'architecture': 'x64'}}):
            good = digest.upper().encode('ascii') + payload + footer
            self.assertEqual(check(good, payload, require_digest=True), digest)
            for stub in (bytes(64), b'0' * 64):
                old = stub + payload + footer
                self.assertEqual(check(old, payload), digest)
                with self.assertRaisesRegex(ValueError, 'embedded ZIP digest'):
                    check(old, payload, require_digest=True)

    def test_mapping_checks_must_be_present_and_complete(self):
        check = qa['stick_results']
        log = fixture_log()
        self.assertEqual(check(log)['system_camera_commands'], 19)
        with self.assertRaisesRegex(AssertionError, 'mapping UI'):
            check(log.replace('19 commands', '18 commands'))

    def test_all_stick_combinations_are_distinct(self):
        check = qa['stick_results']
        log = fixture_log()
        self.assertEqual(check(log)['stick_combinations'], 18)
        with self.assertRaisesRegex(AssertionError, 'matrix'):
            check(log.replace('skin=1', 'skin=0', 1))
        with self.assertRaises(AssertionError):
            check(log.replace('analog_samples=10 angles', 'analog_samples=10 FAIL', 1))


class UiChecks(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.ref = self.base/'reference'
        self.fresh = self.base/'fresh'
        self.ref.mkdir()
        self.fresh.mkdir()
        self.report = self.base/'UI.csv'

    def compare(self):
        # Use one miniature synthetic frame to isolate per-pixel behavior.
        compare = ui['compare']
        with patch.dict(compare.__globals__, {'REQUIRED': {'macro'}}):
            return compare(self.ref, self.fresh, self.report)

    def test_required_matrix_rejects_a_missing_state_even_with_extra_screenshots(self):
        self.assertEqual(len(ui['REQUIRED']), 77)
        for name in (ui['REQUIRED'] - {'macro-selection'}) | {'unused-page'}:
            (self.fresh/f'{name}.png').touch()
        with self.assertRaisesRegex(ValueError, 'macro-selection'):
            ui['check_captures'](self.fresh)

    def test_blank_screen_cannot_pass(self):
        Image.new('RGB', (1400, 880)).save(self.fresh/'macro.png')
        check = ui['check_captures']
        with patch.dict(check.__globals__, {'REQUIRED': {'macro'}}):
            with self.assertRaisesRegex(ValueError, 'Blank'):
                check(self.fresh)

    def test_controller_graph_must_change_even_if_the_header_changes(self):
        names = ['xbox', 'ps', 'switch']
        for i, name in enumerate(names):
            screenshot = Image.new('RGB', (1400, 880))
            screenshot.paste((i*100, 80, 30), (192, 42, 450, 86))
            screenshot.paste((0, 80, 30), (550, 300, 800, 500))
            screenshot.save(self.fresh/f'{name}.png')
        check = ui['check_captures']
        with patch.dict(check.__globals__, {'REQUIRED': set(names)}):
            with self.assertRaisesRegex(ValueError, 'controller diagrams'):
                check(self.fresh)
            for i, name in enumerate(names):
                with Image.open(self.fresh/f'{name}.png') as original:
                    changed = original.copy()
                changed.paste((i*100, 80, 30), (550, 300, 800, 500))
                changed.save(self.fresh/f'{name}.png')
            self.assertEqual(set(check(self.fresh)), set(names))

    def test_single_rgb_or_alpha_change_is_reported(self):
        image = Image.new('RGBA', (4, 4), (0, 0, 0, 255))
        for directory in [self.ref, self.fresh]:
            image.save(directory/'macro.png')
        self.assertEqual(self.compare()['exact_matches'], 1)
        for pixel in [(1, 0, 0, 255), (0, 0, 0, 254)]:
            with self.subTest(pixel=pixel):
                image.putpixel((1, 2), pixel)
                image.save(self.fresh/'macro.png')
                result = self.compare()
                self.assertEqual(result['changed_states'], ['macro.png'])
                self.assertEqual(result['exact_matches'], 0)
                self.assertIn('(1, 2, 2, 3)', self.report.read_text(encoding='utf-8-sig'))

    def test_new_captures_must_not_silently_crop_a_resolution_change(self):
        Image.new('RGB', (4, 4)).save(self.ref/'macro.png')
        Image.new('RGB', (5, 4)).save(self.fresh/'macro.png')
        with self.assertRaisesRegex(ValueError, 'resolution'):
            self.compare()

    def test_stale_output_cannot_substitute_for_missing_fresh_capture(self):
        for directory in [self.ref, self.base]:
            Image.new('RGB', (4, 4)).save(directory/'macro.png')
        with self.assertRaises(FileNotFoundError):
            self.compare()

    def test_refuse_comparison_with_itself(self):
        with self.assertRaisesRegex(ValueError, 'must differ'):
            ui['compare'](self.ref, self.ref, self.report)


if __name__ == '__main__':
    unittest.main()
