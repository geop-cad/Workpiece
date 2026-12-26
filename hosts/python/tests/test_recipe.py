"""What the authoring layer writes into a recipe, without building it (no binary needed):
    python3 -m unittest discover -s hosts/python/tests
"""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from workpiece import Part, datum, on_surface, through, topo, view  # noqa: E402


class Recipes(unittest.TestCase):
    def drawing_args(self, part, **more):
        part.drawing(views=[view("front", "Front", (100, 100))], **more)
        return [s for s in part.recipe()["steps"] if isinstance(s, dict) and s.get("op") == "Drawing"][-1]["args"]

    def test_hole_counts_are_written_iso_by_default(self):
        # `4× Ø9`, not `(4) PLACES`, unless the sheet asks for it.
        self.assertFalse(self.drawing_args(Part())["places"])
        self.assertTrue(self.drawing_args(Part(), places=True)["places"])

    def test_curves_are_drawn_between_points_by_name(self):
        s = Part().sketch("XY", id="s")
        a, b = s.point(0, 0, "a"), s.point(10, 0, "b")
        self.assertEqual(s.line(a, b, "ab"), "ab")
        self.assertEqual(s.circle(s.origin, 5, "c"), "c")
        self.assertEqual(s.arc(a, b, s.origin, "r"), "r")
        with self.assertRaisesRegex(TypeError, r"circle: center is a point's name.*not \(17\.75, 0\)"):
            s.circle((17.75, 0), 5)
        with self.assertRaisesRegex(TypeError, "line: b is a point's name"):
            s.line(a, (1, 2))

    def test_planes_are_said_one_way(self):
        p = Part()
        p.plane("Z", 5, id="mid")
        s = p.sketch(datum("mid"), id="on_mid")
        f = p.sketch(topo("block/end"), id="on_face")
        plane = {x["sketch"]["id"]: x["sketch"]["plane"] for x in p.recipe()["steps"] if "sketch" in x}
        self.assertEqual(plane[s.id], {"Datum": "mid"})
        self.assertEqual(plane[f.id], {"Topology": "block/end"})

    def test_a_part_can_be_drawn_whole_in_a_section(self):
        self.assertEqual(Part(title="SHAFT", sectioned=False).recipe()["properties"],
                         {"Title": "SHAFT", "Sectioned": "No"})
        self.assertNotIn("properties", Part().recipe())

    def test_classic_mates_hold_a_part(self):
        from workpiece import anchor, datum, mate
        with self.assertRaises(ValueError):
            mate(anchor(datum("origin")), anchor(datum("origin")), "Distance")
        with self.assertRaises(ValueError):
            mate(anchor(datum("origin")), anchor(datum("origin")), "Parallel", offset=(0, 0, 1))
        made = mate(anchor(datum("origin")), anchor(datum("origin")), "Distance", value=5)
        self.assertEqual((made["relation"], made["value"]), ("Distance", 5.0))

    def test_what_a_part_touches_is_asked_one_way_at_a_time(self):
        from workpiece import touching
        self.assertEqual(touching("plate", free=1)["onto"], ["plate"])
        self.assertEqual(touching("motor", joint="Revolute", angle=(-20, 20))["angle"], (-20, 20))
        for wrong in (dict(joint="Glued"), dict(joint="Revolute", free=1), dict(angle=(0, 1)), dict(only=["Near"])):
            with self.assertRaises(ValueError):
                touching("plate", **wrong)

    def test_an_assembly_can_move_where_it_is_placed(self):
        p = Part()
        p.add_part("wing.wpc", id="wing", flexible=True)
        p.add_part("wing.wpc", id="still")
        moving, still = (s["args"] for s in p.recipe()["steps"])
        self.assertTrue(moving["flexible"])
        self.assertNotIn("flexible", still)

    def test_a_harness_is_said_and_carried_out(self):
        p = Part()
        p.harness({"board": ("ControllerBoard", "Arduino Nano", (20, 30)), "sonar": ("SensorBoard", "Ultrasonic HC-SR04")},
                  [("board.analog:3,8,9,1", "sonar.pins", "W1")])
        p.harness_part("board", at=(0, 0, 8))
        p.standard_part("SensorBoard", "Ultrasonic HC-SR04", id="eyes")
        p.designate("sonar", "eyes")
        p.harness_wire("W1", via=[on_surface("plate", topo("b/end"), (30, 10, 2)),
                                  through("plate", topo("h/rim"), (40, 0, 2))])
        steps = p.recipe()["steps"]
        self.assertEqual([s["op"] for s in steps],
                         ["Harness", "HarnessPart", "StandardPart", "Designate", "HarnessWire"])
        self.assertEqual(steps[0]["args"]["harness"]["components"][0]["at"], [20.0, 30.0])
        self.assertEqual(len(steps[4]["args"]["via"]), 2)
        with self.assertRaisesRegex(ValueError, "lidar"):
            p.harness_part("lidar")

    def test_a_harness_says_connectors_and_rules_of_its_own(self):
        p = Part()
        p.harness({}, [])
        self.assertNotIn("rules", p.recipe()["steps"][0]["args"]["harness"])
        p.harness({}, [], id="own", connectors=[dict(name="Acme", contacts=3)],
                  rules=[("Pins", "OUT", "DATA", False, "the levels differ"), ("Connectors", "Acme", "JST-XH", True)])
        rules = p.recipe()["steps"][1]["args"]["harness"]["rules"]
        self.assertEqual(rules["connectors"][0]["name"], "Acme")
        self.assertEqual(rules["pairs"][0]["why"], "the levels differ")
        self.assertTrue(rules["pairs"][1]["goes"])


if __name__ == "__main__":
    unittest.main()
