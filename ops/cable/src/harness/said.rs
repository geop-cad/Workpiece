//! A harness as a script says it: a component by what part of the library
//! it is, a wire by the ports it goes from and to. What it leaves out is
//! filled in as the diagram would — the ports, where a box stands, the
//! pins that go together and a type of wire that fits them — so that what
//! is read is whole, and is written so.

use workpiece_core::world::harness::{Component, ComponentPart, Harness, HarnessWire};
use workpiece_ops_standard::StandardKind;

use super::diagram::Paper;
use super::{HarnessArgs, library};

/// The arguments of a [`HarnessDiagram`](super::HarnessDiagram) as they
/// are read.
#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub(super) struct Said {
    harness: Harness,
    paper: Paper,
}

/// `component` with what the library has of it, where it says no more
/// than which part of the library it is.
fn known(mut component: Component) -> Result<Component, String> {
    if let ComponentPart::Library {
        kind,
        size,
        designation,
    } = &component.part
        && designation.is_empty()
    {
        let of = StandardKind::named(kind)
            .ok_or_else(|| format!("the library has no kind of part {kind:?}"))?;
        if !of.sizes().iter().any(|s| s == size) {
            return Err(format!("the library has no {} {size:?}", of.label()));
        }
        let has = library(of, size);
        component.part = has.part;
        component.ports = has.ports;
        if component.name.is_empty() {
            component.name = has.name;
        }
    }
    Ok(component)
}

impl HarnessArgs {
    /// Adds the wire `wire` that has no id yet: between components told by
    /// their ids or their names, by the pins it says or the ones that go
    /// together.
    fn add_said(&mut self, wire: HarnessWire) -> Result<(), String> {
        let harness = &self.harness;
        let mut ends = wire.ends;
        for end in &mut ends {
            let named = |c: &&Component| c.id == end.component || c.name == end.component;
            let component = harness
                .components
                .iter()
                .find(named)
                .ok_or_else(|| format!("the harness has no component {:?}", end.component))?;
            let port = component.port(&end.port).ok_or_else(|| {
                let has: Vec<&str> = component.ports.iter().map(|p| p.name.as_str()).collect();
                format!(
                    "{} has no port {:?}; it has {}",
                    component.name,
                    end.port,
                    has.join(", ")
                )
            })?;
            if let Some(pin) = end
                .pins
                .iter()
                .find(|p| **p >= port.contacts(&harness.rules))
            {
                return Err(format!(
                    "the port {:?} of {} has no pin {}",
                    port.name,
                    component.name,
                    pin + 1
                ));
            }
            end.component.clone_from(&component.id);
        }
        let cores = ends.iter().map(|e| e.pins.len()).max().unwrap_or(0);
        let pairs: Vec<[usize; 2]> = if cores == 0 {
            harness.joined(&ends[0], &ends[1])
        } else {
            if ends
                .iter()
                .any(|e| !e.pins.is_empty() && e.pins.len() != cores)
            {
                return Err("a wire goes to as many pins at one end as at the other".to_owned());
            }
            let pin = |which: usize, k: usize| ends[which].pin(k).unwrap_or(k);
            (0..cores).map(|k| [pin(0, k), pin(1, k)]).collect()
        };
        for end in &mut ends {
            end.pins.clear();
        }
        let kind = (!wire.kind.is_empty()).then_some(wire.kind.as_str());
        let id = self.join(ends, &pairs, kind)?;
        if !wire.label.is_empty()
            && let Some(new) = self.harness.wires.iter_mut().find(|w| w.id == id)
        {
            new.label = wire.label;
        }
        Ok(())
    }
}

impl TryFrom<Said> for HarnessArgs {
    type Error = String;

    fn try_from(said: Said) -> Result<Self, String> {
        let mut harness = said.harness;
        let components = std::mem::take(&mut harness.components);
        let wires = std::mem::take(&mut harness.wires);
        let mut args = HarnessArgs {
            harness,
            paper: said.paper,
        };
        // (Those that are whole first: the others get what is free.)
        let (whole, new): (Vec<_>, Vec<_>) = components.into_iter().partition(|c| !c.id.is_empty());
        for component in whole {
            args.harness.components.push(known(component)?);
        }
        for component in new {
            let mut component = known(component)?;
            if component.at == [0.0; 2] {
                args.add(component);
                continue;
            }
            // (Where it is said to stand.)
            component.id = args.harness.fresh_component();
            component.name = args.harness.fresh_name(&component.name);
            args.harness.components.push(component);
        }
        let (whole, new): (Vec<_>, Vec<_>) = wires.into_iter().partition(|w| !w.id.is_empty());
        args.harness.wires = whole;
        for wire in new {
            args.add_said(wire)?;
        }
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(wires: serde_json::Value) -> Result<HarnessArgs, String> {
        let library = |kind: &str, size: &str| serde_json::json!({ "Library": { "kind": kind, "size": size, "designation": "" } });
        serde_json::from_value(serde_json::json!({ "harness": {
            "components": [
                { "name": "board", "part": library("ControllerBoard", "Arduino Nano"), "at": [30.0, 40.0] },
                { "name": "sonar", "part": library("SensorBoard", "Ultrasonic HC-SR04") },
            ],
            "wires": wires,
        }}))
        .map_err(|e| e.to_string())
    }

    #[test]
    fn a_harness_said_in_short_is_read_whole_and_written_so() {
        let args = said(serde_json::json!([
            { "label": "W1", "ends": [{ "component": "board", "port": "analog", "pins": [3, 8, 9, 1] },
                                      { "component": "sonar", "port": "pins" }] },
        ]))
        .unwrap();
        let harness = &args.harness;
        let board = &harness.components[0];
        assert_eq!(board.at, [30.0, 40.0]);
        assert!(board.port("analog").is_some());
        let wire = &harness.wires[0];
        assert_eq!(wire.label, "W1");
        assert_eq!(wire.ends[0].component, board.id);
        assert_eq!(harness.kind(&wire.kind).unwrap().conductors.len(), 4);
        // Written and read again it is the same.
        let written = serde_json::to_value(&args).unwrap();
        let again: HarnessArgs = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(serde_json::to_value(&again).unwrap(), written);
    }

    #[test]
    fn what_a_harness_has_not_is_refused_by_name() {
        let end = |c: &str, p: &str| serde_json::json!({ "component": c, "port": p });
        let of = |a, b| said(serde_json::json!([{ "ends": [a, b] }])).unwrap_err();
        let e = of(end("lidar", "pins"), end("sonar", "pins"));
        assert!(e.contains("no component \"lidar\""), "{e}");
        let e = of(end("board", "can"), end("sonar", "pins"));
        assert!(
            e.contains("no port \"can\"") && e.contains("digital"),
            "{e}"
        );
    }
}
