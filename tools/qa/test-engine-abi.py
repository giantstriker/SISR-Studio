"""Exercise the pinned, packaged Go DLL without opening a relay or a device."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import ctypes as c
import faulthandler
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import sys
from threading import Barrier

ROOT = Path(__file__).resolve().parents[2]
ENGINE = ROOT / 'dist/SISR-Studio-Portable/Engine'
MODELS = [b'xbox360', b'dualshock4', b'ns2pro', b'dualsense', b'dualsenseedge', b'ns1pro']
WORKERS = 8
ITERATIONS = 128


def load():
    source = (ROOT/'src/engine.rs').read_text(encoding='utf-8')
    pins = dict(re.findall(r'const (CORE|SDL): &str = "([A-F0-9]{64})"', source))
    for name, pin in [('SDL3.dll', 'SDL'), ('sisrcore.dll', 'CORE')]:
        if sha256((ENGINE/name).read_bytes()).hexdigest().upper() != pins[pin]:
            raise RuntimeError(f'Missing or mismatched packaged {name}')
    # Load only from the pinned package directory and Windows System32.
    sdl = c.CDLL(str(ENGINE/'SDL3.dll'), winmode=0x100 | 0x800)
    core = c.CDLL(str(ENGINE/'sisrcore.dll'), winmode=0x100 | 0x800)
    signatures = {
        'SisrRunWithSourceCheck': (c.c_int, [c.c_char_p, c.c_void_p]),
        'SisrStop': (None, []),
        'SisrOutputActive': (c.c_int, []),
        'SisrOutputStage': (c.c_int, []),
        'SisrSwitchOutput': (c.c_int, [c.c_char_p]),
        'SisrSnapshot': (c.c_int, [c.c_void_p, c.c_int]),
        'StudioEffects': (c.c_int, [c.c_void_p, c.c_int]),
        'StudioBridgePaddles': (c.c_int, [c.c_uint64, c.c_uint8]),
        'StudioReadOutput': (c.c_int, [c.c_void_p, c.c_int, c.c_uint64]),
        'StudioRumble': (c.c_uint64, []),
    }
    for name, (result, args) in signatures.items():
        symbol = getattr(core, name)
        symbol.argtypes, symbol.restype = args, result
    return sdl, core, pins['CORE']


def handle_count():
    kernel = c.WinDLL('kernel32', use_last_error=True)
    kernel.GetCurrentProcess.restype = c.c_void_p
    kernel.GetProcessHandleCount.argtypes = [c.c_void_p, c.POINTER(c.c_ulong)]
    value = c.c_ulong()
    if not kernel.GetProcessHandleCount(kernel.GetCurrentProcess(), c.byref(value)):
        raise c.WinError(c.get_last_error())
    return value.value


def exercise(core, gate, worker):
    prefix = b'\xa5' * 8
    full = prefix * 195
    ready = prefix + bytes(32) + full[40:]
    buf = c.create_string_buffer(len(full))
    middle = c.byref(buf, len(prefix))
    capacities = (-1, 0, 1, 16, 31, 32, 33, 64)
    gate.wait(timeout=60)
    for i in range(ITERATIONS):
        cap = capacities[(i + worker) % len(capacities)]
        buf.raw = full
        bound = (-1, 0, 23, 24, 1535, 1536, 1537, 1544)[(i + worker) % 8]
        assert core.StudioBridgePaddles((worker << 32) | i, i & 15) == 0
        assert core.StudioReadOutput(middle, bound, (worker << 32) | i) == 0 and buf.raw == full
        assert core.SisrSnapshot(middle, cap) == 0 and buf.raw == full
        assert core.StudioEffects(middle, cap) == 0
        assert buf.raw == (ready if cap >= 32 else full)
        assert core.SisrSwitchOutput(MODELS[(i+worker) % len(MODELS)]) == -4
        assert core.SisrOutputActive() == 0 and core.SisrOutputStage() == 0
        assert core.StudioRumble() == 0
        core.SisrStop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rounds', default=20, type=int)
    args = parser.parse_args()
    if os.name != 'nt' or c.sizeof(c.c_void_p) != 8 or not __debug__ or args.rounds < 1:
        parser.error('Use 64-bit Windows Python without -O and a positive round count')
    # This is a disposable test process. Fail with thread stacks even if a
    # native call cannot return to Python or the worker pool cannot shut down.
    faulthandler.dump_traceback_later(180, exit=True)
    sdl, core, digest = load()
    # A missing verifier must fail before parsing or opening any session.
    assert core.SisrRunWithSourceCheck(None, None) == 2
    assert core.SisrRunWithSourceCheck(b'[]', None) == 2
    for name in (None, b'', b'keyboard', b'mouse', b'unknown'):
        assert core.SisrSwitchOutput(name) == -1
    assert core.SisrSnapshot(None, 0) == 0
    assert core.StudioEffects(None, 32) == 0
    assert core.StudioBridgePaddles(0, 0) == core.StudioBridgePaddles(1, 255) == 0
    assert core.StudioReadOutput(None, 1536, 0) == 0
    handles = []
    with ThreadPoolExecutor(max_workers=WORKERS) as pool:
        for index in range(args.rounds + 1):  # one warm-up batch
            faulthandler.dump_traceback_later(180, exit=True)
            gate = Barrier(WORKERS)
            tasks = [pool.submit(exercise, core, gate, i) for i in range(WORKERS)]
            for task in tasks:
                task.result()
            handles.append(handle_count())
            print(f'Batch {index}/{args.rounds} finished, handles {handles[-1]}', file=sys.stderr, flush=True)
    faulthandler.cancel_dump_traceback_later()
    print(json.dumps({'status': 'passed', 'engine_sha256': digest,
                      'rounds': args.rounds, 'workers': WORKERS,
                      'checked_iterations': args.rounds * WORKERS * ITERATIONS,
                      'handle_counts_after_warmup_and_each_round': handles,
                      'relay_started': False}))


if __name__ == '__main__':
    main()
