//! What plugs into what: the families of connectors, and the pins of a
//! port.
//!
//! A connector is said in words, as a catalogue does: `JST-XH 4-pin
//! male`, `XT60 female`, `screw terminal 2-pin`. [`Fitting::read`] takes
//! such words apart — the family, how many contacts, which half — and
//! [`Fitting::mates`] says whether two of them go together and, where
//! not, why. Words that name no family that is known are left as they
//! are: nothing is said of them.
//!
//! **Which half is male** goes by the contacts, not by the housing: a
//! pin header is male, the sockets crimped on wires that go on it are
//! female.
//!
//! A pin is said in words too ([`Pin::read`]): `GND`, `5V out`, `VIN
//! 7-12V in`, `TX`, `D9`, `phase A`.

use super::cable::HullPiece;

/// Which half of a connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Gender {
    /// The one with pins.
    Male,
    /// The one with sockets.
    Female,
}

impl Gender {
    /// The other half.
    pub fn other(self) -> Gender {
        match self {
            Gender::Male => Gender::Female,
            Gender::Female => Gender::Male,
        }
    }
}

/// How the halves of a family go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manner {
    /// A housing of so many contacts, for one of as many.
    Keyed,
    /// Bare pins in a row: a smaller plug goes on some of them.
    Row,
    /// Takes the end of a wire: a screw or spring terminal, a solder pad.
    Terminal,
    /// The end of a wire: stripped, tinned or with a ferrule on it.
    WireEnd,
}

/// A family of connectors.
#[derive(Debug, PartialEq)]
pub struct Family {
    /// What it is called.
    pub name: &'static str,
    /// Other names it goes by, in small letters; a trailing space or
    /// dash is part of the name.
    also: &'static [&'static str],
    /// Its halves go together with those of every family of this group.
    group: &'static str,
    /// How they do.
    pub manner: Manner,
    /// How far apart its contacts are.
    pub pitch: f64,
    /// How many contacts it has where that is not said.
    pub contacts: usize,
    /// The plug on a wire: how wide it is over its first contact's
    /// middle and its last's, how high, and how long.
    plug: [f64; 3],
    /// Whether the plug is round.
    round: bool,
}

const fn family(
    name: &'static str,
    also: &'static [&'static str],
    group: &'static str,
    manner: Manner,
    (pitch, contacts): (f64, usize),
    plug: [f64; 3],
    round: bool,
) -> Family {
    Family {
        name,
        also,
        group,
        manner,
        pitch,
        contacts,
        plug,
        round,
    }
}

/// The families there are. Pitches are the makers' (JST's XH 2.5, PH 2.0,
/// ZH 1.5, GH 1.25, SH 1.0; pin headers 2.54). The plugs' outlines are
/// about theirs, to show and to keep room for, not to make one by.
pub const FAMILIES: &[Family] = &{
    use Manner::{Keyed, Row, Terminal, WireEnd};
    [
        family(
            "JST-XH",
            &["jst xh", "balance plug"],
            "xh",
            Keyed,
            (2.5, 2),
            [4.9, 5.75, 9.8],
            false,
        ),
        family(
            "JST-PH",
            &["jst ph"],
            "ph",
            Keyed,
            (2.0, 2),
            [3.8, 4.5, 8.0],
            false,
        ),
        family(
            "JST-ZH",
            &["jst zh"],
            "zh",
            Keyed,
            (1.5, 2),
            [3.0, 3.5, 6.5],
            false,
        ),
        family(
            "JST-GH",
            &["jst gh"],
            "gh",
            Keyed,
            (1.25, 4),
            [3.0, 4.25, 6.0],
            false,
        ),
        family(
            "JST-SH",
            &["jst sh", "qwiic", "stemma qt"],
            "sh",
            Keyed,
            (1.0, 4),
            [2.0, 2.9, 4.3],
            false,
        ),
        family(
            "JST-RCY",
            &["jst rcy", "jst-syp", "jst syp", "bec plug"],
            "rcy",
            Keyed,
            (2.5, 2),
            [5.0, 5.0, 15.0],
            false,
        ),
        family(
            "XT30",
            &[],
            "xt30",
            Keyed,
            (5.0, 2),
            [5.2, 5.2, 13.0],
            false,
        ),
        family(
            "XT60",
            &[],
            "xt60",
            Keyed,
            (7.2, 2),
            [8.8, 8.1, 16.0],
            false,
        ),
        family(
            "XT90",
            &[],
            "xt90",
            Keyed,
            (10.9, 2),
            [10.1, 10.5, 20.5],
            false,
        ),
        family(
            "T-plug",
            &["deans", "t plug"],
            "deans",
            Keyed,
            (6.5, 2),
            [7.5, 6.5, 14.0],
            false,
        ),
        family(
            "EC3",
            &["ec-3"],
            "ec3",
            Keyed,
            (7.6, 2),
            [8.4, 8.0, 19.0],
            false,
        ),
        family(
            "EC5",
            &["ec-5"],
            "ec5",
            Keyed,
            (11.0, 2),
            [11.0, 10.5, 25.0],
            false,
        ),
        family(
            "Tamiya",
            &[],
            "tamiya",
            Keyed,
            (6.2, 2),
            [8.0, 7.0, 23.0],
            false,
        ),
        family(
            "Bullet 2 mm",
            &["2 mm bullet", "2.0 mm bullet"],
            "bullet2",
            Keyed,
            (4.0, 1),
            [2.8, 2.8, 12.0],
            true,
        ),
        family(
            "Bullet 3.5 mm",
            &["3.5 mm bullet"],
            "bullet3.5",
            Keyed,
            (5.5, 1),
            [4.8, 4.8, 17.0],
            true,
        ),
        family(
            "Bullet 4 mm",
            &["4 mm bullet", "4.0 mm bullet"],
            "bullet4",
            Keyed,
            (6.5, 1),
            [5.6, 5.6, 20.0],
            true,
        ),
        family(
            "Bullet 5.5 mm",
            &["5.5 mm bullet"],
            "bullet5.5",
            Keyed,
            (8.0, 1),
            [7.4, 7.4, 22.0],
            true,
        ),
        // (A servo's plug goes on three pins of a header, and a jumper's
        // sockets on a servo's.)
        family(
            "Servo",
            &["jr 3-pin", "futaba", "jr "],
            "header",
            Row,
            (2.54, 3),
            [2.54, 2.6, 14.0],
            false,
        ),
        family(
            "Dupont",
            &["pin header", "jumper", "2.54 mm header"],
            "header",
            Row,
            (2.54, 1),
            [2.54, 2.54, 14.0],
            false,
        ),
        family(
            "Header 2 mm",
            &["2 mm header", "2.0 mm header"],
            "header2",
            Row,
            (2.0, 1),
            [2.0, 2.0, 10.0],
            false,
        ),
        family(
            "USB-A",
            &["usb a"],
            "usb-a",
            Keyed,
            (2.5, 4),
            [8.2, 8.0, 35.0],
            false,
        ),
        family(
            "USB-B",
            &["usb b"],
            "usb-b",
            Keyed,
            (2.5, 4),
            [4.0, 10.5, 30.0],
            false,
        ),
        family(
            "USB-C",
            &["usb c", "type-c"],
            "usb-c",
            Keyed,
            (0.5, 4),
            [10.0, 6.5, 24.0],
            false,
        ),
        family(
            "Micro-USB",
            &["micro usb", "usb micro"],
            "usb-micro",
            Keyed,
            (0.65, 4),
            [8.5, 7.0, 22.0],
            false,
        ),
        family(
            "Mini-USB",
            &["mini usb", "usb mini"],
            "usb-mini",
            Keyed,
            (0.8, 4),
            [8.5, 8.0, 24.0],
            false,
        ),
        family(
            "RJ45",
            &["8p8c", "ethernet"],
            "rj45",
            Keyed,
            (1.02, 8),
            [4.6, 8.0, 21.0],
            false,
        ),
        family(
            "HDMI",
            &["hdmi-a"],
            "hdmi",
            Keyed,
            (0.5, 19),
            [12.0, 11.0, 38.0],
            false,
        ),
        family(
            "Micro-HDMI",
            &["micro hdmi"],
            "hdmi-micro",
            Keyed,
            (0.2, 19),
            [6.5, 6.5, 25.0],
            false,
        ),
        family(
            "FFC",
            &["fpc", "ribbon connector"],
            "ffc",
            Keyed,
            (1.0, 15),
            [2.0, 0.6, 4.0],
            false,
        ),
        family(
            "Barrel 5.5 x 2.1",
            &["barrel jack", "dc jack", "barrel plug", "barrel 5.5"],
            "barrel",
            Keyed,
            (0.0, 2),
            [10.0, 10.0, 30.0],
            true,
        ),
        family(
            "U.FL",
            &["ipex", "u.fl"],
            "ufl",
            Keyed,
            (0.0, 1),
            [2.8, 2.8, 2.5],
            true,
        ),
        family(
            "SMA",
            &["rp-sma"],
            "sma",
            Keyed,
            (0.0, 1),
            [8.0, 8.0, 14.0],
            true,
        ),
        family(
            "Tab 2.8 mm",
            &["2.8 mm tab", "faston 2.8"],
            "tab2.8",
            Keyed,
            (5.0, 1),
            [4.0, 3.0, 15.0],
            false,
        ),
        family(
            "Tab 4.8 mm",
            &["4.8 mm tab", "faston 4.8"],
            "tab4.8",
            Keyed,
            (6.5, 1),
            [6.2, 3.4, 19.0],
            false,
        ),
        family(
            "Tab 6.3 mm",
            &["6.3 mm tab", "faston 6.3", "faston"],
            "tab6.3",
            Keyed,
            (8.0, 1),
            [7.8, 3.6, 21.0],
            false,
        ),
        family(
            "M8",
            &["m8 "],
            "m8",
            Keyed,
            (0.0, 4),
            [10.0, 10.0, 37.0],
            true,
        ),
        family(
            "M12",
            &["m12 "],
            "m12",
            Keyed,
            (0.0, 4),
            [14.5, 14.5, 50.0],
            true,
        ),
        family(
            "Screw terminal",
            &["screw terminals", "terminal block"],
            "terminal",
            Terminal,
            (5.08, 2),
            [0.0; 3],
            false,
        ),
        family(
            "Spring terminal",
            &["lever terminal", "push-in terminal", "wago"],
            "terminal",
            Terminal,
            (5.0, 1),
            [0.0; 3],
            false,
        ),
        family(
            "Solder pad",
            &["solder tab", "solder pads", "solder lug", "solder hole"],
            "terminal",
            Terminal,
            (2.54, 1),
            [0.0; 3],
            false,
        ),
        family(
            "Wire end",
            &["bare wire", "tinned", "ferrule", "stripped"],
            "terminal",
            WireEnd,
            (2.0, 1),
            [0.0; 3],
            false,
        ),
    ]
};

/// A connector, as its words say: `JST-XH 4-pin male`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fitting {
    /// Its family.
    pub family: &'static Family,
    /// How many contacts it has.
    pub contacts: usize,
    /// Which half it is; none where that is not said, or its family has
    /// none.
    pub gender: Option<Gender>,
}

/// The number that stands before `-pin`, `pin`, `-way` or `P` in `words`.
fn count_in(words: &str) -> Option<usize> {
    let all: Vec<&str> = words
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')'))
        .filter(|w| !w.is_empty())
        .collect();
    all.iter().enumerate().find_map(|(k, word)| {
        let digits = word.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let unit = word[digits..].trim_start_matches('-');
        let unit = if unit.is_empty() {
            all.get(k + 1).copied().unwrap_or("")
        } else {
            unit
        };
        let is = matches!(
            unit,
            "pin" | "pins" | "way" | "ways" | "p" | "pole" | "poles" | "core"
        );
        is.then(|| word[..digits].parse().ok()).flatten()
    })
}

impl Fitting {
    /// The connector that `words` say; none where they name no family
    /// that is known.
    pub fn read(words: &str) -> Option<Fitting> {
        let words = words.trim().to_ascii_lowercase();
        // (A name counts where it stands whole; the longest one found is
        // the one meant: `micro usb`, not `usb`.)
        let padded = format!("{words} ");
        let stands = |name: &str| {
            padded.match_indices(name).any(|(at, _)| {
                let before = padded[..at].chars().next_back();
                let after = padded[at + name.len()..].chars().next();
                before.is_none_or(|c| !c.is_alphanumeric())
                    && (name.ends_with(' ') || after.is_none_or(|c| !c.is_alphanumeric()))
            })
        };
        let family = FAMILIES
            .iter()
            .filter_map(|family| {
                let name = family.name.to_ascii_lowercase();
                let own = stands(&name).then_some(name.len());
                let also = family.also.iter().filter(|n| stands(n)).map(|n| n.len());
                Some((own.into_iter().chain(also).max()?, family))
            })
            .max_by_key(|(length, _)| *length)?
            .1;
        let has = |all: &[&str]| all.iter().any(|w| stands(w));
        let gender = match family.manner {
            Manner::Terminal | Manner::WireEnd => None,
            _ if has(&["female", "socket", "receptacle"]) => Some(Gender::Female),
            _ if has(&["male", "pins", "header"]) => Some(Gender::Male),
            _ => None,
        };
        Some(Fitting {
            family,
            contacts: count_in(&words).unwrap_or(family.contacts).max(1),
            gender,
        })
    }

    /// It in words, as [`read`](Self::read) takes them.
    pub fn words(&self) -> String {
        let mut out = self.family.name.to_owned();
        if self.contacts != self.family.contacts || self.family.manner == Manner::Row {
            out.push_str(&format!(" {}-pin", self.contacts));
        }
        match self.gender {
            Some(Gender::Male) => out.push_str(" male"),
            Some(Gender::Female) => out.push_str(" female"),
            None => {}
        }
        out
    }

    /// What goes together with it, for a wire of `cores` conductors: the
    /// other half; of a terminal, the ends of the wire.
    #[must_use]
    pub fn mate(&self, cores: usize) -> Fitting {
        match self.family.manner {
            Manner::Terminal | Manner::WireEnd => Fitting {
                family: FAMILIES
                    .iter()
                    .find(|f| f.manner == Manner::WireEnd)
                    .unwrap_or(self.family),
                contacts: cores.max(1),
                gender: None,
            },
            manner => Fitting {
                family: self.family,
                contacts: if manner == Manner::Row {
                    cores.clamp(1, self.contacts)
                } else {
                    self.contacts
                },
                gender: self.gender.map(Gender::other),
            },
        }
    }

    /// Whether the plug on a wire that it is goes into `port`; where it
    /// does not, why.
    pub fn mates(&self, port: &Fitting) -> Result<(), String> {
        let (a, b) = (self.family, port.family);
        if a.group != b.group {
            return Err(format!(
                "{} does not go into {}",
                self.words(),
                port.words()
            ));
        }
        match (a.manner, b.manner) {
            (Manner::WireEnd, Manner::Terminal) | (Manner::Terminal, Manner::WireEnd) => {
                return Ok(());
            }
            (Manner::Terminal | Manner::WireEnd, _) => {
                return Err(format!(
                    "{} and {} do not hold each other",
                    self.words(),
                    port.words()
                ));
            }
            _ => {}
        }
        if let (Some(x), Some(y)) = (self.gender, port.gender)
            && x == y
        {
            let both = if x == Gender::Male { "male" } else { "female" };
            return Err(format!(
                "{} and {} are both {both}",
                self.words(),
                port.words()
            ));
        }
        let fits = match a.manner {
            // (A plug on some of a header's pins.)
            Manner::Row => self.contacts <= port.contacts,
            _ => self.contacts == port.contacts,
        };
        if fits {
            Ok(())
        } else {
            Err(format!(
                "a plug of {} does not go into a port of {}",
                counted(self.contacts, "contact"),
                counted(port.contacts, "contact")
            ))
        }
    }

    /// The hull of the plug on a wire that it is, along the wire from
    /// where it plugs in (see [`HullPiece`]): none of a bare wire's end.
    pub fn hull(&self) -> Vec<HullPiece> {
        let [width, height, length] = self.family.plug;
        if length <= 0.0 {
            return Vec::new();
        }
        if self.family.round && self.contacts == 1 || self.family.pitch == 0.0 {
            return vec![HullPiece::Round {
                radius: width / 2.0,
                from: 0.0,
                to: length,
            }];
        }
        vec![HullPiece::Block {
            width: width + (self.contacts as f64 - 1.0) * self.family.pitch,
            height,
            from: 0.0,
            to: length,
        }]
    }
}

/// `n` of `what`, said right: `1 pin`, `2 pins`.
pub fn counted(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// What a pin is for.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Role {
    /// The common ground, a battery's minus.
    Ground,
    /// Gives power, at this voltage (its least and its most; the same
    /// where it holds it).
    Gives([f64; 2]),
    /// Takes power, from this voltage to that; none where that is not
    /// said.
    Takes(Option<[f64; 2]>),
    /// Sends.
    Tx,
    /// Listens.
    Rx,
    /// A phase or a pole of a motor, or what drives one.
    Drive,
    /// Any other signal.
    #[default]
    Signal,
    /// Not connected.
    Nothing,
}

/// A pin of a port.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Pin {
    /// What it is called: `GND`, `SDA`, `D9`.
    pub name: String,
    /// What it is for.
    pub role: Role,
    /// Where its contact is, in the port's frame, across the way the
    /// wire leaves.
    #[serde(default)]
    pub at: [f64; 2],
}

/// The voltage `word` says: `5V`, `3.3V`, `3V3`, `7-12V`; none if it says
/// none.
fn volts(word: &str) -> Option<[f64; 2]> {
    let word = word.to_ascii_lowercase();
    let word = word.trim_start_matches('+');
    if let Some((whole, tenth)) = word.split_once('v')
        && let (Ok(whole), Ok(tenth)) = (whole.parse::<u32>(), tenth.parse::<u32>())
    {
        let v = format!("{whole}.{tenth}").parse().ok()?;
        return Some([v, v]);
    }
    let number = word.strip_suffix('v')?;
    match number.split_once('-') {
        Some((low, high)) => Some([low.parse().ok()?, high.parse().ok()?]),
        None => number.parse().ok().map(|v| [v, v]),
    }
}

/// Whether a pin of this name resets, starts or measures for its board,
/// and carries no signal of what is joined to it.
fn steers(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "RESET" | "RST" | "NRST" | "RUN" | "EN" | "BOOT" | "BOOT0" | "AREF" | "VREF" | "IOREF"
    )
}

impl Pin {
    /// The pin that `words` say: its name, then a voltage or a range of
    /// them where the name says none, and `in` or `out` for power that is
    /// taken or given. A bare voltage is power that is given; `VCC`,
    /// `VIN`, `V+` and `VM` take it unless said otherwise.
    pub fn read(words: &str) -> Pin {
        let mut all: Vec<&str> = words.split_whitespace().collect();
        let way = match all.last().map(|w| w.to_ascii_lowercase()).as_deref() {
            Some("in") if all.len() > 1 => {
                all.pop();
                Some(false)
            }
            Some("out") if all.len() > 1 => {
                all.pop();
                Some(true)
            }
            _ => None,
        };
        let range = all.last().and_then(|w| volts(w));
        if range.is_some() && all.len() > 1 {
            all.pop();
        }
        let name = all.join(" ");
        let known = name.to_ascii_uppercase();
        let role = match known.as_str() {
            "GND" | "AGND" | "DGND" | "G" | "-" | "V-" | "BAT-" | "B-" | "VSS" | "0V" | "OUT-"
            | "IN-" => Role::Ground,
            "NC" | "N/C" => Role::Nothing,
            "TX" | "TXD" | "TXO" | "T1" | "T2" | "T3" => Role::Tx,
            "RX" | "RXD" | "RXI" | "R1" | "R2" | "R3" => Role::Rx,
            name if name.starts_with("PHASE") || name.starts_with("MOTOR") => Role::Drive,
            _ => match (way, range) {
                (Some(true), range) => Role::Gives(range.unwrap_or([0.0, f64::INFINITY])),
                (Some(false), range) => Role::Takes(range),
                (None, Some(range)) => Role::Gives(range),
                (None, None) if matches!(&*known, "VCC" | "VIN" | "V+" | "VM" | "VDD" | "+") => {
                    Role::Takes(None)
                }
                (None, None) => Role::Signal,
            },
        };
        // (Power given at no voltage that is said is not written as one.)
        let role = match role {
            Role::Gives([_, high]) if high.is_infinite() => Role::Gives([0.0, 0.0]),
            role => role,
        };
        Pin {
            name,
            role,
            at: [0.0; 2],
        }
    }

    /// The pins that `words` say, one after another with commas between,
    /// in `rows` rows `pitch` apart about the middle of the port: with two
    /// rows, the first and the second pin stand beside each other, as
    /// headers are numbered.
    pub fn list(words: &str, pitch: f64, rows: usize) -> Vec<Pin> {
        let rows = rows.max(1);
        let mut pins: Vec<Pin> = words
            .split(',')
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(Pin::read)
            .collect();
        let columns = pins.len().div_ceil(rows);
        for (k, pin) in pins.iter_mut().enumerate() {
            pin.at = [
                ((k / rows) as f64 - (columns as f64 - 1.0) / 2.0) * pitch,
                ((k % rows) as f64 - (rows as f64 - 1.0) / 2.0) * pitch,
            ];
        }
        pins
    }

    /// It in words, as [`read`](Self::read) takes them.
    pub fn words(&self) -> String {
        let range = |[low, high]: [f64; 2]| {
            if low == high {
                format!("{low}V")
            } else {
                format!("{low}-{high}V")
            }
        };
        let own = volts(&self.name);
        let said = |r: [f64; 2]| {
            if own == Some(r) || r == [0.0, 0.0] {
                String::new()
            } else {
                format!(" {}", range(r))
            }
        };
        match self.role {
            Role::Gives(r) => format!("{}{} out", self.name, said(r)),
            Role::Takes(Some(r)) => format!("{}{} in", self.name, said(r)),
            Role::Takes(None) => format!("{} in", self.name),
            _ => self.name.clone(),
        }
    }

    /// What is wrong with joining it to `other`: whether that does harm,
    /// and why.
    pub fn clash(&self, other: &Pin) -> Option<(bool, String)> {
        use Role::{Drive, Gives, Ground, Nothing, Rx, Takes, Tx};
        let (a, b) = (self, other);
        let names = || format!("{} to {}", a.name, b.name);
        let power = |r: Role| matches!(r, Gives(_) | Takes(_));
        match (a.role, b.role) {
            (Ground, r) | (r, Ground) if power(r) => {
                Some((true, format!("{} joins power to ground", names())))
            }
            (Ground, Drive) | (Drive, Ground) => {
                Some((true, format!("{} joins a motor's drive to ground", names())))
            }
            (Ground, Nothing) | (Nothing, _) | (_, Nothing) | (Ground, Ground) => None,
            (Ground, _) | (_, Ground) => {
                Some((false, format!("{} holds a signal at ground", names())))
            }
            (Gives(_), Gives(_)) => Some((true, format!("{} ties two supplies together", names()))),
            (Gives([low, high]), Takes(Some([least, most])))
            | (Takes(Some([least, most])), Gives([low, high]))
                if high > 0.0 =>
            {
                if high > most + 1e-9 {
                    Some((
                        true,
                        format!("{}: {high} V where no more than {most} V may be", names()),
                    ))
                } else if low < least - 1e-9 {
                    Some((
                        false,
                        format!("{}: {low} V where {least} V are needed", names()),
                    ))
                } else {
                    None
                }
            }
            (r, Drive) | (Drive, r) if power(r) => {
                Some((true, format!("{} joins power to a motor's drive", names())))
            }
            (Tx, Tx) => Some((false, format!("{}: both send, and none listens", names()))),
            (Rx, Rx) => Some((false, format!("{}: both listen, and none sends", names()))),
            // (The lines of a bus are joined to their own.)
            _ => match (bus_line(&a.name), bus_line(&b.name)) {
                (Some(x), Some(y)) if x != y => {
                    Some((false, format!("{} joins different lines of a bus", names())))
                }
                _ => None,
            },
        }
    }

    /// How well it goes with `other`, to guess which pins a wire joins:
    /// the higher the better, nothing where they are not joined.
    pub fn likes(&self, other: &Pin) -> u32 {
        use Role::{Drive, Gives, Ground, Rx, Signal, Takes, Tx};
        if self.clash(other).is_some() {
            return 0;
        }
        let same = self.name.eq_ignore_ascii_case(&other.name);
        match (self.role, other.role) {
            (Ground, Ground) => 9,
            (Gives(_), Takes(_)) | (Takes(_), Gives(_)) => 8,
            (Tx, Rx) | (Rx, Tx) => 8,
            _ if same => 7,
            _ if bus_line(&self.name).is_some()
                && bus_line(&self.name) == bus_line(&other.name) =>
            {
                7
            }
            (Drive, Drive) => 5,
            // (A signal goes to any pin that is free for one, but not to
            // a bus's line.)
            (Signal, Signal)
                if bus_line(&self.name).is_none() && bus_line(&other.name).is_none() =>
            {
                // (A line that resets a board or says a voltage: last.)
                if steers(&self.name) || steers(&other.name) {
                    1
                } else {
                    3
                }
            }
            _ => 0,
        }
    }
}

/// Which line of a bus a pin called `name` is.
fn bus_line(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_uppercase();
    let words = name.split(|c: char| !c.is_ascii_alphanumeric());
    words.into_iter().find_map(|word| {
        Some(match word {
            "SDA" => "SDA",
            "SCL" => "SCL",
            "MOSI" | "COPI" => "MOSI",
            "MISO" | "CIPO" => "MISO",
            "SCK" | "SCLK" => "SCK",
            "CANH" => "CANH",
            "CANL" => "CANL",
            _ => return None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fitting(words: &str) -> Fitting {
        Fitting::read(words).unwrap_or_else(|| panic!("no connector {words}"))
    }

    #[test]
    fn connectors_are_read_from_words_and_written_back() {
        let xh = fitting("JST-XH 4-pin male");
        assert_eq!((xh.family.name, xh.contacts), ("JST-XH", 4));
        assert_eq!(xh.gender, Some(Gender::Male));
        // (A female one is no male one, though the word is in it.)
        assert_eq!(fitting("XT60 female").gender, Some(Gender::Female));
        assert_eq!(fitting("micro usb female").family.name, "Micro-USB");
        assert_eq!(fitting("M12 A-coded 5-pin").contacts, 5);
        assert_eq!(fitting("3.5 mm bullet male").family.name, "Bullet 3.5 mm");
        assert!(Fitting::read("some plug").is_none());
        for family in FAMILIES {
            for gender in [Gender::Male, Gender::Female] {
                let one = Fitting {
                    family,
                    contacts: 3,
                    gender: (!matches!(family.manner, Manner::Terminal | Manner::WireEnd))
                        .then_some(gender),
                };
                assert_eq!(Fitting::read(&one.words()), Some(one), "{}", one.words());
            }
        }
    }

    #[test]
    fn halves_go_together_and_what_does_not_says_why() {
        let mates = |a: &str, b: &str| fitting(a).mates(&fitting(b));
        assert_eq!(mates("JST-XH 4-pin female", "JST-XH 4-pin male"), Ok(()));
        assert!(mates("JST-XH 4-pin female", "JST-XH 3-pin male").is_err());
        assert!(mates("JST-XH 4-pin male", "JST-XH 4-pin male").is_err());
        assert!(mates("JST-PH 4-pin female", "JST-XH 4-pin male").is_err());
        assert!(mates("XT60 male", "XT90 female").is_err());
        // A servo's plug on a header's pins, and jumpers on some of them.
        assert_eq!(mates("Servo 3-pin female", "Dupont 6-pin male"), Ok(()));
        assert!(mates("Dupont 6-pin female", "Servo 3-pin male").is_err());
        // A stripped wire under a screw, not a plug.
        assert_eq!(mates("Wire end 2-pin", "Screw terminal"), Ok(()));
        assert!(mates("XT60 male", "Solder pad").is_err());
        // What is made to fit fits.
        for family in FAMILIES.iter().filter(|f| f.manner != Manner::WireEnd) {
            let port = Fitting {
                family,
                contacts: 4,
                gender: Some(Gender::Male),
            };
            assert_eq!(port.mate(2).mates(&port), Ok(()), "{}", family.name);
        }
    }

    #[test]
    fn pins_say_what_they_are_for_and_what_may_not_be_joined() {
        assert_eq!(Pin::read("GND").role, Role::Ground);
        assert_eq!(Pin::read("5V").role, Role::Gives([5.0, 5.0]));
        assert_eq!(Pin::read("3V3 out").role, Role::Gives([3.3, 3.3]));
        let vin = Pin::read("VIN 7-12V in");
        assert_eq!(
            (vin.name.as_str(), vin.role),
            ("VIN", Role::Takes(Some([7.0, 12.0])))
        );
        for words in [
            "GND",
            "5V out",
            "VIN 7-12V in",
            "TX",
            "D9",
            "phase A",
            "VCC in",
        ] {
            let pin = Pin::read(words);
            assert_eq!(Pin::read(&pin.words()), pin, "{words}");
        }
        let clash = |a: &str, b: &str| Pin::read(a).clash(&Pin::read(b)).map(|c| c.0);
        assert_eq!(clash("GND", "5V"), Some(true));
        assert_eq!(clash("5V", "VCC 3-5.5V in"), None);
        assert_eq!(clash("12V", "VCC 3-5.5V in"), Some(true));
        assert_eq!(clash("5V", "VIN 7-12V in"), Some(false));
        assert_eq!(clash("5V", "3.3V"), Some(true));
        assert_eq!(clash("TX", "TX"), Some(false));
        assert_eq!(clash("TX", "RX"), None);
        assert_eq!(clash("A4 SDA", "SCL"), Some(false));
        assert_eq!(clash("A4 SDA", "SDA"), None);
        // A header of two rows: pins 1 and 2 beside each other.
        let pins = Pin::list("3V3, 5V, SDA, 5V", 2.54, 2);
        assert_eq!(pins[0].at, [-1.27, -1.27]);
        assert_eq!(pins[1].at, [-1.27, 1.27]);
        assert_eq!(pins[2].at, [1.27, -1.27]);
    }
}
