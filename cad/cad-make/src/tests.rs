//! The command line's own tests.
use super::*;
use crate::recipe::plane;
use workpiece_core::Reference;

#[test]
fn a_step_with_an_argument_its_kind_lacks_is_refused() {
    let recipe = |args: Value| json!({ "steps": [{ "op": "Hole", "id": "h", "args": args }] });
    // A known argument is let by (and so is an empty unknown one).
    assert!(made(&recipe(json!({ "diameter": { "value": 5.0 } })), "part.wpc").is_ok());
    let said = match made(&recipe(json!({ "next": true })), "part.wpc") {
        Err(e) => e.to_string(),
        Ok(_) => panic!("refused"),
    };
    assert!(
        said.contains("step 0 (Hole h)") && said.contains("\"next\""),
        "{said}"
    );
    assert!(
        said.contains("extent"),
        "it names the valid arguments: {said}"
    );
}

#[test]
fn a_plane_is_said_as_every_step_says_a_reference() {
    // The origin's planes by their names; a datum and a face as any
    // step refers to them; the sketch-only forms of old are refused.
    assert!(plane(&json!("XY")).is_ok());
    assert_eq!(
        plane(&json!({ "Datum": "mid" })).unwrap(),
        Reference::datum("mid")
    );
    assert_eq!(
        plane(&json!({ "Topology": "base/end" })).unwrap(),
        Reference::topology("base/end")
    );
    assert!(plane(&json!({ "datum": "mid" })).is_err());
}

#[test]
fn a_sketch_of_an_assembly_projects_an_edge_of_a_placed_part() {
    let folder = std::env::temp_dir().join(format!("workpiece_cli_placed_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let in_folder = |name: &str| folder.join(name).to_string_lossy().into_owned();
    let rect = |id: &str, w: f64, h: f64| {
        json!({ "id": id, "plane": "XY",
            "points": { "a": [0.0, 0.0], "b": [w, 0.0], "c": [w, h], "d": [0.0, h] },
            "lines": { "ab": ["a", "b"], "bc": ["b", "c"], "cd": ["c", "d"], "da": ["d", "a"] },
            "constraints": [["horizontal", "ab"], ["horizontal", "cd"],
                            ["vertical", "bc"], ["vertical", "da"]] })
    };
    let plate = json!({ "material": null, "steps": [
        { "sketch": rect("s", 40.0, 20.0) },
        { "op": "Extrude", "id": "plate",
          "args": { "sketch": { "Profile": "s" }, "distance": 10.0, "combine": "NewBody" } },
    ] });
    let (part, _) = made(&plate, &in_folder("plate.wpc")).unwrap();
    std::fs::write(in_folder("plate.wpc"), part.to_text().unwrap()).unwrap();
    // The assembly places it, projects the plate's top edge into a
    // sketch, lays a square on it and extrudes that.
    let mut square = rect("q", 10.0, 10.0);
    square["constraints"]
        .as_array_mut()
        .unwrap()
        .push(json!(["point_on", "a", "rim"]));
    square["project"] = json!({ "rim": { "Placed": { "instance": "p1",
        "source": { "Topology": "plate/end/e11" } } } });
    let said = json!({ "steps": [
        { "op": "AddPart", "id": "p1",
          "args": { "part": "plate.wpc", "hold": { "fixed": true, "mates": [] }, "bodies": [] },
          "pose": { "at": [0.0, 0.0, 5.0], "euler": [0.0, 0.0, 0.0] } },
        { "sketch": square.clone() },
        { "op": "Extrude", "id": "x",
          "args": { "sketch": { "Profile": "q" }, "distance": 3.0, "combine": "NewBody" } },
    ] });
    let made_in_folder = made(&said, &in_folder("asm.wpc"));
    let (assembly, _) = match made_in_folder {
        Ok(made) => made,
        Err(e) => panic!("{e:#}"),
    };
    // And so it does after a cut into the plate, which the plate's own file
    // has no step for before the assembly is written.
    let mut cut = said.clone();
    let mut again = square.clone();
    again["id"] = json!("again");
    let plate_of = json!({ "Placed": { "instance": "p1", "source": { "Topology": "plate" } } });
    cut["steps"].as_array_mut().unwrap().extend([
        json!({ "sketch": rect("c", 4.0, 4.0) }),
        json!({ "op": "Extrude", "id": "pocket",
          "args": { "sketch": { "Profile": "c" }, "distance": 8.0, "combine": "Cut",
                    "target": [plate_of] } }),
        json!({ "sketch": again }),
    ]);
    if let Err(e) = made(&cut, &in_folder("asm.wpc")) {
        panic!("{e:#}");
    }
    let workspace = workspace_of(&in_folder("asm.wpc"), assembly).unwrap();
    let built = workpiece_part::Engine::inline()
        .build(
            &std::sync::Arc::new(workspace),
            &in_folder("asm.wpc"),
            None,
            &|_| true,
            &workpiece_part::Cancel::new(),
        )
        .unwrap();
    assert!(built.world.extent().is_some());
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn make_and_report_say_the_same_of_one_part() {
    // The entry both hosts run: a recipe made into a part file, with its
    // report; then the same part file reported on.
    let folder = std::env::temp_dir().join(format!("workpiece_make_entry_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let at = |name: &str| folder.join(name).to_string_lossy().into_owned();
    let recipe = json!({ "steps": [
        { "sketch": { "id": "s", "plane": "XY",
            "points": { "a": [0.0, 0.0], "b": [20.0, 0.0], "c": [20.0, 10.0], "d": [0.0, 10.0] },
            "lines": { "ab": ["a", "b"], "bc": ["b", "c"], "cd": ["c", "d"], "da": ["d", "a"] },
            "constraints": [["horizontal", "ab"], ["horizontal", "cd"], ["vertical", "bc"], ["vertical", "da"]] } },
        { "op": "Extrude", "id": "plate", "args": { "sketch": { "Profile": "s" }, "distance": 5.0, "combine": "NewBody" } },
    ] });
    files::write(&at("recipe.json"), recipe.to_string()).unwrap();
    let run = |args: &[&str]| {
        let lines = std::cell::RefCell::new(Vec::<String>::new());
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        command(&args, &|line| lines.borrow_mut().push(line.to_owned())).unwrap();
        lines.into_inner()
    };
    let made = run(&[
        "make",
        &at("recipe.json"),
        "-o",
        &at("plate.wpc"),
        "--report",
        &at("r.json"),
    ]);
    assert!(made.contains(&"ok      plate".to_owned()), "{made:?}");
    assert!(made.contains(&"0 of 2 steps failed".to_owned()), "{made:?}");
    let report: Value =
        serde_json::from_str(&files::read_to_string(&at("r.json")).unwrap()).unwrap();
    assert_eq!(report["failed_steps"], 0);
    let volume = report["bodies"][0]["volume"].as_f64().unwrap();
    assert!((volume - 1000.0).abs() < 1e-6, "{volume}");
    let reported = run(&["report", &at("plate.wpc")]);
    assert!(
        reported.contains(&"0 of 2 steps failed".to_owned()),
        "{reported:?}"
    );
    assert!(command(&["frobnicate".to_owned()], &|_| ()).is_err());
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn a_sketch_says_an_ellipse_by_its_centre_and_semi_axes() {
    // An ellipse turned 30° from u, extruded: a cylinder of area pi a b.
    let folder =
        std::env::temp_dir().join(format!("workpiece_make_ellipse_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let at = |name: &str| folder.join(name).to_string_lossy().into_owned();
    let turned = [0.75f64.sqrt(), 0.5]; // 30° from u
    let recipe = json!({ "steps": [
        { "sketch": { "id": "s", "plane": "XY", "points": { "c": [5.0, 2.0] }, "fixed": ["c"],
            "ellipses": { "e": { "center": "c", "major": 12.0, "minor": 7.0, "along": turned } } } },
        { "op": "Extrude", "id": "cam", "args": { "sketch": { "Profile": "s" }, "distance": 4.0, "combine": "NewBody" } },
    ] });
    files::write(&at("recipe.json"), recipe.to_string()).unwrap();
    let args: Vec<String> = [
        "make",
        &at("recipe.json"),
        "-o",
        &at("cam.wpc"),
        "--report",
        &at("r.json"),
    ]
    .iter()
    .map(|a| a.to_string())
    .collect();
    command(&args, &|_| ()).unwrap();
    let report: Value =
        serde_json::from_str(&files::read_to_string(&at("r.json")).unwrap()).unwrap();
    assert_eq!(report["failed_steps"], 0);
    let volume = report["bodies"][0]["volume"].as_f64().unwrap();
    let exact = std::f64::consts::PI * 12.0 * 7.0 * 4.0;
    assert!(
        (volume - exact).abs() < 1e-6 * exact,
        "{volume} against {exact}"
    );
    // Placed by its numbers: nothing of it is left free.
    let sketch = &report["steps"][0]["sketch"];
    assert_eq!(sketch["degrees_of_freedom"], 0, "{sketch}");
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn a_length_is_a_size_and_a_curve_is_drawn_about_points_by_name() {
    let sketch = |points: Value, circles: Value, constraints: Value| {
        json!({ "steps": [{ "sketch": { "id": "s", "plane": "XY", "points": points,
            "circles": circles, "constraints": constraints } }] })
    };
    let refused = |recipe: Value| match made(&recipe, "part.wpc") {
        Err(e) => format!("{e:#}"),
        Ok(_) => panic!("refused"),
    };
    let points = json!({ "a": [0.0, 0.0], "b": [15.0, 0.0] });
    let said = refused(sketch(
        points.clone(),
        json!({}),
        json!([["distance_u", "a", "b", -15.0]]),
    ));
    assert!(said.contains("a length is a size, not negative"), "{said}");
    assert!(
        made(
            &sketch(
                points.clone(),
                json!({}),
                json!([["distance_u", "a", "b", 15.0]])
            ),
            "part.wpc"
        )
        .is_ok()
    );
    let said = refused(sketch(
        points,
        json!({ "c": { "center": [17.75, 0.0], "radius": 5.0 } }),
        json!([]),
    ));
    assert!(
        said.contains("circle \"c\": its center") && said.contains("[17.75,0.0]"),
        "{said}"
    );
}

#[test]
fn an_assembly_that_edits_its_parts_writes_their_steps() {
    let folder = std::env::temp_dir().join(format!("workpiece_cli_edits_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str| folder.join(name).to_string_lossy().into_owned();
    let make = |name: &str, recipe: Value| {
        let from = file("recipe.json");
        std::fs::write(&from, recipe.to_string()).unwrap();
        let args = ["make", &from, "-o", &file(name)].map(str::to_owned);
        command(&args, &|_| {})
    };
    let square = |id: &str, w: f64| {
        json!({ "sketch": { "id": id, "plane": "XY",
            "points": { "a": [0.0, 0.0], "b": [w, 0.0], "c": [w, w], "d": [0.0, w] },
            "lines": { "ab": ["a", "b"], "bc": ["b", "c"], "cd": ["c", "d"], "da": ["d", "a"] } } })
    };
    let plate = json!({ "material": null, "steps": [
        square("s", 20.0),
        { "op": "Extrude", "id": "plate",
          "args": { "sketch": { "Profile": "s" }, "distance": 4.0, "combine": "NewBody" } },
    ] });
    make("plate.wpc", plate).unwrap();
    let place = json!({ "op": "AddPart", "id": "p", "args": { "part": "plate.wpc", "hold": { "fixed": true } } });
    let cut = json!({ "op": "Extrude", "id": "cut", "args": {
        "sketch": { "Profile": "t" }, "distance": 4.0, "combine": "Cut",
        "target": { "Placed": { "instance": "p", "source": { "Topology": "plate" } } } } });
    let plain = json!({ "material": null, "steps": [place, square("t", 5.0)] });
    let mut steps = plain["steps"].as_array().unwrap().clone();
    steps.push(cut);
    let ids = || -> Vec<String> {
        let part = Part::from_text(&std::fs::read_to_string(file("plate.wpc")).unwrap()).unwrap();
        part.program.iter().map(|op| op.id().to_owned()).collect()
    };
    // Made with the cut, the plate's file has its step; made again it has
    // one still; without the cut none.
    for _ in 0..2 {
        make("asm.wpc", json!({ "material": null, "steps": steps })).unwrap();
        assert_eq!(ids(), ["s", "plate", "cut"]);
    }
    make("asm.wpc", plain).unwrap();
    assert_eq!(ids(), ["s", "plate"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_report_of_a_part_says_what_its_assembly_cannot_make() {
    let folder = std::env::temp_dir().join(format!("workpiece_cli_circle_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str| folder.join(name).to_string_lossy().into_owned();
    let make = |name: &str, steps: Value| {
        let recipe = json!({ "material": null, "steps": steps });
        std::fs::write(file("recipe.json"), recipe.to_string()).unwrap();
        let args = ["make", &file("recipe.json"), "-o", &file(name)].map(str::to_owned);
        command(&args, &|_| {}).unwrap();
    };
    let square = |id: &str, w: f64| {
        json!({ "sketch": { "id": id, "plane": "XY",
            "points": { "a": [0.0, 0.0], "b": [w, 0.0], "c": [w, w], "d": [0.0, w] },
            "lines": { "ab": ["a", "b"], "bc": ["b", "c"], "cd": ["c", "d"], "da": ["d", "a"] } } })
    };
    let place = |id: &str| {
        json!({ "op": "AddPart", "id": id,
                "args": { "part": format!("{id}.wpc"), "hold": { "fixed": true } } })
    };
    let body =
        |of: &str| json!({ "Placed": { "instance": of, "source": { "Topology": "plate" } } });
    let cut = |id: &str, depth: f64| {
        json!({ "op": "Extrude", "id": id, "args": {
            "sketch": { "Profile": "t" }, "distance": depth, "combine": "Cut",
            "target": [body("a"), body("b")] } })
    };
    for name in ["a.wpc", "b.wpc"] {
        let plate = json!({ "op": "Extrude", "id": "plate", "args": {
            "sketch": { "Profile": "s" }, "distance": 4.0, "combine": "NewBody" } });
        make(name, json!([square("s", 20.0), plate]));
    }
    let steps = json!([
        place("a"),
        place("b"),
        square("t", 5.0),
        cut("one", 1.0),
        cut("two", 2.0)
    ]);
    make("asm.wpc", steps);
    let failed = |name: &str| -> Vec<String> {
        let said = std::cell::RefCell::new(Vec::new());
        let args = ["report", &file(name)].map(str::to_owned);
        // (A report of steps that fail may fail itself, once all is said.)
        let _ = command(&args, &|line| said.borrow_mut().push(line.to_owned()));
        let lines = said.into_inner().into_iter();
        lines.filter(|l| l.starts_with("FAILED")).collect()
    };
    for name in ["asm.wpc", "a.wpc", "b.wpc"] {
        assert_eq!(failed(name), Vec::<String>::new(), "{name}");
    }
    // The steps swapped in one of the files, as a merge may leave them.
    let mut part = Part::from_text(&std::fs::read_to_string(file("b.wpc")).unwrap()).unwrap();
    part.program.swap(2, 3);
    std::fs::write(file("b.wpc"), part.to_text().unwrap()).unwrap();
    for name in ["asm.wpc", "a.wpc", "b.wpc"] {
        let failed = failed(name);
        assert_eq!(failed.len(), 2, "{name}: {failed:?}");
        for line in failed {
            assert!(line.contains("one of asm.wpc needs b.wpc"), "{line}");
            assert!(!line.contains(&*folder.to_string_lossy()), "{line}");
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}
