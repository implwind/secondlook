"""Drive secondlook through smooth, film-ready UI sequences for screen recording.

Examples (run from repo root or anywhere):
  python scripts/showcase/record_showcase.py --preset glass --real-profile --files "C:/path/a.jpg"
  python scripts/showcase/record_showcase.py --preset compare --exe target/release/secondlook.exe --files "C:/a.jpg" "C:/b.jpg"
  python scripts/showcase/record_showcase.py --preset loupe --loops 2 --out-shots C:/Temp/shots

Uses relative-to-dock/client coordinates so it scales with window size.
Requires Pillow (`pip install pillow`). Uses only stdlib + ctypes for mouse control.
"""

import argparse
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sl_capture as L

DOCK_OFFSETS = [-164.0, -97.0, -47.0, 23.0, 93.0, 163.0]  # Magnifier, EV, WB, Vibrance, Saturation, Contrast


def dock_layout(drv):
    b = L.client_bbox(drv.hwnd)
    w = b[2] - b[0]
    pane_cx = (w - 330) * 0.5
    y = 68.0
    xs = [pane_cx + dx for dx in DOCK_OFFSETS]
    return w, xs, y


def preset_glass(drv, ctx):
    w, xs, y = dock_layout(drv)
    drv.click(w - 60, 16, dur=0.6, settle=1.4)
    time.sleep(1.0)
    # Sweep glass parameters in the center panel if open, then close settings via Back button
    b = L.client_bbox(drv.hwnd)
    cx0 = w * 0.52
    for dy in (0.0, 30.0, 60.0):
        drv.drag(cx0, 300 + dy, cx0 + 90, 300 + dy, dur=1.0, settle=0.3)
    drv.click(w - 40, 30, dur=0.5, settle=1.5)
    # Loupe on, sweep across photo, toggle smoothing in popup, turn off
    drv.click(xs[0], y, dur=0.5, settle=0.8)
    for i in range(6):
        tx = w * (0.25 + 0.08 * i)
        drv.move(tx, 320 + (i % 2) * 120, dur=0.7, arc=25.0)
    drv.click(xs[0], y, right=True, dur=0.4, settle=0.8)


def preset_compare(drv, ctx):
    w, xs, y = dock_layout(drv)
    # Dock popovers sweep
    for idx in (1, 2, 4):
        bx = xs[idx]
        drv.click(bx, y, dur=0.45, settle=0.7)
        drv.drag(bx - 20, 143, bx + 75, 143, dur=1.1, settle=0.3)
        drv.drag(bx + 75, 143, bx + 20, 143, dur=0.9, settle=0.4)
        drv.click(bx, y, dur=0.35, settle=0.4)
    # Toggle magnifier on Difference-like exploration
    drv.click(xs[0], y, dur=0.5, settle=0.8)
    drv.move(w * 0.3, 420, dur=0.8, arc=30)
    drv.move(w * 0.6, 520, dur=0.9, arc=30)
    drv.click(xs[0], y, right=True, dur=0.4, settle=0.8)


def preset_loupe(drv, ctx):
    w, xs, y = dock_layout(drv)
    drv.click(xs[0], y, dur=0.5, settle=0.9)
    for i in range(8):
        tx = w * (0.2 + 0.08 * i)
        ty = 260 + (i % 3) * 130
        drv.move(tx, ty, dur=0.75, arc=35.0)
    drv.click(xs[0], y, right=True, dur=0.4, settle=0.8)


PRESETS = {
    "glass": preset_glass,
    "compare": preset_compare,
    "loupe": preset_loupe,
}


def main():
    ap = argparse.ArgumentParser(description="Record smooth showcase runs of secondlook.")
    ap.add_argument("--exe", default=None, help="Path to secondlook.exe (default: target/release/secondlook.exe relative to repo)")
    ap.add_argument("--files", nargs="*", default=[], help="Image paths passed on launch (1 file or 2 files for A/B)")
    ap.add_argument("--preset", choices=sorted(PRESETS.keys()), default="glass")
    ap.add_argument("--loops", type=int, default=1, help="How many times to repeat the preset")
    ap.add_argument("--real-profile", action="store_true", help="Use your real config/settings (default: isolated temp profile)")
    ap.add_argument("--delay", type=float, default=3.0, help="Seconds to wait after launch before starting")
    ap.add_argument("--keep-open", action="store_true", help="Leave window open after finishing (e.g. for OBS capture)")
    ap.add_argument("--out-shots", default=None, help="Optional folder to save screenshots after each loop")
    args = ap.parse_args()

    repo_root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
    exe = args.exe or os.path.join(repo_root, "target", "release", "secondlook.exe")
    p, hwnd, logp = L.launch(exe, args.files, "showcase_rec", real_profile=args.real_profile, maximize=True)
    if not hwnd:
        print(json_safe({"error": "window not found", "pid": p.pid}))
        return 1
    print(json_safe({"started_pid": p.pid, "log": logp, "preset": args.preset}))
    time.sleep(args.delay)
    drv = L.Driver(hwnd)
    L.maximize_focus(hwnd)
    time.sleep(0.5)

    for i in range(args.loops):
        PRESETS[args.preset](drv, args)
        if args.out_shots:
            out = os.path.join(args.out_shots, f"{args.preset}_{i + 1}.png")
            L.grab_client(hwnd, out)
            print(json_safe({"shot": out}))

    if not args.keep_open:
        p.terminate()
        try:
            p.wait(timeout=10)
        except Exception:
            pass
    else:
        print(json_safe({"left_open_pid": p.pid}))
    return 0


def json_safe(obj):
    import json

    return json.dumps(obj, ensure_ascii=True)


if __name__ == "__main__":
    sys.exit(main())
