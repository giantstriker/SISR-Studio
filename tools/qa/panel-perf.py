"""Measure opt-in panel QA using a compiled release test EXE on Windows.

cargo test --release --no-run
python tools/qa/panel-perf.py path/to/test.exe results.csv --rounds 1000
Uses a private desktop, local temporary layouts and a spare test hotkey. Counts
through WM_PAINT return, not input polling, monitor scan-out or game FPS.
"""
import argparse
import csv
import json
import math
import os
import re
from pathlib import Path
import statistics
import subprocess
import sys

TEST = "desktop::game_panel::window::tests::perf::panel_submission"


def quantile(values, pct):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered)*pct/100)-1)]


def describe(rows):
    info = {}
    for op in dict.fromkeys(r["op"] for r in rows):
        by_op = [r for r in rows if r["op"] == op]
        warm = by_op[1:]
        wall = [int(r["submit_us"])/1000 for r in warm]
        prep = [int(r["prepare_us"])/1000 for r in warm]
        info[op] = dict(first_ms=int(by_op[0]["submit_us"])/1000,
                        prepare_p95_ms=quantile(prep,95), p50_ms=quantile(wall,50),
                        p95_ms=quantile(wall,95),p99_ms=quantile(wall,99),max_ms=max(wall),
                        tiles=int(warm[-1]["tiles"]))
        # Keep first-use and warm samples separate. Count every menu click,
        # including the first one, so that outliers cannot hide behind a P95.
        if op == "open":
            info[op].update(first_over_200ms=info[op]["first_ms"]>200,
                            reopens=len(wall), reopens_over_80ms=sum(ms>80 for ms in wall))
        elif op in ("files","sets"):
            info[op].update(clicks=len(by_op),
                            clicks_over_30ms=sum(int(r["submit_us"])>30000 for r in by_op))
    frames = [int(r["interval_us"])/1000 for r in rows if r["op"] == "frame" and int(r["interval_us"])]
    if frames:
        info["frame"].update(mean_fps=1000/statistics.mean(frames), interval_p95_ms=quantile(frames,95),
                             interval_p99_ms=quantile(frames,99), gaps_over_25ms=sum(x>25 for x in frames))
    end = [r for r in rows if r["op"] == "close"]
    window = max(1, min(50,len(end)//5))
    for key in ("ws","private","gdi","user"):
        samples = [int(r[key]) for r in end]
        initial = statistics.median(samples[window:2*window])
        tail = statistics.median(samples[-window:])
        info[key] = dict(initial=initial, end=tail, delta=tail-initial,peak=max(int(r[key]) for r in rows))
    return info


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("exe",type=Path)
    ap.add_argument("output",type=Path)
    ap.add_argument("--rounds",default=50,type=int)
    ap.add_argument("--queued",action="store_true",help="Exercise the actual shortcut dispatcher and panel timer")
    ap.add_argument("--maximized",action="store_true",help="Start with a maximized editor and check restoration after each close")
    ap.add_argument("--frames",type=int,default=0,help="Drive 2..5000 stick updates at a target 60 Hz on the first open")
    ap.add_argument("--files",default=500,type=int)
    ap.add_argument("--theme",choices=("steam", "mist", "eclipse"),default="steam")
    ap.add_argument("--size",nargs=2,type=int,default=(1920,1080),metavar=("WIDTH","HEIGHT"),
                    help="Client size of the simulated game, in physical pixels")
    ap.add_argument("--disk",action="store_true",help="Create temporary, distinct VDFs and time the first background inventory scan")
    ap.add_argument("--art",type=Path,help="Optional local steamui/images/controller directory")
    args = ap.parse_args()
    if not 2 <= args.rounds <= 5000 or not 1 <= args.files <= 10000:
        ap.error("Use 2..5000 rounds and 1..10000 files")
    if args.frames and not 2 <= args.frames <= 5000:
        ap.error("Use 0 or 2..5000 frames")
    width,height=args.size
    if not (480 <= width <= 7680 and 320 <= height <= 4320):
        ap.error("Use a width of 480..7680 and height of 320..4320")
    if args.output.exists():
        ap.error("Refusing to overwrite an earlier measurement")
    env = dict(os.environ, SISR_PERF_QUEUE="1" if args.queued else "0", SISR_PERF_DISK="1" if args.disk else "0",
               SISR_PERF_MAXIMIZED="1" if args.maximized else "0", SISR_PERF_THEME=args.theme,
               SISR_PERF_WIDTH=str(width), SISR_PERF_HEIGHT=str(height),
               SISR_PERF_FRAMES=str(args.frames), SISR_PERF_N=str(args.rounds), SISR_PERF_FILES=str(args.files),
               SISR_PERF_CSV=str(args.output.absolute()), RUST_MIN_STACK="8388608")
    if args.art:
        env["SISR_PERF_ART"]=str(args.art.absolute())
    trial = subprocess.run([str(args.exe.absolute()),"--exact",TEST,"--ignored","--test-threads=1","--nocapture"],
                   env=env,capture_output=True,timeout=60+args.rounds*4+args.frames)
    if trial.returncode:
        sys.stderr.buffer.write(trial.stdout+trial.stderr)
        trial.check_returncode()
    with args.output.open(encoding="utf8",newline="") as f:
        rows=list(csv.DictReader(f))
    if not rows or not {"native_width","native_height","scale"}.issubset(rows[0]):
        raise RuntimeError("Missing first-paint geometry. Rebuild the test executable.")
    if sum(r["op"]=="frame" for r in rows) != args.frames:
        raise RuntimeError("Incomplete animation sample")
    standard = [r for r in rows if r["op"]!="frame"]
    expected=("open","sets","unmenu","files","dismiss","close")
    if len(standard)!=6*args.rounds or any(
            int(r["round"])!=i//6 or r["op"]!=expected[i%6] for i,r in enumerate(standard)):
        raise RuntimeError("Missing or out-of-order panel operation")
    panel=[r for r in rows if r["op"]!="close"]
    for row in panel:
        scale=float(row["scale"])
        if (int(row["native_width"])!=width or int(row["native_height"])!=height
                or not math.isfinite(scale) or scale<=0
                or abs(int(row["width"])-width/scale)>1
                or abs(int(row["height"])-height/scale)>1):
            raise RuntimeError(f"Unexpected panel size in round {row['round']} on {row['op']}")
    if ("SISR_PANEL_THEME "+args.theme).encode() not in trial.stdout:
        raise RuntimeError("Panel theme not confirmed. Rebuild the test executable.")
    results=describe(rows)
    results["theme"]=args.theme
    results["geometry"]=dict(width=width,height=height,checked=len(panel))
    if args.disk:
        match = re.search(rb"SISR_DISK (\d+) (\d+) (\d+)", trial.stdout)
        if not match or int(match[1])!=args.files+1:
            raise RuntimeError("Missing initial disk inventory. Rebuild the test executable.")
        results["inventory"] = dict(files=int(match[1]), elapsed_ms=int(match[2])/1000,
                                    publish_ms=int(match[3])/1000)
    print(json.dumps(results,indent=2))


if __name__=="__main__":
    main()
