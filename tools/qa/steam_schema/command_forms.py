"""Parameter controls defined in Steam's command dialogs, outside the setting tables.

IDs here are controller actions, never group setting IDs. A dialog default is
metadata, not an instruction to overwrite an absent value in a user's layout.
"""

import re


def parse(text, locales):
    result = {}

    def add(action, field, token, kind, *, bounds=None, choices=None, default=None, unit='', **flags):
        name = 'ControllerBinding_' + token
        item = dict(
            field=field,
            token=name,
            kind=kind,
            bounds=bounds,
            choices=choices,
            dialog_default=default,
            unit=unit,
            **flags,
        )
        for lang, short in [('zh-CN', 'zh'), ('en-US', 'en')]:
            item[short] = locales[lang].get(name, '')
        if '#' + name not in text:
            item['review'] = True
        result.setdefault(action, []).append(item)
        return item

    def slider(action, name, token, unit):
        anchor = '#ControllerBinding_' + token
        start = text.find(anchor + '\x60)')
        body = text[start : start + 320] if start != -1 else ''
        # The order of the controls in the dialog can differ from the order
        # of the arguments in the saved binding.
        values = {
            k: int(float(v))
            for k, v in re.findall(
                r'\b(min|max|resetValue|step):(-?\d+(?:e\d+)?)(?=[,}])', body.split('bottomSeparator')[0]
            )
        }
        if set(values) != {'min', 'max', 'resetValue', 'step'}:
            add(action, name, token, 'integer', review=True)
            return
        add(
            action,
            name,
            token,
            'integer',
            bounds=[values['min'], values['max']],
            default=values['resetValue'],
            unit=unit,
            step=values['step'],
        )

    for key, suffix in [('target', 'Set'), ('display', 'DisplayName'), ('beep', 'Beep')]:
        add(
            0,
            key,
            'ControllerActionModal_ActionSetDialog_' + suffix,
            'set' if key == 'target' else 'toggle',
        )
    for action in (3, 36):
        for axis in ('x', 'y'):
            add(
                action,
                axis,
                'MousePositionModal_' + axis.upper() + 'Position',
                'integer',
                bounds=[-2147483648, 2147483647],
                storage='signed int32',
                default=0,
            )
    add(
        3,
        'restore',
        'MousePositionModal_TeleportSetting',
        'toggle',
        default=True if re.search(r'restore:\w+\?\.restore\?\?!0', text) else None,
    )
    # Raw RGB, brightness and saturation in a VDF can use different units
    # from the client dialog. Do not infer a percentage scale for raw bytes.
    seed = re.search(
        r'\{setting:(\d+),brightness:(\d+),saturation:(\d+),color_r:(\d+),color_g:(\d+),color_b:(\d+)\}',
        text,
    )
    defaults = list(map(int, seed.groups())) if seed else [None] * 6
    add(23, 'setting', 'LightSetting', 'choice', choices=[0, 1, 2], default=defaults[0])
    add(23, 'brightness', 'SetLED_Brightness', 'integer', default=defaults[1], raw_scale_verified=False)
    add(23, 'saturation', 'SetLED_Color', 'integer', default=defaults[2], raw_scale_verified=False)
    for pos, channel in enumerate(('r', 'g', 'b')):
        add(23, 'color_' + channel, 'SetLED_Color', 'integer', bounds=[0, 255], default=defaults[3 + pos])
    player = re.search(r'\?\.player_number\?\?(\d+)\),\w+=\[(.{1,250}?)\],', text)
    add(
        31,
        'player_number',
        'ControllerActionModal_ChangePlayerNumber',
        'choice',
        choices=list(map(int, re.findall(r'data:(\d+),label:', player[2]))) if player else [],
        default=int(player[1]) if player else None,
        review=not player,
    )
    slider(37, 'delay_duration', 'CameraHorizonReset_DelayMS', 'ms')
    slider(37, 'camera_horizon_reset_angle', 'CameraHorizonReset_ResetAngles', '°')
    slider(38, 'spin_by_amount', 'DotsPer360CalibrationSpin_SpinAngle', '°')
    slider(38, 'spin_duration', 'DotsPer360CalibrationSpin_SpinDuration', 'ms')
    allowed = re.search(
        r'\b([\w$]+)=\[((?:\d+,){2,}\d+)\];function [\w$]+\(\w+\)\{[^{}]*\{existingBinding:'
        r'.{0,150}?\bsource_of_direction\?\?(\d+)\).{0,350}?\1\.filter\(',
        text,
    )
    add(
        39,
        'source_of_direction',
        'CameraTurnToFaceDirection_SourceOfDirection',
        'choice',
        choices=list(map(int, allowed[2].split(','))) if allowed else [],
        default=int(allowed[3]) if allowed else None,
        device_dependent=True,
        review=not allowed,
    )
    add(
        39,
        'use_last_direction_if_deadzoned',
        'CameraTurnToFaceDirection_UseLastDirectionIfDeadzoned',
        'toggle',
        default=False if 'use_last_direction_if_deadzoned??!1' in text else None,
    )
    slider(39, 'turn_duration', 'CameraTurnToFaceDirection_TurnDuration', 'ms')
    return result


def valid_variants(key, args):
    """Check payloads, not just the existence of matching action keywords."""
    rows = []
    for tokens in args:
        if all(re.fullmatch(r'-?\d{1,11}', t) for t in tokens):
            rows.append(tuple(map(int, tokens)))
    if key == 0:
        return any(len(t) == 3 and t[0] > 0 and all(x in (0, 1) for x in t[1:]) for t in rows)
    if key == 3:
        return {None, 0, 1} <= {(t[2] if len(t) == 3 else None) for t in rows if len(t) in (2, 3)}
    if key == 36:
        return any(len(t) == 2 for t in rows)
    if key == 23:
        return any(len(t) == 6 and all(0 <= x <= 255 for x in t[:5]) and 0 <= t[5] <= 2 for t in rows)
    if key == 31:
        return set(rows) == {(i,) for i in range(1, 5)}
    if key == 37:
        return any(len(t) == 3 and t[0] == 180 and 0 <= t[1] <= 100 and 45 <= t[2] <= 135 for t in rows)
    if key == 38:
        return any(len(t) == 2 and -360 <= t[0] <= 360 and 0 <= t[1] <= 1000 for t in rows)
    if key == 39:
        return any(
            len(t) == 3 and t[0] in (3, 12, 1, 2, 13, 4) and 0 <= t[1] <= 1000 and t[2] in (0, 1)
            for t in rows
        )
    return bool(args)
