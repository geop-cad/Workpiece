# Radio-controlled sport plane

A printed aeroplane of 0.96 m span on two carbon tubes: one through the wing, one from the pod to the tail.

![Picture](render.png)

- About 0.9 kg to fly; it stalls at 8.5 m/s, so it wants a fast throw. The centre of gravity is 8 % of the
  chord in front of the neutral point.
- The spar carries 83 MPa at 5 g.
- The wires of the battery and of both aileron servos are longer than their leads: they need extensions.

Everything here is worked out and drawn, not built: nobody has printed it yet.

Run `python3 examples/rc_sport_plane/rc_sport_plane.py` to rebuild it. How it is made by hand in the application can be watched:
`workpiece-app tutorial examples/rc_sport_plane/rc_sport_plane.wpc -o tutorial.mp4 --only rc_sport_plane.wpc --length 150` (Linux, needs ffmpeg).
