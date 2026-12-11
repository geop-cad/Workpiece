"""The wiring: battery -> ESC (XT60), ESC -> motor (three phase leads, 3.5 mm bullets), ESC BEC -> receiver CH3,
receiver -> the servos (ailerons on CH1 and CH5, mixed in the transmitter as "two-servo ailerons": no Y-lead),
routed through the holes made for them: the ribs' Ø10 holes, F2's opening, the firewall's Ø14 hole and the
motor mount's middle. The cut lengths come from the model (report.cables)."""
import design as D
import bought as B

FUSE = "fuselage"
SERVO_WIRE = dict(kind="3 x 26 AWG servo wire (JR: brown / red / orange)", diameter=2.0, bend_radius=3.0,
                  colour=[200, 120, 40])
PHASE = dict(kind="16 AWG silicone, 1 core", diameter=2.6, bend_radius=7.0, colour=[30, 30, 30])
# (fine-strand silicone wire, laid once and tied down, bends to 1,5 x its outside diameter: 12 AWG is 4,4)
POWER = dict(kind="12 AWG silicone pair, red / black", diameter=4.4, bend_radius=6.6, colour=[180, 20, 20])


def port(inst, name):
    return dict(instance=list(inst), port=name)


def hole(inst, at, axis):
    """A point the cable goes through: a hole's centre, in that part's own coordinates."""
    return dict(instance=list(inst), face="", at=[float(v) for v in at], centre=True, axis=[float(v) for v in axis])


RIB_HOLE = (D.RIB_T / 2, D.WIRE_X, D.WIRE_Z)
F2_OPENING = (1.5, 18.0, -62.0)            # its battery opening's upper right corner region (clear of the pack)
FW_HOLE = (1.5, 0.0, D.THRUST_Z)
MOUNT_HOLE = (0.0, 0.0, 28.0)              # the mount's front plate's Ø12, in the mount's frame


def rib(side, k):
    """The rib instance k (0 = the middle one) of a side, as the wing's part pattern names them."""
    return ["wing", f"rib_{side}" if k == 0 else f"ribs_{side}/{k + 1}"] if side == "r" else \
        ["wing", f"rib_l" if k == len(D.RIB_Y) - 1 else f"ribs_l/{len(D.RIB_Y) - k}"]


CABLES = []   # (id, label, from, to, via, style, plugs)


def plan():
    out = []
    # Power: battery -> ESC.
    out.append(("w_batt", "W1 BATTERY", port([FUSE, "lipo"], "power"), port([FUSE, "esc"], "battery"),
                [hole([FUSE], (D.X_BATT + 96.0, 16.0, -48.0), (-0.9, 0.45, 0.0))], POWER,
                ["XT60 female (battery)", "XT60 male (ESC)"]))
    # Motor: three phases through the firewall and the mount.
    for c, ph in (("a", "W2A"), ("b", "W2B"), ("c", "W2C")):
        out.append((f"w_phase_{c}", f"{ph} MOTOR PHASE {c.upper()}", port([FUSE, "esc"], f"motor_{c}"),
                    port([FUSE, "motor_unit", "motor"], f"phase_{c}"),
                    [hole([FUSE, "f1"], FW_HOLE, (1, 0, 0))],
                    PHASE, ["3.5 mm bullet female", "3.5 mm bullet male"]))
    # BEC: ESC -> receiver CH3 (throttle; it also powers the receiver and the servos).
    out.append(("w_bec", "W3 ESC BEC / THROTTLE", port([FUSE, "esc"], "bec"), port([FUSE, "receiver"], "ch3"), [],
                SERVO_WIRE, ["JR 3-pin female", "JR 3-pin into CH3"]))
    # Tail servos: forward along the floor, through F2's opening to the receiver.
    for name, ch, w, sgn in (("elevator", "ch2", "W4", -1.0), ("rudder", "ch4", "W5", 1.0)):
        out.append((f"w_{name}", f"{w} {name.upper()} SERVO", port([FUSE, f"{name}_servo"], "lead"),
                    port([FUSE, "receiver"], ch),
                    [hole([FUSE], (D.X_LE + 156.0, 24.0 * sgn, -86.0), (-0.5, -sgn, 0.0)),   # a loop round to the side
                     hole([FUSE, "f2"], F2_OPENING, (1, 0, 0))], SERVO_WIRE,
                    ["JR 3-pin female (servo)", f"JR 3-pin into {ch.upper()}"]))
    # Ailerons: inboard through the ribs' holes, down through the saddle and F2's opening.
    for side, ch, w in (("r", "ch1", "W6"), ("l", "ch5", "W7")):
        via = [hole(rib(side, k), RIB_HOLE, (1, 0, 0)) for k in range(4, -1, -1)]
        via.append(hole(["wing"], (125.0, 0.0, 2.0), (0, 0, -1)))          # down through the saddle
        via.append(hole([FUSE, "f2"], F2_OPENING, (1, 0, 0)))
        out.append((f"w_aileron_{side}", f"{w} AILERON {'RIGHT' if side == 'r' else 'LEFT'}",
                    port(["wing", f"ail_servo_{side}"], "lead"), port([FUSE, "receiver"], ch), via, SERVO_WIRE,
                    ["JR 3-pin female (servo lead + extension)", f"JR 3-pin into {ch.upper()}"]))
    return out


def cables(a):
    for id, label, frm, to, via, style, plugs in plan():
        a.op("Cable", id, **{"from": frm, "to": to}, via=via, label=label, plugs=plugs, slack=8.0, **style)
        a.on_sheet(id, on_drawing=False)
