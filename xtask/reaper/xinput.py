#!/usr/bin/env python3
"""X11 helper for the REAPER scenarios that need the editor window (cargo xtask reaper-test; lane RH).

Talks to the display in $DISPLAY, which is always the Xvfb server `xvfb-run` started for REAPER: it refuses to run
anywhere else. Uses only the standard library (ctypes) with libX11 and libXtst, which Xvfb setups ship.

    xinput.py find <title-substring>         print "<window id> <x> <y> <w> <h>" of the top-level window
    xinput.py client <title-substring>       the same for its innermost (largest leaf) child: the plugin's own window
    xinput.py raise <title-substring>        stack the top-level window on top (there is no window manager)
    xinput.py click <x> <y>                  press and release button 1 at root coordinates
    xinput.py drag <x1> <y1> <x2> <y2>       press at 1, move in steps to 2, release
    xinput.py key <keysym-name>              press and release a key (e.g. z, Escape)
    xinput.py chord <modifier> <keysym-name> hold a modifier keysym, press and release a key, release it (lane SKD: the
                                             platform's Paste, `chord Control_L v`)
    xinput.py down <x> <y>                   move there and press button 1, holding it (lane PBU: hold an audition)
    xinput.py up <x> <y>                     move there and release button 1
    xinput.py stats <title-substring>        raise the window, then print "<distinct colours> <non-background fraction>"
                                             of the client window's pixels (sampled)
    xinput.py shot <png-path> [<title>]      write a PNG of the whole display, or of the client window of the window
                                             whose title has <title-substring> (a diagnostic: the pixels a click met)
    xinput.py dropfile <title> <x> <y> <file> [direct]
                                             drag <file> from a file manager and drop it at (x, y) of the client
                                             window (lane HRN): an XDND version 5 source on this connection, as
                                             drop-probe's (vendor/tests/drop-probe): it owns XdndSelection, sends
                                             XdndEnter, XdndPosition and, once accepted, XdndDrop to the outermost
                                             XdndAware window under the point (a Qt-style source; with `direct`, to
                                             the client window itself) and answers ConvertSelection with a
                                             text/uri-list. Prints what it heard; exit 0 when the drop finished
                                             accepted, 4 when it was refused or no answer came. Run it in the
                                             background from a REAPER script (starter_sound.lua): REAPER's own
                                             window answers XDND on REAPER's main thread, which a blocking
                                             os.execute holds (no XdndStatus then; measured)

Exit status 0 on success, 2 when the window is missing, 3 when it is not (yet) drawable, 1 on any other error.
"""
import ctypes
import ctypes.util
import os
import struct
import sys
import time
import zlib

DISPLAY = os.environ.get("DISPLAY", "")
# xvfb-run's displays are :99 and up ("-a" picks a free one); the real display is :0 or :1 on this machine.
if not DISPLAY.startswith(":") or not DISPLAY[1:].split(".")[0].isdigit() or int(DISPLAY[1:].split(".")[0]) < 50:
    sys.exit("xinput: refusing to run on DISPLAY=%r: only under xvfb-run" % DISPLAY)

x11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
xtst = ctypes.CDLL(ctypes.util.find_library("Xtst") or "libXtst.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XDefaultRootWindow.restype = ctypes.c_ulong
x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x11.XQueryTree.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong),
                           ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)), ctypes.POINTER(ctypes.c_uint)]
x11.XFree.argtypes = [ctypes.c_void_p]
x11.XFetchName.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_char_p)]
x11.XRaiseWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XFlush.argtypes = [ctypes.c_void_p]
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XTranslateCoordinates.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_int, ctypes.c_int,
                                      ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_ulong)]
xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]


class Attributes(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int), ("y", ctypes.c_int), ("width", ctypes.c_int), ("height", ctypes.c_int),
                ("border_width", ctypes.c_int), ("depth", ctypes.c_int), ("visual", ctypes.c_void_p),
                ("root", ctypes.c_ulong), ("klass", ctypes.c_int), ("bit_gravity", ctypes.c_int),
                ("win_gravity", ctypes.c_int), ("backing_store", ctypes.c_int), ("backing_planes", ctypes.c_ulong),
                ("backing_pixel", ctypes.c_ulong), ("save_under", ctypes.c_int), ("colormap", ctypes.c_ulong),
                ("map_installed", ctypes.c_int), ("map_state", ctypes.c_int), ("all_event_masks", ctypes.c_long),
                ("your_event_mask", ctypes.c_long), ("do_not_propagate_mask", ctypes.c_long),
                ("override_redirect", ctypes.c_int), ("screen", ctypes.c_void_p)]


class Image(ctypes.Structure):
    _fields_ = [("width", ctypes.c_int), ("height", ctypes.c_int), ("xoffset", ctypes.c_int), ("format", ctypes.c_int),
                ("data", ctypes.POINTER(ctypes.c_ubyte)), ("byte_order", ctypes.c_int), ("bitmap_unit", ctypes.c_int),
                ("bitmap_bit_order", ctypes.c_int), ("bitmap_pad", ctypes.c_int), ("depth", ctypes.c_int),
                ("bytes_per_line", ctypes.c_int), ("bits_per_pixel", ctypes.c_int)]


x11.XGetWindowAttributes.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(Attributes)]
x11.XGetImage.restype = ctypes.POINTER(Image)
x11.XGetImage.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint, ctypes.c_uint,
                          ctypes.c_ulong, ctypes.c_int]

# An X error (a window that went away between two calls, a read from an unviewable window) must not print a dump and
# kill the helper in the middle of a scenario: remember it and let the command fail with a status.
X_ERRORS = []
ERROR_HANDLER = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(lambda display, event: X_ERRORS.append(1) or 0)
x11.XSetErrorHandler.argtypes = [ctypes.c_void_p]
x11.XSetErrorHandler(ERROR_HANDLER)

dpy = x11.XOpenDisplay(None)
if not dpy:
    sys.exit("xinput: cannot open display %s" % DISPLAY)
root = x11.XDefaultRootWindow(dpy)


def children(window):
    r, p = ctypes.c_ulong(), ctypes.c_ulong()
    kids, n = ctypes.POINTER(ctypes.c_ulong)(), ctypes.c_uint()
    if not x11.XQueryTree(dpy, window, ctypes.byref(r), ctypes.byref(p), ctypes.byref(kids), ctypes.byref(n)):
        return []
    out = [kids[i] for i in range(n.value)]
    if kids:
        x11.XFree(kids)
    return out


def name(window):
    text = ctypes.c_char_p()
    if x11.XFetchName(dpy, window, ctypes.byref(text)) and text.value:
        return text.value.decode("utf-8", "replace")
    return ""


def geometry(window):
    """(x, y, w, h) in root coordinates, and whether the window is viewable."""
    a = Attributes()
    x11.XGetWindowAttributes(dpy, window, ctypes.byref(a))
    ox, oy, child = ctypes.c_int(), ctypes.c_int(), ctypes.c_ulong()
    x11.XTranslateCoordinates(dpy, window, root, 0, 0, ctypes.byref(ox), ctypes.byref(oy), ctypes.byref(child))
    return ox.value, oy.value, a.width, a.height, a.map_state == 2


def find(substring):
    for window in children(root):
        if substring in name(window):
            return window
    sys.exit(2)


def leaf(window):
    """The largest descendant that has no children: the plugin's own window inside REAPER's frame."""
    kids = children(window)
    if not kids:
        return window
    best = max(kids, key=lambda k: geometry(k)[2] * geometry(k)[3])
    return leaf(best)


def pause(seconds=0.02):
    x11.XFlush(dpy)
    time.sleep(seconds)


def move(x, y):
    xtst.XTestFakeMotionEvent(dpy, -1, int(x), int(y), 0)
    pause()


def button(down):
    xtst.XTestFakeButtonEvent(dpy, 1, 1 if down else 0, 0)
    pause()


def write_png(path, width, height, rows):
    """A truecolour PNG from `rows`, each `width` RGB triples as bytes (standard library only)."""
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)
    raw = b"".join(b"\x00" + row for row in rows)
    with open(path, "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                  + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b""))


def shot(path, window):
    """Writes `window`'s pixels as a PNG (a ZPixmap of 32 bits per pixel, blue first: what Xvfb serves)."""
    x, y, w, h, viewable = geometry(window)
    if not viewable or w < 1 or h < 1:
        sys.exit(3)
    img = x11.XGetImage(dpy, window, 0, 0, w, h, 0xFFFFFFFF, 2)
    x11.XSync(dpy, 0)
    if not img or X_ERRORS:
        sys.exit(3)
    im = img.contents
    stride, bpp = im.bytes_per_line, im.bits_per_pixel // 8
    if bpp not in (3, 4):
        sys.exit("xinput: shot needs 24 or 32 bits per pixel, got %d" % (bpp * 8))
    raw = ctypes.string_at(im.data, stride * h)
    rows = []
    for row in range(h):
        line = raw[row * stride:row * stride + w * bpp]
        rgb = bytearray(w * 3)
        rgb[0::3] = line[2::bpp]
        rgb[1::3] = line[1::bpp]
        rgb[2::3] = line[0::bpp]
        rows.append(bytes(rgb))
    write_png(path, w, h, rows)


# ---- XDND (lane HRN): a drag source like a file manager's ----------------------------------------------------------

x11.XInternAtom.restype = ctypes.c_ulong
x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x11.XCreateSimpleWindow.restype = ctypes.c_ulong
x11.XCreateSimpleWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint,
                                    ctypes.c_uint, ctypes.c_uint, ctypes.c_ulong, ctypes.c_ulong]
x11.XDestroyWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XSetSelectionOwner.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong]
x11.XGetSelectionOwner.restype = ctypes.c_ulong
x11.XGetSelectionOwner.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p]
x11.XChangeProperty.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_int,
                                ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
x11.XPending.argtypes = [ctypes.c_void_p]
x11.XNextEvent.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
x11.XGetWindowProperty.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_long, ctypes.c_long,
                                   ctypes.c_int, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong),
                                   ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_ulong),
                                   ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.POINTER(ctypes.c_ubyte))]

x11.XSelectInput.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_long]

CLIENT_MESSAGE, SELECTION_REQUEST, SELECTION_NOTIFY, PROPERTY_NOTIFY = 33, 30, 31, 28
PROPERTY_CHANGE_MASK = 1 << 22


def atom(text):
    return x11.XInternAtom(dpy, text.encode(), 0)


def aware(window):
    """The window's XdndAware version, or None."""
    kind, fmt, n, after = ctypes.c_ulong(), ctypes.c_int(), ctypes.c_ulong(), ctypes.c_ulong()
    data = ctypes.POINTER(ctypes.c_ubyte)()
    ok = x11.XGetWindowProperty(dpy, window, atom("XdndAware"), 0, 1, 0, 4, ctypes.byref(kind), ctypes.byref(fmt),
                                ctypes.byref(n), ctypes.byref(after), ctypes.byref(data))
    version = None
    if ok == 0 and n.value >= 1 and fmt.value == 32:
        version = ctypes.cast(data, ctypes.POINTER(ctypes.c_ulong))[0]
    if data:
        x11.XFree(data)
    return version


def outermost_aware(x, y):
    """The outermost viewable XdndAware window under root point (x, y), searching down from the root (Qt's way)."""
    window = root
    while True:
        under = None
        for kid in reversed(children(window)):  # the topmost first
            kx, ky, kw, kh, viewable = geometry(kid)
            if viewable and kx <= x < kx + kw and ky <= y < ky + kh:
                under = kid
                break
        if under is None:
            return None
        if aware(under) is not None:
            return under
        window = under


def client_message(target, kind, data):
    event = (ctypes.c_long * 24)()
    raw = ctypes.cast(event, ctypes.POINTER(ctypes.c_ulong))
    struct.pack_into("i", event, 0, CLIENT_MESSAGE)
    raw[4] = target          # window
    raw[5] = kind            # message_type
    struct.pack_into("i", event, 48, 32)  # format
    for i, v in enumerate(data):
        raw[7 + i] = v
    x11.XSendEvent(dpy, target, 0, 0, event)
    x11.XFlush(dpy)


def server_time(window):
    """A server timestamp, from a zero-length property append (ICCCM 2.1), as drop-probe and real drag sources stamp
    their XdndPosition and XdndDrop (not CurrentTime, 0)."""
    stamp = atom("ENTH_XINPUT_STAMP")
    x11.XChangeProperty(dpy, window, stamp, atom("STRING"), 8, 2, b"", 0)  # PropModeAppend
    x11.XFlush(dpy)
    event = (ctypes.c_long * 24)()
    raw = ctypes.cast(event, ctypes.POINTER(ctypes.c_ulong))
    until = time.time() + 2.0
    while time.time() < until:
        while x11.XPending(dpy):
            x11.XNextEvent(dpy, event)
            if struct.unpack_from("i", event, 0)[0] == PROPERTY_NOTIFY and raw[4] == window and raw[5] == stamp:
                return raw[6]
        time.sleep(0.005)
    return 0


def drop_file(title, x, y, path, direct):
    client = leaf(find(title))
    cx, cy, _, _, _ = geometry(client)
    rx, ry = cx + int(x), cy + int(y)
    target = client if direct else outermost_aware(rx, ry)
    if target is None:
        print("no XdndAware window under (%d, %d)" % (rx, ry))
        return 4
    print("drop at (%d, %d) on the root, target %#x %r (XdndAware %s), client %#x" % (
        rx, ry, target, name(target), aware(target), client))
    source = x11.XCreateSimpleWindow(dpy, root, 0, 0, 1, 1, 0, 0, 0)
    x11.XSelectInput(dpy, source, PROPERTY_CHANGE_MASK)
    uri_list, selection = atom("text/uri-list"), atom("XdndSelection")
    action = atom("XdndActionCopy")
    stamp = server_time(source)
    x11.XSetSelectionOwner(dpy, selection, source, stamp)
    owned = x11.XGetSelectionOwner(dpy, selection) == source
    uri = ("file://" + os.path.abspath(path).replace("%", "%25").replace(" ", "%20") + "\r\n").encode()
    client_message(target, atom("XdndEnter"), [source, 5 << 24, uri_list, 0, 0])
    client_message(target, atom("XdndPosition"), [source, 0, (rx << 16) | ry, stamp, action])
    requestors = []
    event = (ctypes.c_long * 24)()
    raw = ctypes.cast(event, ctypes.POINTER(ctypes.c_ulong))

    def serve():
        """Answers one ConvertSelection; returns ("status", accept) / ("finished", accepted) for a client message."""
        x11.XNextEvent(dpy, event)
        kind = struct.unpack_from("i", event, 0)[0]
        if kind == SELECTION_REQUEST:
            requestor, sel, want, prop, when = raw[5], raw[6], raw[7], raw[8], raw[9]
            requestors.append(requestor)
            reply = (ctypes.c_long * 24)()
            out = ctypes.cast(reply, ctypes.POINTER(ctypes.c_ulong))
            struct.pack_into("i", reply, 0, SELECTION_NOTIFY)
            out[4], out[5], out[6], out[8] = requestor, sel, want, when
            if want == uri_list and prop:
                x11.XChangeProperty(dpy, requestor, prop, uri_list, 8, 0, uri, len(uri))
                out[7] = prop
            else:
                out[7] = 0
            x11.XSendEvent(dpy, requestor, 0, 0, reply)
            x11.XFlush(dpy)
        elif kind == CLIENT_MESSAGE:
            what = raw[5]
            if what == atom("XdndStatus"):
                return ("status", bool(raw[8] & 1), raw[7])
            if what == atom("XdndFinished"):
                return ("finished", bool(raw[8] & 1), raw[7])
        return None

    def wait_for(kind, seconds):
        until = time.time() + seconds
        while time.time() < until:
            while x11.XPending(dpy):
                got = serve()
                if got and got[0] == kind:
                    return got
            time.sleep(0.01)
        return None

    status = wait_for("status", 3.0)
    print("server time %d; selection owned %s; XdndStatus %s" % (stamp, owned, "none" if status is None else
                                                  "accept %s from %#x" % (status[1], status[2])))
    if not status or not status[1]:
        client_message(target, atom("XdndLeave"), [source, 0, 0, 0, 0])
        x11.XDestroyWindow(dpy, source)
        x11.XFlush(dpy)
        return 4
    client_message(target, atom("XdndDrop"), [source, 0, stamp, 0, 0])
    finished = wait_for("finished", 5.0)
    print("data requested by [%s]; XdndFinished %s" % (", ".join("%#x" % r for r in requestors), "none"
          if finished is None else "accepted %s from %#x" % (finished[1], finished[2])))
    # Keep answering a late request for a moment before the source goes away.
    until = time.time() + 0.3
    while time.time() < until:
        while x11.XPending(dpy):
            serve()
        time.sleep(0.01)
    x11.XDestroyWindow(dpy, source)
    x11.XFlush(dpy)
    return 0 if finished and finished[1] else 4


def main():
    args = sys.argv[1:]
    cmd = args[0] if args else ""
    if cmd in ("find", "client"):
        window = find(args[1])
        if cmd == "client":
            window = leaf(window)
        x, y, w, h, _ = geometry(window)
        print(window, x, y, w, h)
    elif cmd == "raise":
        x11.XRaiseWindow(dpy, find(args[1]))
        pause(0.1)
    elif cmd == "click":
        move(args[1], args[2])
        pause(0.05)
        button(True)
        pause(0.05)
        button(False)
    elif cmd == "drag":
        x1, y1, x2, y2 = (float(a) for a in args[1:5])
        move(x1, y1)
        pause(0.05)
        button(True)
        for i in range(1, 11):
            move(x1 + (x2 - x1) * i / 10, y1 + (y2 - y1) * i / 10)
        pause(0.05)
        button(False)
    elif cmd in ("down", "up"):
        move(args[1], args[2])
        pause(0.05)
        button(cmd == "down")
    elif cmd == "key":
        code = x11.XKeysymToKeycode(dpy, x11.XStringToKeysym(args[1].encode()))
        xtst.XTestFakeKeyEvent(dpy, code, 1, 0)
        pause(0.05)
        xtst.XTestFakeKeyEvent(dpy, code, 0, 0)
        pause()
    elif cmd == "chord":
        mod = x11.XKeysymToKeycode(dpy, x11.XStringToKeysym(args[1].encode()))
        code = x11.XKeysymToKeycode(dpy, x11.XStringToKeysym(args[2].encode()))
        xtst.XTestFakeKeyEvent(dpy, mod, 1, 0)
        pause(0.05)
        xtst.XTestFakeKeyEvent(dpy, code, 1, 0)
        pause(0.05)
        xtst.XTestFakeKeyEvent(dpy, code, 0, 0)
        pause(0.05)
        xtst.XTestFakeKeyEvent(dpy, mod, 0, 0)
        pause()
    elif cmd == "dropfile":
        sys.exit(drop_file(args[1], args[2], args[3], args[4], len(args) > 5 and args[5] == "direct"))
    elif cmd == "stats":
        top = find(args[1])
        window = leaf(top)
        x, y, w, h, viewable = geometry(window)
        if not viewable or w < 16 or h < 16:
            sys.exit(3)
        # A window under another one reads back the other one's pixels, so stack it first and give it a moment to
        # repaint the exposed part.
        x11.XRaiseWindow(dpy, top)
        pause(0.15)
        img = x11.XGetImage(dpy, window, 0, 0, w, h, 0xFFFFFFFF, 2)
        x11.XSync(dpy, 0)
        if not img or X_ERRORS:
            sys.exit(3)
        im = img.contents
        stride, bpp = im.bytes_per_line, im.bits_per_pixel // 8
        raw = ctypes.string_at(im.data, stride * h)
        colours, counts = {}, 0
        step = 4
        for row in range(0, h, step):
            line = raw[row * stride:row * stride + w * bpp]
            for col in range(0, w, step):
                px = line[col * bpp:(col + 1) * bpp]
                colours[px] = colours.get(px, 0) + 1
                counts += 1
        background = max(colours.values())
        print(len(colours), "%.4f" % (1.0 - background / counts))
    elif cmd == "shot":
        if len(args) > 2:
            top = find(args[2])
            x11.XRaiseWindow(dpy, top)
            pause(0.1)
            shot(args[1], leaf(top))
        else:
            shot(args[1], root)
    else:
        sys.exit(__doc__)
    x11.XSync(dpy, 0)


main()
