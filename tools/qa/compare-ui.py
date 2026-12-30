"""Compare fresh Studio captures with current or legacy WPF references."""
import argparse
import csv
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

QA = Path(__file__).resolve().parents[2] / 'verification'

# These states are emitted by src/smoke.rs with --check-backup-ui, even when
# no physical pad is attached. access-list and access-confirm are conditional.
REQUIRED = set("""
backup-delete-confirm backup-live-menu backup-panes backup-sections backup-snapshot-menu
backup binding-settings cursor-rules gamepad-access
group-dpad group-four_buttons group-joystick_move group-single_button group-switches group-trigger
gyro-deflection gyro-direction gyro-mouse gyro-picker-settings gyro-picker gyro-region gyro-view
layout-delete-menu layout-files macro-combo macro-delay macro-selection macro new-layout
picker-actionset picker-camera picker-keyboard picker-mouse picker-numpad picker-pad picker-system
quick-mouse-panel quick-stick-behaviors quick-stick-click quick-touch-behaviors quick-touch-panel
quick-touch-radial running-games set-list set-menu set-name set-row-menu set-switch settings setup
stick-mouse-inline switch-error touch-inline touch-click touch-contact touch-dual
trigger-chord trigger-Double_Press trigger-Full_Press trigger-Long_Press trigger-release trigger-Start_Press
""".split())
REQUIRED.update(pad + suffix for pad in ('ps', 'switch', 'xbox')
                for suffix in ('', '-quick', '-palette-0', '-palette-1', '-palette-2'))


# Older full-screen references predate the scrollable mapping sidebar.
# Keep them usable as a comparison input but require the current filenames
# from a freshly built application.
OLD_VIEWS = {'stick-mouse-advanced': 'stick-mouse-inline', 'touch-advanced': 'touch-inline'}


def check_captures(folder):
    images = {p.stem: p for p in folder.glob('*.png')}
    missing = REQUIRED - images.keys()
    if missing:
        raise ValueError(f'Missing smoke states: {sorted(missing)}')
    for name, path in images.items():
        if name.startswith('editor-'):
            raise ValueError(f'Obsolete editor state: {name}')
        with Image.open(path) as image:
            if image.format != 'PNG' or image.size != (1400, 880):
                raise ValueError(f'Invalid capture {name}: {image.format}, {image.size}')
            rgba = image.convert('RGBA').getextrema()
            if not rgba[3][1] or all(lo == hi for lo, hi in rgba[:3]):
                raise ValueError(f'Blank capture: {name}')
    # A live WinUSB session used to block the smoke preview: all 15
    # screenshots still existed but every family showed the same PS pad.
    # Ignore the top bar, notices and palette when comparing diagrams.
    for suffix in ('', '-quick', '-palette-0', '-palette-1', '-palette-2'):
        diagrams = {}
        for pad in ('xbox', 'ps', 'switch'):
            name = pad + suffix
            if name not in images:
                continue  # subset checks; full runs already require all 15
            with Image.open(images[name]) as shot:
                diagram = shot.crop((370, 245, 980, 600)).convert('RGB')
            for previous, other in diagrams.items():
                delta = ImageChops.difference(diagram, other).convert('L')
                if sum(delta.histogram()[8:]) < 500:
                    raise ValueError(f'Indistinguishable controller diagrams: {previous}, {name}')
            diagrams[name] = diagram
    return images


def regions(ref, actual, name, legacy):
    width, height = ref.size
    if ref.size == actual.size:
        return ref, actual, (0, 0, width, height)
    if not legacy:
        raise ValueError(f'Unexpected resolution change for {name}: {ref.size} vs {actual.size}')
    # Legacy WPF references include individual dialogs and right-hand panels.
    if name.startswith('group-') or name == 'binding-settings':
        x, y = actual.width - width, 97
        height = min(height, actual.height - 126)
        ref = ref.crop((0, 0, width, height))
    elif name in ('set-list', 'set-menu'):
        x, y = 524, 85
    elif name == 'set-switch':
        x, y = 980, 523
    else:
        x, y = (actual.width-width)//2, (actual.height-height)//2
    rect = (x, y, x+width, y+height)
    if min(x, y) < 0 or height <= 0 or rect[2] > actual.width or rect[3] > actual.height:
        raise ValueError(f'Invalid legacy crop for {name}: {rect} in {actual.size}')
    return ref, actual.crop(rect), rect


def compare(reference, rendered, report):
    if reference.resolve() == rendered.resolve():
        raise ValueError('Reference and rendered directories must differ')
    refs = {p.stem: p for p in reference.glob('*.png') if not p.stem.startswith('editor-')}
    for previous, current in OLD_VIEWS.items():
        if previous in refs:
            refs.setdefault(current, refs.pop(previous))
    legacy = len(refs) == 46 and not all(_full_view(p) for p in refs.values())
    if not legacy and REQUIRED - refs.keys():
        raise ValueError(f'Incomplete reference set: {sorted(REQUIRED - refs.keys())}')
    if legacy and not refs.keys() <= REQUIRED | {'access-list', 'access-confirm'}:
        raise ValueError(f'Unknown legacy states: {sorted(refs.keys() - REQUIRED)}')
    rows, changed = [], []
    for name, ref in sorted(refs.items()):
        path = rendered / f'{name}.png'
        with Image.open(ref) as a, Image.open(path) as b:
            raw = [a.size, b.size]
            mode = 'RGB' if legacy else 'RGBA'
            a, b, rect = regions(a.convert(mode), b.convert(mode), name, legacy)
            delta = ImageChops.difference(a, b)
            # Image.getbbox for RGBA may consider only alpha. Include all channels.
            bounds = [band.getbbox() for band in delta.split()]
            bounds = [box for box in bounds if box]
            if bounds:
                changed.append(ref.name)
                box = (min(b[0] for b in bounds), min(b[1] for b in bounds),
                       max(b[2] for b in bounds), max(b[3] for b in bounds))
            else:
                box = None
            rgb = delta.convert('RGB')
            hist = rgb.convert('L').histogram()
            rows.append([path.name, a.size, b.size, round(sum(ImageStat.Stat(rgb).mean)/3, 5),
                         round(sum(hist[21:])*100/sum(hist), 5), *raw, rect, not bounds, box])
    report.parent.mkdir(exist_ok=True, parents=True)
    with report.open('w', newline='', encoding='utf-8-sig') as f:
        writer = csv.writer(f)
        writer.writerow(['page', 'reference_region', 'rust_region', 'mean_absolute_channel_error_0_255',
                         'pixels_luma_delta_above_20_percent', 'reference_raw', 'rust_raw',
                         'rust_crop_xyxy', 'equal_pixels', 'changed_region_xyxy'])
        writer.writerows(rows)
    return {'reference_states': len(rows), 'exact_matches': len(rows)-len(changed),
            'changed_states': changed, 'legacy_regions': legacy,
            'ui_comparison': 'differences' if changed else 'exact'}


def _full_view(path):
    with Image.open(path) as image:
        return image.size == (1400, 880)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, default=QA/'reference')
    parser.add_argument('--rendered', type=Path, default=QA/'rendered')
    parser.add_argument('--report', type=Path, default=QA/'rust'/'UI.csv')
    parser.add_argument('--review-differences', action='store_true',
                        help='Report pixel differences for manual review instead of failing on them')
    args = parser.parse_args()
    result = compare(args.reference, args.rendered, args.report)
    print(result)
    if result['changed_states'] and not args.review_differences:
        raise SystemExit(f'UI changed. Review {args.report}')


if __name__ == '__main__':
    main()
