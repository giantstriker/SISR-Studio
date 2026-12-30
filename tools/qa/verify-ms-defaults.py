"""Check restore/cancel/reset persistence inside fresh, offline copies of the Windows ZIP."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CHECKS = runpy.run_path(str(HERE / "verify-release.py"))


def validate(folder, lang, output, idle_toggle=False):
    output.mkdir()
    exe = (folder / "SISR Studio.exe").rename(folder / "Steam Input Studio Rust.exe")
    fixture = folder / "controller-test.vdf"
    shutil.copyfile(ROOT / "examples/controller-test.vdf", fixture)
    data = folder / "Data"
    data.mkdir(exist_ok=True)
    shared = data / "ms_gyro.json"
    shared.write_text(json.dumps({
        "enabled": True, "sensitivity": 5.0, "vertical_ratio": 1.31,
        "auto_calibrate": True, "smoothing": 2, "fast_multiplier": 1.6,
    }), encoding="utf-8")
    prefs = data / "settings.json"
    prefs.write_text(json.dumps({"RelayMotionMode": "ms_aim", "MsGyroCurve": True}))
    protected = {p: p.read_bytes() for p in (fixture, shared, prefs)}
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("SISR_QA_", "DOTNET_", "COREHOST_", "COMPLUS_"))}
    env["PATH"] = os.pathsep.join(str(Path(env["SYSTEMROOT"]) / x) for x in ["System32", ""])
    scratch = folder / "scratch"
    scratch.mkdir()
    env.update(SISR_QA_LANGUAGE=lang, SISR_QA_HINTS="1", SISR_QA_READ_USBIP="0", SISR_QA_MS_RESET=str(folder),
               TEMP=str(scratch), TMP=str(scratch))
    if idle_toggle:
        env["SISR_QA_IDLE_TOGGLE"] = "1"
    if lang == "en-US":
        env["SISR_QA_STRINGS"] = "1"
    start = subprocess.STARTUPINFO()
    start.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    start.wShowWindow = subprocess.SW_HIDE
    result = {"language": lang, "exe": sha256(exe.read_bytes()).hexdigest()}
    for phase in ("click", "reload"):
        dst = output / phase
        dst.mkdir()
        run = subprocess.run([exe, "--smoke", fixture], cwd=folder, env=env, timeout=240,
                             creationflags=subprocess.CREATE_NO_WINDOW, startupinfo=start,
                             capture_output=True)
        panic = folder / "native-panic.log"
        if panic.exists():
            raise RuntimeError(panic.read_text(encoding="utf-8")[-1200:])
        run.check_returncode()
        hints = folder / "qa-hints.log"
        result[phase + "_hint_controls"] = CHECKS["check_ui_hints"](hints, (
            "msbtn:close_calib", "msbtn:reset_defaults", "msbtn:confirm_defaults"))
        shutil.move(str(hints), str(dst / "qa-hints.log"))
        if idle_toggle:
            expected = json.loads(protected[prefs])
            expected["IdleGyroCalibration"] = phase == "click"
            assert json.loads(prefs.read_bytes()) == expected
            assert all(p.read_bytes() == old for p, old in protected.items() if p != prefs)
        else:
            assert all(p.read_bytes() == original for p, original in protected.items())
        sidecar, = (data / "ms_profiles").glob("*.json")
        saved = sidecar.read_bytes()
        if phase == "click":
            result["sha256"] = sha256(saved).hexdigest()
            (output / "profile.json").write_bytes(saved)
        assert sha256(saved).hexdigest() == result["sha256"]
        cfg = json.loads(saved)["default"]
        assert cfg["sensitivity"] == cfg["vertical_ratio"] == cfg["fast_multiplier"] == 1
        assert cfg["hold_angles"] == [0, 0, 0]
        assert all(not cfg[k] for k in (
            "invert_x", "invert_y", "smoothing", "smoothing_ms", "space", "curve",
            "roll_contribution", "auto_calibrate", "stability_enabled", "noise_threshold",
            "cutoff_dps", "angle_snap", "brake_strength"))
        assert all(pt[1] == 1 for pt in cfg["custom_points"] + cfg["bezier_points"])
        if lang == "en-US":
            labels = json.loads((folder / "qa-ui-strings.json").read_bytes())
            texts = dict(row.split("\t", 1) for row in labels)
            assert texts["恢复默认设置"] == "Restore defaults"
            assert texts["确认恢复"] == "Restore"
            missing = [k for k, v in texts.items() if re.search("[一-龥]", v)]
            assert not missing, missing[:15]
            result[phase + "_translations"] = len(texts)
        screens = [f"{title}-{mode}" for mode in (1, 2, 3, 5) for title in ("curve", "confirm")]
        screens.extend(f"zero-{stage}" for stage in (
            "quick", "wait", "shake", "done", "ready", "scope", "cleared"))
        if idle_toggle:
            screens.append("zero-toggle")
        if phase == "click":
            screens.extend(("restored", "unity-curve"))
        for name in screens:
            img = folder / (name + ".png")
            assert img.stat().st_size > 18000
            shutil.copyfile(img, dst / img.name)
            img.unlink()
        result[phase] = len(screens)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--idle-toggle", action="store_true",
                        help="Also enable idle calibration, reload and disable it in the disposable copy")
    args = parser.parse_args()
    release = args.release.resolve()
    artifact = CHECKS["check_portable"](release)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    result = {"zip_sha256": artifact["sha256"]}
    for lang in ("zh-CN", "en-US"):
        with tempfile.TemporaryDirectory(prefix="sisr-curve-qa-") as temp:
            folder = Path(temp).resolve()
            with zipfile.ZipFile(release / artifact["zip"]) as archive:
                CHECKS["check_members"](archive.namelist())
                for name, entry in artifact["files"].items():
                    assert sha256(archive.read(name)).hexdigest() == entry["sha256"]
                archive.extractall(folder)
            result[lang] = validate(folder, lang, output / lang, args.idle_toggle)
    assert result["zh-CN"]["sha256"] == result["en-US"]["sha256"]
    result["status"] = "passed"
    (output / "ms-defaults.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(result)


if __name__ == "__main__":
    main()
