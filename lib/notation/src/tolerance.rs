//! The tolerance of a size: how it is entered after the size, how a
//! drawing writes it, and whether it can be held to.

use crate::numbers::{alike, deviations, number, numbers};

/// The tolerance of a dimension.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Tolerance {
    /// None given: the drawing's general tolerance applies.
    #[default]
    General,
    /// Plus and minus the same amount: `10 ±0,1`.
    Symmetric(f64),
    /// An upper and a lower deviation: `10 +0,2 −0,1`.
    Deviations {
        /// The upper deviation.
        upper: f64,
        /// The lower deviation.
        lower: f64,
    },
    /// An upper and a lower deviation, written as the two limits of
    /// size the one over the other: `10,2` over `9,9`.
    Limits {
        /// The upper deviation.
        upper: f64,
        /// The lower deviation.
        lower: f64,
    },
    /// An ISO 286 tolerance class: `⌀10 H7`.
    Fit(String),
    /// For reference only: the value is written in brackets, `(60)`,
    /// and nothing is held to it — it follows from other dimensions.
    Reference,
    /// Theoretically exact (ISO 1101, TED): the value is written in a
    /// box, `[88]`, and held by no tolerance of its own — the geometric
    /// tolerance that refers to it (a position, a profile) holds it.
    Exact,
}

impl Tolerance {
    /// What is entered, apart: the number or formula before it, and the
    /// tolerance written after it — `10 ±0.1` (or `+-`, `+/-`), `10
    /// +0.2/-0.1`, `10 +0.2/-0.1 limits`, `10 H7` — or the general
    /// tolerance where none is.
    pub fn split(text: &str) -> (&str, Tolerance) {
        apart(text)
    }

    /// As it is entered after a number (see [`Tolerance::split`]): ` ±0.1`,
    /// ` +0.2/-0.1`, ` +0.2/-0.1 limits`, ` H7`; nothing where the
    /// general tolerance applies.
    pub fn entered(&self) -> String {
        match self {
            Tolerance::General | Tolerance::Reference | Tolerance::Exact => String::new(),
            Tolerance::Symmetric(by) => format!(" ±{by}"),
            Tolerance::Deviations { upper, lower } | Tolerance::Limits { upper, lower } => {
                let signed = |x: f64| match x < 0.0 {
                    true => format!("{x}"),
                    false => format!("+{x}"),
                };
                // (Nothing below is written `-0`: a deviation has its
                // sign.)
                let lower = match *lower == 0.0 {
                    true => "-0".to_owned(),
                    false => signed(*lower),
                };
                let limits = match self {
                    Tolerance::Limits { .. } => " limits",
                    _ => "",
                };
                format!(" {}/{lower}{limits}", signed(*upper))
            }
            Tolerance::Fit(class) => format!(" {class}"),
        }
    }

    /// What follows the value `size` (its `unit` after each number of
    /// it: `°` of an angle): ` ±0,1`, ` +0,2/−0,1`, ` H7` — with the
    /// sheet's [`crate::Numbers::fit_deviations`] ` H7 (+0,021/0)`; nothing
    /// where the general tolerance applies.
    pub fn suffix(&self, size: f64, unit: &str) -> String {
        match self {
            Tolerance::General | Tolerance::Reference | Tolerance::Exact => String::new(),
            Tolerance::Symmetric(t) => format!(" ±{}{unit}", number(t.abs())),
            Tolerance::Deviations { upper, lower } => {
                let [u, l] = deviations(*upper, *lower, unit);
                format!(" {u}/{l}")
            }
            Tolerance::Limits { upper, lower } => {
                let [u, l] = alike(size + upper, size + lower);
                format!(" ({l}{unit}…{u}{unit})")
            }
            Tolerance::Fit(class) => match self.fit_deviations(size) {
                Some([u, l]) => format!(" {class} ({u}/{l})"),
                None => format!(" {class}"),
            },
        }
    }

    /// Of a tolerance class written with its deviations (as the sheet
    /// says, see [`crate::Numbers::fit_deviations`]): them, upper and lower.
    pub fn fit_deviations(&self, size: f64) -> Option<[String; 2]> {
        let Tolerance::Fit(class) = self else {
            return None;
        };
        if !numbers().fit_deviations {
            return None;
        }
        let (upper, lower) = crate::fits::limits(class, size).ok()?;
        Some(deviations(upper, lower, ""))
    }

    /// Whether it can be held to of the size `size`: a tolerance class
    /// that ISO 286 tables for it (else why not), deviations the upper
    /// over the lower.
    pub fn check(&self, size: f64) -> Result<(), String> {
        match self {
            Tolerance::Fit(class) => crate::fits::limits(class, size).map(|_| ()),
            Tolerance::Deviations { upper, lower } | Tolerance::Limits { upper, lower }
                if upper < lower =>
            {
                Err(format!(
                    "the upper deviation {upper} is below the lower one {lower}"
                ))
            }
            Tolerance::Symmetric(t) if *t <= 0.0 => {
                Err(format!("a ± tolerance is more than nothing, not {t}"))
            }
            _ => Ok(()),
        }
    }

    /// The same numbers written the way of `kind`: deviations stay
    /// deviations when they are to be written as limits, and a
    /// symmetric tolerance becomes as much up as down.
    #[must_use]
    pub fn as_kind(&self, kind: &Tolerance) -> Tolerance {
        let (upper, lower) = match self {
            Tolerance::Symmetric(t) => (t.abs(), -t.abs()),
            Tolerance::Deviations { upper, lower } | Tolerance::Limits { upper, lower } => {
                (*upper, *lower)
            }
            Tolerance::General | Tolerance::Fit(_) | Tolerance::Reference | Tolerance::Exact => {
                return kind.clone();
            }
        };
        match kind {
            Tolerance::Symmetric(_) => Tolerance::Symmetric(upper.abs().max(lower.abs())),
            Tolerance::Deviations { .. } => Tolerance::Deviations { upper, lower },
            Tolerance::Limits { .. } => Tolerance::Limits { upper, lower },
            other => other.clone(),
        }
    }
}

/// A number of a tolerance as it was typed: with a point or a comma,
/// its minus sign of either kind.
fn typed(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".").replace('−', "-");
    let text = text.strip_prefix('+').unwrap_or(&text);
    text.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// What is entered, apart: the number or formula, and the tolerance
/// written after it.
fn apart(text: &str) -> (&str, Tolerance) {
    // `10 ±0.1`, `10 +-0.1`, `10 +/-0.1`.
    for sign in ["±", "+/-", "+-"] {
        if let Some((body, rest)) = text.rsplit_once(sign)
            && let Some(by) = typed(rest)
            && !body.trim().is_empty()
        {
            return (body.trim_end(), Tolerance::Symmetric(by.abs()));
        }
    }
    // `10 +0.2/-0.1 limits`: deviations, written as limits of size.
    let trimmed = text.trim_end();
    for word in [" limits", " lim"] {
        if let Some(rest) = trimmed.strip_suffix(word)
            && let (body, Tolerance::Deviations { upper, lower }) = apart(rest)
        {
            return (body, Tolerance::Limits { upper, lower });
        }
    }
    let Some((body, last)) = text.rsplit_once(char::is_whitespace) else {
        return (text, Tolerance::General);
    };
    let said = body.trim().trim_start_matches('=').trim_end();
    if said.is_empty() || said.ends_with(['+', '-', '*', '/', '^', '(', ',']) {
        return (text, Tolerance::General);
    }
    // `10 +0.2/-0.1`: both deviations with their signs.
    let signed = |t: &str| t.starts_with(['+', '-', '−']);
    if let Some((upper, lower)) = last.split_once('/')
        && signed(upper)
        && signed(lower)
        && let (Some(a), Some(b)) = (typed(upper), typed(lower))
    {
        let (upper, lower) = (a.max(b), a.min(b));
        return (body.trim_end(), Tolerance::Deviations { upper, lower });
    }
    // `10 H7`: a tolerance class of ISO 286, a letter or two and its
    // grade.
    let letters = last.trim_end_matches(|c: char| c.is_ascii_digit());
    let grade = last.len() - letters.len();
    if (1..=2).contains(&letters.len())
        && (1..=2).contains(&grade)
        && letters.chars().all(|c| c.is_ascii_alphabetic())
    {
        return (body.trim_end(), Tolerance::Fit(last.to_owned()));
    }
    (text, Tolerance::General)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::numbers::{Numbers, written};

    #[test]
    fn numbers_are_written_as_a_sheet_says() {
        // By themselves: a comma, no more decimals than needed.
        assert_eq!(number(0.75), "0,75");
        assert_eq!(number(15.5892), "15,5892");
        assert_eq!(number(-0.00001), "0");
        // An inch sheet: three decimals after a point, no zero before it.
        let inch = Numbers {
            decimals: Some(3),
            bare: true,
            point: true,
            trim: false,
            fit_deviations: false,
        };
        let said = written(inch, || {
            [number(0.75), number(4.5), number(1.0), number(-0.5)]
        });
        assert_eq!(said, [".750", "4.500", "1.000", "−.500"]);
        // Two decimals round a number that has more; and afterwards
        // numbers are written as before.
        let two = Numbers {
            decimals: Some(2),
            ..Numbers::default()
        };
        assert_eq!(written(two, || number(15.5892)), "15,59");
        assert_eq!(number(15.5892), "15,5892");
        // Trimmed: no more decimals than needed, three at the most.
        let trimmed = Numbers { trim: true, ..inch };
        let said = written(trimmed, || {
            [
                number(0.5),
                number(1.125),
                number(2.75),
                number(3.0),
                number(0.12345),
            ]
        });
        assert_eq!(said, [".5", "1.125", "2.75", "3", ".123"]);
    }

    #[test]
    fn tolerances_are_written_as_iso_129_has_them() {
        // Deviations with as many decimals as each other; a zero bare.
        assert_eq!(deviations(0.25, -0.1, ""), ["+0,25", "−0,10"]);
        assert_eq!(deviations(0.021, 0.0, ""), ["+0,021", "0"]);
        assert_eq!(deviations(0.5, -0.5, "°"), ["+0,5°", "−0,5°"]);
        // Limits alike; an angle's ± with its degree sign.
        assert_eq!(alike(20.021, 20.0), ["20,021", "20,000"]);
        assert_eq!(Tolerance::Symmetric(0.5).suffix(30.0, "°"), " ±0,5°");
        // A class alone, or with its deviations where the sheet says.
        let fit = Tolerance::Fit("H7".into());
        assert_eq!(fit.suffix(20.0, ""), " H7");
        let with = Numbers {
            fit_deviations: true,
            ..Numbers::default()
        };
        assert_eq!(written(with, || fit.suffix(20.0, "")), " H7 (+0,021/0)");
        assert!(Tolerance::Fit("H77".into()).check(20.0).is_err());
        assert!(Tolerance::Fit("k6".into()).check(20.0).is_ok());
    }
}
