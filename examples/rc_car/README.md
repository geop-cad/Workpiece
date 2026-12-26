# Radio-controlled car (1/12)

A rear-driven hot rod with its motor in the open, 210 mm between the axles. The harness says the electrics
first (2S pack, brushed speed controller, receiver, servo, 370 motor); the components stand where they
balance, and the printed parts are made round them.

![Picture](render.png)

- 1140 g, half of it on the driven axle; 39 km/h at the most; turns in a radius of 444 mm.
- No two parts stand in one another, and every part has a clear way in for the instructions.

Everything here is worked out and drawn, not built: nobody has printed it yet.

Run `python3 examples/rc_car/rc_car.py` to rebuild it. How it is made by hand in the application can be watched:
`workpiece-app tutorial examples/rc_car/rc_car.wpc -o tutorial.mp4 --only rc_car.wpc --length 150` (Linux, needs ffmpeg).
