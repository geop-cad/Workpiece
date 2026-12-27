"""The sums of the excavator: the tracks' pull and speed, the slew's turn, the arm's reach and dig force,
and whether it stands or tips. `python3 calc.py` prints them; rc_excavator.py takes the arm's linkage
from here. What is assumed is said where it stands."""
import math

# The tracks: a 370-size can with a crawler's winding (few turns of thick wire: slow and strong; makers
# list 5000 to 9000 rpm free for these) behind the library's one ratio, a 12T pinion to a 60T spur, driving
# a Ø40 drum in a stretchy band. The library's 370 is nameless: these are ASSUMED, middling values for
# the winding.
VOLT, FREE_RPM, FREE_A, STALL_A = 7.4, 6000.0, 0.8, 16.0
OHM = VOLT / STALL_A
KE = (VOLT - FREE_A * OHM) / (FREE_RPM * 2 * math.pi / 60)      # V s = N m / A
TEETH, MESH, GRIP = (12, 60), 0.90, 0.7     # plastic spur on brass pinion, TPU band on a knurled drum
DRUM_R, WHEEL_R, BAND_T = 20.0, 16.0, 6.0    # mm

# The arm, all of it in the plane of x (forward) and z (up), each part in its parent's frame. A joint's
# angle is up from its parent's x; every lug hangs 135° behind its part's x, so the rods pull a curled
# arm closed. The servos: their cases are assumed from their class (a 40 x 20 standard, a low profile,
# a 17 g mini), their torques likewise; the horn's outermost hole is 20 out and the crank pins sit in it.
PIVOT = (48.0, 30.0)        # the boom's axis, in the turret's frame (x from the slew axis, z off the deck)
BOOM_L, STICK_L = 145.0, 95.0
BOOM_SERVO = (-13.0, 10.0)  # in the turret's frame: lying on the deck at the house's back
HORN_R, LUG_R = 20.0, (20.0, 16.0, 16.0)    # the horn's pin hole, and each lug's reach from its pivot
STICK_SERVO = (9.3, 25.2)   # in the boom's frame, 138 from the stick's pivot: the pushrod's own length
BUCKET_SERVO = (35.0, 14.5)  # in the stick's frame, 64 from the bucket's pivot: the link's own length
PUSHROD = 138.0              # pin to pin: a 100 rod with a clevis screwed on each end
LUG_ANGLE = (-135.0, -10.0, 60.0)   # where each lug sits, from its part's x, degrees


def at(p, r, a_deg):
    c, s = math.cos(math.radians(a_deg)), math.sin(math.radians(a_deg))
    return (p[0] + r * c, p[1] + r * s)


def turned(p, a_deg):
    c, s = math.cos(math.radians(a_deg)), math.sin(math.radians(a_deg))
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


def horn_pin(servo, pin, length):
    """The horn's angle that puts its pin hole `length` from the lug's pin, and where each pin then is.
    (Always solvable: the servo stands that length from the joint, and the lug swings no further from
    it than the horn is long.)"""
    d = math.dist(servo, pin)
    assert abs(d - length) <= HORN_R + 1e-6, (d, length)
    half = math.acos(min(1.0, (HORN_R * HORN_R + d * d - length * length) / (2 * HORN_R * d)))
    base = math.atan2(pin[1] - servo[1], pin[0] - servo[0])
    return dict(servo=servo, pin=pin, horn=math.degrees(base + half), hole=at(servo, HORN_R, math.degrees(base + half)))


def boom(theta):
    """The boom at `theta` degrees up: its tip, its lug, and its servo's horn."""
    tip = at(PIVOT, BOOM_L, theta)
    lug = at(PIVOT, LUG_R[0], theta + LUG_ANGLE[0])
    return dict(theta=theta, tip=tip, lug=lug, **horn_pin(BOOM_SERVO, lug, math.dist(BOOM_SERVO, PIVOT)))


def stick(theta):
    """The stick at `theta` up of the boom: in the boom's frame, its tip, its lug, and its servo's horn."""
    tip = at((BOOM_L, 0.0), STICK_L, theta)
    lug = at((BOOM_L, 0.0), LUG_R[1], theta + LUG_ANGLE[1])
    return dict(theta=theta, tip=tip, lug=lug, **horn_pin(STICK_SERVO, lug, PUSHROD))


def bucket(theta):
    """The bucket at `theta` up of the stick: in the stick's frame, its lug and its servo's horn."""
    lug = at((STICK_L, 0.0), LUG_R[2], theta + LUG_ANGLE[2])
    return dict(theta=theta, lug=lug, **horn_pin(BUCKET_SERVO, lug, math.dist(BUCKET_SERVO, (STICK_L, 0.0))))


def reach(theta, psi):
    """Where the bucket's hinge ends up in the turret's frame, for the boom's and the stick's angles."""
    tip = boom(theta)["tip"]
    of_stick = turned(stick(psi)["tip"], theta)
    return (tip[0] + of_stick[0], tip[1] + of_stick[1])


def driving(mass):
    ratio = TEETH[1] / TEETH[0]
    r = DRUM_R / 1000
    pull = lambda amp: KE * (amp - FREE_A) * ratio * MESH / r
    speed = lambda amp: (VOLT - amp * OHM) / KE / ratio * r
    stall = VOLT / OHM
    return dict(ratio=ratio, top=speed(FREE_A), pull=pull(stall), stall_amp=stall,
                grip=GRIP * mass * 9.81)


# The masses, for the balance: the prints weighed by the build, the rest assumed from their class.
MASSES = [("band, drum and wheels, a side", 0.30, -55.0), ("the base and its motors", 0.55, -20.0),
          ("the 3S pack, as counterweight", 0.098, -60.0), ("the house, cab and box", 0.39, -25.0),
          ("the electrics in the house", 0.10, -10.0), ("the boom", 0.14, 100.0),
          ("the stick", 0.04, 200.0), ("the bucket", 0.03, 280.0)]
TRACK_EDGE, FULCRUM = 81.0, 20.0    # the band's front and rear ends; the boom's tip with a payload


def balance(payload):
    """The whole machine's centre, and whether the arm and a load in the bucket tip it off its tracks."""
    arm = dict()
    rows = []
    for name, m, x in MASSES:
        rows.append((name, m, x))
    total = sum(m for _, m, _ in rows) + payload
    moment = sum(m * x for _, m, x in rows) + payload * FULCRUM
    centre = moment / total
    tipped = centre > TRACK_EDGE
    return dict(mass=total, centre=centre, tipped=tipped,
                margin=TRACK_EDGE - centre)


def show():
    print("the tracks:")
    d = driving(2.5)
    print(f"  ratio {d['ratio']:.0f}:1; wide open {d['top']:.2f} m/s = {3.6 * d['top']:.1f} km/h"
          f" (a crawler's winding: the transmitter's end points are set to a walking pace)")
    print(f"  pull at the bands {2 * d['pull']:.0f} N at stall ({d['stall_amp']:.0f} A a motor);"
          f" grip of the bands {2 * d['grip']:.0f} N on wet grass")
    print("the slew: the same ratio, spur on the turret's boss:")
    print(f"  {FREE_RPM / d['ratio']:.0f} rpm wide open - the stick is set low and the drag brake stops it dead;"
          " a worm drive is the first thing a builder would change")
    print("the arm, the linkage worked out over each joint's swing (servo angle for the joint's):")
    for label, fn, lo, hi in (("boom", boom, -40.0, 45.0), ("stick", stick, -110.0, 45.0),
                              ("bucket", bucket, -60.0, 75.0)):
        row = "  "
        for k in range(5):
            q = fn(lo + (hi - lo) * k / 4)
            row += f"{q['theta']:6.0f}° -> {q['horn']:6.1f}°   "
        print(f"{label}: {row}")
    b, s = boom(35.0), stick(-55.0)
    print(f"  the pose of the picture: boom {b['theta']:.0f}°, stick {s['theta']:.0f}°,"
          f" bucket 25°: the horn pins {math.dist(b['hole'], b['lug']):.1f},"
          f" {math.dist(s['hole'], s['lug']):.1f} and {math.dist(bucket(25.0)['hole'], bucket(25.0)['lug']):.1f} apart")
    print("the balance, the arm out level with a load in the bucket:")
    for payload in (0.0, 0.1):
        q = balance(payload)
        print(f"  {q['mass']:.2f} kg with {1000 * payload:.0f} g carried: centre {q['centre']:.0f} mm from the"
              f" slew axis, {q['margin']:.0f} mm from tipping off the front ({'tips!' if q['tipped'] else 'stands'})")


if __name__ == "__main__":
    show()
