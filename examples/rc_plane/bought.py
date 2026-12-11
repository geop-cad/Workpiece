"""Bought parts as simple bodies of the right size, from typical datasheets, each weighing what its datasheet
says (its material's density is set so: `weigh`), with ports where its leads come out.

Frames: each is modelled where its datasheet puts its datum (a motor's mounting face, a servo's tab underside
at its output shaft); the assemblies place them."""
import math
from workpiece import Part, shop, material, topo, axis
import common as C
import shop_ext

# Datasheet numbers (mm, g).
MOTOR = dict(name="Brushless outrunner 2212, 1000 KV (SunnySky X2212 class)", can_d=27.7, can_l=26.0, base_d=25.0,
             base_l=4.0, adapter_d=8.0, adapter_l=18.0, holes=(16.0, 19.0), mass=56.0, kv=1000,
             lead=70.0)        # 3 x 70 leads with 3.5 mm bullets; prop adapter (collet) M6 x 18
PROP = dict(name="Propeller 10 x 4.7 slow-flyer (APC 10x4.7SF class)", d=254.0, hub_d=19.0, hub_l=11.0, bore=8.2,
            chord=24.0, t=3.0, pitch_deg=14.0, mass=14.0)
ESC = dict(name="ESC 30 A, 5 V / 2 A BEC (Hobbywing Skywalker 30A class)", l=45.0, w=24.0, h=11.0, mass=32.0)
LIPO = dict(name="LiPo 3S 2200 mAh 25C, XT60 (Turnigy 2200 3S class)", l=106.0, w=34.0, h=24.0, mass=188.0)
RX = dict(name="Receiver 6 ch 2.4 GHz (FlySky FS-iA6B class)", l=47.0, w=33.1, h=14.7, mass=14.9)
SERVO = dict(name="Micro servo 9 g (TowerPro SG90 class)", l=22.8, w=12.6, below=15.9, tab=2.5, top=4.3, span=32.5,
             hole_pitch=28.0, shaft_off=5.9, boss_d=11.8, boss_h=4.0, spline_d=4.8, spline_h=3.2, arm_r=10.0,
             mass=9.0, lead=250.0)
WHEEL = dict(name="Foam wheel 65 x 22, Ø3,2 bore (2.5 in, light foam)", d=65.0, w=22.0, hub_d=20.0, hub_w=24.0,
             bore=3.2, mass=18.0)
COLLAR = dict(name="Wheel collar 3 mm, M3 set screw", d=8.0, l=5.0, bore=3.0, mass=1.5)
CLEVIS = dict(name="Clevis M2, steel, with lock tube (Du-Bro 2-56 class)", l=22.0, w=4.0, gap=1.7, cheek=0.9,
              barrel_d=3.5, barrel_l=9.0, mass=0.9)
BALL_LINK = dict(name="Ball link M2 with ball stud (Du-Bro 2-56 ball link class)", ball_d=4.8, housing_d=8.0,
                 housing_h=4.5, bore=4.9, l=20.0, shank_d=4.0, mass=1.2, offset=4.0, stud_d=2.0, nut_d=4.4,
                 nut_t=1.6, stud_mass=0.6)
BLIND_NUT = dict(name="Blind nut (T-nut) M3", flange_d=10.0, flange_t=1.0, barrel_d=4.2, barrel_l=6.0, mass=0.8)


def weigh(p, name, grams, colour):
    """Builds the body once to find its volume, then gives the part a material of the density that makes
    it weigh `grams` (the datasheet's mass): mass properties and the CG then come out right."""
    if name in C.BOUGHT:                               # (worked out once a run)
        p.material = name
        return p
    rep = p.build(C.os.path.join(C.HERE, "_scratch", "volume_" + p.file))
    vol = rep.volume                                   # mm3
    rho = grams / 1000 / (vol * 1e-9)                  # kg/m3
    C.BOUGHT[name] = (rho, colour)
    material(C.HERE, name, rho, colour)
    p.material = name
    return p


def motor():
    m = MOTOR
    p = Part(file="motor.wpc", title=m["name"])
    # Along +z from its mounting face (z = 0) to the prop adapter's tip.
    prof = [(0, 0), (0, m["base_d"] / 2), (m["base_l"], m["base_d"] / 2), (m["base_l"], m["can_d"] / 2),
            (m["base_l"] + m["can_l"], m["can_d"] / 2), (m["base_l"] + m["can_l"], m["adapter_d"] / 2),
            (m["base_l"] + m["can_l"] + m["adapter_l"], m["adapter_d"] / 2), (m["base_l"] + m["can_l"] + m["adapter_l"], 0)]
    shop.plain(p, "body", prof)
    # Its mounting holes: M3 on 16 and 19 (cross pattern), 4 deep.
    pts = [(8.0, 0.0), (-8.0, 0.0), (0.0, 9.5), (0.0, -9.5)]
    s = p.sketch("XY", id="holes", on_drawing=False)
    for k, (x, y) in enumerate(pts):
        d = s.dot(x, y, f"h{k}")
        s.fix(d)
    p.hole(s, 2.5, depth=4.0, id="m3")
    # The shaft's axis (the propeller turns about it): z forward, from the mounting face.
    shop.frame(p, "shaft", (0.0, 0.0, 0.0), shop.rot((1, 0, 0), (0, 0, 1)))
    # Its three phase leads leave the back of the stator, through the mount's middle to the firewall's hole.
    for c, y in (("a", -3.0), ("b", 0.0), ("c", 3.0)):
        shop.port(p, f"phase_{c}", (0.0, y, 0.0), (0.0, 0.0, -1.0), f"3.5 mm bullet male, phase {c}", 4.0)
    return weigh(p, "Motor 2212 (bought)", m["mass"], (60, 60, 66))


def propeller():
    m = PROP
    p = Part(file="propeller.wpc", title=m["name"])
    # The blades as a flat blank turned to the pitch angle at 75 % radius (what it sweeps is right), cut
    # clear of the hub; then the hub with its bore.
    shop.block(p, "blades", "Z", (m["hub_l"] - m["t"]) / 2, (m["hub_l"] + m["t"]) / 2, -m["d"] / 2, m["d"] / 2,
               -m["chord"] / 2, m["chord"] / 2, combine="NewBody")
    p.op("Transform", "pitch", motion="Rotate", body=topo("blades"), axis=axis("X"), angle=m["pitch_deg"])
    shop_ext.cylinder(p, "hub_clear", "Z", -10.0, m["hub_l"] + 10.0, 0.0, 0.0, m["hub_d"] / 2, combine="Cut")
    shop.plain(p, "hub", [(0, m["bore"] / 2), (0, m["hub_d"] / 2), (m["hub_l"], m["hub_d"] / 2), (m["hub_l"], m["bore"] / 2)])
    shop.frame(p, "bore", (0.0, 0.0, 0.0), shop.rot((1, 0, 0), (0, 0, 1)))
    return weigh(p, "Propeller 10x4.7 (bought)", m["mass"], (30, 30, 30))


def box_part(file, title, l, w, h, name, grams, colour, ports=(), z0=0.0):
    """A box l (x) x w (y) x h (z), its lower face on z = z0, middle on x = y = 0; ports [(name, at, dir, plug, lead)]."""
    p = Part(file=file, title=title)
    shop.block(p, "case", "Z", z0, z0 + h, -l / 2, l / 2, -w / 2, w / 2, combine="NewBody")
    for port in ports:
        shop.port(p, *port)
    return weigh(p, name, grams, colour)


def esc():
    m = ESC
    return box_part("esc.wpc", m["name"], m["l"], m["w"], m["h"], "ESC 30A (bought)", m["mass"], (40, 90, 200),
                    ports=[("battery", (m["l"] / 2, -4.0, m["h"] / 2), (1, 0, 0), "XT60 male (on a 12 AWG lead)", 10.0),
                           ("bec", (m["l"] / 2, 6.0, m["h"] / 2), (1, 0, 0), "JR 3-pin (BEC lead)", 10.0)]
                    + [(f"motor_{c}", (-m["l"] / 2, y, m["h"] / 2), (-1, 0, 0), f"3.5 mm bullet female, phase {c}", 10.0)
                       for c, y in (("a", -7.0), ("b", 0.0), ("c", 7.0))])


def lipo():
    m = LIPO
    return box_part("lipo.wpc", m["name"], m["l"], m["w"], m["h"], "LiPo 3S 2200 (bought)", m["mass"], (220, 40, 40),
                    ports=[("power", (m["l"] / 2 - 4.0, 0.0, m["h"]), (0, 0, 1), "XT60 female (on its 12 AWG lead)", 10.0)])


def receiver():
    m = RX
    ports = [(f"ch{k}", (m["l"] / 2, -m["w"] / 2 + 5.0 + 4.6 * (k - 1), m["h"] - 3.0), (1, 0, 0), f"JR 3-pin header, channel {k}", 8.0)
             for k in range(1, 7)]
    return box_part("receiver.wpc", m["name"], m["l"], m["w"], m["h"], "Receiver 6ch (bought)", m["mass"],
                    (30, 30, 30), ports=ports)


def servo():
    """SG90: its frame at the output shaft's axis on the tabs' underside (the mounting plane), z up the shaft,
    the case toward +x from the shaft; the arm along +x (its outer hole 10 out)."""
    m = SERVO
    p = Part(file="servo.wpc", title=m["name"])
    a, b = -m["shaft_off"], m["l"] - m["shaft_off"]
    shop.block(p, "case", "Z", -m["below"], m["tab"] + m["top"], a, b, -m["w"] / 2, m["w"] / 2, combine="NewBody")
    t = (m["span"] - m["l"]) / 2
    shop.block(p, "tabs", "Z", 0.0, m["tab"], a - t, b + t, -m["w"] / 2, m["w"] / 2)
    z = m["tab"] + m["top"]
    shop_ext.cylinder(p, "boss", "Z", z, z + m["boss_h"], 0.0, 0.0, m["boss_d"] / 2)
    z += m["boss_h"]
    shop_ext.cylinder(p, "spline", "Z", z, z + m["spline_h"], 0.0, 0.0, m["spline_d"] / 2)
    shop.port(p, "lead", (b, 0.0, -m["below"] + 3.0), (1, 0, 0), "JR 3-pin (250 lead)", 5.0)
    # The output shaft's axis on the spline's top, its x the way the arm points at neutral: the arm's
    # revolute joint (left, right, or back toward -x).
    top = spline_top()
    for name, x in (("shaft_l", (0, -1, 0)), ("shaft_r", (0, 1, 0)), ("shaft_b", (-1, 0, 0))):
        shop.frame(p, name, (0.0, 0.0, top), shop.rot(x, (0, 0, 1)))
    return weigh(p, "Servo SG90 (bought)", m["mass"] - 0.4, (40, 70, 200))


def servo_arm():
    """The servo's single arm (comes with it): on the spline's top, holes Ø1,8 at 10 and 13 along +x."""
    m = SERVO
    p = Part(file="servo_arm.wpc", title="Servo arm, single, holes at 10 and 13 (with the SG90)")
    shop_ext.cylinder(p, "hub", "Z", 0.0, 1.6, 0.0, 0.0, 3.5, combine="NewBody")
    shop.block(p, "bar", "Z", 0.0, 1.6, 0.0, 13.0 + 2.5, -2.5, 2.5)
    shop_ext.cylinder(p, "hole", "Z", -1.0, 2.6, m["arm_r"], 0.0, 0.9, combine="Cut")
    shop_ext.cylinder(p, "hole_13", "Z", -1.0, 2.6, 13.0, 0.0, 0.9, combine="Cut")
    shop.frame(p, "pivot", (0.0, 0.0, 0.0), shop.rot((1, 0, 0), (0, 0, 1)))
    # Where the pushrod's straight part starts: over the outer hole, its Z-bend's leg 3 up (a ball joint).
    shop.frame(p, "rod_end", (m["arm_r"], 0.0, 0.8 + 3.0), shop.rot((1, 0, 0), (0, 0, 1)))
    shop.frame(p, "rod_end_13", (13.0, 0.0, 0.8 + 3.0), shop.rot((1, 0, 0), (0, 0, 1)))
    return weigh(p, "Servo arm (bought)", 0.4, (240, 240, 240))


def spline_top():
    """The spline's top above the servo's mounting plane: where its arm sits."""
    m = SERVO
    return m["tab"] + m["top"] + m["boss_h"] + m["spline_h"]


def wheel():
    m = WHEEL
    p = Part(file="wheel.wpc", title=m["name"])
    shop.plain(p, "wheel", [(-m["hub_w"] / 2, m["bore"] / 2), (-m["hub_w"] / 2, m["hub_d"] / 2), (-m["w"] / 2, m["hub_d"] / 2),
                            (-m["w"] / 2, m["d"] / 2 - 5), (-m["w"] / 2 + 5, m["d"] / 2), (m["w"] / 2 - 5, m["d"] / 2),
                            (m["w"] / 2, m["d"] / 2 - 5), (m["w"] / 2, m["hub_d"] / 2), (m["hub_w"] / 2, m["hub_d"] / 2),
                            (m["hub_w"] / 2, m["bore"] / 2)])
    return weigh(p, "Foam wheel 65 (bought)", m["mass"], (25, 25, 25))


def collar():
    m = COLLAR
    p = Part(file="collar.wpc", title=m["name"])
    shop.plain(p, "collar", [(0, m["bore"] / 2), (0, m["d"] / 2), (m["l"], m["d"] / 2), (m["l"], m["bore"] / 2)])
    return weigh(p, "Wheel collar 3 (bought)", m["mass"], (200, 200, 205))


def clevis():
    """M2 clevis: its frame on the pin's axis (z) at the middle of the jaw, the body back along -x to the
    threaded barrel the pushrod screws into. (Its pin is part of one cheek and snaps through the horn's hole as
    the jaw is sprung open: not drawn, so the jaw can be shown going on.)"""
    m = CLEVIS
    p = Part(file="clevis.wpc", title=m["name"])
    g, c = m["gap"] / 2, m["cheek"]
    shop.block(p, "cheek_a", "Z", g, g + c, -m["l"] + m["barrel_l"], 3.0, -m["w"] / 2, m["w"] / 2, combine="NewBody")
    shop.block(p, "cheek_b", "Z", -g - c, -g, -m["l"] + m["barrel_l"], 3.0, -m["w"] / 2, m["w"] / 2, combine="NewBody")
    shop.block(p, "bridge", "Z", -g - c, g + c, -m["l"] + m["barrel_l"], -m["l"] + m["barrel_l"] + 2.0, -m["w"] / 2,
               m["w"] / 2, combine="NewBody")
    shop_ext.cylinder(p, "barrel", "X", -m["l"], -m["l"] + m["barrel_l"], 0.0, 0.0, m["barrel_d"] / 2, combine="NewBody")
    return weigh(p, "Clevis M2 (bought)", m["mass"], (200, 200, 205))


def ball_link():
    """M2 ball link (the socket): its frame at the ball's centre, the housing's ring about z, the threaded
    shank back along -x to its end (the pushrod screws in there)."""
    m = BALL_LINK
    p = Part(file="ball_link.wpc", title=m["name"])
    h = m["housing_h"] / 2
    shop.plain(p, "housing", [(-h, m["bore"] / 2), (-h, m["housing_d"] / 2), (h, m["housing_d"] / 2), (h, m["bore"] / 2)])
    r = m["housing_d"] / 2 - 0.5
    shop_ext.cylinder(p, "shank", "X", -m["l"], -r, 0.0, 0.0, m["shank_d"] / 2)
    return weigh(p, "Ball link M2 (bought)", m["mass"], (40, 40, 44))


def ball_stud():
    """Its ball stud, through the horn's Ø2,1 hole: its frame at the ball's centre, z away from the horn; the
    ball, a neck to the horn's face, the M2 shank through it (its nut: `stud_nut`)."""
    m = BALL_LINK
    p = Part(file="ball_stud.wpc", title="Ball stud M2, ball Ø4,8, with nut")
    rb, off = m["ball_d"] / 2, m["offset"]
    web = 0.75                                            # (the horn's web: 1,5 thick, its middle `offset` from the ball)
    z0, zw, rn = -off - web - m["nut_t"] - 0.6, -off + web, 1.5
    zc = -math.sqrt(rb ** 2 - rn ** 2)                    # where the neck meets the ball
    a0 = math.acos(-zc / rb)
    arc = [(rb * math.cos(math.pi - a0 - (math.pi - a0) * k / 10), rb * math.sin(math.pi - a0 - (math.pi - a0) * k / 10))
           for k in range(11)]
    shop.plain(p, "stud", [(z0, 0.0), (z0, m["stud_d"] / 2), (zw, m["stud_d"] / 2), (zw, rn)] + arc)
    shop.frame(p, "ball", (0.0, 0.0, 0.0), shop.rot((1, 0, 0), (0, 0, 1)))
    return weigh(p, "Ball stud M2 (bought)", m["stud_mass"], (200, 200, 205))


def stud_nut():
    """The ball stud's M2 nut, on the horn's far side: its frame on its face against the horn, z away from it."""
    m = BALL_LINK
    p = Part(file="stud_nut.wpc", title="Nut M2 (with the ball stud)")
    shop.plain(p, "nut", [(0.0, m["stud_d"] / 2), (0.0, m["nut_d"] / 2), (m["nut_t"], m["nut_d"] / 2), (m["nut_t"], m["stud_d"] / 2)])
    shop.frame(p, "face", (0.0, 0.0, 0.0), shop.rot((1, 0, 0), (0, 0, 1)))
    return weigh(p, "Nut M2 (bought)", 0.1, (200, 200, 205))


def blind_nut():
    m = BLIND_NUT
    p = Part(file="blind_nut.wpc", title=m["name"])
    shop.plain(p, "nut", [(0, 1.25), (0, m["flange_d"] / 2), (m["flange_t"], m["flange_d"] / 2),
                          (m["flange_t"], m["barrel_d"] / 2), (m["flange_t"] + m["barrel_l"], m["barrel_d"] / 2),
                          (m["flange_t"] + m["barrel_l"], 1.25)])
    return weigh(p, "Blind nut M3 (bought)", m["mass"], (190, 190, 120))


def pushrod(name, length):
    """A pushrod: music wire Ø1,6 cut to `length` (its Z-bend at the servo, its thread in the clevis), along
    +z from its servo end. Bought wire, cut: listed with its cut length."""
    p = Part(material="Music wire", file=f"pushrod_{name}.wpc", title=f"PUSHROD {name.upper()} Ø1,6 x {length:.0f}")
    shop.plain(p, "wire", [(0, 0), (0, 0.8), (length, 0.8), (length, 0)])
    return p


PARTS = {"motor": motor, "propeller": propeller, "esc": esc, "lipo": lipo, "receiver": receiver, "servo": servo,
         "servo_arm": servo_arm,
         "wheel": wheel, "collar": collar, "ball_link": ball_link, "ball_stud": ball_stud,
         "stud_nut": stud_nut}
