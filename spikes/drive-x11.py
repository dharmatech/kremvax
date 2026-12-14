"""Drive one X11 window with XTest and capture it, for checking the GUI.

GPUI reads the mouse through XInput2, which XSendEvent cannot fake, so this
uses XTest. Run it against a private X server, not your desktop's: XTest
moves that server's pointer, and on GNOME the desktop's XWayland may ask
for remote-control permission. A rootful Xwayland works:

    Xwayland :7 -geometry 2900x1900 -decorate -noreset &
    env -u WAYLAND_DISPLAY DISPLAY=:7 GPUI_X11_SCALE_FACTOR=2 kremvax-gui --home /tmp/k-alice &
    DISPLAY=:7 python3 spikes/drive-x11.py Kremvax click 600 330 wait 1 shot out.png

Commands run in order. Coordinates are pixels within the window:

    click X Y         left click
    double X Y        double click
    move X Y          move the pointer
    scroll X Y N      scroll N steps down (negative: up)
    type TEXT         type text (\\n is Enter)
    key NAME          press a key, such as Return, Tab or ctrl+a
    wait SECONDS      pause
    shot FILE.png     capture the window

Needs libX11, libXtst and Pillow.
"""

import ctypes
import ctypes.util
import importlib.util
import os
import sys
import time

spec = importlib.util.spec_from_file_location(
    "capture", os.path.join(os.path.dirname(os.path.abspath(__file__)), "capture-x11.py"))
capture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(capture)
X, Window = capture.X, capture.Window

XTST = ctypes.cdll.LoadLibrary(ctypes.util.find_library("Xtst") or "libXtst.so.6")
XTST.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
XTST.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
XTST.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
X.XTranslateCoordinates.argtypes = [
    ctypes.c_void_p, Window, Window, ctypes.c_int, ctypes.c_int,
    ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int), ctypes.POINTER(Window),
]
X.XStringToKeysym.restype = ctypes.c_ulong
X.XStringToKeysym.argtypes = [ctypes.c_char_p]
X.XKeysymToKeycode.restype = ctypes.c_ubyte
X.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
X.XkbKeycodeToKeysym.restype = ctypes.c_ulong
X.XkbKeycodeToKeysym.argtypes = [ctypes.c_void_p, ctypes.c_ubyte, ctypes.c_int, ctypes.c_int]
X.XSetInputFocus.argtypes = [ctypes.c_void_p, Window, ctypes.c_int, ctypes.c_ulong]
X.XRaiseWindow.argtypes = [ctypes.c_void_p, Window]
X.XFlush.argtypes = [ctypes.c_void_p]
X.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]

# Characters whose keysym name is not the character itself.
NAMES = {
    " ": "space", "\n": "Return", "\t": "Tab", ".": "period", ",": "comma",
    ":": "colon", ";": "semicolon", ">": "greater", "<": "less", "*": "asterisk",
    "`": "grave", "-": "minus", "_": "underscore", "/": "slash", "?": "question",
    "!": "exclam", "'": "apostrophe", '"': "quotedbl", "(": "parenleft",
    ")": "parenright", "[": "bracketleft", "]": "bracketright", "=": "equal",
    "+": "plus", "#": "numbersign", "@": "at", "&": "ampersand", "%": "percent",
    "$": "dollar", "^": "asciicircum", "~": "asciitilde", "|": "bar",
    "\\": "backslash", "{": "braceleft", "}": "braceright",
}
MODIFIERS = {"ctrl": "Control_L", "shift": "Shift_L", "alt": "Alt_L", "super": "Super_L"}


class Driver:
    def __init__(self, needle):
        self.d = X.XOpenDisplay(None)
        if not self.d:
            sys.exit("cannot open X display")
        self.root = X.XDefaultRootWindow(self.d)
        atoms = [X.XInternAtom(self.d, b"_NET_WM_NAME", 0), X.XInternAtom(self.d, b"WM_NAME", 0)]
        self.window = capture.find(self.d, self.root, needle, atoms)
        if not self.window:
            sys.exit(f"no window titled like {needle!r}")
        X.XRaiseWindow(self.d, self.window)
        X.XSetInputFocus(self.d, self.window, 1, 0)  # RevertToPointerRoot, CurrentTime
        X.XSync(self.d, 0)

    def to_root(self, x, y):
        rx, ry, child = ctypes.c_int(), ctypes.c_int(), Window()
        X.XTranslateCoordinates(self.d, self.window, self.root, x, y,
                                ctypes.byref(rx), ctypes.byref(ry), ctypes.byref(child))
        return rx.value, ry.value

    def move(self, x, y):
        rx, ry = self.to_root(x, y)
        XTST.XTestFakeMotionEvent(self.d, -1, rx, ry, 0)
        X.XSync(self.d, 0)
        time.sleep(0.05)

    def button(self, b):
        XTST.XTestFakeButtonEvent(self.d, b, 1, 0)
        X.XSync(self.d, 0)
        time.sleep(0.03)
        XTST.XTestFakeButtonEvent(self.d, b, 0, 0)
        X.XSync(self.d, 0)
        time.sleep(0.05)

    def keycode(self, name):
        sym = X.XStringToKeysym(name.encode())
        if not sym:
            sys.exit(f"unknown key {name!r}")
        code = X.XKeysymToKeycode(self.d, sym)
        if not code:
            sys.exit(f"no key for {name!r} in this keymap")
        shifted = X.XkbKeycodeToKeysym(self.d, code, 0, 0) != sym
        return code, shifted

    def press(self, codes):
        for c in codes:
            XTST.XTestFakeKeyEvent(self.d, c, 1, 0)
        for c in reversed(codes):
            XTST.XTestFakeKeyEvent(self.d, c, 0, 0)
        X.XSync(self.d, 0)
        time.sleep(0.02)

    def key(self, combo):
        *mods, name = combo.split("+")
        code, shifted = self.keycode(name)
        codes = [self.keycode(MODIFIERS[m])[0] for m in mods]
        if shifted and "shift" not in mods:
            codes.append(self.keycode("Shift_L")[0])
        self.press(codes + [code])

    def type(self, text):
        for ch in text:
            self.key(NAMES.get(ch, ch))

    def shot(self, out):
        attrs = capture.XWindowAttributes()
        X.XGetWindowAttributes(self.d, self.window, ctypes.byref(attrs))
        image = X.XGetImage(self.d, self.window, 0, 0, attrs.width, attrs.height, 0xFFFFFFFF, 2)
        if not image:
            sys.exit("XGetImage failed")
        img = image.contents
        data = ctypes.string_at(img.data, img.bytes_per_line * img.height)
        capture.Image.frombuffer("RGB", (img.width, img.height), data, "raw", "BGRX",
                                 img.bytes_per_line, 1).save(out)
        print(f"saved {out} ({img.width}x{img.height})")


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    drv = Driver(sys.argv[1])
    args = sys.argv[2:]
    while args:
        cmd = args.pop(0)
        if cmd in ("click", "double", "move"):
            x, y = int(args.pop(0)), int(args.pop(0))
            drv.move(x, y)
            for _ in range({"click": 1, "double": 2, "move": 0}[cmd]):
                drv.button(1)
        elif cmd == "scroll":
            x, y, n = int(args.pop(0)), int(args.pop(0)), int(args.pop(0))
            drv.move(x, y)
            for _ in range(abs(n)):
                drv.button(5 if n > 0 else 4)
        elif cmd == "type":
            drv.type(args.pop(0).replace("\\n", "\n"))
        elif cmd == "key":
            drv.key(args.pop(0))
        elif cmd == "wait":
            time.sleep(float(args.pop(0)))
        elif cmd == "shot":
            drv.shot(args.pop(0))
        else:
            sys.exit(f"unknown command {cmd!r}")


if __name__ == "__main__":
    main()
