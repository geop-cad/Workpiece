# Tutorial films

`workpiece-app tutorial` films how a part is made. It opens the application on an empty part, works out from the
part file what a person would click, drag and type to come to the same, does it with a pointer and a keyboard, and
writes a film of the window. Nothing is recorded beforehand and nobody has to sit there.

```sh
workpiece-app tutorial part.wpc -o film.mp4                 # every step, at a person's pace
workpiece-app tutorial part.wpc -o film.mp4 --length 90     # faster, so that it lasts about 90 seconds
workpiece-app tutorial assembly.wpc -o film.mp4 --only assembly.wpc   # the assembly, not the parts it places
workpiece-app tutorial part.wpc --check --report report.json          # no film: can it be made by hand?
```

An assembly's parts are made first, each in its own file, and then placed. `--steps 5` stops after five steps.
It runs on Linux; the film needs `ffmpeg`. No window opens.

## The check

For each step the controls of its dialog, the canvas and the view are tried on a copy of the model, and what brings
the step nearer to the file's is then done for real: a click counts only where the application itself would take it.
What no control comes to is a *miss*. A miss is said in the output and in the report (`not by hand`), and that value
is then taken from the file, so that the next steps stand on the right thing; the film says so where it happens.

Three things to know when reading a report:

- A miss says that the search found no way, not that there is none. It gives up on a click or a wire after a while,
  so a slow computer finds a little less.
- The order of an assembly's instructions is not clicked through: Earlier and Later move a step one place a click,
  which is hundreds of clicks in a large assembly. It is left out and named (`orders not clicked through`).
- A direction from which a part goes in, or the view its step is drawn from, written in a script as numbers has no
  field in the application, where an edge, a face or the present view is taken instead. Such a step is made without
  it, and counted (`ways in typed as numbers`): only the assembly instructions differ.
