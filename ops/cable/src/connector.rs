//! The fields a port is said by, wherever it is: on a part's own port
//! and on a component of a harness that is said by hand. Its connector —
//! one that is known, or one of its own with what it takes — and its
//! pins.

use std::rc::Rc;
use std::sync::Arc;

use workpiece_core::Hotkey;
use workpiece_core::widgets::{
    Check, Choice, Label, Mood, NumericInput, Table, TextInput, ToolButton, Widget,
};
use workpiece_core::world::wiring::{Family, Gender, Manner, Pin, Role, Rules, counted};

/// Makes the message of a change to what `T` is now.
pub(crate) type Set<T, M> = Rc<dyn Fn(T) -> M>;

/// A number that is not said while it is nothing.
pub(crate) fn limit<M: 'static>(
    caption: &str,
    is: Option<f64>,
    set: impl Fn(Option<f64>) -> M + 'static,
) -> Widget<M> {
    NumericInput::new(caption, is.unwrap_or(0.0), move |v| {
        set((v > 0.0).then_some(v))
    })
    .into()
}

/// The fields a connector is said by: its family of those there are by
/// `rules`, how many contacts, which half; and all of it in words. `none`
/// is what it is while nothing is said.
pub(crate) fn fields<M: 'static>(
    caption: &str,
    words: &str,
    none: &str,
    rules: &Rules,
    set: Set<String, M>,
) -> Vec<Widget<M>> {
    let fitting = rules.read(words);
    let families: Vec<Arc<Family>> = rules.families().cloned().collect();
    let mut options = vec![none.to_owned()];
    options.extend(families.iter().map(|f| f.name.clone()));
    let at = fitting
        .as_ref()
        .and_then(|f| families.iter().position(|k| k.name == f.family.name));
    // (A family chosen: with as many contacts as such a one has, of the
    // half the one before it was.)
    let (was, choose, all) = (fitting.clone(), set.clone(), rules.clone());
    let family = Choice::new(caption, options, at.map_or(0, |k| k + 1), move |k| {
        let Some(family) = k.checked_sub(1).map(|k| &families[k]) else {
            return choose(String::new());
        };
        let half = match was.as_ref().and_then(|w| w.gender) {
            Some(Gender::Male) => "male",
            _ => "female",
        };
        let words = format!("{} {}-pin {half}", family.name, family.contacts);
        choose(all.read(&words).map_or(words, |f| f.words()))
    })
    .drop_down();
    let mut out: Vec<Widget<M>> = vec![family.into()];
    // (Before the fields that come and go with what is typed in it: were it
    // to move, the rest of the word would be typed into nothing.)
    let on = set.clone();
    out.push(TextInput::new("In words", words, move |text| on(text)).into());
    if let Some(f) = &fitting {
        let (is, on) = (f.clone(), set.clone());
        out.push(
            NumericInput::integer("Contacts", f.contacts as i64, move |n| {
                let mut new = is.clone();
                new.contacts = n.clamp(1, 200) as usize;
                on(new.words())
            })
            .into(),
        );
        if !matches!(f.family.manner, Manner::Terminal | Manner::WireEnd) {
            let halves = [Some(Gender::Male), Some(Gender::Female), None];
            let at = halves.iter().position(|g| *g == f.gender).unwrap_or(2);
            let names = ["Pins (male)", "Sockets (female)", "Not said"];
            let (is, on) = (f.clone(), set.clone());
            out.push(
                Choice::new("Half", names.map(str::to_owned).to_vec(), at, move |k| {
                    let mut new = is.clone();
                    new.gender = halves[k];
                    on(new.words())
                })
                .buttons()
                .into(),
            );
        }
    }
    if fitting.is_none() && !words.trim().is_empty() {
        out.push(
            Label::new(
                "",
                "None that is known: only a rule about it says what goes into it",
                Mood::Warning,
            )
            .into(),
        );
    }
    out
}

/// A connector of one's own to start with, that none of `rules` is
/// called as.
pub(crate) fn fresh(rules: &Rules) -> Family {
    let name = (1..)
        .map(|n| match n {
            1 => "Own connector".to_owned(),
            n => format!("Own connector {n}"),
        })
        .find(|n| rules.families().all(|f| f.name != *n))
        .unwrap_or_default();
    Family {
        name,
        ..Family::default()
    }
}

/// The fields of a connector of one's own: what it is and what it takes.
/// `rules` are those it is among.
pub(crate) fn own<M: 'static>(
    family: &Family,
    rules: &Rules,
    set: Set<Family, M>,
) -> Vec<Widget<M>> {
    let family = Rc::new(family.clone());
    let with = |f: fn(&mut Family, f64)| {
        let (is, set) = (family.clone(), set.clone());
        move |v: f64| {
            let mut new = (*is).clone();
            f(&mut new, v);
            set(new)
        }
    };
    let said = |f: fn(&mut Family, Option<f64>)| {
        let (is, set) = (family.clone(), set.clone());
        move |v: Option<f64>| {
            let mut new = (*is).clone();
            f(&mut new, v);
            set(new)
        }
    };
    let mut out: Vec<Widget<M>> = Vec::new();
    let (is, on) = (family.clone(), set.clone());
    out.push(
        TextInput::new("Name", family.name.clone(), move |name| {
            on(Family {
                name,
                ..(*is).clone()
            })
        })
        .into(),
    );
    if family.name.trim().is_empty() {
        out.push(
            Label::new(
                "",
                "Give it a name: ports and plugs say it by that",
                Mood::Warning,
            )
            .into(),
        );
    }
    const MANNERS: [(Manner, &str); 4] = [
        (Manner::Keyed, "Housing"),
        (Manner::Row, "Pins in a row"),
        (Manner::Terminal, "Terminal"),
        (Manner::WireEnd, "Wire end"),
    ];
    let at = MANNERS
        .iter()
        .position(|m| m.0 == family.manner)
        .unwrap_or(0);
    let (is, on) = (family.clone(), set.clone());
    out.push(
        Choice::new(
            "Goes in",
            MANNERS.map(|m| m.1.to_owned()).to_vec(),
            at,
            move |k| {
                on(Family {
                    manner: MANNERS[k].0,
                    ..(*is).clone()
                })
            },
        )
        .buttons()
        .into(),
    );
    let what = match family.manner {
        Manner::Keyed => "A housing goes into one of as many contacts, whole",
        Manner::Row => "A plug goes on some of the pins, each wired by itself",
        Manner::Terminal => "Takes the bare end of any wire; several go in one",
        Manner::WireEnd => "The bare end of a wire: goes into any terminal",
    };
    out.push(Label::new("", what, Mood::Plain).into());
    out.push(
        NumericInput::integer("Contacts by default", family.contacts as i64, {
            let (is, on) = (family.clone(), set.clone());
            move |n| {
                on(Family {
                    contacts: n.clamp(1, 200) as usize,
                    ..(*is).clone()
                })
            }
        })
        .into(),
    );
    out.push(NumericInput::new("Pitch", family.pitch, with(|f, v| f.pitch = v.max(0.0))).into());
    // The plug on a wire, to show and to keep room for.
    out.push(
        NumericInput::new(
            if family.round {
                "Plug diameter"
            } else {
                "Plug width"
            },
            family.plug[0],
            with(|f, v| f.plug[0] = v.max(0.0)),
        )
        .into(),
    );
    if !family.round {
        out.push(
            NumericInput::new(
                "Plug height",
                family.plug[1],
                with(|f, v| f.plug[1] = v.max(0.0)),
            )
            .into(),
        );
    }
    out.push(
        NumericInput::new(
            "Plug length",
            family.plug[2],
            with(|f, v| f.plug[2] = v.max(0.0)),
        )
        .into(),
    );
    let (is, on) = (family.clone(), set.clone());
    out.push(
        Check::new("Round plug", family.round, move |round| {
            on(Family {
                round,
                // (One round body has no pitch to grow by.)
                pitch: if round { 0.0 } else { 2.54 },
                ..(*is).clone()
            })
        })
        .with_hint("The plug is one round body, however many contacts it has; without, a block that is wider by the pitch for each contact after the first")
        .into(),
    );
    // What it stands and what it asks for: nothing is not said.
    out.push(limit(
        "Current, A",
        family.current,
        said(|f, v| f.current = v),
    ));
    out.push(limit(
        "Voltage, V",
        family.voltage,
        said(|f, v| f.voltage = v),
    ));
    out.push(gauge(family.gauge, {
        let (is, on) = (family.clone(), set.clone());
        move |gauge| {
            on(Family {
                gauge,
                ..(*is).clone()
            })
        }
    }));
    let (is, on) = (family.clone(), set.clone());
    out.push(
        Check::new(
            "Asks for a shielded wire",
            family.shielded,
            move |shielded| {
                on(Family {
                    shielded,
                    ..(*is).clone()
                })
            },
        )
        .with_hint("A wire without a shield that is plugged into it is warned of")
        .into(),
    );
    // What it goes into besides its own other half.
    for (k, name) in family.goes_into.iter().enumerate() {
        let (is, on) = (family.clone(), set.clone());
        let remove = ToolButton::new("mate-remove", "Remove", Hotkey::shift('X'), move || {
            let mut new = (*is).clone();
            new.goes_into.remove(k);
            on(new)
        })
        .with_hint("It goes together with this no longer");
        out.push(
            workpiece_core::widgets::HBox::new(vec![
                Label::new("Goes with", name.clone(), Mood::Plain).into(),
                remove.into(),
            ])
            .into(),
        );
    }
    let others: Vec<String> = rules
        .families()
        .map(|f| f.name.clone())
        .filter(|n| *n != family.name && !family.goes_into.contains(n))
        .collect();
    let (is, names) = (family.clone(), others.clone());
    out.push(
        Choice::new("Goes with", others, usize::MAX, move |k| {
            let mut new = (*is).clone();
            new.goes_into.push(names[k].clone());
            set(new)
        })
        .searched()
        .into(),
    );
    out
}

/// The gauge of wire a connector is wired with, if it says one.
fn gauge<M: 'static>(is: Option<u32>, set: impl Fn(Option<u32>) -> M + 'static) -> Widget<M> {
    let all: Vec<u32> = crate::harness::presets::awg().collect();
    let mut options = vec!["Any".to_owned()];
    options.extend(all.iter().map(|g| format!("{g} AWG")));
    let at = is
        .and_then(|g| all.iter().position(|a| *a == g))
        .map_or(0, |k| k + 1);
    Choice::new("Wired with", options, at, move |k| {
        set(k.checked_sub(1).map(|k| all[k]))
    })
    .drop_down()
    .into()
}

/// Changes a pin by a number typed for it.
type ByNumber = Rc<dyn Fn(&mut Pin, f64)>;

/// What each of [`Role::WORDS`] is called.
const ROLES: [&str; 8] = [
    "Ground",
    "Gives power",
    "Takes power",
    "Sends (TX)",
    "Listens (RX)",
    "Motor drive",
    "Signal",
    "Not connected",
];

/// The table of the pins of a port: of each its name, what it is for, at
/// which voltages and how much current; and a button for one more.
pub(crate) fn pins<M: 'static>(pins: &[Pin], set: Set<Vec<Pin>, M>) -> Vec<Widget<M>> {
    let all = Rc::new(pins.to_vec());
    let change = |k: usize, f: ByNumber| {
        let (all, set) = (all.clone(), set.clone());
        move |v: f64| {
            let mut new = (*all).clone();
            f(&mut new[k], v);
            set(new)
        }
    };
    let columns = ["Pin", "Is", "V", "to V", "A", ""]
        .map(str::to_owned)
        .to_vec();
    let mut table = Table::new(columns).showing(pins.len().clamp(1, 12));
    for (k, pin) in pins.iter().enumerate() {
        let (every, on) = (all.clone(), set.clone());
        let name = TextInput::new("", pin.name.clone(), move |name| {
            // (A name that says what the pin is — GND, TX — while nothing
            // else was said of it.)
            let mut new = (*every).clone();
            let own = Pin::read(&new[k].name).role;
            if new[k].role == own || new[k].name.is_empty() {
                new[k].role = Pin::read(&name).role;
            }
            new[k].name = name;
            on(new)
        });
        let at = Role::WORDS
            .iter()
            .position(|(w, _)| *w == pin.role.word())
            .unwrap_or(6);
        let (every, on) = (all.clone(), set.clone());
        let role = Choice::new("Is", ROLES.map(str::to_owned).to_vec(), at, move |r| {
            let mut new = (*every).clone();
            new[k].role = Role::WORDS[r].1.at_volts(new[k].role.volts());
            on(new)
        })
        .drop_down();
        let volts = pin.role.volts().unwrap_or([0.0, 0.0]);
        let low = change(
            k,
            Rc::new(|pin, v| {
                let high = pin.role.volts().map_or(v, |r| r[1].max(v));
                pin.role = pin
                    .role
                    .at_volts((high > 0.0).then_some([v.max(0.0), high]));
            }),
        );
        let high = change(
            k,
            Rc::new(|pin, v| {
                let low = pin.role.volts().map_or(v, |r| r[0].min(v));
                pin.role = pin.role.at_volts((v > 0.0).then_some([low.max(0.0), v]));
            }),
        );
        let amperes = change(k, Rc::new(|pin, a| pin.current = (a > 0.0).then_some(a)));
        let mut cells: Vec<Widget<M>> = vec![name.into(), role.into()];
        // (Only power is at a voltage.)
        if matches!(pin.role, Role::Gives(_) | Role::Takes(_)) {
            cells.push(NumericInput::new("", volts[0], low).into());
            cells.push(NumericInput::new("", volts[1], high).into());
        } else {
            cells.extend([0, 1].map(|_| Label::new("", "", Mood::Plain).into()));
        }
        cells.push(NumericInput::new("", pin.current.unwrap_or(0.0), amperes).into());
        let (every, on) = (all.clone(), set.clone());
        cells.push(
            ToolButton::new(
                "mate-remove",
                "Remove this pin",
                Hotkey::shift('X'),
                move || {
                    let mut new = (*every).clone();
                    new.remove(k);
                    on(new)
                },
            )
            .into(),
        );
        table = table.row(cells, None);
    }
    let add = ToolButton::new("mate-add", "Add a pin", Hotkey::shift('P'), move || {
        let mut new = (*all).clone();
        new.push(Pin {
            name: format!("{}", new.len() + 1),
            ..Pin::default()
        });
        set(new)
    })
    .with_hint("One more contact, after the others: its name, and what it is for");
    vec![
        Label::new("Pins", counted(pins.len(), "pin"), Mood::Plain).into(),
        table.into(),
        add.into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_typed_letter_by_letter_stay_in_the_field_they_are_typed_in() {
        let at = |words: &str| {
            let set: Set<String, String> = Rc::new(|text| text);
            let all = fields("Plug", words, "None", &Rules::default(), set);
            let named =
                |w: &Widget<String>| matches!(w, Widget::TextInput(t) if t.label == "In words");
            (all.iter().position(named), all.len())
        };
        let typed = "Servo male";
        let all: Vec<_> = (0..=typed.len()).map(|n| at(&typed[..n])).collect();
        assert!(
            all.iter().all(|a| a.0.is_some() && a.0 == all[0].0),
            "{all:?}"
        );
        // (Fields do come up on the way.)
        assert!(all.iter().any(|a| a.1 > all[0].1), "{all:?}");
    }
}
