# Files of other CAD programs

How many files of other CAD programs Workpiece reads, rebuilds with all their
operations, and gets the same shape of as the one stored in them.

```sh
cargo build --release -p workpiece-convert --example survey
python3 bench/convert/fetch.py ~/cad-files          # 1.4 GB, from public projects
python3 bench/convert/run.py ~/cad-files/list.json results.jsonl --jobs 4
python3 bench/convert/known.py results.jsonl ~/cad-files/cadmpeg__cadmpeg/corpus
```

The files are not in this repository: `fetch.py` names each project, its commit
and its licence. `real` files are a fixed random sample of openly licensed
hardware projects, `controls` are cadmpeg's own test files, mostly of one trait
each. Only files are looked at, never the programs that wrote them.

The stages, each counted by itself:

- **opened**: the file can be read at all.
- **history**: it has operations. **ops_read**: cadmpeg knows what each does;
  **ops_known**: so does Workpiece's converter, all its operands included.
- **rebuilt**: every operation was made again. (Parts only.)
- **shape_stored**, **shape_read**: the final shape is in the file, and
  Workpiece can import it. (A SolidWorks assembly names its parts' files.)
- **measures**: solids, volume, area and moments are those of the stored shape,
  within 1e-5. **same**: besides, the ends and middles of all edges of each lie
  on the other, within 0.001 mm and the edges' own tolerance.

## 2026-12-28, cadmpeg 0.7.13

| set | format | | files | opened | history | ops_read | ops_known | rebuilt | shape_stored | shape_read | measures | same |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| controls | f3d | assembly | 58 | 58 (100%) | 58 (100%) | 41 (70%) | 0 (0%) | 0 (0%) | 58 (100%) | 53 (91%) | 0 (0%) | 0 (0%) |
| controls | f3d | part | 232 | 232 (100%) | 232 (100%) | 204 (87%) | 66 (28%) | 53 (22%) | 230 (99%) | 215 (92%) | 45 (19%) | 45 (19%) |
| controls | f3z | assembly | 5 | 5 (100%) | 5 (100%) | 3 (60%) | 0 (0%) | 0 (0%) | 5 (100%) | 5 (100%) | 0 (0%) | 0 (0%) |
| controls | sldprt | part | 21 | 21 (100%) | 21 (100%) | 21 (100%) | 18 (85%) | 16 (76%) | 21 (100%) | 21 (100%) | 16 (76%) | 16 (76%) |
| nist | prt | assembly | 1 | 1 (100%) | 1 (100%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |
| nist | prt | part | 1 | 1 (100%) | 1 (100%) | 0 (0%) | 0 (0%) | 0 (0%) | 1 (100%) | 1 (100%) | 0 (0%) | 0 (0%) |
| nist | sldprt | part | 2 | 2 (100%) | 2 (100%) | 2 (100%) | 0 (0%) | 0 (0%) | 2 (100%) | 2 (100%) | 0 (0%) | 0 (0%) |
| real | f3d | assembly | 185 | 185 (100%) | 177 (95%) | 24 (12%) | 2 (1%) | 0 (0%) | 185 (100%) | 177 (95%) | 0 (0%) | 0 (0%) |
| real | f3d | part | 79 | 79 (100%) | 75 (94%) | 65 (82%) | 15 (18%) | 10 (12%) | 78 (98%) | 76 (96%) | 5 (6%) | 5 (6%) |
| real | f3z | assembly | 39 | 39 (100%) | 39 (100%) | 3 (7%) | 0 (0%) | 0 (0%) | 39 (100%) | 36 (92%) | 0 (0%) | 0 (0%) |
| real | sldasm | assembly | 68 | 68 (100%) | 6 (8%) | 4 (5%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |
| real | sldprt | part | 369 | 367 (99%) | 346 (93%) | 325 (88%) | 206 (55%) | 162 (43%) | 363 (98%) | 328 (88%) | 140 (37%) | 136 (36%) |
| real | x_t | part | 1 | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |

A file has 60 s; 21 took longer and count as failed from there on. Of the 136
real SolidWorks parts that come out the same, 61 are of two operations, and half
of three or fewer: the median of all is nine. 16 are lengths of one profile.
All come from four projects. A cosmetic thread counts as known: it changes no
shape, is left out, and is said.

Before holes, patterns, extrusions to a face, angled chamfers and picks by what
made them were read (the day before, the same files), 82 of the 369 had all
operations known, 73 were rebuilt and 72 came out the same. None of those was
lost.

Before the reading of stored shapes was mended (threads, bores across seams,
coarse intersections, faces the wrong way around), 275 of those 369 shapes were
read. Some of the 41 that still are not are open surfaces, not solids.
Four large Fusion assemblies whose shapes were read before now run out of time:
their threads, refused then, are read, slowly.

Before bodies, flat faces and starts off a sketch were read from Fusion, 10 of
the 79 real Fusion parts had all operations known, 6 were rebuilt and 4 came out
the same. Of the assemblies, 61 are circuit boards that Fusion generated: they
have stored bodies and no history to rebuild.
