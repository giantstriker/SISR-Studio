"""Windows feedback diagnostic for Studio's USB/IP outputs. No Steam API or input events.

Run python relay/test-rumble.py --mode dualshock4 for a Studio-owned output.
For an isolated test, build relay/build-engine.ps1 -StageOnly -BuildRumbleProbe
and run python relay/test-rumble.py --probe with Studio's output turned off.
Only the probe creates virtual controllers. Both modes send two short rumble
requests exclusively to a verified USB/IP endpoint. A running Studio may
forward those requests to its paired physical controller.
"""
import argparse
import ctypes as ct
import re
import subprocess
import time
from pathlib import Path

DWORD, ref = ct.c_uint32, ct.byref
cm, hid = ct.windll.cfgmgr32, ct.windll.hid
kernel = ct.WinDLL("kernel32", use_last_error=True)
kernel.CreateFileW.restype = ct.c_void_p
xinput = ct.windll.xinput1_4
MODELS = {
    "ns2pro": "VID_057E&PID_2069",
    "dualshock4": "VID_054C&PID_09CC",
    "xbox360": "VID_045E&PID_028E",
}
PULSES = [(102, 51), (0, 0), (35, 157), (0, 0)]


def interfaces():
    guid = ct.create_string_buffer(16)
    hid.HidD_GetHidGuid(guid)
    size = DWORD()
    for _ in range(3):
        if cm.CM_Get_Device_Interface_List_SizeW(ref(size), guid, None, 0):
            continue
        if not 0 < size.value <= 4_000_000:
            break
        buf = ct.create_unicode_buffer(size.value)
        if not cm.CM_Get_Device_Interface_ListW(guid, None, buf, size.value, 0):
            return {p for p in buf[:].split("\0") if p}
    raise RuntimeError("Could not enumerate HID interfaces")


def is_usbip(path):
    parts = path[4:].upper().split("#")
    if len(parts) != 4 or parts[0] != "HID":
        return False
    node, buf = DWORD(), ct.create_unicode_buffer(4096)
    if cm.CM_Locate_DevNodeW(ref(node), "\\".join(parts[:3]), 0):
        return False
    for _ in range(24):
        if cm.CM_Get_Parent(ref(node), node.value, 0):
            break
        if cm.CM_Get_Device_IDW(node.value, buf, len(buf), 0):
            break
        if buf.value.upper().startswith("ROOT\\USB\\"):
            size = DWORD(ct.sizeof(buf))
            if cm.CM_Get_DevNode_Registry_PropertyW(node.value, 2, None, buf, ref(size), 0):
                return False
            return r"ROOT\USBIP_WIN2\UDE" in buf[:size.value // 2].upper().split("\0")
    return False


def endpoints(mode):
    return {p for p in interfaces() if MODELS[mode] in p.upper() and is_usbip(p)}


def xbox_slots():
    # XInputGetCapabilitiesEx (ordinal 108) reports the device VID/PID.
    class Capabilities(ct.Structure):
        _fields_ = [("base", ct.c_ubyte * 20), ("vid", ct.c_uint16),
                    ("pid", ct.c_uint16), ("rest", ct.c_ubyte * 32)]

    slots = set()
    for index in range(4):
        cap = Capabilities()
        if not xinput[108](1, index, 0, ref(cap)) and (cap.vid, cap.pid) == (0x045E, 0x028E):
            slots.add(index)
    return slots


def report(mode, strong, weak, seq):
    if mode == "dualshock4":
        return bytes([5, 1, 0, 0, weak, strong]) + bytes(26)
    # SDL Switch 2 Pro, one five-byte HD rumble sample per side.
    lo, hi = strong * 29000 // 255, weak * 29000 // 255
    side = bytes([0x50 | seq, 0x87, ((hi >> 4) & 252) | 1, (hi >> 12) | 0x20,
                  (lo & 192) | 0x11, lo >> 8]) + bytes(10)
    return bytes([2]) + side + side + bytes(31)


def transmit(mode, path, slot, strong, weak, seq):
    if endpoints(mode) != {path}:
        raise RuntimeError("USB/IP output changed")
    if mode == "xbox360":
        if xbox_slots() != {slot} or any(
            MODELS[mode] in p.upper() and p != path for p in interfaces()
        ):
            raise RuntimeError("Missing or ambiguous Xbox 360 device")
        state = (ct.c_uint16 * 2)(strong * 257, weak * 257)
        rc = xinput.XInputSetState(slot, ref(state))
        if rc:
            raise ct.WinError(rc)
    else:
        packet = report(mode, strong, weak, seq)
        handle = kernel.CreateFileW(path, 0x40000000, 3, None, 3, 0, None)
        if handle == ct.c_void_p(-1).value:
            raise ct.WinError(ct.get_last_error())
        try:
            n = DWORD()
            if not kernel.WriteFile(ct.c_void_p(handle), packet, len(packet), ref(n), None):
                raise ct.WinError(ct.get_last_error())
            if n.value != len(packet):
                raise RuntimeError("Short HID output write")
        finally:
            kernel.CloseHandle(ct.c_void_p(handle))
    print(f"tx mode={mode} strong={strong} weak={weak}", flush=True)


def send(mode):
    for _ in range(50):
        paths = endpoints(mode)
        if len(paths) == 1:
            break
        time.sleep(0.1)
    if len(paths) != 1:
        raise RuntimeError(f"{mode}: found {len(paths)} qualifying USB/IP gamepads")
    path = next(iter(paths))
    time.sleep(0.6)
    slot = None
    if mode == "xbox360":
        slots = xbox_slots()
        if len(slots) != 1:
            raise RuntimeError("Cannot uniquely identify Xbox slot")
        slot = next(iter(slots))
    print(f"verified mode={mode} model={MODELS[mode]} USB/IP slot={slot}", flush=True)
    for seq, (strong, weak) in enumerate(PULSES[::2], 1):
        try:
            transmit(mode, path, slot, strong, weak, 2 * seq - 1)
            time.sleep(0.28)
        finally:
            transmit(mode, path, slot, 0, 0, 2 * seq)
        time.sleep(0.28)


def probe():
    runner = Path(__file__).resolve().parents[1] / ".build/rust-ui/go/studio-rumble-probe.exe"
    if any(endpoints(mode) for mode in MODELS) or xbox_slots():
        raise RuntimeError("Turn off Studio output and other matching Xbox controllers first")
    events = {mode: [] for mode in MODELS}
    serial = 0
    errors = []
    with subprocess.Popen([str(runner), "-attach"], stdout=subprocess.PIPE, text=True,
                          encoding="utf8", creationflags=subprocess.CREATE_NO_WINDOW) as app:
        for line in app.stdout:
            print(line, end="", flush=True)
            begin = re.match(r"mode=(\w+) begin ", line)
            if begin:
                try:
                    send(begin.group(1))
                except Exception as exc:
                    # Keep draining stdout until the runner has removed all devices.
                    errors.append(str(exc))
            event = re.match(r"mode=(\w+) event=(\d+) strong=(\d+) weak=(\d+)", line)
            if event:
                mode, current, strong, weak = event.groups()
                if int(current) <= serial:
                    errors.append("Non-monotonic sequence")
                serial = int(current)
                events[mode].append((int(strong), int(weak)))
    time.sleep(1)
    for mode, received in events.items():
        if endpoints(mode):
            errors.append(f"{mode} still attached")
        progress = 0
        for sample in received:
            if progress < len(PULSES) and sample == PULSES[progress]:
                progress += 1
        if progress != len(PULSES):
            errors.append(f"{mode} incomplete response")
    if app.returncode or xbox_slots():
        errors.append("Runner failed or Xbox device still present")
    if errors:
        raise RuntimeError(", ".join(errors))
    print("PASS all three modes, ordered motor events and USB/IP teardown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--mode", choices=list(MODELS), help="send to existing Studio virtual pad")
    action.add_argument("--probe", action="store_true", help="temporarily attach three test pads")
    args = parser.parse_args()
    if args.probe:
        probe()
    else:
        send(args.mode)
