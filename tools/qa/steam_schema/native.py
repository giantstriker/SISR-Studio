"""Read only the Steam Input vocabulary bundled with a LOCAL client.

The exporter never loads the DLL. Only the fixed non-executable data tables
named below are read. Text order alone does not encode setting numbers.
"""

import csv
import json
import re
import struct


class Metadata:
    def __init__(self, path):
        self.data = path.read_bytes()
        b = self.data

        def word(offset, fmt):
            return struct.unpack_from("<" + fmt, b, offset)[0]

        pe = word(60, 'I')
        if b[:2] != b'MZ' or b[pe : pe + 4] != b'PE\0\0':
            raise ValueError("Client metadata format changed")
        opt = pe + 24
        self.width = {0x20B: 8, 0x10B: 4}[word(opt, "H")]
        self.start = word(opt + 24, 'Q') if self.width == 8 else word(opt + 28, 'I')
        self.sections = []
        off = opt + word(pe + 20, 'H')
        for n in range(word(pe + 6, 'H')):
            pos = off + 40 * n
            if word(pos + 36, 'I') & 0x20000000:
                continue
            begin, length = word(pos + 20, 'I'), word(pos + 16, 'I')
            if begin and length and begin + length <= len(b):
                self.sections.append((begin, begin + length, self.start + word(pos + 12, 'I') - begin))

    def pos_for_name(self, name):
        token = b'\0' + name.encode('ascii') + b'\0'
        for lo, hi, delta in self.sections:
            cursor = lo
            while True:
                matched = self.data.find(token, cursor, hi)
                if matched < 0:
                    break
                cursor = matched + 1
                addr = (cursor + delta).to_bytes(self.width, 'little')
                for left, right, _ in self.sections:
                    p = left
                    while True:
                        index = self.data.find(addr, p, right)
                        if index < 0:
                            break
                        yield index
                        p = index + 1

    def entry(self, p, allow_upper=False):
        w = self.width
        if p < w or p + w > len(self.data):
            return None
        ident = int.from_bytes(self.data[p - w : p - w + 4], 'little')
        if ident > 65535 or not any(lo <= p - w and p + w <= hi for lo, hi, _ in self.sections):
            return None
        addr = int.from_bytes(self.data[p : p + w], 'little')
        for lo, hi, delta in self.sections:
            i = addr - delta
            if lo <= i < hi:
                match = re.match(
                    rb'([a-z0-9][a-z_0-9]{0,80})\x00',
                    self.data[i : min(i + 82, hi)],
                    re.IGNORECASE if allow_upper else 0,
                )
                if match:
                    return ident, match[1].decode('ascii')
        return None

    def table(
        self,
        name,
        check,
        *,
        next_table=False,
        prefix='',
        aliases=None,
        allow_upper=False,
        stop_on=None,
        anchor=0,
    ):
        stride = 2 * self.width
        for offset in self.pos_for_name(name):
            offset -= anchor * stride

            def item(i, base=offset):
                return self.entry(base + i * stride, allow_upper)

            if not all(item(i) == expected for i, expected in check.items()):
                continue
            rows = {}
            for n in range(512):
                hit = item(n)
                if (
                    not hit
                    or hit == stop_on
                    or (hit[0] == 0 and n and next_table)
                    or not hit[1].startswith(prefix)
                ):
                    break
                if hit[0] in rows:
                    if aliases is not None:
                        aliases.setdefault(hit[0], []).append(hit[1])
                        continue
                    if next_table:
                        raise ValueError("Ambiguous Steam Input metadata table " + name)
                    break
                rows[hit[0]] = hit[1]
            return rows
        raise ValueError("Steam Input table not recognized: " + name)


def vocabulary(path):
    d = Metadata(path)
    tables = {}
    for kind, word, one, two in [
        ('settings', 'left_trackpad_mode', 'right_trackpad_mode', 'trackpad_trigger_data'),
        ('modes', 'none', 'dpad', 'buttons'),
        ('sources', 'none', 'left_trackpad', 'right_trackpad'),
        ('activators', 'none', 'full_press', 'soft_press'),
        ('bindings', 'none', 'key', 'mouse'),
        ('inputs', 'none', 'dpad_north', 'dpad_northwest'),
    ]:
        second = 8 if kind == 'inputs' else 2
        table = d.table(
            word,
            {0: (0, word), 1: (1, one), 2: (second, two)},
            next_table=True,
            aliases=tables.setdefault('input_aliases', {}) if kind == 'inputs' else None,
        )
        tables[kind] = table
    tables['devices'] = d.table(
        'controller_steamcontroller_unknown',
        {0: (1, 'controller_steamcontroller_unknown'), 4: (31, 'controller_xbox360')},
        prefix='controller_',
    )
    tables["keyboard_aliases"] = {}
    tables["keyboard"] = d.table(
        "ESCAPE",
        {0: (4, "A"), 1: (5, "B"), 2: (6, "C"), 22: (26, "W")},
        anchor=38,
        allow_upper=True,
        next_table=True,
        aliases=tables["keyboard_aliases"],
    )
    tables["mouse"] = d.table(
        "LEFT",
        {0: (0, "LEFT"), 1: (1, "RIGHT"), 2: (2, "MIDDLE")},
        allow_upper=True,
        stop_on=(1, "TRIGGER_LEFT"),
    )
    tables["gamepad"] = d.table(
        "TRIGGER_LEFT",
        {0: (1, "TRIGGER_LEFT"), 1: (2, "TRIGGER_RIGHT"), 2: (3, "A")},
        allow_upper=True,
        next_table=True,
    )
    tables["action"] = d.table(
        "CHANGE_PRESET",
        {0: (0, "CHANGE_PRESET"), 1: (1, "SHOW_KEYBOARD"), 2: (2, "SCREENSHOT")},
        allow_upper=True,
        next_table=True,
    )
    for kind, key in [
        ('keyboard', 'NEXT_TRACK'),
        ('mouse', 'SCROLL_UP'),
        ('gamepad', 'LSTICK_UP'),
        ('action', 'controller_poweroff'),
        ('settings', 'delay_start'),
        ('settings', 'gyro_to_joystick_out_min'),
        ('inputs', 'button_a'),
        ('modes', 'gyro_to_mouse'),
        ('activators', 'chord'),
        ('devices', 'controller_ps4'),
        ('sources', 'right_joystick'),
    ]:
        if key not in tables[kind].values():
            raise ValueError(f'Incomplete {kind} table')
    return tables


def read_tables(steam):
    names = [
        steam / name for name in ('steamclient64.dll', 'steamclient.dll') if (steam / name).is_file()
    ]
    if not names:
        raise ValueError("Provide a local Steam installation with Input metadata")
    copies = [vocabulary(path) for path in names]
    if any(x != copies[0] for x in copies):
        raise ValueError("32/64-bit Steam vocabulary mismatch. Keep versions separate.")
    return copies[0], [p.name for p in names]


HEADER = ['source_id', 'mode_id', 'setting_id', 'int_min', 'int_max', 'int_default']
COLUMNS = ['type', 'style', 'source', 'mode', 'activation', 'setting', 'min', 'max', 'default']


def read_cache(path, version):
    data = json.loads(path.read_text('utf-8-sig'))
    if data['columns'] != COLUMNS or data['version'] != version:
        raise ValueError('Use one version per native parameter catalog')
    rows = set()
    for row in data['rows']:
        if len(row) != 9 or not all(type(v) is int and -(2**31) <= v < 2**31 for v in row):
            raise ValueError('Unexpected native schema. Only numeric metadata is allowed.')
        if min(row[2], row[3], row[5]) < 0 or row[4] < -1:
            raise ValueError('Invalid source or mode')
        rows.add(tuple(row))
    return rows


def read_legacy(path):
    with path.open(encoding='utf-8-sig', newline='') as file:
        rows = csv.reader(file)
        if next(rows, None) != HEADER:
            raise ValueError('Expected the six-column Steam Input catalog')
        out = set()
        for values in rows:
            if len(values) != 6 or any(not re.fullmatch(r'-?\d{1,10}', v) for v in values):
                raise ValueError('Only numeric schema metadata is allowed')
            s, m, k, lo, hi, default = map(int, values)
            if min(s, m, k) < 0 or any(not -(2**31) <= int(x) < 2**31 for x in values):
                raise ValueError('Unexpected native CSV value')
            out.add((s, m, k, lo, hi, default))
        return out


def observations(rows, csv_paths):
    rows = set(rows)
    previous = {(s, m, k, l, h, d) for _, _, s, m, a, k, l, h, d in rows if a == -1}
    archived = set()
    for path in csv_paths:
        archived |= read_legacy(path)
    # Unversioned rows are evidence of observation only. Never silently assign
    # the current device/build to a historical file.
    for s, m, k, lo, hi, d in archived - previous:
        rows.add((-1, -1, s, m, -1, k, lo, hi, d))
    return sorted(rows), {
        'archive_rows': len(archived),
        'matched': len(previous & archived),
        'archive_only': len(archived - previous),
        'current_only': len(previous - archived),
    }
