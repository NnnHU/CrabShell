#!/usr/bin/env python3
"""Send keys and mouse events to an X window, the way a keyboard and a mouse would.

Usage:
  drive.py WINDOW_ID KEY...                       characters, or keysym names with
                                                  S-, C-, M- in front: Return, C-c, C-S-v
  drive.py WINDOW_ID --move X Y
  drive.py WINDOW_ID --click X Y [BUTTON]         1 left, 2 middle, 3 right
  drive.py WINDOW_ID --clicks X Y COUNT           double and triple clicks
  drive.py WINDOW_ID --drag X0 Y0 X1 Y1 [BUTTON]
  drive.py WINDOW_ID --wheel X Y LINES            positive scrolls up

Coordinates are pixels from the window's top left corner. A key goes out only
while `WINDOW_ID` has the keyboard focus, so that nothing lands in another window.
Requires XTest (`python3-xlib` is not needed; X11 and Xtst are loaded with ctypes).
"""

import ctypes
import ctypes.util
import subprocess
import sys
import time

from ctypes import POINTER, byref, c_char_p, c_int, c_uint, c_ulong, c_ubyte, c_void_p

x11 = ctypes.cdll.LoadLibrary(ctypes.util.find_library("X11"))
xtst = ctypes.cdll.LoadLibrary(ctypes.util.find_library("Xtst"))
x11.XOpenDisplay.restype, x11.XOpenDisplay.argtypes = c_void_p, [c_char_p]
x11.XStringToKeysym.restype, x11.XStringToKeysym.argtypes = c_ulong, [c_char_p]
x11.XGetInputFocus.argtypes = [c_void_p, POINTER(c_ulong), POINTER(c_int)]
x11.XDisplayKeycodes.argtypes = [c_void_p, POINTER(c_int), POINTER(c_int)]
x11.XGetKeyboardMapping.restype = POINTER(c_ulong)
x11.XGetKeyboardMapping.argtypes = [c_void_p, c_ubyte, c_int, POINTER(c_int)]
x11.XFlush.argtypes = [c_void_p]
x11.XCloseDisplay.argtypes = [c_void_p]
xtst.XTestFakeKeyEvent.argtypes = [c_void_p, c_uint, c_int, c_ulong]
xtst.XTestFakeMotionEvent.argtypes = [c_void_p, c_int, c_int, c_int, c_ulong]
xtst.XTestFakeButtonEvent.argtypes = [c_void_p, c_uint, c_int, c_ulong]

window = int(sys.argv[1], 0)
display = x11.XOpenDisplay(None)


def keysym(name):
    return x11.XStringToKeysym(name.encode())


# Which keycode and keyboard level (plain, Shift, AltGr, Shift+AltGr) make which keysym.
first, last, per = c_int(), c_int(), c_int()
x11.XDisplayKeycodes(display, byref(first), byref(last))
syms = x11.XGetKeyboardMapping(display, first.value, last.value - first.value + 1, byref(per))
count = (last.value - first.value + 1) * per.value
table = [syms[i] for i in range(count)]


def find(wanted):
    for code in range(first.value, last.value + 1):
        for level in range(per.value):
            if table[(code - first.value) * per.value + level] == wanted:
                return code, level
    return None


MODIFIERS = {"S": keysym("Shift_L"), "C": keysym("Control_L"), "M": keysym("Alt_L")}


def key(code, pressed):
    xtst.XTestFakeKeyEvent(display, code, pressed, 0)
    x11.XFlush(display)


def button(number, pressed):
    xtst.XTestFakeButtonEvent(display, number, pressed, 0)
    x11.XFlush(display)


def move(x, y):
    xtst.XTestFakeMotionEvent(display, -1, origin[0] + x, origin[1] + y, 0)
    x11.XFlush(display)


def send(name):
    held = []
    while len(name) > 2 and name[1] == "-":
        held.append(find(MODIFIERS[name[0]])[0])
        name = name[2:]
    # One character is named by itself; anything else is a keysym's name.
    wanted = keysym(name) if len(name) > 1 else ord(name)
    code, level = find(wanted)
    if level % 2:
        held.append(find(MODIFIERS["S"])[0])
    if level >= 2:
        held.append(find(keysym("ISO_Level3_Shift"))[0] if find(keysym("ISO_Level3_Shift")) else find(keysym("Mode_switch"))[0])
    focus, revert = c_ulong(), c_int()
    x11.XGetInputFocus(display, byref(focus), byref(revert))
    if focus.value != window:
        sys.exit(f"window {window:#x} lost the keyboard focus to {focus.value:#x}; stopped before {name!r}")
    for held_code in held:
        key(held_code, 1)
    key(code, 1)
    key(code, 0)
    for held_code in reversed(held):
        key(held_code, 0)
    time.sleep(0.03)


def click(x, y, number=1):
    move(x, y)
    time.sleep(0.05)
    button(number, 1)
    time.sleep(0.03)
    button(number, 0)
    time.sleep(0.08)


args = sys.argv[2:]
if args and args[0].startswith("--"):
    origin = [0, 0]
    geometry = subprocess.run(["xwininfo", "-id", hex(window)], capture_output=True, text=True).stdout
    for side, name in enumerate(("Absolute upper-left X", "Absolute upper-left Y")):
        origin[side] = int([line for line in geometry.splitlines() if name in line][0].split(":")[1])
    action, *rest = args
    numbers = [int(value) for value in rest]
    if action == "--move":
        move(*numbers)
    elif action == "--click":
        click(*numbers)
    elif action == "--clicks":
        for _ in range(numbers[2]):
            click(*numbers[:2])
    elif action == "--drag":
        x0, y0, x1, y1 = numbers[:4]
        move(x0, y0)
        time.sleep(0.05)
        button(numbers[4] if len(numbers) > 4 else 1, 1)
        for step in range(1, 9):
            move(x0 + (x1 - x0) * step // 8, y0 + (y1 - y0) * step // 8)
            time.sleep(0.02)
        time.sleep(0.05)
        button(numbers[4] if len(numbers) > 4 else 1, 0)
        time.sleep(0.1)
    elif action == "--wheel":
        x, y, lines = numbers
        move(x, y)
        time.sleep(0.05)
        wheel_button = 4 if lines > 0 else 5
        for _ in range(abs(lines)):
            button(wheel_button, 1)
            time.sleep(0.03)
            button(wheel_button, 0)
            time.sleep(0.03)
else:
    for name in args:
        send(name)
x11.XFlush(display)
x11.XCloseDisplay(display)
