//! A face of a mesh: the points around it, and what it is called. The
//! name is its own for as long as it is there, whatever is done to the
//! rest of the mesh, and no other face is ever given it: what later steps
//! refer to by it (`subd1/f26`) stays what it was.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::str::FromStr;

/// What a face is called: `f26`; its mirror image across y `f26y`; and the
/// quarters subdivision makes of it `f26.0` to `f26.3`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Called {
    /// Its number, once it has one.
    pub id: Option<usize>,
    /// Whether it is an image, across x, y and z.
    pub image: [bool; 3],
    /// Which piece of the face it is, of which piece …
    pub part: Vec<usize>,
}

impl Called {
    /// The name of its image across `axis`.
    #[must_use]
    pub fn mirrored(&self, axis: usize) -> Self {
        let mut image = self.clone();
        image.image[axis] ^= true;
        image
    }

    /// The name of its piece number `k`.
    #[must_use]
    pub fn piece(&self, k: usize) -> Self {
        let mut piece = self.clone();
        piece.part.push(k);
        piece
    }
}

impl fmt::Display for Called {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "f{}", self.id.unwrap_or(0))?;
        for (axis, _) in ["x", "y", "z"].iter().zip(self.image).filter(|(_, on)| *on) {
            f.write_str(axis)?;
        }
        self.part.iter().try_for_each(|k| write!(f, ".{k}"))
    }
}

/// Reads the name of a whole face, as it is written.
impl FromStr for Called {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let no = || format!("{text:?} is no name of a face of a mesh");
        let rest = text.strip_prefix('f').ok_or_else(no)?;
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let mut called = Called {
            id: Some(rest[..end].parse().map_err(|_| no())?),
            ..Called::default()
        };
        for c in rest[end..].chars() {
            let axis = "xyz".find(c).ok_or_else(no)?;
            called.image[axis] = true;
        }
        Ok(called)
    }
}

/// A face: the points around it, counter-clockwise seen from outside. As
/// good as a list of them; but one made of a list has no name yet
/// ([`Poly::name_faces`](crate::poly::Poly::name_faces)).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Face {
    ring: Vec<usize>,
    /// What it is called.
    pub called: Called,
}

impl Face {
    /// The face goes around `ring` now: it is still the same one.
    pub fn set(&mut self, ring: Vec<usize>) {
        self.ring = ring;
    }

    /// The face around `ring`, called `called`.
    pub fn new(ring: Vec<usize>, called: Called) -> Self {
        Self { ring, called }
    }
}

impl From<Vec<usize>> for Face {
    fn from(ring: Vec<usize>) -> Self {
        Self::new(ring, Called::default())
    }
}

impl FromIterator<usize> for Face {
    fn from_iter<I: IntoIterator<Item = usize>>(ring: I) -> Self {
        Vec::from_iter(ring).into()
    }
}

impl Deref for Face {
    type Target = Vec<usize>;

    fn deref(&self) -> &Vec<usize> {
        &self.ring
    }
}

impl DerefMut for Face {
    fn deref_mut(&mut self) -> &mut Vec<usize> {
        &mut self.ring
    }
}

impl IntoIterator for Face {
    type Item = usize;
    type IntoIter = std::vec::IntoIter<usize>;

    fn into_iter(self) -> Self::IntoIter {
        self.ring.into_iter()
    }
}

impl<'a> IntoIterator for &'a Face {
    type Item = &'a usize;
    type IntoIter = std::slice::Iter<'a, usize>;

    fn into_iter(self) -> Self::IntoIter {
        self.ring.iter()
    }
}
