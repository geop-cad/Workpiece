//! How a drawing writes numbers (ISO 129-1): with a comma, no more
//! decimals than they have — or as the sheet they are written on says —
//! and deviations and limits alike.

/// How numbers are written: a sheet's own way, where it has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Numbers {
    /// How many decimals every number has (`.750`); none for no more
    /// than it needs, at most four.
    #[serde(default)]
    pub decimals: Option<u8>,
    /// Whether a number less than one is written without its zero:
    /// `.75`, as inch drawings have it.
    #[serde(default)]
    pub bare: bool,
    /// Whether the decimals follow a point, not a comma.
    #[serde(default)]
    pub point: bool,
    /// Whether, with `decimals`, a number has no more of them than it
    /// needs — `.5`, `1.125`, `2.75` — `decimals` the most it has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trim: bool,
    /// Whether a tolerance class is written with its deviations after it
    /// in brackets, `⌀20 H7 (+0,021/0)`; else as the class alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fit_deviations: bool,
}

thread_local! {
    static NUMBERS: std::cell::Cell<Numbers> = const {
        std::cell::Cell::new(Numbers {
            decimals: None,
            bare: false,
            point: false,
            trim: false,
            fit_deviations: false,
        })
    };
}

/// What `work` gives with every [`number`] it writes written as
/// `numbers` say.
pub fn written<T>(numbers: Numbers, work: impl FnOnce() -> T) -> T {
    let before = NUMBERS.replace(numbers);
    let made = work();
    NUMBERS.set(before);
    made
}

/// How numbers are written just now.
pub fn numbers() -> Numbers {
    NUMBERS.get()
}

/// A number as a drawing writes it (ISO 129-1): with a comma, no more
/// decimals than it has, at most four — or as the sheet it is written
/// on says (see [`written`]).
pub fn number(x: f64) -> String {
    let how = NUMBERS.get();
    let text = match how.decimals {
        Some(decimals) if !how.trim => format!("{x:.*}", decimals as usize),
        Some(decimals) => {
            let text = format!("{x:.*}", decimals as usize);
            match text.contains('.') {
                true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
                false => text,
            }
        }
        None => {
            let text = format!("{x:.4}");
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    };
    let zero = |t: &str| {
        t.trim_start_matches('-')
            .chars()
            .all(|c| c == '0' || c == '.')
    };
    let text = if zero(&text) && text.starts_with('-') {
        text[1..].to_owned()
    } else {
        text
    };
    let text = match (how.bare, text.strip_prefix("0."), text.strip_prefix("-0.")) {
        (true, Some(rest), _) => format!(".{rest}"),
        (true, _, Some(rest)) => format!("-.{rest}"),
        _ => text,
    };
    let text = if how.point {
        text
    } else {
        text.replace('.', ",")
    };
    text.replace('-', "−")
}

/// How many decimals a number has as written: after its comma (or
/// point).
fn decimals_of(text: &str) -> usize {
    text.rsplit_once([',', '.']).map_or(0, |(_, d)| d.len())
}

/// `text` with zeros after it to `decimals` decimals.
fn padded(text: String, decimals: usize) -> String {
    let had = decimals_of(&text);
    if had >= decimals {
        return text;
    }
    let comma = if numbers().point { "." } else { "," };
    let text = if had == 0 { text + comma } else { text };
    text + &"0".repeat(decimals - had)
}

/// Two numbers written with as many decimals as the one that has more
/// (ISO 129-1): `10,2` and `9,9`, `20,021` and `20,000`.
pub fn alike(a: f64, b: f64) -> [String; 2] {
    let (a, b) = (number(a), number(b));
    let d = decimals_of(&a).max(decimals_of(&b));
    [padded(a, d), padded(b, d)]
}

/// An upper and a lower deviation as a drawing writes them (ISO 129-1):
/// each with its sign and as many decimals as the other, but a deviation
/// of nothing, which is a bare `0`; `unit` after each but that (`°`).
pub fn deviations(upper: f64, lower: f64, unit: &str) -> [String; 2] {
    let zero = |x: f64| number(x.abs()) == "0";
    let [u, l] = alike(upper.abs(), lower.abs());
    let d = match (zero(upper), zero(lower)) {
        (true, false) => decimals_of(&l),
        (false, true) => decimals_of(&u),
        _ => decimals_of(&u).max(decimals_of(&l)),
    };
    let signed = |x: f64, text: String| match zero(x) {
        true => "0".to_owned(),
        false => format!(
            "{}{}{unit}",
            if x > 0.0 { "+" } else { "−" },
            padded(text, d)
        ),
    };
    [signed(upper, u), signed(lower, l)]
}
