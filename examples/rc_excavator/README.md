# Radio-controlled excavator (1/16)

A tracked excavator that slews, with a three-piece arm worked by three servos through links and a
pushrod. The harness says the electrics first (a 3S pack as counterweight, three brushed controllers,
a receiver, three servos, three 370 motors); the components stand where they balance, and the printed
parts are made round them.

![Picture](render.png)

- 1.85 kg; a crawler's winding in each side wall turns its track through the library's one gear
  ratio, 9 km/h at the most and 77 N of pull at stall; the house slews on a printed ring the same way.
- The arm's linkage is worked out over each joint's swing; with 100 g carried in the bucket and the
  arm out level, the machine stands 88 mm from tipping off the front of its tracks.
- No two parts stand in one another, and every part has a clear way in for the instructions.

Everything here is worked out and drawn, not built: nobody has printed it yet.

Run `python3 examples/rc_excavator/rc_excavator.py` to rebuild it. The bucket servo's lead needs a
300 mm servo extension to reach the receiver; everything else plugs straight in.
