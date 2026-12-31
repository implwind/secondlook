"""Four deep verification checks for secondlook (writes only under --workdir and temp env).

Modes:
  tiff     - Real Export / To TIFF runs to disk, bit-depth/alpha/pixel checks vs libheif .ref ground truth.
  conflict - Run Full and Pro simultaneously sharing APPDATA/LOCALAPPDATA and observe config/log clobbering.
  stress   - Rapid folder flipping with edits/loupe while tracking RAM, commit and GPU dedicated VRAM.
  heic     - HEIC fixtures (grid rotated, 10-bit alpha, large) in both builds + To TIFF against libheif refs.

All printed lines are ASCII-safe JSON (`ensure_ascii=True`).
"""

import argparse
import ctypes
import glob
import json
import os
import shutil
import struct
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sl_capture as L
from PIL import Image, ImageDraw

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))


def jprint(obj):
    print(json.dumps(obj, ensure_ascii=True), flush=True)


def find_testdata():
    base = os.path.expanduser("~/.cargo/registry/src")
    for p in glob.glob(os.path.join(base, "*", "heif-oxide-*", "testdata")):
        if os.path.isdir(p):
            return p
    return None


def read_tiff_header(path):
    data = open(path, "rb").read()
    if data[:2] != b"II":
        return {"error": "not little-endian tiff", "head": data[:8].hex()}
    off_ifd = struct.unpack("<I", data[4:8])[0]
    n = struct.unpack("<H", data[off_ifd : off_ifd + 2])[0]
    tags = {}
    for i in range(n):
        pos = off_ifd + 2 + i * 12
        tag, typ, cnt = struct.unpack("<HHI", data[pos : pos + 8])
        sz = {1: 1, 2: 1, 3: 2, 4: 4}.get(typ, 1) * cnt
        raw = data[pos + 8 : pos + 12] if sz <= 4 else data[struct.unpack("<I", data[pos + 8 : pos + 12])[0] :][:sz]
        val = None
        if typ == 3 and len(raw) >= 2 * cnt:
            val = struct.unpack("<" + "H" * cnt, raw[: 2 * cnt])
        elif typ == 4 and len(raw) >= 4 * cnt:
            val = struct.unpack("<" + "I" * cnt, raw[: 4 * cnt])
        tags[tag] = val if cnt > 1 or val is None else val[0]
    compression = tags.get(259, 1)
    result = {
        "w": tags.get(256),
        "h": tags.get(257),
        "bits": tags.get(258),
        "compression": compression,
        "samples_per_pixel": tags.get(277),
        "extra_samples": tags.get(338),
        "has_icc": 34675 in tags,
        "size_mb": round(len(data) / 1048576, 2),
    }
    if compression == 1 and isinstance(tags.get(273), int) and isinstance(tags.get(279), int):
        start, count = tags[273], tags[279]
        raw_pixels = data[start : start + count]
        result["pixel_bytes"] = len(raw_pixels)
        if tags.get("bits") == (16, 16, 16) and tags.get(277) == 3:
            vals = struct.unpack("<" + "H" * (len(raw_pixels) // 2), raw_pixels)
            non257 = sum(1 for v in vals if v % 257 != 0)
            result["u16_non_multiple_of_257_ratio"] = round(non257 / max(1, len(vals)), 4)
            result["u16_max"] = max(vals)
            result["u16_mean"] = round(sum(vals) / len(vals), 1)
    return result


def parse_ref(path):
    raw = open(path, "rb").read()
    w, h = struct.unpack(">HH", raw[:4])
    step = 4
    xs = list(range(0, w, step))
    ys = list(range(0, h, step))
    if raw[4:5] == b"":
        pass
    # 8-bit RGB files use 3-byte BE samples, 16-bit alpha files use 8-byte samples
    body = len(raw) - 4
    per_px = body // (len(xs) * len(ys))
    samples = []
    pos = 4
    for y in ys:
        for x in xs:
            vals = struct.unpack(">" + ("H" if per_px == 8 else "B") * (per_px // (2 if per_px == 8 else 1)), raw[pos : pos + per_px])
            samples.append((x, y, vals))
            pos += per_px
    return w, h, samples, per_px


def header_buttons(img):
    # Find bright text clusters on header row y=16 (buttons have text starting around y=11..20)
    import numpy as np

    arr = np.asarray(img.convert("RGB"))[9:23, 0:420].mean(axis=2)
    cols = (arr > 140).any(axis=0)
    clusters = []
    in_c = False
    start = 0
    for x, v in enumerate(cols):
        if v and not in_c:
            in_c = True
            start = x
        elif not v and in_c:
            in_c = False
            if x - start >= 2:
                clusters.append((start, x))
    # merge gaps < 12 px into button labels
    merged = []
    for a, b in clusters:
        if merged and a - merged[-1][1] <= 12:
            merged[-1] = (merged[-1][0], b)
        else:
            merged.append((a, b))
    return [(a + b) // 2 for a, b in merged]


def write_rgb16_tiff(path, w=4096, h=512):
    row = [int(i * 65535 / (w - 1)) for i in range(w)]
    buf = bytearray()
    for y in range(h):
        for x in range(w):
            r = row[x]
            g = r // 2
            b = 65535 - r // 3
            buf += struct.pack("<HHH", r, g, b)
    data = bytes(buf)
    ifd_off = (8 + len(data) + 1) & ~1
    bps_off = ifd_off + 2 + 10 * 12 + 4
    tags = [
        (256, 4, 1, struct.pack("<I", w)),
        (257, 4, 1, struct.pack("<I", h)),
        (258, 3, 3, struct.pack("<I", bps_off)),
        (259, 3, 1, struct.pack("<H", 1) + b"\0\0"),
        (262, 3, 1, struct.pack("<H", 2) + b"\0\0"),
        (273, 4, 1, struct.pack("<I", 8)),
        (277, 3, 1, struct.pack("<H", 3) + b"\0\0"),
        (278, 4, 1, struct.pack("<I", h)),
        (279, 4, 1, struct.pack("<I", len(data))),
        (284, 3, 1, struct.pack("<H", 1) + b"\0\0"),
    ]
    tags.sort(key=lambda t: t[0])
    out = bytearray(b"II*\x00\x08\x00\x00\x00") + data
    if len(out) % 2:
        out.append(0)
    out += struct.pack("<H", len(tags))
    for t in tags:
        out += struct.pack("<HHI", t[0], t[1], t[2]) + t[3]
    out += struct.pack("<I", 0) + struct.pack("<HHH", 16, 16, 16)
    open(path, "wb").write(out)


def make_inputs(work):
    inp = os.path.join(work, "inputs")
    os.makedirs(inp, exist_ok=True)
    tif16 = os.path.join(inp, "rgb16_grad.tif")
    if not os.path.exists(tif16):
        write_rgb16_tiff(tif16)

    alpha_png = os.path.join(inp, "alpha_circle.png")
    if not os.path.exists(alpha_png):
        im = Image.new("RGBA", (800, 600), (0, 0, 0, 0))
        d = ImageDraw.Draw(im)
        d.ellipse((200, 100, 600, 500), fill=(210, 140, 90, 255))
        im.save(alpha_png)

    hidden_png = os.path.join(inp, "alpha_hidden_rgb.png")
    if not os.path.exists(hidden_png):
        import numpy as np

        w, h = 800, 600
        arr = np.zeros((h, w, 4), dtype=np.uint8)
        arr[:, :, 0] = 200
        arr[:, :, 1] = 120
        arr[:, :, 2] = 80
        yy, xx = __import__("numpy").mgrid[0:h, 0:w]
        m = ((xx - 400) ** 2 / 200**2 + (yy - 300) ** 2 / 150**2) < 1.0
        arr[:, :, 3] = m.astype(__import__("numpy").uint8) * 255
        Image.fromarray(arr).save(hidden_png)

    heic_files = {}
    td = find_testdata()
    if td:
        for name in ("flat_red_64.heic", "libheif_1024.heic", "libheif_10bit_alpha.heic", "libheif_grid.heic"):
            dst = os.path.join(inp, name)
            shutil.copy2(os.path.join(td, name), dst)
            ref = os.path.join(td, name.replace(".heic", ".ref"))
            if os.path.exists(ref):
                shutil.copy2(ref, os.path.join(inp, os.path.basename(ref)))
            heic_files[name] = dst
    return inp, tif16, alpha_png, hidden_png, heic_files


def mode_tiff(exe_full, exe_pro, work):
    inp, tif16, alpha_png, hidden_png, heic_files = make_inputs(work)
    out = {}
    exp_dir = os.path.join(work, "exports")
    os.makedirs(exp_dir, exist_ok=True)

    # 1) Full export of 16-bit TIFF with no adjustments
    p, hwnd, lp = L.launch(exe_full, [tif16], "tiff_full16", root=os.path.join(work, "envs"))
    L.wait_log(lp, "applying Loaded", 30)
    time.sleep(1.5)
    drv = L.Driver(hwnd)
    scr = L.grab_client(hwnd, os.path.join(work, "shots", "tiff_full16_header.png"))
    hbs = header_buttons(scr)
    out["header_button_x_full"] = hbs
    if len(hbs) >= 3:
        exp_x = hbs[2]
        drv.click(exp_x, 16, dur=0.2, settle=0.8)
        dst = os.path.join(exp_dir, "full16_noedit.tif")
        if os.path.exists(dst):
            os.remove(dst)
        ok = L.handle_save_dialog(p.pid, dst, timeout=20)
        time.sleep(2.5)
        out["export16_noedit"] = read_tiff_header(dst) if os.path.exists(dst) else {"saved": ok}

    # Cancel export dialog -> check status stuck
    drv.click(hbs[2] if len(hbs) >= 3 else 246, 16, dur=0.2, settle=0.8)
    cancelled = L.handle_save_dialog(p.pid, "", timeout=15, cancel=True)
    time.sleep(1.0)
    scr_cancel = L.grab_client(hwnd, os.path.join(work, "shots", "export_cancel_status.png"))
    out["export_cancel_dialog_closed"] = cancelled
    out["export_cancel_topbar_row_hash"] = hash(scr_cancel.crop((370, 6, 650, 26)).tobytes())

    # 2) Full export of transparent PNG after saturation change via preview pair (default)
    p.terminate()
    p.wait(timeout=10)

    p, hwnd, lp = L.launch(exe_full, [hidden_png], "tiff_alpha", root=os.path.join(work, "envs"))
    L.wait_log(lp, "applying Loaded", 30)
    time.sleep(2.0)
    drv = L.Driver(hwnd)
    w, xs, y = dock_xs(hwnd)
    drv.click(xs[4], y, dur=0.2, settle=0.8)  # Saturation dock button
    drv.drag(xs[4] - 20, 143, xs[4] + 80, 143, dur=0.5, settle=0.5)
    time.sleep(1.5)
    scr_after = L.grab_client(hwnd, os.path.join(work, "shots", "alpha_sat_pair_baseline.png"))
    import numpy as np

    arr = np.asarray(scr_after.convert("RGB"))
    # B preview image orange fill check: count bright orange pixels in right half
    right = arr[120:800, 860:1500]
    orange = ((right[:, :, 0] > 180) & (right[:, :, 1] > 60) & (right[:, :, 1] < 170) & (right[:, :, 2] < 100)).mean()
    out["alpha_sat_bright_orange_fraction_in_right_pane"] = round(float(orange), 4)
    # Export via button and inspect alpha in saved TIFF (if alpha present)
    scr0 = L.grab_client(hwnd, os.path.join(work, "shots", "tmp_hdr.png"))
    hbs2 = header_buttons(scr0)
    if len(hbs2) >= 3:
        drv.click(hbs2[2], 16, dur=0.2, settle=0.8)
        dst_a = os.path.join(exp_dir, "alpha_sat_export.tif")
        if os.path.exists(dst_a):
            os.remove(dst_a)
        L.handle_save_dialog(p.pid, dst_a, timeout=20)
        time.sleep(4.0)
        if os.path.exists(dst_a):
            hdr = read_tiff_header(dst_a)
            im_t = Image.open(dst_a)
            hdr["pil_mode"] = im_t.mode
            hdr["pil_bands"] = im_t.getbands()
            out["alpha_export_tiff"] = hdr
    p.terminate()
    p.wait(timeout=10)

    # 3) Pro: To TIFF on 10-bit alpha HEIC and grid HEIC (baseline RGB strip test)
    if "libheif_10bit_alpha.heic" in heic_files:
        for hname in ("libheif_10bit_alpha.heic", "libheif_grid.heic"):
            hp = heic_files[hname]
            p, hwnd, lp = L.launch(exe_pro, [hp], "heic_tiff_pro_" + hname[:10], root=os.path.join(work, "envs"))
            L.wait_log(lp, "applying Loaded", 30)
            time.sleep(2.0)
            L.grab_client(hwnd, os.path.join(work, "shots", f"pro_view_{hname}.png"))
            # To TIFF button: 4th cluster in header (Open, Add for comparison, Export, To TIFF)
            scr = L.grab_client(hwnd, os.path.join(work, "shots", f"hdr_{hname}.png"))
            hbs = header_buttons(scr)
            tiff_btn_x = hbs[3] if len(hbs) >= 4 else 340
            drv = L.Driver(hwnd)
            drv.click(tiff_btn_x, 16, dur=0.2, settle=1.0)
            # check if a file dialog unexpectedly opened
            t0 = time.time()
            dlg_seen = False
            out_tif = os.path.join(os.path.dirname(hp), os.path.splitext(hname)[0] + ".tif")
            for n in range(1, 30):
                cand = os.path.join(os.path.dirname(hp), f"{os.path.splitext(hname)[0]} ({n}).tif")
                if os.path.exists(cand):
                    out_tif = cand
                    break
            time.sleep(4.0)
            dlg = L.find_dialog(p.pid)
            dlg_seen = bool(dlg)
            if dlg:
                L.handle_save_dialog(p.pid, "", cancel=True)
            candidates = sorted(glob.glob(os.path.join(os.path.dirname(hp), os.path.splitext(hname)[0] + "*.tif")))
            info = {"dialog_opened_unexpectedly": dlg_seen, "tifs": [os.path.basename(c) for c in candidates]}
            for c in candidates:
                ti = read_tiff_header(c)
                im_t = Image.open(c)
                ti["pil_mode"] = im_t.mode
                ref_path = hp.replace(".heic", ".ref")
                if os.path.exists(ref_path):
                    rw, rh, samples, per_px = parse_ref(ref_path)
                    ti["ref_wh"] = [rw, rh]
                    if im_t.size == (rw, rh):
                        diffs = []
                        im_rgb = im_t.convert("RGB")
                        for x, y, vals in samples:
                            got = im_rgb.getpixel((x, y))
                            scale = 257.0 if per_px == 8 else 1.0
                            exp3 = [v / scale for v in vals[:3]]
                            diffs.append(max(abs(got[i] - exp3[i]) for i in range(3)))
                        ti["ref_max_rgb_diff_8bit"] = round(max(diffs), 2) if diffs else None
                        ti["ref_mean_rgb_diff_8bit"] = round(sum(diffs) / len(diffs), 2) if diffs else None
                info.setdefault("outputs", []).append(ti)
            out[f"to_tiff_{hname}"] = info
            p.terminate()
            p.wait(timeout=10)

    # 4) To TIFF while 16-bit TIFF is already open: does it convert it or open dialog?
    p, hwnd, lp = L.launch(exe_pro, [tif16], "to_tiff_open16", root=os.path.join(work, "envs"))
    L.wait_log(lp, "applying Loaded", 30)
    time.sleep(1.5)
    scr = L.grab_client(hwnd, os.path.join(work, "shots", "to_tiff_open16_hdr.png"))
    hbs = header_buttons(scr)
    drv = L.Driver(hwnd)
    drv.click(hbs[3] if len(hbs) >= 4 else 340, 16, dur=0.2, settle=1.5)
    time.sleep(1.5)
    out["to_tiff_when_16bit_tif_open_opens_dialog"] = bool(L.find_dialog(p.pid))
    if L.find_dialog(p.pid):
        L.handle_save_dialog(p.pid, "", cancel=True)
    p.terminate()
    p.wait(timeout=10)
    return out


def dock_xs(hwnd):
    b = L.client_bbox(hwnd)
    w = b[2] - b[0]
    pane_cx = (w - 330) * 0.5
    offs = [-164.0, -97.0, -47.0, 23.0, 93.0, 163.0]
    return w, [pane_cx + o for o in offs], 68.0


def mode_conflict(exe_full, exe_pro, work):
    shared = os.path.join(work, "shared_profile")
    os.makedirs(shared, exist_ok=True)
    # Pre-seed config so both read identical values on launch
    ad = os.path.join(shared, "appdata", "secondlook")
    os.makedirs(ad, exist_ok=True)
    cfg = os.path.join(ad, "config.toml")
    open(cfg, "w", encoding="utf-8").write(
        'language = "en"\nbeautiful_animations = true\ncolor_probe = true\naccent_color = "#cdbdf0"\nglass_refraction = 10.0\nglass_tint_alpha = 0.49\n'
    )
    p_full, hwnd_f, lp_f = L.launch(exe_full, [], "shared_full", shared_env=shared)
    p_pro, hwnd_p, lp_p = L.launch(exe_pro, [], "shared_pro", shared_env=shared)
    time.sleep(3.0)
    log_txt = L.read_log(lp_f)
    pids_in_log = sorted(set(__import__("re").findall(r"\[(\d+)\]", log_txt)))
    out = {"same_log_file": lp_f == lp_p, "log_path": lp_f, "pids_in_shared_log": pids_in_log,
           "expected_pids": [p_full.pid, p_pro.pid]}

    # Simulate Full having saved newer settings (and/or actually save from Full UI)
    text = open(cfg, encoding="utf-8").read()
    text_new = text.replace("glass_refraction = 10.0", "glass_refraction = 23.7").replace('language = "en"', 'language = "ru"')
    open(cfg, "w", encoding="utf-8").write(text_new)
    out["disk_before_pro_save"] = {"glass_refraction": 23.7, "language": "ru"}

    # Trigger Pro's settings open + toggle Disable element transparency via real UI click
    L.maximize_focus(hwnd_p)
    drv_p = L.Driver(hwnd_p)
    b = L.client_bbox(hwnd_p)
    w = b[2] - b[0]
    drv_p.click(w - 60, 16, dur=0.2, settle=1.2)
    # In Pro settings Appearance panel has 'Disable element transparency' switch: measured earlier at x~623,y~349
    # Find it robustly: toggle is the first switch inside Appearance panel (left column, below Language).
    # Click via image scan for purple switch track in left-mid region.
    scr = L.grab_client(hwnd_p, os.path.join(work, "shots", "pro_settings_for_conflict.png"))
    sw_pos = find_purple_switches(scr)
    out["pro_switch_positions_found"] = sw_pos
    if sw_pos:
        # Appearance switch is one around y=300..420; pick the first in x range 550..700
        cand = [pt for pt in sw_pos if 540 <= pt[0] <= 700 and 280 <= pt[1] <= 450]
        target = cand[0] if cand else sw_pos[0]
        drv_p.click(target[0], target[1], dur=0.2, settle=1.2)
    after = open(cfg, encoding="utf-8").read() if os.path.exists(cfg) else "<deleted>"
    kv = dict(line.split("=", 1) for line in after.splitlines() if "=" in line and not line.strip().startswith("#"))
    kv = {k.strip(): v.strip() for k, v in kv.items()}
    out["disk_after_pro_save"] = {
        "glass_refraction": kv.get("glass_refraction"),
        "language": kv.get("language"),
        "accent_color": kv.get("accent_color"),
    }

    p_full.terminate()
    p_pro.terminate()
    p_full.wait(timeout=10)
    p_pro.wait(timeout=10)
    return out


def find_purple_switches(img):
    import numpy as np

    arr = np.asarray(img.convert("RGB"))
    r, g, b = arr[:, :, 0].astype(int), arr[:, :, 1].astype(int), arr[:, :, 2].astype(int)
    mask = (r > 165) & (b > 185) & (g > 150) & (b > r - 5)
    pts = []
    # scan grid for centers
    h, w = mask.shape
    for y in range(50, h - 40, 8):
        for x in range(50, w - 40, 8):
            if mask[y - 3 : y + 4, x - 10 : x + 11].mean() > 0.75:
                if not pts or all(abs(px - x) > 25 or abs(py - y) > 15 for px, py in pts):
                    pts.append((x, y))
    return pts


def mode_stress(exe_full, exe_pro, work):
    flip_dir = os.path.join(work, "flip_imgs")
    os.makedirs(flip_dir, exist_ok=True)
    import numpy as np

    if len(glob.glob(os.path.join(flip_dir, "f_*.jpg"))) < 80:
        for i in range(80):
            x = __import__("numpy").linspace(0, 255, 2400, dtype="uint8")[None, :]
            y = __import__("numpy").linspace(0, 255, 1600, dtype="uint8")[:, None]
            arr = __import__("numpy").zeros((1600, 2400, 3), dtype="uint8")
            arr[:, :, 0] = (x.astype(int) + i * 3) % 256
            arr[:, :, 1] = (y.astype(int) + i * 5) % 256
            arr[:, :, 2] = (i * 17 + x // 2) % 256
            Image.fromarray(arr).save(os.path.join(flip_dir, f"f_{i:03d}.jpg"), quality=85)

    out = {}
    for label, exe, presses in (("full", exe_full, 120), ("pro", exe_pro, 60)):
        p, hwnd, lp = L.launch(exe, [os.path.join(flip_dir, "f_000.jpg")], f"stress_{label}", root=os.path.join(work, "envs"))
        L.wait_log(lp, "applying Loaded", 40)
        time.sleep(2.0)
        # Turn on loupe and apply EV preview via keyboard M
        drv = L.Driver(hwnd)
        drv.key(L.VK_M)
        time.sleep(0.8)
        # Focus window foreground before sending arrow keys
        L.maximize_focus(hwnd)
        ws, cm, vram = L.mem_mb(p.pid), L.vram_mb(p.pid)
        samples = [{"press": 0, "ws": ws.get("ws"), "commit": ws.get("commit"), "vram_mb": vram}]
        u32 = ctypes.windll.user32
        for k in range(1, presses + 1):
            # Send Right arrow via WM_KEYDOWN directly to hwnd as well as foreground key
            u32.keybd_event(0x27, 0, 0, 0)
            u32.keybd_event(0x27, 0, 2, 0)
            time.sleep(0.09)
            if k % (presses // 4) == 0:
                L.maximize_focus(hwnd)
                time.sleep(0.3)
                m = L.mem_mb(p.pid)
                samples.append({"press": k, "ws": m.get("ws"), "commit": m.get("commit"), "vram_mb": L.vram_mb(p.pid)})
        time.sleep(5.0)
        m_end = L.mem_mb(p.pid)
        samples.append({"press": presses, "after_5s_idle": True, "ws": m_end.get("ws"), "commit": m_end.get("commit"), "vram_mb": L.vram_mb(p.pid)})
        log_txt = L.read_log(lp)
        out[label] = {"samples": samples, "panics": log_txt.count("PANIC"), "loaded_count": log_txt.count("applying Loaded")}
        p.terminate()
        p.wait(timeout=10)
    return out


def mode_heic(exe_full, exe_pro, work):
    inp, _, _, _, heic_files = make_inputs(work)
    out = {}
    for hname, hp in sorted(heic_files.items()):
        for label, exe in (("full", exe_full), ("pro", exe_pro)):
            p, hwnd, lp = L.launch(exe, [hp], f"heic_{label}_{hname[:8]}", root=os.path.join(work, "envs"))
            L.wait_log(lp, "applying Loaded", 30)
            time.sleep(2.0)
            scr = L.grab_client(hwnd, os.path.join(work, "shots", f"heic_{label}_{hname}.png"))
            log_txt = L.read_log(lp)
            out.setdefault(hname, {})[label] = {"panics": log_txt.count("PANIC"), "loaded": "applying Loaded" in log_txt}
            p.terminate()
            p.wait(timeout=10)
    # Specific ref checks via To TIFF in Pro for grid and 10bit alpha (already runs in tiff, here just Pro/Full export refs if needed)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe-dir", default=os.path.join(REPO, "target", "release-assets"))
    ap.add_argument("--full", default=None)
    ap.add_argument("--pro", default=None)
    ap.add_argument("--mode", default="all", choices=["tiff", "conflict", "stress", "heic", "all"])
    ap.add_argument("--workdir", default=r"C:\Temp\sl_deep_check")
    args = ap.parse_args()
    os.makedirs(args.workdir, exist_ok=True)
    exe_full = args.full or os.path.join(args.exe_dir, "secondlook.exe")
    exe_pro = args.pro or os.path.join(args.exe_dir, "secondlook-pro.exe")

    res = {"exe_full": exe_full, "exe_pro": exe_pro}
    L.suppress_overlay()
    if args.mode in ("tiff", "all"):
        res["tiff"] = mode_tiff(exe_full, exe_pro, args.workdir)
        jprint({"phase": "tiff", "done": True})
    if args.mode in ("conflict", "all"):
        res["conflict"] = mode_conflict(exe_full, exe_pro, args.workdir)
        jprint({"phase": "conflict", "done": True})
    if args.mode in ("stress", "all"):
        res["stress"] = mode_stress(exe_full, exe_pro, args.workdir)
        jprint({"phase": "stress", "done": True})
    if args.mode in ("heic", "all"):
        res["heic"] = mode_heic(exe_full, exe_pro, args.workdir)
        jprint({"phase": "heic", "done": True})

    out_path = os.path.join(args.workdir, f"results_{args.mode}.json")
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(res, f, ensure_ascii=True, indent=2)
    jprint({"saved_results": out_path})
    return 0


if __name__ == "__main__":
    sys.exit(main())
