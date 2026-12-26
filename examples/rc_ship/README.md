# Radio-controlled harbour tug

A 413 mm tug. The hull is lofted through three waterlines, shelled and printed in two halves, screwed
together; the motor stands on a bed of its own and turns the propeller through a stern tube.

![Picture](render.png)

- 1650 g: it floats 58 mm deep, 2 mm deeper at the bow, with a metacentric height of 13 mm. That is upright,
  but not by much: put nothing heavy up high.
- The battery's wire is 15 mm longer than its lead: it needs a short extension.
- Four parts overlap on purpose: the clevises screwed onto the pushrod, and the servo's horn on its shaft
  and with the clevis's pin through it (its hole is drilled out).

Everything here is worked out and drawn, not built: nobody has printed it yet.

Run `python3 examples/rc_ship/rc_ship.py` to rebuild it. How it is made by hand in the application can be watched:
`workpiece-app tutorial examples/rc_ship/rc_ship.wpc -o tutorial.mp4 --only rc_ship.wpc --length 150` (Linux, needs ffmpeg).
