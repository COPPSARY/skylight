//! How icons grow under the pointer. Each one only needs its own place at rest
//! and that of the pointer, so the compositor can do it for every frame while
//! this program sleeps. What is under the pointer stays exactly there, so a
//! click lands on what is seen and nothing slips away while it is aimed at.

use std::f32::consts::PI;

/// How the dock swells. Lengths are in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    /// Size right under the pointer, where 1 is the size at rest.
    pub most: f32,
    /// How far from the pointer something still grows.
    pub reach: f32,
}

impl Wave {
    /// Size of something at `u`, with the pointer at `p`.
    pub fn size(&self, u: f32, p: f32) -> f32 {
        let a = (u - p).abs().min(self.reach);
        1.0 + (self.most - 1.0) / 2.0 * (1.0 + (PI * a / self.reach).cos())
    }

    /// Where it is then: all that grew between it and the pointer pushes it away.
    #[cfg(test)]
    pub fn place(&self, u: f32, p: f32) -> f32 {
        let a = (u - p).abs().min(self.reach);
        let by = (self.most - 1.0) / 2.0 * (a + self.reach / PI * (PI * a / self.reach).sin());
        u + if u < p { -by } else { by }
    }

    /// How far the ends are pushed out at most.
    pub fn spill(&self) -> f32 {
        (self.most - 1.0) / 2.0 * self.reach
    }

    /// The same for the compositor. `u` is an expression, and `p` a set with `X`
    /// for the pointer, `On` from 0 to 1, `Most` and `Reach`.
    pub fn size_text(u: &str) -> String {
        format!("(1 + p.On * (p.Most - 1) / 2 * (1 + Cos(Pi * Min(Abs({u} - p.X), p.Reach) / p.Reach)))")
    }

    pub fn place_text(u: &str) -> String {
        let a = format!("Min(Abs({u} - p.X), p.Reach)");
        format!(
            "({u} + ({u} < p.X ? -1 : 1) * p.On * (p.Most - 1) / 2 * ({a} + p.Reach / Pi * Sin(Pi * {a} / p.Reach)))"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: Wave = Wave { most: 1.5, reach: 135.0 };

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        for p in [-20.0, 0.0, 133.7, 900.0] {
            assert_eq!(W.place(p, p), p);
            assert_eq!(W.size(p, p), 1.5);
        }
    }

    #[test]
    fn neighbours_never_swap_and_always_touch_as_much_as_before() {
        // Edges of a box move with the wave, so a box is as wide as its size says.
        for p in 0..400 {
            let p = p as f32;
            let at: Vec<f32> = (0..=40).map(|i| W.place(i as f32 * 10.0, p)).collect();
            assert!(at.windows(2).all(|w| w[1] - w[0] >= 10.0 - 1e-3), "{p}");
            let wide = W.place(205.0, p) - W.place(195.0, p);
            assert!((wide / 10.0 - W.size(200.0, p)).abs() < 0.02, "{p}: {wide}");
        }
    }

    #[test]
    fn it_ends_smoothly() {
        let near = W.size(134.0, 0.0) - 1.0;
        assert!(near > 0.0 && near < 0.001);
        assert_eq!(W.size(200.0, 0.0), 1.0);
        assert!((W.place(500.0, 0.0) - 500.0 - W.spill()).abs() < 1e-3);
        assert!((W.place(-500.0, 0.0) + 500.0 + W.spill()).abs() < 1e-3);
    }
}
