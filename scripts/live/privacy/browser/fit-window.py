#!/usr/bin/env python3
"""Fit a normal Mozilla window into the current X screen, as the browser UID.

Use the window manager's real frame extents, not a guessed VM resolution or a
content viewport preference. This private X session uses a single screen.
"""
import sys
import time

from Xlib import X, Xatom, display, error

INSTANCES = {"navigator", "librewolf", "firefox", "tor browser"}


def normal_browser(window, wm_type, normal_type):
    if window.get_attributes().map_state != X.IsViewable:
        return False
    geometry = window.get_geometry()
    if geometry.width < 100 or geometry.height < 100:
        return False
    wm_class = window.get_wm_class()
    if not wm_class or wm_class[0].lower() not in INSTANCES:
        return False
    if window.get_wm_transient_for() is not None:
        return False
    types = window.get_full_property(wm_type, Xatom.ATOM)
    return types is None or normal_type in types.value


def browser_frames(connection, root):
    wm_type = connection.intern_atom("_NET_WM_WINDOW_TYPE")
    normal_type = connection.intern_atom("_NET_WM_WINDOW_TYPE_NORMAL")
    # TWM reparents the client into a root-level frame. Only consider mapped
    # Mozilla top-level windows, never the progress dialog or child widgets.
    for frame in root.query_tree().children:
        try:
            if normal_browser(frame, wm_type, normal_type):
                yield frame, frame
                continue
            for child in frame.query_tree().children:
                if normal_browser(child, wm_type, normal_type):
                    yield frame, child
        except error.XError:
            # Windows may disappear between the tree and attribute queries.
            continue


def fit(connection, root, frame, window):
    screen = root.get_geometry()
    for attempt in range(5):
        outer = frame.get_geometry()
        inner = window.get_geometry()
        border = outer.border_width
        # Frame width/height include the title bar, not their external border.
        width = max(1, screen.width - (outer.width + 2 * border - inner.width))
        height = max(1, screen.height - (outer.height + 2 * border - inner.height))
        if (outer.x == 0 and outer.y == 0
                and outer.width + 2 * border <= screen.width
                and outer.height + 2 * border <= screen.height
                and screen.width - (outer.width + 2 * border) <= 8
                and screen.height - (outer.height + 2 * border) <= 8):
            return True
        if attempt == 4:
            break
        # ICCCM ConfigureRequest: TWM applies the client's gravity and size
        # hints. Its NorthWest gravity places the frame one border width
        # before the requested origin. Leave room for the actual decorations,
        # including the close button.
        window.configure(x=border, y=border, width=width, height=height)
        connection.sync()
        time.sleep(0.15)
    # Some Mozilla builds may enforce a minimum size on very small displays.
    # Do not strand the user on a blank screen if the browser is still mapped.
    return False


def main():
    connection = display.Display()
    try:
        root = connection.screen().root
        for frame, window in browser_frames(connection, root):
            # Under TWM the browser must be reparented before resizing it;
            # the next readiness poll can try again if it has just mapped.
            if frame == window:
                continue
            try:
                return 0 if fit(connection, root, frame, window) else 2
            except error.XError:
                continue
        return 1
    finally:
        connection.close()


if __name__ == "__main__":
    sys.exit(main())
