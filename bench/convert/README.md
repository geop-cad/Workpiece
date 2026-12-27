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

## 2026-12-27, cadmpeg 0.7.13

| set | format | | files | opened | history | ops_read | ops_known | rebuilt | shape_stored | shape_read | measures | same |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| controls | f3d | assembly | 58 | 58 (100%) | 58 (100%) | 41 (70%) | 0 (0%) | 0 (0%) | 58 (100%) | 53 (91%) | 0 (0%) | 0 (0%) |
| controls | f3d | part | 232 | 232 (100%) | 232 (100%) | 204 (87%) | 50 (21%) | 36 (15%) | 230 (99%) | 213 (91%) | 28 (12%) | 28 (12%) |
| controls | f3z | assembly | 5 | 5 (100%) | 5 (100%) | 3 (60%) | 0 (0%) | 0 (0%) | 5 (100%) | 5 (100%) | 0 (0%) | 0 (0%) |
| controls | sldprt | part | 21 | 21 (100%) | 21 (100%) | 21 (100%) | 18 (85%) | 13 (61%) | 21 (100%) | 21 (100%) | 13 (61%) | 13 (61%) |
| nist | prt | assembly | 1 | 1 (100%) | 1 (100%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |
| nist | prt | part | 1 | 1 (100%) | 1 (100%) | 0 (0%) | 0 (0%) | 0 (0%) | 1 (100%) | 1 (100%) | 0 (0%) | 0 (0%) |
| nist | sldprt | part | 2 | 2 (100%) | 2 (100%) | 2 (100%) | 0 (0%) | 0 (0%) | 2 (100%) | 2 (100%) | 0 (0%) | 0 (0%) |
| real | f3d | assembly | 184 | 184 (100%) | 176 (95%) | 24 (13%) | 2 (1%) | 0 (0%) | 184 (100%) | 177 (96%) | 0 (0%) | 0 (0%) |
| real | f3d | part | 80 | 77 (96%) | 73 (91%) | 65 (81%) | 10 (12%) | 6 (7%) | 76 (95%) | 74 (92%) | 4 (5%) | 4 (5%) |
| real | f3z | assembly | 37 | 37 (100%) | 37 (100%) | 3 (8%) | 0 (0%) | 0 (0%) | 37 (100%) | 33 (89%) | 0 (0%) | 0 (0%) |
| real | f3z | part | 2 | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |
| real | sldasm | assembly | 68 | 68 (100%) | 6 (8%) | 4 (5%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |
| real | sldprt | part | 369 | 366 (99%) | 345 (93%) | 324 (87%) | 205 (55%) | 162 (43%) | 362 (98%) | 275 (74%) | 140 (37%) | 136 (36%) |
| real | x_t | part | 1 | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) | 0 (0%) |

A file has 60 s; 21 took longer and count as failed from there on. Of the 136
real SolidWorks parts that come out the same, 61 are of two operations, and half
of three or fewer: the median of all is nine. 16 are lengths of one profile.
All come from four projects. A cosmetic thread counts as known: it changes no
shape, is left out, and is said.

Before holes, patterns, extrusions to a face, angled chamfers and picks by what
made them were read (the same day, the same files), 82 of the 369 had all
operations known, 73 were rebuilt and 72 came out the same. None of those was
lost.
