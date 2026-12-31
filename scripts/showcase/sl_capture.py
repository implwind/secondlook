"""Helpers for driving secondlook windows on Windows: isolated launches, smooth mouse
movements for video capture, screenshots, native dialog automation, and memory stats.
Only stdlib + Pillow. Safe against non-ASCII console output.
"""

import ctypes
import ctypes.wintypes as wt
import glob
import json
import math
import os
import subprocess
import time

from PIL import ImageGrab

u32 = ctypes.windll.user32
k32 = ctypes.windll.kernel32
psapi = ctypes.windll.psapi

EnumProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wt.HWND, wt.LPARAM)

VK_LEFT = 0x25
VK_UP = 0x26
VK_RIGHT = 0x27
VK_DOWN = 0x28
VK_ESCAPE = 0x1B
VK_SPACE = 0x20
VK_RETURN = 0x0D
VK_F = 0x46
VK_O = 0x4F
VK_J = 0x4A
VK_M = 0x4D


class PMC(ctypes.Structure):
    _fields_ = [
        ("cb", wt.DWORD),
        ("PageFaultCount", wt.DWORD),
    ] + [
        (n, ctypes.c_size_t)
        for n in (
            "PeakWorkingSetSize",
            "WorkingSetSize",
            "QuotaPeakPagedPoolUsage",
            "QuotaPagedPoolUsage",
            "QuotaPeakNonPagedPoolUsage",
            "QuotaNonPagedPoolUsage",
            "PagefileUsage",
            "PeakPagefileUsage",
        )
    ]


def suppress_overlay():
    def cb(hwnd, _):
        buf = ctypes.create_unicode_buffer(256)
        u32.GetClassNameW(hwnd, buf, 256)
        if buf.value == "CEF-OSC-WIDGET":
            u32.ShowWindow(hwnd, 0)
        return True

    u32.EnumWindows(EnumProc(cb), 0)


def find_hwnd(pid):
    found = []

    def cb(hwnd, _):
        p = wt.DWORD()
        u32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid and u32.IsWindowVisible(hwnd) and u32.GetWindowTextLengthW(hwnd) > 0:
            found.append(hwnd)
        return True

    u32.EnumWindows(EnumProc(cb), 0)
    return found[0] if found else None


def find_dialog(pid):
    found = []

    def cb(hwnd, _):
        p = wt.DWORD()
        u32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        buf = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(hwnd, buf, 64)
        if p.value == pid and buf.value == "#32770" and u32.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    u32.EnumWindows(EnumProc(cb), 0)
    return found[0] if found else None


u32.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
u32.SendMessageW.restype = ctypes.c_ssize_t
u32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
u32.GetWindowLongW.restype = ctypes.c_long
u32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]


def _enum_children(hwnd, cb):
    u32.EnumChildWindows(hwnd, EnumProc(cb), 0)


def _controls(hwnd):
    out = []

    def cb(h, _):
        cls = ctypes.create_unicode_buffer(64)
        txt = ctypes.create_unicode_buffer(256)
        u32.GetClassNameW(h, cls, 64)
        u32.GetWindowTextW(h, txt, 256)
        cid = u32.GetWindowLongW(h, -12)
        vis = bool(u32.IsWindowVisible(h))
        out.append((h, cls.value, txt.value, cid, vis))
        return True

    _enum_children(hwnd, cb)
    return out


def _find_child_edit(hwnd):
    ctrls = _controls(hwnd)
    for h, cls, _, cid, vis in ctrls:
        if cls == "Edit" and vis and cid == 1148:
            return h
    for h, cls, _, cid, vis in ctrls:
        if cls == "Edit" and vis:
            return h
    return 0


def _btn_by_id(hwnd, cmd_id):
    for h, cls, _, cid, vis in _controls(hwnd):
        if vis and cid == cmd_id and cls == "Button":
            return h
    return 0


def handle_save_dialog(pid, save_path, timeout=30, cancel=False, dialog_hook=None):
    t0 = time.time()
    dlg = None
    while time.time() - t0 < timeout:
        dlg = find_dialog(pid)
        if dlg:
            break
        time.sleep(0.15)
    if not dlg:
        return False
    time.sleep(0.5)
    if dialog_hook:
        dialog_hook(dlg)
        return True
    if cancel:
        btn = _btn_by_id(dlg, 2)
        if btn:
            u32.SendMessageW(btn, 0x00F5, 0, 0)  # BM_CLICK
        else:
            u32.PostMessageW(dlg, 0x0111, 2, 0)
        time.sleep(0.5)
        return True
    os.makedirs(os.path.dirname(os.path.abspath(save_path)), exist_ok=True)
    edit = _find_child_edit(dlg)
    buf = ctypes.create_unicode_buffer(save_path)
    if edit:
        u32.SendMessageW(edit, 0x000C, 0, ctypes.addressof(buf))  # WM_SETTEXT
    time.sleep(0.25)
    ok = _btn_by_id(dlg, 1)
    if ok:
        u32.SendMessageW(ok, 0x00F5, 0, 0)
    else:
        u32.PostMessageW(dlg, 0x0111, 1, edit)
    t1 = time.time()
    while time.time() - t1 < 15:
        if not u32.IsWindow(dlg) or not u32.IsWindowVisible(dlg):
            break
        # Possible overwrite confirmation modal
        other = None
        for h in _enum_toplevel():
            p = wt.DWORD()
            u32.GetWindowThreadProcessId(h, ctypes.byref(p))
            cls = ctypes.create_unicode_buffer(64)
            u32.GetClassNameW(h, cls, 64)
            if p.value == pid and cls.value == "#32770" and h != dlg and u32.IsWindowVisible(h):
                other = h
                break
        if other:
            yb = _btn_by_id(other, 6) or _btn_by_id(other, 1)
            if yb:
                u32.SendMessageW(yb, 0x00F5, 0, 0)
        time.sleep(0.25)
    t2 = time.time()
    while time.time() - t2 < 20:
        if os.path.exists(save_path) and os.path.getsize(save_path) > 0:
            time.sleep(0.4)
            return True
        time.sleep(0.2)
    return os.path.exists(save_path)


def _enum_toplevel():
    wins = []

    def cb(h, _):
        wins.append(h)
        return True

    u32.EnumWindows(EnumProc(cb), 0)
    return wins


def maximize_focus(hwnd):
    suppress_overlay()
    u32.ShowWindow(hwnd, 3)
    cur_tid = k32.GetCurrentThreadId()
    fg_tid = u32.GetWindowThreadProcessId(u32.GetForegroundWindow(), None)
    u32.AttachThreadInput(cur_tid, fg_tid, True)
    u32.SetForegroundWindow(hwnd)
    u32.BringWindowToTop(hwnd)
    u32.AttachThreadInput(cur_tid, fg_tid, False)
    time.sleep(0.3)


def client_bbox(hwnd):
    r = wt.RECT()
    u32.GetClientRect(hwnd, ctypes.byref(r))
    pt = wt.POINT(0, 0)
    u32.ClientToScreen(hwnd, ctypes.byref(pt))
    return (pt.x, pt.y, pt.x + r.right, pt.y + r.bottom)


def grab_client(hwnd, out):
    suppress_overlay()
    b = client_bbox(hwnd)
    im = ImageGrab.grab(bbox=b)
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    im.save(out)
    return im


def mem_mb(pid):
    h = k32.OpenProcess(0x1000, False, pid)
    if not h:
        return {}
    pmc = PMC()
    pmc.cb = ctypes.sizeof(PMC)
    ok = psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb)
    k32.CloseHandle(h)
    if not ok:
        return {}
    return {
        "ws": round(pmc.WorkingSetSize / 1048576, 1),
        "peak_ws": round(pmc.PeakWorkingSetSize / 1048576, 1),
        "commit": round(pmc.PagefileUsage / 1048576, 1),
        "peak_commit": round(pmc.PeakPagefileUsage / 1048576, 1),
    }


def vram_mb(pid):
    cmd = (
        "$c = Get-Counter '\\GPU Process Memory(*pid_%d_*)\\Dedicated Usage' -ErrorAction SilentlyContinue; "
        "if ($c) { ($c.CounterSamples | Measure-Object CookedValue -Sum).Sum } else { 0 }"
    ) % pid
    try:
        out = subprocess.check_output(
            ["powershell", "-NoProfile", "-Command", cmd],
            timeout=10,
            stderr=subprocess.DEVNULL,
        ).decode("ascii", "replace").strip()
        return round(float(out or 0) / 1048576, 1)
    except Exception:
        return -1.0


def launch(exe, args, tag, root=r"C:\Temp\sl_showcase_env", shared_env=None, real_profile=False, maximize=True):
    env = os.environ.copy()
    if real_profile:
        env.pop("SECONDLOOK_NO_SINGLE_INSTANCE", None)
    else:
        env["SECONDLOOK_NO_SINGLE_INSTANCE"] = "1"
        base = shared_env if shared_env else os.path.join(root, tag)
        ad = os.path.join(base, "appdata")
        lad = os.path.join(base, "localappdata")
        os.makedirs(ad, exist_ok=True)
        os.makedirs(lad, exist_ok=True)
        env["APPDATA"] = ad
        env["LOCALAPPDATA"] = lad
    p = subprocess.Popen(
        [os.path.abspath(exe)] + list(args),
        env=env,
        cwd=os.path.dirname(os.path.abspath(exe)),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    hwnd = None
    t0 = time.time()
    while time.time() - t0 < 10:
        hwnd = find_hwnd(p.pid)
        if hwnd:
            break
        time.sleep(0.15)
    if hwnd and maximize:
        maximize_focus(hwnd)
    logp = _find_log(p.pid, env)
    return p, hwnd, logp


def _find_log(pid, env):
    lad = env.get("LOCALAPPDATA", "")
    names = ("secondlook.log", "secondlook-pro.log")
    for nm in names:
        cand = os.path.join(lad, "secondlook", "logs", nm)
        cand2 = os.path.join(lad, "secondlook-pro", "logs", nm)
        for c in (cand, cand2):
            if os.path.exists(c):
                return c
    root = os.path.dirname(lad) or lad
    for dp, _, fns in os.walk(root):
        for fn in fns:
            if fn in names:
                return os.path.join(dp, fn)
    return os.path.join(lad, "secondlook", "logs", names[0])


def read_log(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except Exception:
        return ""


def wait_log(path, sub, timeout=40, start_len=0):
    t0 = time.time()
    while time.time() - t0 < timeout:
        txt = read_log(path)
        if sub in txt[start_len:]:
            return True, time.time() - t0
        time.sleep(0.15)
    return False, -1


def log_time_s(txt, needle, last=False):
    matches = [ln for ln in txt.splitlines() if needle in ln]
    if not matches:
        return None
    line = matches[-1] if last else matches[0]
    ts = line[5:23]
    try:
        return int(ts[11:13]) * 3600 + int(ts[14:16]) * 60 + float(ts[17:23])
    except Exception:
        return None


class Driver:
    """Smooth mouse/keyboard driver in client coordinates. Good for filming."""

    def __init__(self, hwnd):
        self.hwnd = hwnd

    def point(self, cx, cy):
        b = client_bbox(self.hwnd)
        return b[0] + int(round(cx)), b[1] + int(round(cy))

    def move(self, cx, cy, dur=0.5, arc=0.0):
        b = client_bbox(self.hwnd)
        x1, y1 = b[0] + cx, b[1] + cy
        cur = wt.POINT()
        u32.GetCursorPos(ctypes.byref(cur))
        x0, y0 = cur.x, cur.y
        steps = max(2, int(dur * 120))
        mx, my = (x0 + x1) * 0.5, (y0 + y1) * 0.5 - arc
        for i in range(1, steps + 1):
            t = i / steps
            e = t * t * (3 - 2 * t)
            u = 1 - e
            x = u * u * x0 + 2 * u * e * mx + e * e * x1
            y = u * u * y0 + 2 * u * e * my + e * e * y1
            u32.SetCursorPos(int(round(x)), int(round(y)))
            time.sleep(dur / steps)
        return x1, y1

    def down(self, right=False):
        u32.mouse_event(0x0008 if right else 0x0002, 0, 0, 0, 0)

    def up(self, right=False):
        u32.mouse_event(0x0010 if right else 0x0004, 0, 0, 0, 0)

    def click(self, cx, cy, right=False, dur=0.35, settle=0.35):
        self.move(cx, cy, dur=dur, arc=min(40.0, abs(cx) * 0.01))
        time.sleep(0.06)
        self.down(right)
        time.sleep(0.06)
        self.up(right)
        time.sleep(settle)

    def drag(self, x0, y0, x1, y1, dur=1.0, settle=0.4, hold_end=0.2):
        self.move(x0, y0, dur=min(0.45, dur * 0.4))
        time.sleep(0.05)
        self.down()
        steps = max(4, int(dur * 90))
        for i in range(1, steps + 1):
            t = i / steps
            e = t * t * (3 - 2 * t)
            u32.SetCursorPos(*self.point(x0 + (x1 - x0) * e, y0 + (y1 - y0) * e))
            time.sleep(dur / steps)
        time.sleep(hold_end)
        self.up()
        time.sleep(settle)

    def key(self, vk, shift=False, ctrl=False, hold=0.05):
        if shift:
            u32.keybd_event(0x10, 0, 0, 0)
        if ctrl:
            u32.keybd_event(0x11, 0, 0, 0)
        u32.keybd_event(vk, 0, 0, 0)
        time.sleep(hold)
        u32.keybd_event(vk, 0, 2, 0)
        if ctrl:
            u32.keybd_event(0x11, 0, 2, 0)
        if shift:
            u32.keybd_event(0x10, 0, 2, 0)

    def scroll(self, ticks, cx=None, cy=None):
        if cx is not None and cy is not None:
            x, y = self.point(cx, cy)
            u32.SetCursorPos(x, y)
            time.sleep(0.1)
        for _ in range(abs(ticks)):
            u32.mouse_event(0x0800, 0, 0, -120 if ticks > 0 else 120, 0)
            time.sleep(0.04)
