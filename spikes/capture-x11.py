"""Capture one X11 window to a PNG, by part of its title.

Used by the GUI spike, because GPUI cannot capture its own window on Linux.
Run the app on XWayland (WAYLAND_DISPLAY unset), then:

    python3 spikes/capture-x11.py "Kremvax spike" out.png

Needs only libX11 and Pillow.
"""

import ctypes
import ctypes.util
import sys

from PIL import Image

X = ctypes.cdll.LoadLibrary(ctypes.util.find_library("X11") or "libX11.so.6")
Window = ctypes.c_ulong
Atom = ctypes.c_ulong


class XWindowAttributes(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_int), ("y", ctypes.c_int),
        ("width", ctypes.c_int), ("height", ctypes.c_int),
        ("border_width", ctypes.c_int), ("depth", ctypes.c_int),
        ("visual", ctypes.c_void_p), ("root", Window),
        ("class", ctypes.c_int), ("bit_gravity", ctypes.c_int),
        ("win_gravity", ctypes.c_int), ("backing_store", ctypes.c_int),
        ("backing_planes", ctypes.c_ulong), ("backing_pixel", ctypes.c_ulong),
        ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong),
        ("map_installed", ctypes.c_int), ("map_state", ctypes.c_int),
        ("all_event_masks", ctypes.c_long), ("your_event_mask", ctypes.c_long),
        ("do_not_propagate_mask", ctypes.c_long), ("override_redirect", ctypes.c_int),
        ("screen", ctypes.c_void_p),
    ]


class XImage(ctypes.Structure):
    _fields_ = [
        ("width", ctypes.c_int), ("height", ctypes.c_int),
        ("xoffset", ctypes.c_int), ("format", ctypes.c_int),
        ("data", ctypes.c_void_p), ("byte_order", ctypes.c_int),
        ("bitmap_unit", ctypes.c_int), ("bitmap_bit_order", ctypes.c_int),
        ("bitmap_pad", ctypes.c_int), ("depth", ctypes.c_int),
        ("bytes_per_line", ctypes.c_int), ("bits_per_pixel", ctypes.c_int),
        ("red_mask", ctypes.c_ulong), ("green_mask", ctypes.c_ulong),
        ("blue_mask", ctypes.c_ulong),
    ]


X.XOpenDisplay.restype = ctypes.c_void_p
X.XOpenDisplay.argtypes = [ctypes.c_char_p]
X.XDefaultRootWindow.restype = Window
X.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
X.XInternAtom.restype = Atom
X.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
X.XQueryTree.argtypes = [
    ctypes.c_void_p, Window, ctypes.POINTER(Window), ctypes.POINTER(Window),
    ctypes.POINTER(ctypes.POINTER(Window)), ctypes.POINTER(ctypes.c_uint),
]
X.XGetWindowProperty.argtypes = [
    ctypes.c_void_p, Window, Atom, ctypes.c_long, ctypes.c_long, ctypes.c_int, Atom,
    ctypes.POINTER(Atom), ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_ulong),
    ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_void_p),
]
X.XGetWindowAttributes.argtypes = [ctypes.c_void_p, Window, ctypes.POINTER(XWindowAttributes)]
X.XGetImage.restype = ctypes.POINTER(XImage)
X.XGetImage.argtypes = [
    ctypes.c_void_p, Window, ctypes.c_int, ctypes.c_int, ctypes.c_uint, ctypes.c_uint,
    ctypes.c_ulong, ctypes.c_int,
]


def title(display, window, atoms):
    for atom in atoms:
        kind, fmt = Atom(), ctypes.c_int()
        count, after, data = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.c_void_p()
        ok = X.XGetWindowProperty(display, window, atom, 0, 1024, 0, 0, ctypes.byref(kind),
                                  ctypes.byref(fmt), ctypes.byref(count), ctypes.byref(after),
                                  ctypes.byref(data))
        if ok == 0 and data.value and count.value:
            return ctypes.string_at(data.value, count.value).decode("utf-8", "replace")
    return ""


def find(display, window, needle, atoms, depth=0):
    if needle in title(display, window, atoms):
        return window
    if depth > 3:
        return None
    root, parent = Window(), Window()
    children, n = ctypes.POINTER(Window)(), ctypes.c_uint()
    if not X.XQueryTree(display, window, ctypes.byref(root), ctypes.byref(parent),
                        ctypes.byref(children), ctypes.byref(n)):
        return None
    for i in range(n.value):
        found = find(display, children[i], needle, atoms, depth + 1)
        if found:
            return found
    return None


def main():
    needle, out = sys.argv[1], sys.argv[2]
    display = X.XOpenDisplay(None)
    if not display:
        sys.exit("cannot open X display")
    atoms = [X.XInternAtom(display, b"_NET_WM_NAME", 0), X.XInternAtom(display, b"WM_NAME", 0)]
    window = find(display, X.XDefaultRootWindow(display), needle, atoms)
    if not window:
        sys.exit(f"no window titled like {needle!r}")
    attrs = XWindowAttributes()
    X.XGetWindowAttributes(display, window, ctypes.byref(attrs))
    image = X.XGetImage(display, window, 0, 0, attrs.width, attrs.height, ~0 & 0xFFFFFFFF, 2)
    if not image:
        sys.exit("XGetImage failed")
    img = image.contents
    data = ctypes.string_at(img.data, img.bytes_per_line * img.height)
    Image.frombuffer("RGB", (img.width, img.height), data, "raw", "BGRX",
                     img.bytes_per_line, 1).save(out)
    print(f"saved {out} ({img.width}x{img.height})")


if __name__ == "__main__":
    main()
