# Radio-controlled drone (5 inch)

A quadcopter on a printed frame. The wire harness comes first, then the components, then two plates and
four equal arms with a groove each for the motor's wires.

![Picture](render.png)

- 688 g with its battery; the propellers lift 7.6 times that; about 7.5 minutes of hovering.
- The arms bend first at 254 Hz, between the propellers' speed in the hover (175 Hz) and at full throttle
  (475 Hz): it passes through that speed.
- At full throttle the motors ask for as much as the battery's label promises (150 A) and more than the XT60
  plug takes for long: for bursts only.

Everything here is worked out and drawn, not built: nobody has printed it yet.

Run `python3 examples/rc_drone/rc_drone.py` to rebuild it. How it is made by hand in the application can be watched:
`workpiece-app tutorial examples/rc_drone/rc_drone.wpc -o tutorial.mp4 --only rc_drone.wpc --length 150` (Linux, needs ffmpeg).
