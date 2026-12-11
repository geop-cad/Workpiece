"""Where the servos, arms, horns, clevises and pushrods go, worked out from the numbers (aircraft axes for the
fuselage's, the wing's own axes for the ailerons'), and the control throws that follow.

A pose is (origin, R) with R's columns the part's x, y, z axes in the parent's frame."""
import math
import design as D
import bought as B
import parts_print as PP


# ------------------------------------------------------------------------------------------ rotation helpers
def mat_cols(x, y, z):
    return [[x[i], y[i], z[i]] for i in range(3)]


def euler_of(x, y, z):
    """Euler angles (deg, about the fixed x, then y, then z: R = Rz Ry Rx) of the rotation with these columns."""
    M = mat_cols(x, y, z)
    ry = math.asin(max(-1.0, min(1.0, -M[2][0])))
    if abs(math.cos(ry)) > 1e-9:
        rx = math.atan2(M[2][1], M[2][2])
        rz = math.atan2(M[1][0], M[0][0])
    else:
        rx = math.atan2(-M[1][2], M[1][1])
        rz = 0.0
    return tuple(round(math.degrees(a), 9) for a in (rx, ry, rz))


def rot_of(euler):
    """Columns (x, y, z) of R = Rz Ry Rx."""
    rx, ry, rz = (math.radians(a) for a in euler)
    cx, sx, cy, sy, cz, sz = math.cos(rx), math.sin(rx), math.cos(ry), math.sin(ry), math.cos(rz), math.sin(rz)
    M = [[cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
         [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
         [-sy, cy * sx, cy * cx]]
    return tuple(tuple(M[i][j] for i in range(3)) for j in range(3))


def apply(pose, p):
    o, (x, y, z) = pose
    return tuple(o[i] + x[i] * p[0] + y[i] * p[1] + z[i] * p[2] for i in range(3))


def vec(pose, v):
    _, (x, y, z) = pose
    return tuple(x[i] * v[0] + y[i] * v[1] + z[i] * v[2] for i in range(3))


def sub(a, b): return tuple(p - q for p, q in zip(a, b))
def add(a, b, k=1.0): return tuple(p + k * q for p, q in zip(a, b))
def dot(a, b): return sum(p * q for p, q in zip(a, b))
def norm(a):
    n = math.sqrt(dot(a, a))
    return tuple(p / n for p in a)
def cross(a, b): return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def turn_step(pose, centre, axis, degrees):
    """A PatternPart's step (in the copy's own frame) turning a part placed at `pose` by `degrees` about the
    line through `centre` along `axis` (the library's shop.about_z does it about the world's Z only)."""
    from workpiece import shop
    a = norm(axis)
    t = math.radians(degrees)
    c, s_ = math.cos(t), math.sin(t)
    def q(v):                                   # Rodrigues
        return add(add(tuple(c * x for x in v), tuple(s_ * x for x in cross(a, v))), tuple((1 - c) * dot(a, v) * x for x in a))
    o, R = pose
    QR = [q(col) for col in R]                  # the turned axes
    # step rotation: R^T QR (columns: each turned axis in the old part frame)
    step_cols = [tuple(dot(R[i], col) for i in range(3)) for col in QR]
    moved = add(centre, q(sub(o, centre)))
    tr = tuple(dot(R[i], sub(moved, o)) for i in range(3))
    return {"rotation": shop.quaternion(tuple(step_cols)), "translation": [round(v, 9) for v in tr]}


def inverse_vec(pose, v):
    """A direction of the parent's in the part's own frame (for `approach`)."""
    o, R = pose
    return tuple(round(dot(R[i], v), 9) for i in range(3))


def move_step(pose, v):
    """A PatternPart's step (in the copy's own frame) moving a part placed at `pose` by the vector v (its
    parent's axes)."""
    o, R = pose
    return {"rotation": [0, 0, 0, 1], "translation": [round(dot(R[i], v), 9) for i in range(3)]}


def place(pose):
    """add_part keywords for a pose."""
    o, (x, y, z) = pose
    return dict(at=tuple(round(v, 6) for v in o), euler=euler_of(x, y, z))


# --------------------------------------------------------------------------------------------- the servos
TOP = B.spline_top()
ROD_LIFT = 3.0               # the rod's straight part starts this far off the arm (its Z-bend's leg)
SEAT = 0.1                   # the tabs' rubber grommets: the servo stands 0,1 off its tray


def fuselage_servo(name):
    """A fuselage servo: shaft up, case aft; its arm out sideways (elevator left, rudder right)."""
    y = PP.SERVO_Y[0] if name == "elevator" else PP.SERVO_Y[1]
    z = PP.TRAY_Z + SEAT
    servo = ((PP.servo_x(), y, z), ((1, 0, 0), (0, 1, 0), (0, 0, 1)))
    out = -1.0 if name == "elevator" else 1.0
    arm = ((PP.servo_x(), y, z + TOP), ((0, out, 0), (-out, 0, 0), (0, 0, 1)))
    hole = apply(arm, (ARM_R[name], 0, 0.8))
    return servo, arm, add(hole, (0, 0, ROD_LIFT))


def aileron_servo(side):
    """An aileron servo in the wing (wing axes), shaft down, case and arm outboard."""
    s = 1.0 if side == "r" else -1.0
    o = (D.AIL_SERVO[0], s * D.AIL_SERVO[1], D.AIL_TRAY_Z - SEAT)
    servo = (o, ((0, -s, 0), (-s, 0, 0), (0, 0, -1)))          # its case (and lead) inboard of the shaft
    arm_o = apply(servo, (0, 0, TOP))
    arm = (arm_o, ((0, s, 0), (s, 0, 0), (0, 0, -1)))
    hole = apply(arm, (B.SERVO["arm_r"], 0, 0.8))
    return servo, arm, add(hole, (0, 0, -ROD_LIFT))


# ------------------------------------------------------------------------------------------------ the horns
# Each horn in its surface's own part frame (as that surface's file has it), and in the parent's frame at
# neutral. Horn frame: x aft, z away from the surface, y = z x x; its hole at (-0.5, 0, HORN_H).
HORN_HEIGHT = {"aileron": PP.HORN_H, "elevator": PP.HORN_H, "rudder": PP.HORN_H_TALL}   # each surface's horn
ARM_R = {"aileron": 10.0, "elevator": 10.0, "rudder": 13.0}    # the servo arm's hole each rod is in
RUDDER_HORN_Z = -18.0          # the rudder horn's height: its rod crosses the left side well above its bottom edge
HORN_FRONT_GAP = 2.5          # its base's front edge behind the surface's leading edge (on the flat)


def horn_elevator():
    """Under the elevator, right of its notch (y = 23: the base 19 .. 27)."""
    x0 = D.X_ELEV + HORN_FRONT_GAP
    y = D.ELEV_NOTCH + 6.0
    in_part = ((0.0, y, -x0), ((0, 0, -1), (0, -1, 0), (-1, 0, 0)))     # elevator part frame (= the stab's)
    world = ((x0, y, D.Z_STAB), ((1, 0, 0), (0, -1, 0), (0, 0, -1)))   # (= the stab's turn of in_part)
    return in_part, world


def horn_rudder():
    """On the rudder's left face, low (z = -18), 18,5 behind its leading edge: its hole clears the fuselage's left
    side when the rudder is full over (and its ball link the side's end)."""
    x0 = D.X_RUD + HORN_FRONT_GAP + 16.0
    in_part = ((D.TAIL_T / 2, x0, RUDDER_HORN_Z), ((0, 1, 0), (0, 0, 1), (1, 0, 0)))  # rudder part frame (= the fin's)
    world = ((x0, -D.TAIL_T / 2, RUDDER_HORN_Z), ((1, 0, 0), (0, 0, 1), (0, -1, 0)))
    return in_part, world


def horn_aileron(side):
    """Under the aileron, in line with its servo's arm hole."""
    s = 1.0 if side == "r" else -1.0
    x0 = D.X_HINGE + D.HINGE_GAP + 3.0 + 0.5            # on the flat behind the V nose
    y = s * (D.AIL_SERVO[1] + B.SERVO["arm_r"])
    # Aileron part frame: the right one's is the right web's ((0, 590, 0), turned -90 about z): wing
    # (x, y, z) = (py, 590 - px, pz); the left one's: (py, -(px + 301), pz).
    px = D.HALF_SPAN - y if side == "r" else -y - (D.AILERON_Y0 + D.AILERON_GAP)
    in_part = ((px, x0, 0.0), ((0, 1, 0), (-1, 0, 0) if side == "r" else (-1, 0, 0), (0, 0, -1)))
    in_part = ((px, x0, 0.0), ((0, 1, 0), (1, 0, 0), (0, 0, -1)))
    world = ((x0, y, 0.0), ((1, 0, 0), (0, -1, 0), (0, 0, -1)))
    return in_part, world


def horn_hole(world_pose, h=PP.HORN_H):
    return apply(world_pose, (-0.5, 0.0, h))


def horn_hole_axis(world_pose):
    return vec(world_pose, (0, 1, 0))


# ------------------------------------------------------------------------------------- clevises and rods
def stud_in_horn(h=PP.HORN_H):
    """The ball stud in its horn's frame: through the hole, the ball 4 off the web on its -y side."""
    return ((-0.5, -B.BALL_LINK["offset"], h), ((1, 0, 0), (0, 0, 1), (0, -1, 0)))


STUD_IN_HORN = stud_in_horn()


def ball_centre(horn_world, h=PP.HORN_H):
    return apply(horn_world, stud_in_horn(h)[0])


def linkage(start, horn_world, h=PP.HORN_H):
    """The ball link's pose on the horn's ball (x from the arm toward the ball, square to the stud's axis; z the
    stud's axis), the rod from `start` (over the arm's hole) to the link's shank end, and the rod's length."""
    c = ball_centre(horn_world, h)
    a = norm(vec(horn_world, (0, -1, 0)))
    d = sub(c, start)
    dp = norm(sub(d, tuple(dot(d, a) * v for v in a)))
    link = (c, (dp, cross(a, dp), a))
    end = apply(link, (-B.BALL_LINK["l"] - 0.5, 0, 0))     # 0,5 short of the shank's end (it screws in)
    rod = sub(end, start)
    L = math.sqrt(dot(rod, rod))
    z = norm(rod)
    xr = norm(cross((0, 0, 1), z)) if abs(z[2]) < 0.99 else (1, 0, 0)
    rod_pose = (start, (xr, cross(z, xr), z))
    return link, rod_pose, L


def throw(arm_r, horn_world, hinge_point, hinge_axis, servo_deg=40.0, h=PP.HORN_H):
    """Surface deflection (deg) for the servo's arm swung ±servo_deg: the horn's hole's arm about the hinge
    is its distance from the hinge line; the arm's end moves arm_r sin(servo_deg) along the rod."""
    r = sub(horn_hole(horn_world, h), hinge_point)
    a = norm(hinge_axis)
    rp = sub(r, tuple(dot(r, a) * v for v in a))
    lever = math.sqrt(dot(rp, rp))
    return math.degrees(math.asin(arm_r * math.sin(math.radians(servo_deg)) / lever)), lever


def side_crossing(start, end, sign):
    """Where a rod from `start` to `end` crosses a side's middle plane (sign +1 right, -1 left): (x, z)."""
    y0 = D.HALF_W0 - D.SKIN_T / 2 / D.COS_T
    for k in range(20001):
        t = k / 20000
        p = add(start, sub(end, start), t)
        ym = y0 - D.TAN_T * p[0]
        if sign * p[1] >= ym:
            return p
    return None


def report():
    out = {}
    for name, horn in (("elevator", horn_elevator()), ("rudder", horn_rudder())):
        servo, arm, start = fuselage_servo(name)
        clevis, rod, L = linkage(start, horn[1], HORN_HEIGHT[name])
        out[name] = dict(start=start, hole=horn_hole(horn[1], HORN_HEIGHT[name]), rod=L,
                         exit=side_crossing(start, apply(clevis, (-B.BALL_LINK["l"], 0, 0)), 1 if name == "elevator" else -1))
    return out


if __name__ == "__main__":
    for k, v in report().items():
        print(k, {a: (tuple(round(c, 1) for c in b) if isinstance(b, tuple) else round(b, 1)) for a, b in v.items()})


# ------------------------------------------------------------------------------ the linkage as a sub-assembly
def rod_asm(parts, name, start, horn_world, arm_pose=None, h=PP.HORN_H):
    """The pushrod with its ball link screwed on (one rigid piece), in the rod's frame: frame `a` at the rod's
    servo end (a ball joint on the arm's `rod_end`: the Z-bend in the arm's hole), frame `b` at the ball link's
    ball (a ball joint on the horn's ball stud)."""
    from workpiece import Part
    import shop_ext
    link, rod, L = linkage(start, horn_world, h)
    o, R = rod
    inv = lambda q: tuple(dot(R[i], sub(q, o)) for i in range(3))
    invv = lambda v: tuple(dot(R[i], v) for i in range(3))
    a = Part(file=f"linkage_{name}.wpc", title=f"PUSHROD {name.upper()} WITH BALL LINK")
    a.add_part(parts[f"pushrod_{name.split('_')[0]}"], id="rod")
    co, cR = link
    a.add_part(parts["ball_link"], id="link", **place((inv(co), tuple(invv(c) for c in cR))))
    # (Each frame turned as the one it joins is at neutral: the joints start where they stand, no turn to make.)
    aR = arm_pose[1] if arm_pose else ((1, 0, 0), (0, 1, 0), (0, 0, 1))
    shop_ext.frame(a, "a", (0.0, 0.0, 0.0), tuple(invv(c) for c in aR))
    bR = tuple(vec(horn_world, c) for c in stud_in_horn(h)[1])
    shop_ext.frame(a, "b", inv(co), tuple(invv(c) for c in bR))
    return a, rod
