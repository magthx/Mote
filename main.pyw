import ctypes
import datetime
import os
import sys
from ctypes import wintypes as w

DAYS = ("LUNES", "MARTES", "MIERCOLES", "JUEVES", "VIERNES", "SABADO", "DOMINGO")
FONT_FAMILY, FONT_PT = "Anurati", 36
WIDTH, HEIGHT = 600, 200  # at 96 dpi

# Resolve assets relative to the script (or the PyInstaller bundle), not the cwd.
base = getattr(sys, "_MEIPASS", os.path.dirname(os.path.abspath(__file__)))

u32 = ctypes.WinDLL("user32", use_last_error=True)
g32 = ctypes.WinDLL("gdi32")
k32 = ctypes.WinDLL("kernel32")
s32 = ctypes.WinDLL("shell32")

LRESULT = ctypes.c_ssize_t
WNDPROC = ctypes.WINFUNCTYPE(LRESULT, w.HWND, w.UINT, w.WPARAM, w.LPARAM)

WM_DESTROY, WM_TIMER, WM_RBUTTONUP, WM_TRAY = 0x2, 0x113, 0x205, 0x8001
NIM_ADD, NIM_DELETE = 0, 2
ID_QUIT, ID_TIMER = 1, 1


class WNDCLASS(ctypes.Structure):
    _fields_ = [("style", w.UINT), ("lpfnWndProc", WNDPROC), ("cbClsExtra", ctypes.c_int),
                ("cbWndExtra", ctypes.c_int), ("hInstance", w.HINSTANCE), ("hIcon", w.HICON),
                ("hCursor", w.HANDLE), ("hbrBackground", w.HBRUSH), ("lpszMenuName", w.LPCWSTR),
                ("lpszClassName", w.LPCWSTR)]


class NOTIFYICON(ctypes.Structure):  # legacy (V1) layout, enough for icon + tooltip
    _fields_ = [("cbSize", w.DWORD), ("hWnd", w.HWND), ("uID", w.UINT), ("uFlags", w.UINT),
                ("uCallbackMessage", w.UINT), ("hIcon", w.HICON), ("szTip", w.WCHAR * 128)]


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", w.DWORD), ("biWidth", w.LONG), ("biHeight", w.LONG),
                ("biPlanes", w.WORD), ("biBitCount", w.WORD), ("biCompression", w.DWORD),
                ("biSizeImage", w.DWORD), ("biXPelsPerMeter", w.LONG), ("biYPelsPerMeter", w.LONG),
                ("biClrUsed", w.DWORD), ("biClrImportant", w.DWORD)]


class BLEND(ctypes.Structure):
    _fields_ = [("op", ctypes.c_ubyte), ("flags", ctypes.c_ubyte),
                ("alpha", ctypes.c_ubyte), ("format", ctypes.c_ubyte)]


# 64-bit safe signatures for everything that takes or returns a handle/pointer.
u32.DefWindowProcW.restype = LRESULT
u32.DefWindowProcW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u32.CreateWindowExW.restype = w.HWND
u32.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int,
                                ctypes.c_int, ctypes.c_int, w.HWND, w.HANDLE, w.HINSTANCE, w.LPVOID]
u32.RegisterClassW.argtypes = [ctypes.POINTER(WNDCLASS)]
u32.GetDC.restype = w.HDC
u32.GetDC.argtypes = [w.HWND]
u32.ReleaseDC.argtypes = [w.HWND, w.HDC]
u32.DrawTextW.argtypes = [w.HDC, w.LPCWSTR, ctypes.c_int, ctypes.POINTER(w.RECT), w.UINT]
u32.UpdateLayeredWindow.argtypes = [w.HWND, w.HDC, ctypes.POINTER(w.POINT), ctypes.POINTER(w.SIZE),
                                    w.HDC, ctypes.POINTER(w.POINT), w.COLORREF,
                                    ctypes.POINTER(BLEND), w.DWORD]
u32.SetTimer.argtypes = [w.HWND, ctypes.c_size_t, w.UINT, w.LPVOID]
u32.SetWindowPos.argtypes = [w.HWND, w.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                             ctypes.c_int, w.UINT]
u32.LoadImageW.restype = w.HANDLE
u32.LoadImageW.argtypes = [w.HINSTANCE, w.LPCWSTR, w.UINT, ctypes.c_int, ctypes.c_int, w.UINT]
u32.CreatePopupMenu.restype = w.HANDLE
u32.AppendMenuW.argtypes = [w.HANDLE, w.UINT, ctypes.c_size_t, w.LPCWSTR]
u32.TrackPopupMenu.argtypes = [w.HANDLE, w.UINT, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                               w.HWND, w.LPVOID]
u32.SetForegroundWindow.argtypes = [w.HWND]
u32.DestroyWindow.argtypes = [w.HWND]
u32.GetMessageW.argtypes = [ctypes.POINTER(w.MSG), w.HWND, w.UINT, w.UINT]
u32.DispatchMessageW.argtypes = [ctypes.POINTER(w.MSG)]
g32.CreateCompatibleDC.restype = w.HDC
g32.CreateCompatibleDC.argtypes = [w.HDC]
g32.CreateDIBSection.restype = w.HANDLE
g32.CreateDIBSection.argtypes = [w.HDC, ctypes.POINTER(BITMAPINFOHEADER), w.UINT,
                                 ctypes.POINTER(ctypes.c_void_p), w.HANDLE, w.DWORD]
g32.SelectObject.restype = w.HANDLE
g32.SelectObject.argtypes = [w.HDC, w.HANDLE]
g32.CreateFontW.restype = w.HANDLE
g32.SetTextColor.argtypes = [w.HDC, w.COLORREF]
g32.SetBkMode.argtypes = [w.HDC, ctypes.c_int]
g32.AddFontResourceExW.argtypes = [w.LPCWSTR, w.DWORD, w.LPVOID]
g32.GetDeviceCaps.argtypes = [w.HDC, ctypes.c_int]
k32.GetModuleHandleW.restype = w.HINSTANCE
s32.Shell_NotifyIconW.argtypes = [w.DWORD, ctypes.POINTER(NOTIFYICON)]

# DPI awareness so the text is sharp; sizes below are scaled by the system dpi.
u32.SetProcessDPIAware()
screen = u32.GetDC(None)
dpi = g32.GetDeviceCaps(screen, 90)  # LOGPIXELSY
W, H = WIDTH * dpi // 96, HEIGHT * dpi // 96

# Off-screen 32-bit bitmap the text is drawn into.
mem = g32.CreateCompatibleDC(screen)
bmi = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), W, -H, 1, 32, 0)
bits = ctypes.c_void_p()
g32.SelectObject(mem, g32.CreateDIBSection(screen, ctypes.byref(bmi), 0, ctypes.byref(bits), None, 0))
g32.AddFontResourceExW(os.path.join(base, "Anurati-Regular.otf"), 0x10, None)  # FR_PRIVATE
g32.SelectObject(mem, g32.CreateFontW(-FONT_PT * dpi // 72, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0,
                                      4, 0, FONT_FAMILY))  # ANTIALIASED_QUALITY
g32.SetTextColor(mem, 0xFFFFFF)
g32.SetBkMode(mem, 1)  # TRANSPARENT

SIZE_BYTES = W * H * 4
POS = w.POINT((u32.GetSystemMetrics(0) - W) // 2, (u32.GetSystemMetrics(1) - H) // 2)
hwnd = None
last = None


def paint(text):
    """White text on black -> coverage is the gray level -> premultiplied white with alpha."""
    ctypes.memset(bits, 0, SIZE_BYTES)
    u32.DrawTextW(mem, text, -1, ctypes.byref(w.RECT(0, 0, W, H)), 0x25)  # center, vcenter, single
    cov = ctypes.string_at(bits, SIZE_BYTES)[0::4]
    out = bytearray(SIZE_BYTES)
    for i in range(4):
        out[i::4] = cov
    ctypes.memmove(bits, bytes(out), SIZE_BYTES)
    u32.UpdateLayeredWindow(hwnd, screen, ctypes.byref(POS), ctypes.byref(w.SIZE(W, H)), mem,
                            ctypes.byref(w.POINT(0, 0)), 0, ctypes.byref(BLEND(0, 0, 255, 1)), 2)


def refresh():
    global last
    now = datetime.datetime.now()
    text = DAYS[now.weekday()]
    if text != last:
        last = text
        paint(text)
    # Sleep until midnight, capped at 1h so suspend/resume or clock changes self-correct.
    midnight = (now + datetime.timedelta(days=1)).replace(hour=0, minute=0, second=1, microsecond=0)
    u32.SetTimer(hwnd, ID_TIMER, int(min((midnight - now).total_seconds(), 3600) * 1000), None)


icon = u32.LoadImageW(None, os.path.join(base, "duck.ico"), 1, 0, 0, 0x8010)  # from file, default size
nid = None
menu = None
TASKBAR_CREATED = u32.RegisterWindowMessageW("TaskbarCreated")


def add_tray():
    s32.Shell_NotifyIconW(NIM_ADD, ctypes.byref(nid))


def wndproc(h, msg, wp, lp):
    if msg == WM_TIMER:
        refresh()
    elif msg == WM_TRAY and lp == WM_RBUTTONUP:
        pt = w.POINT()
        u32.GetCursorPos(ctypes.byref(pt))
        u32.SetForegroundWindow(h)
        if u32.TrackPopupMenu(menu, 0x180, pt.x, pt.y, 0, h, None) == ID_QUIT:  # RETURNCMD|RIGHTBUTTON
            u32.DestroyWindow(h)
    elif msg == TASKBAR_CREATED:  # explorer restarted, tray icon was lost
        add_tray()
    elif msg == WM_DESTROY:
        s32.Shell_NotifyIconW(NIM_DELETE, ctypes.byref(nid))
        u32.PostQuitMessage(0)
        return 0
    return u32.DefWindowProcW(h, msg, wp, lp)


proc = WNDPROC(wndproc)  # keep a reference or it gets garbage collected
hinst = k32.GetModuleHandleW(None)
u32.RegisterClassW(ctypes.byref(WNDCLASS(0, proc, 0, 0, hinst, None, None, None, None, "winwid")))
# LAYERED | TRANSPARENT (click-through) | TOOLWINDOW (no taskbar button) | NOACTIVATE
hwnd = u32.CreateWindowExW(0x80000 | 0x20 | 0x80 | 0x8000000, "winwid", "winwid", 0x80000000,
                           POS.x, POS.y, W, H, None, None, hinst, None)
refresh()
u32.ShowWindow(hwnd, 4)  # SW_SHOWNOACTIVATE
u32.SetWindowPos(hwnd, w.HWND(1), 0, 0, 0, 0, 0x13)  # HWND_BOTTOM, NOMOVE|NOSIZE|NOACTIVATE

menu = u32.CreatePopupMenu()
u32.AppendMenuW(menu, 0, ID_QUIT, "Salir")
nid = NOTIFYICON(ctypes.sizeof(NOTIFYICON), hwnd, 1, 0x7, WM_TRAY, icon, "winwid")  # MESSAGE|ICON|TIP
add_tray()

msg = w.MSG()
while u32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
    u32.TranslateMessage(ctypes.byref(msg))
    u32.DispatchMessageW(ctypes.byref(msg))
