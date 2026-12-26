# Tutorial films

`workpiece-app tutorial` films how a part is made. It opens the application on an empty part, works out from the
part file what a person would click, drag and type to come to the same, does it with a pointer and a keyboard, and
writes a film of the window. Nothing is recorded beforehand and nobody has to sit there. The film opens with the
finished part, turning round once for five seconds.

## From the application

*File → Tutorial film…* makes one of the part that is open (the command search, Ctrl+K, finds it too). Say how long
it is to be, or have it at a person's pace; of an assembly, whether the parts it places are made first. The part has
to be saved: the film is made from its file. It is made beside the window, which shows how far it is, and you can go
on working. At the end the window says where the film is, and what in it could not be done by hand.

## From the command line

```sh
workpiece-app tutorial part.wpc -o film.mp4                 # every step, at a person's pace
workpiece-app tutorial part.wpc -o film.mp4 --length 90     # faster, so that it lasts about 90 seconds
workpiece-app tutorial assembly.wpc -o film.mp4 --only assembly.wpc   # the assembly, not the parts it places
workpiece-app tutorial part.wpc --check --report report.json          # no film: can it be made by hand?
```

The film takes much longer to make than to watch, longer still without a graphics card.

An assembly's parts are made first, each in its own file, and then placed. `--steps 5` stops after five steps.
It runs on Linux; the film needs `ffmpeg`. No window opens.

A drawing's sheet is said first (size, scale, projection), then its views are added and dragged to their places, then
its title block is filled in. Notes and dimensions put on a sheet one by one are not made yet, and count as misses.

Wires of a harness are laid by clicking *Route it*, which finds a way round the parts. A wire whose way in the file
was dragged otherwise is a miss: route it again in the file to have it filmed.

## The check

For each step the controls of its dialog, the canvas and the view are tried on a copy of the model, and what brings
the step nearer to the file's is then done for real: a click counts only where the application itself would take it.
What no control comes to is a *miss*. A miss is said in the output and in the report (`not by hand`), and that value
is then taken from the file, so that the next steps stand on the right thing; the film says so where it happens.

Three things to know when reading a report:

- A miss says that the search found no way, not that there is none. It gives up on a click or a wire after a while,
  so a slow computer finds a little less.
- The order of an assembly's instructions is said by taking the assembly apart: each part and wire is clicked off,
  the last step first. What is said of a step is typed while the step shows.
- A direction from which a part goes in, or the view its step is drawn from, written in a script as numbers has no
  field in the application, where an edge, a face or the present view is taken instead. Such a step is made without
  it, and counted (`ways in typed as numbers`): only the assembly instructions differ.
