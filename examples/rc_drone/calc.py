"""The sums of the drone: mass, centre of gravity, thrust, currents, flying time, clearances, the arm's first mode.

    python3 calc.py          prints them (rc_drone.py does so too, after it has built the assembly)

The library's motors, boards and battery are shapes and weigh what their shapes weigh: too much or too
little. REAL has what such things weigh by their makers, typically; it replaces the model's mass, the
place of each stays the model's."""
import json, math, os, re, subprocess, sys, tempfile
from parts import ARM, BOLTS, PAD, PLATE, REACH

HERE = os.path.dirname(os.path.abspath(__file__))
REAL = {  # g, typical of what is sold (assumed, not weighed)
    "battery": 185, "motor": 33, "propeller": 4.5, "esc": 15, "fc": 8, "vtx": 8, "camera": 9, "receiver": 2, "xt60": 6}
WIRES = 32          # g: wires, plug, solder, ties, antennas (assumed), about the middle of the back
WIRES_AT = (-45.0, 0.0, 12.0)
# One motor on 4S with a 5 inch three-blade propeller. The two lower points are a maker's (EMAX ECO II
# 2207 2400KV at 16.8 V, 5026 propeller); the full one is what independent tests of such motors give, about.
BENCH = [(180, 2.31, 10710), (440, 7.3, 16390), (1300, 38.0, 28500)]   # g, A, rpm
VOLTS, AMPERE_HOURS, USED, C_RATING, ELECTRONICS = 14.8, 1.5, 0.8, 100, 0.9
ESC_LIMIT, XT60_LIMIT = 45, 60
E_MODULUS = 5320.0  # MPa, PET-CF bent in the plane of its layers, a maker's data sheet (their PETG-CF: 2900)
RHO = 1.29e-3       # g/mm3
PROP_RADIUS = 64.8
CANOPY = [(24, 30), (66, 13), (-24, 30), (-65, 13)]


def bench(thrust):
    """Current and speed at a thrust, along a power law between the two points about it."""
    (t0, a0, n0), (t1, a1, n1) = BENCH[:2] if thrust < BENCH[1][0] else BENCH[1:]
    k = math.log(thrust / t0) / math.log(t1 / t0)
    return a0 * (a1 / a0) ** k, n0 * (n1 / n0) ** k


def weighed(placed):
    """(name, g, centre) of each placed part."""
    out = []
    for p in placed:
        if not p["bodies"]:
            continue
        v = sum(b["volume"] for b in p["bodies"])
        c = [sum(b["volume"] * b["centre"][k] for b in p["bodies"]) / v for k in range(3)]
        kind = re.sub(r"(?<=motor)\d$|s?/\d$|_\d$", "", p["name"])
        out.append((p["name"], REAL.get(kind, p["mass"] * 1000), c))
    return out


def first_mode(tip, root):
    """The arm held from `root` (mm from the middle) inwards, bent up and down with `tip` grams at the motor:
    its first natural frequency by Rayleigh, the shape being that of a force at the tip. And its stiffness."""
    n = 400
    h = (REACH - root) / n
    xs = [root + (i + .5) * h for i in range(n)]

    def section(x):
        w = 20.0 if x < 58 else 20.0 - 4.0 * min((x - 58) / 44, 1)
        z0 = 0.0 if x < 72 else min((x - 72) / 26, 1) * PAD
        parts = [(w, z0, ARM)]
        if 63.5 < x < 100.5:
            parts.append((-7.0, ARM - 3, ARM))
        A = sum(b * (t - s) for b, s, t in parts)
        c = sum(b * (t - s) * (s + t) / 2 for b, s, t in parts) / A
        return A, sum(b * (t - s) ** 3 / 12 + b * (t - s) * ((s + t) / 2 - c) ** 2 for b, s, t in parts)

    slope = y = 0.0
    shape, areas = [], []
    for x in xs:
        A, I = section(x)
        slope += (REACH - x) / (E_MODULUS * I) * h      # by 1 N at the tip
        y += slope * h
        shape.append(y); areas.append(A)
    k = 1 / y                                           # N/mm
    m = tip + sum(RHO * A * h * (s / y) ** 2 for A, s in zip(areas, shape))
    return math.sqrt(k * 1000 / (m / 1000)) / (2 * math.pi), k


def sums(placed):
    parts = weighed(placed) + [("wires", WIRES, WIRES_AT)]
    mass = sum(m for _, m, _ in parts)
    cog = [sum(m * c[k] for _, m, c in parts) / mass for k in range(3)]
    per = mass / 4
    amps, rpm = bench(per)
    total = 4 * amps + ELECTRONICS
    full, most, top = BENCH[-1]
    say = [f"all-up mass {mass:.0f} g: printed {sum(m for n, m, _ in parts if n.split('/')[0] in ('arm', 'arms', 'bottom_plate', 'top_plate', 'skid', 'skids', 'canopy')):.0f}, "
           f"battery {REAL['battery']}, motors and propellers {4 * (REAL['motor'] + REAL['propeller']):.0f}, the rest {mass - 0:.0f} less these",
           f"centre of gravity {cog[0]:+.1f} forward, {cog[1]:+.1f} left of the motors' middle, z {cog[2]:.1f} (the propellers turn at z 40)",
           f"thrust to weight {4 * full / mass:.1f} (4 x {full} g)",
           f"hover {per:.0f} g a motor: {100 * per / full:.0f} % of the thrust, about {100 * math.sqrt(per / full):.0f} % of the full speed, {rpm:.0f} rpm, {amps:.1f} A a motor",
           f"hovering {total:.1f} A in all: {60 * AMPERE_HOURS * USED / total:.1f} min on {100 * USED:.0f} % of {1000 * AMPERE_HOURS:.0f} mAh",
           f"full throttle {most:.0f} A a motor (ESC {ESC_LIMIT} A), {4 * most:.0f} A in all: the battery gives {AMPERE_HOURS * C_RATING:.0f} A by its label, the XT60 {XT60_LIMIT} A for long: bursts of seconds only",
           ]
    at = REACH / math.sqrt(2)
    canopy = min(math.hypot(at - abs(x), at - y) for x, y in CANOPY) - PROP_RADIUS
    say.append(f"propellers: {2 * at - 2 * PROP_RADIUS:.1f} from tip to tip, {canopy:.1f} from the canopy")
    tip = REAL["motor"] + REAL["propeller"] + 5
    for root, how in ((BOLTS[1], "held up to its outer bolt"), (BOLTS[0], "held at its inner bolt only")):
        f, k = first_mode(tip, root)
        say.append(f"arm {how}: {k:.0f} N/mm at the motor, first mode {f:.0f} Hz = {60 * f:.0f} rpm; hover {rpm / 60:.0f} Hz, full {top / 60:.0f} Hz")
    f, k = first_mode(tip, BOLTS[1])
    say.append(f"at full thrust an arm bends {full * 9.81e-3 / k:.2f} mm at the motor; stress at the root {full * 9.81e-3 * (REACH - BOLTS[1]) / (20 * ARM ** 2 / 6):.1f} MPa")
    say[0] = say[0].split(", the rest")[0]
    return say, {"mass": mass, "cog": cog}


def main(placed=None):
    if placed is None:
        sys.path.insert(0, os.path.join(HERE, "..", "..", "hosts", "python"))
        from workpiece._bin import command_line
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "report.json")
            subprocess.run([command_line(), "report", os.path.join(HERE, "rc_drone.wpc"), "--report", out], capture_output=True)
            with open(out) as f:
                placed = json.load(f)["placed"]
    say, values = sums(placed)
    print("\n".join("sum: " + line for line in say))
    return values


if __name__ == "__main__":
    main()
