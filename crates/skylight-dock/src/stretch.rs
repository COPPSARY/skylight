//! How the dock stretches by hand: where it holds on softly, how it gives way like
//! rubber at its ends, and what it shows at which size. Sizes are those of icons at
//! rest, in DIPs.

pub const SLIM: f32 = 24.0;
pub const NORMAL: f32 = 36.0;
pub const LARGE: f32 = 56.0;
/// The largest it stays at.
pub const MOST: f32 = 72.0;
/// How far it gives way beyond its ends, at most.
pub const RUBBER: f32 = 14.0;
/// This close to one of the three sizes it holds on, and that close it goes there.
const HOLD: f32 = 3.0;
const NEAR: f32 = 1.6;

/// What there is room for at a size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Form {
    Slim,
    #[default]
    Normal,
    Large,
}

impl Form {
    pub fn of(size: f32) -> Self {
        match size {
            s if s < 30.0 => Self::Slim,
            s if s < 50.0 => Self::Normal,
            _ => Self::Large,
        }
    }
}

const NAMED: [(f32, &str); 3] = [(SLIM, "Slim"), (NORMAL, "Normal"), (LARGE, "Large")];

fn close(size: f32, by: f32) -> Option<(f32, &'static str)> {
    NAMED.into_iter().find(|n| (n.0 - size).abs() < by)
}

pub fn rubber(over: f32) -> f32 {
    RUBBER * (1.0 - 1.0 / (over * 0.55 / RUBBER + 1.0))
}

/// The size while it is pulled to `raw`. `most` is what there is room for.
pub fn pulled(raw: f32, most: f32) -> f32 {
    if raw > most {
        return most + rubber(raw - most);
    }
    if raw < SLIM {
        return SLIM - rubber(SLIM - raw);
    }
    // Slower the closer it gets, and never a jump.
    close(raw, HOLD).filter(|n| n.0 < most && n.0 > SLIM).map_or(raw, |(at, _)| at + HOLD * ((raw - at) / HOLD).powi(3))
}

/// Where it goes when it is let go there.
pub fn rest(raw: f32, most: f32) -> f32 {
    let size = raw.clamp(SLIM, most.max(SLIM));
    close(size, NEAR).map_or(size.round(), |n| n.0).min(most.max(SLIM))
}

/// What to call a size.
pub fn name(size: f32) -> String {
    close(size, NEAR / 2.0).map_or_else(|| format!("{}", size.round()), |n| n.1.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_without_a_jump_and_ends_like_rubber() {
        let all: Vec<f32> = (-400..2000).map(|i| pulled(i as f32 / 10.0, MOST)).collect();
        assert!(all.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.4), "never back, never far");
        assert!(all.iter().all(|s| *s > SLIM - RUBBER && *s < MOST + RUBBER));
        for free in [28.0, 32.0, 45.0, 65.0] {
            assert_eq!(pulled(free, MOST), free);
        }
        assert!((pulled(37.0, MOST) - NORMAL).abs() < 0.2, "holds on");
        assert!(pulled(60.0, 50.0) < 50.0 + RUBBER, "no more than there is room for");
    }

    #[test]
    fn it_comes_to_rest_at_whole_sizes() {
        assert_eq!((rest(35.1, MOST), rest(40.4, MOST), rest(3.0, MOST), rest(400.0, MOST)), (NORMAL, 40.0, SLIM, MOST));
        assert_eq!((rest(400.0, 41.0), rest(56.0, 55.0)), (41.0, 55.0));
        assert_eq!((name(36.2), name(24.0), name(41.0)), ("Normal".into(), "Slim".into(), "41".into()));
    }

    #[test]
    fn each_size_has_its_form() {
        assert_eq!([SLIM, NORMAL, LARGE].map(Form::of), [Form::Slim, Form::Normal, Form::Large]);
    }
}
