//! What the operations of this crate make.

use workpiece_ops_standard::StandardPartArgs;
use workpiece_ops_testing::*;

#[test]
fn standard_parts_have_the_sizes_the_standards_give() -> anyhow::Result<()> {
    use workpiece_ops_standard::{StandardKind, StandardPart, StandardPartArgs, lengths, standard};
    let hexagon = |flats: f64| 3.0_f64.sqrt() / 2.0 * flats * flats;
    // An M6 nut: a hexagon 10 across, 5.2 high, with a hole of 6.
    let nut = standard("n", StandardKind::HexNut, "M6", 0.0)?;
    close(
        workpiece_boolean::measure(&nut).volume,
        (hexagon(10.0) - PI * 9.0) * 5.2,
        1e-6,
    );
    // An M8 × 30 screw: a head 13 across and 5.3 high on a shank of 8.
    let screw = standard("s", StandardKind::HexScrew, "M8", 30.0)?;
    close(
        workpiece_boolean::measure(&screw).volume,
        hexagon(13.0) * 5.3 + PI * 16.0 * 30.0,
        1e-6,
    );
    // A 608 bearing: 8 × 22 × 7. Placed by the operation, it is a part
    // of its own, to be dragged and held by joints like any other.
    let mut b = Standalone::new();
    StandardPart {
        id: "bearing".into(),
        args: StandardPartArgs {
            kind: StandardKind::Bearing,
            size: "608".into(),
            ..Default::default()
        },
    }
    .apply(&mut b)?;
    let placed = &b.world.instances["bearing"];
    assert_eq!(placed.world.topo.validate(), Ok(()));
    // Its two rings, each 0.36 of the section's height; of steel, called
    // by its designation, cut by a section like any ring.
    let ring = |name: &str| -> anyhow::Result<f64> {
        let id = placed.world.topo.resolve(name).expect("the ring");
        let ring = workpiece_boolean::read(&placed.world.topo, id)?;
        Ok(workpiece_boolean::measure(&ring).volume)
    };
    let wall: f64 = 7.0 * 0.36;
    close(
        ring("bearing")?,
        PI * (121.0 - (11.0 - wall).powi(2)) * 7.0,
        1e-6,
    );
    close(
        ring("bearing/inner")?,
        PI * ((4.0 + wall).powi(2) - 16.0) * 7.0,
        1e-6,
    );
    assert_eq!(placed.world.material.as_deref(), Some("Steel"));
    assert_eq!(
        placed.world.designation.as_deref(),
        Some("Deep groove ball bearing 608")
    );
    assert_eq!(
        placed.world.sectioned,
        workpiece_core::world::Sectioned::Cut
    );
    // A screw is drawn whole where a section runs along it.
    assert_eq!(
        StandardKind::SocketScrew.designation("M5", 16.0),
        "Socket head cap screw ISO 4762 M5×16"
    );
    assert!(
        !StandardKind::SocketScrew
            .sectioned()
            .cuts(workpiece_core::math::Point3::X)
    );
    // Screws come in the lengths of the standard, each size in its own
    // range of them; no other length is made.
    assert_eq!(
        lengths("M3").first().zip(lengths("M3").last()),
        Some((&6.0, &30.0))
    );
    assert!(lengths("M8").contains(&35.0) && !lengths("M8").contains(&12.0));
    let screw = |length: f64| StandardPart {
        id: "screw".into(),
        args: StandardPartArgs {
            size: "M8".into(),
            length,
            ..Default::default()
        },
    };
    assert!(screw(35.0).apply(&mut b.clone()).is_ok());
    assert!(screw(33.0).apply(&mut b).is_err());
    assert!(standard("x", StandardKind::Washer, "M7", 0.0).is_err());
    Ok(())
}

#[test]
fn the_catalogue_is_one_list_that_filters_narrow() -> anyhow::Result<()> {
    use workpiece_core::widgets::Shown;
    use workpiece_core::{Operation, Widget};
    use workpiece_ops_standard::{Family, Filter, StandardKind, StandardPart, catalogue};
    let all = catalogue();
    // Every screw in every length, and one of everything else a size.
    let label = "Socket head cap screw M5 × 16 · ISO 4762";
    assert!(all.iter().any(|e| e.label() == label));
    assert!(
        all.iter()
            .any(|e| e.label() == "Deep groove ball bearing 608 · ISO 15")
    );
    let nuts = Filter {
        family: Some(Family::Nuts),
        size: Some("M8".into()),
        ..Filter::default()
    };
    let shown: Vec<_> = all.iter().filter(|e| nuts.takes(e)).collect();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].kind, StandardKind::HexNut);
    // The dialog: the filters, then the list, searched; choosing a row
    // makes the part that row is.
    let op = StandardPart {
        id: "s".into(),
        args: Default::default(),
    };
    let world = std::sync::Arc::new(workpiece_core::World::new());
    let cache = workpiece_core::Cache::default();
    let context = workpiece_core::EditContext::standalone(&world, &cache);
    let screws = Filter {
        family: Some(Family::Screws),
        size: Some("M8".into()),
        ..Filter::default()
    };
    let edit = op.args.visualize_edit(&context, &screws);
    let Widget::VBox(groups) = &edit.dialog else {
        anyhow::bail!("expected a column of groups");
    };
    let Some(Widget::Group(part)) = groups.children.first() else {
        anyhow::bail!("expected what part it is first");
    };
    assert_eq!(part.label, "Part");
    let labels: Vec<&str> = groups
        .children
        .iter()
        .filter_map(|g| match g {
            Widget::Group(g) => Some(g.label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Part", "Held", "Goes in", "Instructions"]);
    let Some(Widget::Choice(list)) = part.children.get(1) else {
        anyhow::bail!("expected the catalogue");
    };
    assert_eq!(list.shown, Shown::Searched);
    assert!(list.options.iter().all(|o| o.contains(" M8 ")));
    // (An M6 screw is placed: the filter hides it, so none is chosen.)
    assert!(list.selected >= list.options.len());
    let row = list
        .options
        .iter()
        .position(|o| o.starts_with("Socket head cap screw M8 × 30"));
    let args = list
        .set(row.expect("the row"))
        .and_then(|e| e.args)
        .expect("arguments");
    assert_eq!(
        (args.kind, args.size.as_str(), args.length),
        (StandardKind::SocketScrew, "M8", 30.0)
    );
    let screw = StandardPart {
        id: "s".into(),
        args,
    };
    screw.apply(&mut Standalone::new())?;
    Ok(())
}

/// A builder holding a plate 3 thick with a hole 17 across through its
/// middle (an M16 washer, as good a plate as any), placed and fixed:
/// its top at z = 3.
fn plate() -> anyhow::Result<Standalone> {
    use workpiece_ops_standard::{StandardKind, standard};
    let mut world = workpiece_core::World::new();
    let ring = standard("plate", StandardKind::Washer, "M16", 0.0)?;
    workpiece_boolean::write(&mut world.topo, &ring, "plate")?;
    let mut b = Standalone::new();
    b.world.instances.insert(
        "plate".into(),
        workpiece_core::world::Instance {
            pose: workpiece_core::Pose::IDENTITY,
            world: std::sync::Arc::new(world),
            fixed: true,
            assembling: Default::default(),
        },
    );
    Ok(b)
}

/// Picks, in the dialog of `op`, its first field `label` with the
/// pointer at `at` on `source` of the plate: as a click there would.
fn pick(
    op: &workpiece_ops_standard::StandardPart,
    b: &Standalone,
    label: &str,
    source: &str,
    at: workpiece_core::math::Point3,
) -> anyhow::Result<workpiece_ops_standard::StandardPart> {
    use workpiece_core::Widget;
    use workpiece_core::widgets::Picked;
    let world = std::sync::Arc::new(b.world.clone());
    let context = workpiece_core::EditContext::standalone(&world, &b.cache);
    let edit = op.args.visualize_edit(&context, &Default::default());
    let mut found = None;
    edit.dialog.visit(&mut |w| {
        if let Widget::ConnectorInput(input) = w
            && input.label == label
            && found.is_none()
        {
            found = Some(input.set(Picked {
                instance: vec!["plate".into()],
                source: Source::Topology(source.into()),
                at,
                near: 0.5,
                within: b.world.instances["plate"].world.clone(),
                root: world.clone(),
                whole: false,
            }));
        }
    });
    let args = found
        .and_then(|e| e.args)
        .ok_or_else(|| anyhow::anyhow!("no field {label}"))?;
    Ok(workpiece_ops_standard::StandardPart {
        id: op.id.to_owned(),
        args,
    })
}

#[test]
fn every_kind_has_a_seat_and_a_screw_sits_on_a_hole_by_one_pick() -> anyhow::Result<()> {
    use workpiece_core::math::{Axis, Point3};
    use workpiece_core::world::{Datum, JointKind};
    use workpiece_ops_instances::assembly;
    use workpiece_ops_standard::{SEAT, StandardKind, lengths};
    // Each kind is placed with its seat as a frame of its own, on its
    // axis and on its solid; its first mate starts there.
    for kind in StandardKind::ALL {
        let mut op = StandardPartArgs::new("p");
        op.args.kind = kind;
        op.args.size = kind.sizes()[1].to_owned();
        op.args.length = lengths(&op.args.size).first().copied().unwrap_or(0.0);
        let mut b = Standalone::new();
        op.apply(&mut b)?;
        let part = &b.world.instances["p"].world;
        let Some(Datum::Frame(seat)) = part.datums.get(SEAT) else {
            anyhow::bail!("{kind:?} has no seat");
        };
        let o = seat.pose().translation();
        assert!(o.x.abs() + o.y.abs() < 1e-9, "{kind:?}: {o}");
        let (lo, hi) = part.extent().expect("a solid");
        assert!(o.z >= lo.z - 1e-9 && o.z <= hi.z + 1e-9, "{kind:?}");
        assert_eq!(op.args.hold.mates.len(), 1);
        assert_eq!(op.args.hold.mates[0].kind, JointKind::Revolute);
        assert!(op.args.hold.mates[0].onto.is_none());
    }
    // An M6 screw: one pick on the plate's top, by the rim of the
    // hole, and it stands in the hole, its head on the top.
    let mut b = plate()?;
    let screw = StandardPartArgs::new("screw");
    let screw = pick(&screw, &b, "Onto", "plate/end", Point3::new(-6.1, 6.1, 3.0))?;
    screw.apply(&mut b)?;
    assembly::settle(&mut b.world, &mut b.cache);
    let pose = b.world.instances["screw"].pose;
    assert!(
        pose.translation()
            .abs_diff_eq(Point3::new(0.0, 0.0, 3.0), 1e-6),
        "{pose:?}"
    );
    assert!(pose.axis(Axis::Z).abs_diff_eq(Point3::Z, 1e-6));
    // Pointed at the rim itself, the same: a rim is out of its face.
    let world = &b.world.instances["plate"].world;
    let topo = &world.topo;
    let rim = topo
        .edges()
        .iter()
        .filter_map(|(id, e)| {
            let name = topo.name_of(id)?;
            let p = topo.vertex(e.start)?.point;
            (p.z > 2.9 && p.truncate().length() < 9.0).then(|| name.to_owned())
        })
        .find(|name| workpiece_ops_instances::connector::rim_face(world, name).is_some())
        .expect("the hole's rim on the top");
    let mut again = plate()?;
    let by_rim = pick(
        &StandardPartArgs::new("screw"),
        &again,
        "Onto",
        &rim,
        Point3::new(-6.0, 6.0, 3.0),
    )?;
    by_rim.apply(&mut again)?;
    assembly::settle(&mut again.world, &mut again.cache);
    let by_rim = again.world.instances["screw"].pose;
    assert!(by_rim.translation().abs_diff_eq(pose.translation(), 1e-6));
    assert!(by_rim.axis(Axis::Z).abs_diff_eq(Point3::Z, 1e-6));

    // Turned over, by the button beside its own reference: the head
    // under the plate's top, the shank up out of it.
    let mut flipped = screw.clone();
    flipped.args.hold.mates[0].flip_with = true;
    let mut again = plate()?;
    again.cache = b.cache.clone();
    flipped.apply(&mut again)?;
    assembly::settle(&mut again.world, &mut again.cache);
    let pose = again.world.instances["screw"].pose;
    assert!(
        pose.translation()
            .abs_diff_eq(Point3::new(0.0, 0.0, 3.0), 1e-6)
    );
    assert!(pose.axis(Axis::Z).abs_diff_eq(-Point3::Z, 1e-6), "{pose:?}");

    // One mate leaves it to turn about its axis; a second, fastening
    // its origin 3 above the plate's, holds that too: dragged round, it
    // stays.
    let turned = |b: &Standalone| {
        let drag = assembly::Drag {
            instance: "screw".into(),
            local: Point3::new(5.0, 0.0, 0.0),
            target: Point3::new(0.0, 5.0, 3.0),
        };
        let solved = assembly::solve(&b.world, Some(&drag));
        solved.poses["screw"].axis(Axis::X).y
    };
    assert!(turned(&b) > 0.5);
    let mut two = screw.clone();
    let origin = |instance: &[&str]| workpiece_ops_instances::Anchor {
        instance: instance.iter().map(|s| (*s).to_owned()).collect(),
        source: Source::Datum(ORIGIN.into()),
        snap: workpiece_ops_instances::connector::Snap::Datum,
    };
    two.args.hold.mates.push(workpiece_ops_instances::Mating {
        offset: [0.0, 0.0, 3.0],
        ..workpiece_ops_instances::Mating::new(JointKind::Fastened, origin(&["plate"]), origin(&[]))
    });
    let mut b = plate()?;
    two.apply(&mut b)?;
    let names: Vec<_> = b.world.joints.iter().map(|j| j.name.as_str()).collect();
    assert_eq!(names, ["screw", "screw/2"]);
    assembly::settle(&mut b.world, &mut b.cache);
    assert!(turned(&b).abs() < 1e-6, "{}", turned(&b));
    Ok(())
}

#[test]
fn a_bearing_in_full_has_its_raceways_balls_and_seals() -> anyhow::Result<()> {
    use workpiece_ops_standard::{Detail, StandardKind, StandardPart, StandardPartArgs};
    let mut b = Standalone::new();
    StandardPart {
        id: "b".into(),
        args: StandardPartArgs {
            kind: StandardKind::Bearing,
            size: "6204".into(),
            detail: Detail::Full,
            ..Default::default()
        },
    }
    .apply(&mut b)?;
    let part = &b.world.instances["b"].world;
    assert_eq!(part.topo.validate(), Ok(()));
    let volume = |name: &str| -> anyhow::Result<f64> {
        let id = part.topo.resolve(name).expect(name);
        Ok(workpiece_boolean::measure(&workpiece_boolean::read(&part.topo, id)?).volume)
    };
    // 20 × 47 × 14: balls 0.3 of the 27 of section, eight of them.
    let ball = 0.3 * 27.0;
    let balls = (0..20)
        .filter(|k| {
            part.topo
                .resolve::<workpiece_core::world::topo::BodyId>(&format!("b/ball/{k}"))
                .is_some()
        })
        .count();
    assert_eq!(balls, 8);
    close(volume("b/ball/0")?, PI / 6.0 * ball * ball * ball, 1e-6);
    // The rings less than plain rings of their sections: the raceways
    // and the recesses are taken out of them; the balls clear them.
    let pitch = 16.75;
    assert!(volume("b")? < PI * (23.5_f64.powi(2) - (pitch + 0.3 * ball).powi(2)) * 14.0);
    assert!(volume("b/inner")? < PI * ((pitch - 0.3 * ball).powi(2) - 100.0) * 14.0);
    for ring in ["b", "b/inner", "b/seal/a", "b/seal/b"] {
        let ring = workpiece_boolean::read(&part.topo, part.topo.resolve(ring).unwrap())?;
        let first = workpiece_boolean::read(&part.topo, part.topo.resolve("b/ball/0").unwrap())?;
        let met = workpiece_boolean::interference(&ring, &first)?;
        assert!(met.volume < 1e-6, "{met:?}");
    }
    // The seals are rubber; the part is steel.
    assert_eq!(part.looks["b/seal/a"].material.as_deref(), Some("Rubber"));
    assert_eq!(part.material.as_deref(), Some("Steel"));
    Ok(())
}

#[test]
fn spiral_retaining_rings_sit_in_din_grooves() -> anyhow::Result<()> {
    use workpiece_ops_standard::{StandardKind, ring_groove, standard};
    // A ring for a 30 shaft in its 28.6 groove, 1.5 thick, a 3 wall;
    // one for a 42 bore in its 44.5 groove, 1.75 thick, a 3.2 wall:
    // flat rings less their notch.
    assert_eq!(
        ring_groove(StandardKind::ShaftRing, "30"),
        Some((28.6, 1.6))
    );
    assert_eq!(
        ring_groove(StandardKind::HousingRing, "42"),
        Some((44.5, 1.85))
    );
    let shaft =
        workpiece_boolean::measure(&standard("s", StandardKind::ShaftRing, "30", 0.0)?).volume;
    let plain = PI * (17.3_f64.powi(2) - 14.3_f64.powi(2)) * 1.5;
    assert!(
        shaft < plain && shaft > plain * 0.97,
        "{shaft} against {plain}"
    );
    let bore =
        workpiece_boolean::measure(&standard("h", StandardKind::HousingRing, "42", 0.0)?).volume;
    let plain = PI * (22.25_f64.powi(2) - 19.05_f64.powi(2)) * 1.75;
    assert!(
        bore < plain && bore > plain * 0.97,
        "{bore} against {plain}"
    );
    assert_eq!(
        StandardKind::ShaftRing.designation("30", 0.0),
        "Spiral retaining ring for shafts Smalley DNS-30"
    );
    assert!(ring_groove(StandardKind::Bearing, "608").is_none());
    Ok(())
}

#[test]
fn o_rings_and_shaft_seals_are_rubber_of_their_sizes() -> anyhow::Result<()> {
    use workpiece_ops_standard::{
        Detail, StandardKind, StandardPart, StandardPartArgs, lengths, o_ring_groove, standard,
    };
    // An O-ring 66 × 2: a torus about a circle of 34 of a cord of 2.
    let ring = standard("o", StandardKind::ORing, "66x2", 0.0)?;
    close(
        workpiece_boolean::measure(&ring).volume,
        2.0 * PI * PI * 34.0 * 1.0,
        1e-4,
    );
    assert_eq!(o_ring_groove("66x2"), Some((1.5, 2.7)));
    assert_eq!(
        StandardKind::ORing.designation("66x2", 0.0),
        "O-ring ISO 3601-1 66×2"
    );
    // A seal 84 × 94 × 5: less than its plain ring by the recess in front
    // of its lip, more than half of it.
    let seal =
        workpiece_boolean::measure(&standard("s", StandardKind::ShaftSeal, "84x94x5", 0.0)?).volume;
    let plain = PI * (47.0_f64.powi(2) - 42.0_f64.powi(2)) * 5.0;
    assert!(
        seal < plain * 0.9 && seal > plain * 0.5,
        "{seal} against {plain}"
    );
    assert_eq!(
        StandardKind::ShaftSeal.designation("84x94x5", 0.0),
        "Radial shaft seal DIN 3760 AS 84×94×5"
    );
    // In full: its spring too, clear of the rubber; the part is rubber,
    // the spring steel.
    let mut b = Standalone::new();
    StandardPart {
        id: "s".into(),
        args: StandardPartArgs {
            kind: StandardKind::ShaftSeal,
            size: "40x52x7".into(),
            detail: Detail::Full,
            ..Default::default()
        },
    }
    .apply(&mut b)?;
    let part = &b.world.instances["s"].world;
    assert_eq!(part.topo.validate(), Ok(()));
    let body =
        |name: &str| workpiece_boolean::read(&part.topo, part.topo.resolve(name).expect(name));
    let met = workpiece_boolean::interference(&body("s")?, &body("s/spring")?)?;
    assert!(met.volume < 1e-6, "{met:?}");
    assert_eq!(part.material.as_deref(), Some("Rubber"));
    assert_eq!(part.looks["s/spring"].material.as_deref(), Some("Steel"));
    // M2.5 socket screws, 6 to 25 long.
    assert_eq!(
        lengths("M2.5"),
        vec![6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0]
    );
    let screw = standard("m", StandardKind::SocketScrew, "M2.5", 20.0)?;
    close(
        workpiece_boolean::measure(&screw).volume,
        PI * (2.25 * 2.25 * 2.5 + 1.25 * 1.25 * 20.0),
        1e-6,
    );
    Ok(())
}

#[test]
fn every_component_is_sound_light_and_has_sensible_ports() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    use workpiece_core::world::Datum;
    use workpiece_core::world::wiring::Fitting;
    use workpiece_ops_standard::{Detail, Family, StandardKind, world_of};
    let mut slowest = (std::time::Duration::ZERO, String::new());
    let mut wrong = Vec::new();
    let mut count = 0;
    for kind in StandardKind::ALL {
        let component = !matches!(
            kind.family(),
            Family::Screws
                | Family::Nuts
                | Family::Washers
                | Family::Pins
                | Family::Bearings
                | Family::Rings
                | Family::Seals
        );
        if !component {
            continue;
        }
        assert!(!kind.sizes().is_empty(), "{kind:?}");
        for size in kind.sizes() {
            count += 1;
            let what = kind.designation(size, 0.0);
            let start = std::time::Instant::now();
            let world = match world_of("p", kind, size, 0.0, Detail::Simple) {
                Ok(world) => world,
                Err(e) => {
                    wrong.push(format!("{what}: {e:#}"));
                    continue;
                }
            };
            slowest = slowest.max((start.elapsed(), what.clone()));
            if let Err(e) = world.topo.validate() {
                wrong.push(format!("{what}: {e:?}"));
            }
            for (id, _) in world.topo.bodies().iter() {
                let name = world.topo.name_of(id).unwrap_or("?").to_owned();
                match workpiece_boolean::read(&world.topo, id) {
                    Ok(solid) if workpiece_boolean::measure(&solid).volume > 0.0 => {}
                    Ok(solid) => wrong.push(format!(
                        "{what}: {name} is {} large",
                        workpiece_boolean::measure(&solid).volume
                    )),
                    Err(e) => wrong.push(format!("{what}: {name}: {e}")),
                }
            }
            let (lo, hi) = world.extent().expect("bodies");
            let grown = Point3::splat(2.0);
            let near = |p: Point3| p.cmpge(lo - grown).all() && p.cmple(hi + grown).all();
            for (name, datum) in &world.datums {
                if let Datum::Frame(frame) = datum
                    && !near(frame.pose().translation())
                {
                    wrong.push(format!("{what}: its frame {name} is off it"));
                }
            }
            if kind.wired() == world.ports.is_empty() && kind != StandardKind::Marine {
                wrong.push(format!("{what}: it has {} ports", world.ports.len()));
            }
            assert_eq!(StandardKind::named(&kind.name()), Some(kind));
            for (name, port) in &world.ports {
                if !near(port.frame.translation()) {
                    wrong.push(format!("{what}: its port {name} is off it"));
                }
                if port.pins.is_empty() {
                    wrong.push(format!("{what}: its port {name} has no pins"));
                }
                match Fitting::read(&port.connector) {
                    Some(f) => {
                        // (A cable's many contacts are one line of it.)
                        let whole = f.contacts != port.pins.len() && port.pins.len() == 1;
                        if f.contacts != port.pins.len() && !whole {
                            wrong.push(format!(
                                "{what}: {name}: {} pins in a {}",
                                port.pins.len(),
                                port.connector
                            ));
                        }
                    }
                    None if kind == StandardKind::BatteryCell => {}
                    None => wrong.push(format!("{what}: {name}: what is a {}?", port.connector)),
                }
                // What a wire is plugged in with leaves the part: it does
                // not go back into it.
                let out = port.frame.transform_vector(Point3::Z);
                let ahead = port.frame.translation() + out * (hi - lo).length();
                if near(ahead) {
                    wrong.push(format!("{what}: its port {name} faces into it"));
                }
            }
        }
    }
    println!(
        "{count} components; the slowest, {}: {:?}",
        slowest.1, slowest.0
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(count > 180, "{count}");
    // (Built as tests are, not as the app is: many times slower.)
    assert!(slowest.0.as_secs_f64() < 5.0, "{slowest:?}");
    Ok(())
}
