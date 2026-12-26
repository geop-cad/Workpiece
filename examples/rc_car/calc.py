"""The sums of the car: steering, gearing, speed, currents, run time, balance. `python3 calc.py` prints them; rc_car.py
takes the steering's positions from here. What is assumed is said where it stands."""
import math

WHEELBASE, KINGPIN_Y, ARM, ROD = 210.0, 49.0, (-21.0, -5.0), 88.0
SERVO_X, HORN, PIN_X = -5.0, 16.0, -21.0           # the servo's axis and the horn's pin, from the front axle
WHEEL_OUT, WHEEL_WIDE, WHEEL_R = 5.08, 26.0, 32.5  # the tyre's inner face from the kingpin
G = 9.81


def turned(p, a):
    c, s = math.cos(a), math.sin(a)
    return (c * p[0] - s * p[1], s * p[0] + c * p[1])


def bisect(f, lo, hi):
    a = f(lo)
    for _ in range(80):
        m = (lo + hi) / 2
        if (f(m) > 0) == (a > 0):
            lo = m
        else:
            hi = m
    return (lo + hi) / 2


def steering(left_deg):
    """The linkage with the left wheel turned `left_deg` to the left: the right wheel's angle, the servo's, and where
    the tie rod is: its middle (from the front axle's middle) and turn; how far the pin has gone along its slot."""
    a = math.radians(left_deg)
    x, y = turned(ARM, a)
    pl = (x, KINGPIN_Y + y)
    end = lambda b: (lambda q: (q[0], -KINGPIN_Y + q[1]))(turned((ARM[0], -ARM[1]), b))
    b = bisect(lambda b: math.dist(pl, end(b)) - ROD, a - 0.35, a + 0.35) if left_deg else 0.0
    pr = end(b)
    mid = ((pl[0] + pr[0]) / 2, (pl[1] + pr[1]) / 2)
    turn = math.atan2(-(pl[0] - pr[0]), pl[1] - pr[1])
    # The pin sits on the horn, and in the slot, which runs along the rod's own x through its middle.
    off = lambda s: (lambda d: -math.sin(turn) * d[0] + math.cos(turn) * d[1])(
        (SERVO_X - HORN * math.cos(s) - mid[0], -HORN * math.sin(s) - mid[1]))
    s = bisect(off, -1.2, 1.2)
    pin = (SERVO_X - HORN * math.cos(s), -HORN * math.sin(s))
    slot = math.cos(turn) * (pin[0] - mid[0]) + math.sin(turn) * (pin[1] - mid[1])
    return dict(left=left_deg, right=math.degrees(b), servo=math.degrees(s), mid=mid, turn=math.degrees(turn), pin=pin, slot=slot)


def ackermann(inner):
    """The outer wheel's angle for rolling without scrub, for the inner's."""
    return math.degrees(math.atan(1 / (1 / math.tan(math.radians(inner)) + 2 * KINGPIN_Y / WHEELBASE)))


LOCK = 28.0           # the inner wheel's


def lock():
    """The outer wheel's angle when the inner one is at LOCK."""
    return bisect(lambda a: abs(steering(-a)["right"]) - LOCK, 1.0, 35.0)


TEETH = (12, 60)
# The motor: a hobby 370 on two cells. No data sheet for the library's nameless one: these are ASSUMED, middling
# values for the size (makers list 12 000 to 25 000 rpm); from them its constant and resistance follow.
VOLT, FREE_RPM, FREE_A, STALL_A = 7.4, 18000.0, 0.6, 14.0
OHM = VOLT / STALL_A
KE = (VOLT - FREE_A * OHM) / (FREE_RPM * 2 * math.pi / 60)      # V s = N m / A
MESH = 0.90           # one plastic spur on a brass pinion and four ball bearings, assumed
GRIP, ROLL, CDA = 0.8, 0.035, 0.6 * 0.012   # tyre on asphalt, rolling resistance, drag area m2, assumed


def driving(mass, volt=VOLT, share_rear=0.5):
    ratio = TEETH[1] / TEETH[0]
    r = WHEEL_R / 1000
    pull = lambda amp: KE * (amp - FREE_A) * ratio * MESH / r
    speed = lambda amp: (volt - amp * OHM) / KE / ratio * r
    need = lambda v: ROLL * mass * G + 0.5 * 1.2 * CDA * v * v
    amp = bisect(lambda i: pull(i) - need(speed(i)), FREE_A, STALL_A)
    stall = volt / OHM
    return dict(ratio=ratio, free=speed(FREE_A), top=speed(amp), top_amp=amp, stall_amp=stall, stall_pull=pull(stall),
                grip=GRIP * mass * G * share_rear, cruise=bisect(lambda i: pull(i) - need(speed(i)), FREE_A, STALL_A))


def show(mass=1.14, rear=0.5):
    print("steering to the right, to the lock (inner wheel %.0f):" % LOCK)
    full = lock()
    for k in range(5):
        s = steering(-full * k / 4)
        inner, outer = abs(s["right"]), abs(s["left"])
        print(f"  inner {inner:5.1f}  outer {outer:5.1f} (rolling true {ackermann(inner) if inner else 0:5.1f})"
              f"  servo {abs(s['servo']):5.1f}  pin in slot {s['slot']:5.2f}")
    centre = WHEELBASE / math.tan(math.radians(LOCK)) + KINGPIN_Y
    print(f"turning radius (middle of the rear axle) {centre:.0f} mm, outermost tyre {math.hypot(centre + 80, WHEELBASE):.0f} mm")
    d = driving(mass, share_rear=rear)
    print(f"mass {mass:.3f} kg, rear axle carries {100 * rear:.0f} %; ratio {d['ratio']:.0f}:1")
    print(f"top speed {d['top']:.1f} m/s = {3.6 * d['top']:.0f} km/h at {d['top_amp']:.1f} A; wheels off the ground {3.6 * d['free']:.0f} km/h")
    print(f"stall {d['stall_amp']:.0f} A, {d['stall_pull']:.1f} N at the tyres; grip of the rear tyres {d['grip']:.1f} N")
    for amp in (d["top_amp"], 4.0):
        print(f"run time at {amp:.1f} A: {0.8 * 5.0 / amp * 60:.0f} min on 80 % of 5000 mAh")
    front = mass * (1 - rear) * G
    print(f"steering standing still: both front tyres scrub {GRIP * front * 8:.0f} N mm (8 mm mean arm, assumed), "
          f"at the servo {GRIP * front * 8 * HORN / 21.6:.0f} of about 300 N mm (3 kg cm, 17 g class)")


if __name__ == "__main__":
    show()
