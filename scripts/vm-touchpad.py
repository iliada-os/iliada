"""A virtual touchpad for the dev VM, to try trackpad gestures without one.

The dev VM has no touchpad, so COSMIC Settings hides its Touchpad page and
gestures cannot be tried. This makes one through uinput (run it as root in
the VM, with a Python that has evdev), then waits for commands on
/tmp/touchpad.fifo:

    echo right > /tmp/touchpad.fifo   # three fingers right
    left | right | up | down          # three-finger swipes
    pinch                             # thumb and three fingers
    move DX DY                        # one finger moves the pointer
    tap                               # one-finger tap (a click)
    scroll-up | scroll-down           # two-finger scroll
    quit
"""
import os, sys, time
from evdev import UInput, AbsInfo, ecodes as e

W, H, RES = 1200, 800, 12  # 100 x 66 mm
caps = {
    e.EV_KEY: [e.BTN_LEFT, e.BTN_TOOL_FINGER, e.BTN_TOUCH, e.BTN_TOOL_DOUBLETAP,
               e.BTN_TOOL_TRIPLETAP, e.BTN_TOOL_QUADTAP, e.BTN_TOOL_QUINTTAP],
    e.EV_ABS: [
        (e.ABS_X, AbsInfo(0, 0, W, 0, 0, RES)),
        (e.ABS_Y, AbsInfo(0, 0, H, 0, 0, RES)),
        (e.ABS_MT_SLOT, AbsInfo(0, 0, 4, 0, 0, 0)),
        (e.ABS_MT_TRACKING_ID, AbsInfo(0, 0, 65535, 0, 0, 0)),
        (e.ABS_MT_POSITION_X, AbsInfo(0, 0, W, 0, 0, RES)),
        (e.ABS_MT_POSITION_Y, AbsInfo(0, 0, H, 0, 0, RES)),
    ],
}
TOOL = {1: e.BTN_TOOL_FINGER, 2: e.BTN_TOOL_DOUBLETAP, 3: e.BTN_TOOL_TRIPLETAP, 4: e.BTN_TOOL_QUADTAP}
ui = UInput(caps, name="Iliada test touchpad", vendor=0x1234, product=0x5678,
            input_props=[e.INPUT_PROP_POINTER, e.INPUT_PROP_BUTTONPAD])
track = [100]

def frame(points, first=False, last=False):
    for i, (x, y) in enumerate(points):
        ui.write(e.EV_ABS, e.ABS_MT_SLOT, i)
        if first:
            track[0] += 1
            ui.write(e.EV_ABS, e.ABS_MT_TRACKING_ID, track[0])
        if last:
            ui.write(e.EV_ABS, e.ABS_MT_TRACKING_ID, -1)
        else:
            ui.write(e.EV_ABS, e.ABS_MT_POSITION_X, int(x))
            ui.write(e.EV_ABS, e.ABS_MT_POSITION_Y, int(y))
    n = len(points)
    if first:
        ui.write(e.EV_KEY, e.BTN_TOUCH, 1)
        ui.write(e.EV_KEY, TOOL[n], 1)
    if last:
        ui.write(e.EV_KEY, e.BTN_TOUCH, 0)
        ui.write(e.EV_KEY, TOOL[n], 0)
    else:
        ui.write(e.EV_ABS, e.ABS_X, int(points[0][0]))
        ui.write(e.EV_ABS, e.ABS_Y, int(points[0][1]))
    ui.syn()

def gesture(start, step, steps=40):
    pts = list(start)
    frame(pts, first=True); time.sleep(0.03)
    for k in range(steps):
        pts = [step(p, k) for p in pts]
        frame(pts); time.sleep(0.012)
    time.sleep(0.03)
    frame(pts, last=True)

def swipe(dx, dy):
    row = [(500, 400), (600, 380), (700, 400)]
    gesture(row, lambda p, k: (p[0] + dx, p[1] + dy))

def pinch():
    c = (600, 420)
    hand = [(420, 250), (600, 210), (780, 250), (430, 640)]
    gesture(hand, lambda p, k: (p[0] + (c[0] - p[0]) * 0.04, p[1] + (c[1] - p[1]) * 0.04))

def move(dx, dy):
    gesture([(600, 400)], lambda p, k: (p[0] + dx, p[1] + dy), steps=20)

def scroll(dy):
    gesture([(560, 400), (660, 400)], lambda p, k: (p[0], p[1] + dy), steps=25)

def tap():
    frame([(600, 400)], first=True); time.sleep(0.05)
    frame([(600, 400)], last=True)

ACTIONS = {"tap": tap, "move-center": lambda: [move(12, 8) for _ in range(6)],
           "scroll-down": lambda: scroll(-12), "scroll-up": lambda: scroll(12),
"left": lambda: swipe(-14, 0), "right": lambda: swipe(14, 0),
           "up": lambda: swipe(0, -10), "down": lambda: swipe(0, 10), "pinch": pinch}

fifo = "/tmp/touchpad.fifo"
if os.path.exists(fifo):
    os.remove(fifo)
os.mkfifo(fifo, 0o666)
os.chmod(fifo, 0o666)
print("touchpad ready", flush=True)
while True:
    with open(fifo) as f:
        for line in f:
            cmd = line.strip()
            if cmd == "quit":
                sys.exit(0)
            if cmd.startswith("move "):
                _, dx, dy = cmd.split()
                move(float(dx), float(dy))
                print("did", cmd, flush=True)
            elif cmd in ACTIONS:
                ACTIONS[cmd]()
                print("did", cmd, flush=True)
