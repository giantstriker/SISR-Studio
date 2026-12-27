"""Run only the explicitly selected Rust motion replay with the QA worker."""
from pathlib import Path
import runpy
import shutil
import sys
import tempfile


def main():
    suite = runpy.run_path(str(Path(__file__).resolve().parents[1] / "test-offline.py"))
    worker = Path(sys.argv[1]).resolve(strict=True)
    log = Path(sys.argv[2]).resolve(strict=True) if len(sys.argv) > 2 else None
    # Use the exact test executable emitted by a successful release build.
    with tempfile.TemporaryDirectory(dir=suite["BUILD"] / "buildtemp") as folder:
        out = Path(folder)
        suite["copy_test_program"](out, log, False)
        # Force crate::root() to use an empty, private settings tree.
        (out / "Engine").mkdir()
        shutil.copyfile(worker, out / "relay-worker.test.exe")
        response = suite["run"](
            out / "motion.log", out / "studio-tests.exe",
            "--ignored", "--exact", "hid::winusb::relay_replay::replay_from_normalized_frame",
            "--nocapture", "--test-threads=1", cwd=out, limit=960,
        )
        suite["count"](r"test result: ok\. (1) passed; 0 failed;", response)


if __name__ == "__main__":
    main()
