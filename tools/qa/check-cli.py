"""Read-only CLI integration checks. No switch, restore, or simulated input."""
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[2]
cli = root / 'releases/rust/sisr.exe'
def test(*args, code=0, lines=1):
    p = subprocess.run([cli, *args], capture_output=True, timeout=20, encoding='utf8')
    assert p.returncode == code, (args, p.returncode, p.stdout, p.stderr)
    rows = [json.loads(s) for s in p.stdout.splitlines()]
    assert len(rows) == lines and all(r['ok'] == (code == 0) for r in rows), rows
    print(args[0], code, len(rows))

if __name__ == '__main__':
    test('status')
    test('watch', '--seconds', '2', lines=2)
    test('layout', root/'templates/gamepad.vdf')
    test('layout', root/'missing-layout.vdf', code=1)
    test('watch', '--seconds', '0', code=2)
    test('map', '--layout', root/'templates/gamepad.vdf', '--seconds', '3', code=2)
    test('steam-map', '--layout', root/'templates/gamepad.vdf', '--seconds', '3', code=2)
    test('restore', code=2)
    test('unknown', code=2)
