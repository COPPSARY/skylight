//! A very small 3D drawer for the devices on the island. Every shape is a
//! formula, so there are no picture files, and it is sharp at any size. A shape
//! becomes triangles once, and only lives while its card is open.

mod maths;
mod mesh;
mod paint;
mod things;

use maths::*;
use mesh::Mesh;
pub use paint::{Film, Picture};
pub use things::{Buds, Thing, Tone};

/// What a spot of a part looks like.
#[derive(Clone, Copy)]
struct Ink {
    /// Without the light on it, 0 to 1 for red, green and blue.
    color: V,
    /// How much it shines, 0 to 1.
    gloss: f32,
    /// How much of its colour is light of its own.
    glow: f32,
}

/// Where a part is: first made larger, then turned, then moved.
#[derive(Clone, Copy)]
struct Pose {
    at: V,
    /// Around x, y and z, in degrees.
    turn: V,
    size: f32,
}

impl Pose {
    const HOME: Self = Self { at: [0.0; 3], turn: [0.0; 3], size: 1.0 };
}

/// Something that moves by itself, such as a lid.
struct Part {
    mesh: Mesh,
    /// Its look at a spot of its own space and a time in seconds.
    ink: Box<dyn Fn(V, f32) -> Ink + Send>,
    /// Each one is inside the one before it.
    poses: Vec<fn(f32) -> Pose>,
}

/// A device and its movement.
pub struct Model {
    parts: Vec<Part>,
    /// How long it moves, in seconds. After that it stands still.
    pub long: f32,
}

impl Model {
    /// Draws it at a time, on `film`.
    pub fn draw(&self, film: &mut Film, time: f32) {
        film.clear();
        let time = time.clamp(0.0, self.long);
        for part in &self.parts {
            film.part(part, time);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many dots of a picture show something, and how many of those at its sides.
    fn seen(p: &Picture) -> (usize, usize) {
        let (w, h) = (p.size.0 as usize, p.size.1 as usize);
        let on = |x: usize, y: usize| p.pixels[(y * w + x) * 4 + 3] > 0;
        let all = (0..h).map(|y| (0..w).filter(|x| on(*x, y)).count()).sum();
        let edge = (0..h).filter(|y| on(0, *y) || on(w - 1, *y)).count() + (0..w).filter(|x| on(*x, 0) || on(*x, h - 1)).count();
        (all, edge)
    }

    #[test]
    fn each_one_ends_whole_in_its_picture() {
        for thing in Thing::ALL {
            let model = thing.model(Tone::Black);
            let mut film = Film::new((140, 100));
            model.draw(&mut film, model.long);
            let (all, edge) = seen(&film.picture());
            assert!(all > 1200, "{thing:?} is too small, {all}");
            assert_eq!(edge, 0, "{thing:?} is cut off");
        }
    }

    #[test]
    fn each_one_comes_from_outside() {
        for thing in Thing::ALL {
            let model = thing.model(Tone::White);
            let mut film = Film::new((140, 100));
            model.draw(&mut film, 0.0);
            let first = seen(&film.picture()).0;
            model.draw(&mut film, model.long);
            assert!(first < seen(&film.picture()).0, "{thing:?}");
        }
    }

    #[test]
    fn models_stay_small() {
        for thing in Thing::ALL {
            let points: usize = thing.model(Tone::Black).parts.iter().map(|p| p.mesh.points.len()).sum();
            assert!(points < 14_000, "{thing:?} has {points} points");
        }
    }
}
