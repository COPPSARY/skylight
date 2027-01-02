//! Glass that a finger holds. It bends what lies under it, like the glass of
//! Skylight Control. Windows draws all of it, from a live picture of that part of
//! the page, and only while something is held.

use crate::ui::Ui;
use windows::core::Result;
use windows::UI::Composition::*;

/// Where glass is held: over all that can be seen through it.
#[derive(Clone)]
pub struct Stage {
    #[cfg_attr(not(windows), allow(dead_code))]
    seen: ContainerVisual,
    #[cfg_attr(not(windows), allow(dead_code))]
    top: ContainerVisual,
}

impl Stage {
    /// `top` lies above `seen`, and not in it.
    pub fn new(seen: &ContainerVisual, top: &ContainerVisual) -> Self {
        Self { seen: seen.clone(), top: top.clone() }
    }

    /// Glass over `held`, which has this outline and is somewhere in what is seen.
    /// It goes along with it, and is never larger than `most`. The curve along its
    /// edge is `bezel` wide. Not every system can do it.
    #[cfg(not(windows))]
    pub fn lens(&self, _: &Ui, _: &ContainerVisual, _: &CompositionRoundedRectangleGeometry, _: (f32, f32), _: f32) -> Result<Option<Lens>> {
        Ok(None)
    }
}

#[cfg(not(windows))]
pub struct Lens;

#[cfg(not(windows))]
impl Lens {
    pub fn leave(self, _: &Ui) -> Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
pub use real::Lens;

#[cfg(windows)]
mod real {
    use super::*;
    use crate::ui::ms;
    use windows::core::{Error, Interface};
    use windows::Foundation::Numerics::{Vector2, Vector3};
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::Foundation::E_INVALIDARG;
    use windows::UI::Color;

    /// How far light is moved at the edge, and how much larger the middle is.
    const BEND: f32 = 9.0;
    const ZOOM: f32 = 0.07;
    /// How wide one ring of the curve is.
    const STEP: f32 = 0.6;
    /// How far the shadow reaches, and the room for it on each side.
    const SOFT: usize = 9;
    const ROOM: f32 = 14.0;
    /// Light along the edge from above on the left, and what comes out again on
    /// the other side.
    const RIM: [(f32, f32); 5] = [(0.0, 0.9), (0.25, 0.34), (0.5, 0.08), (0.78, 0.2), (1.0, 0.6)];
    const SHEEN: [(f32, f32); 4] = [(0.0, 0.16), (0.3, 0.04), (0.75, 0.03), (1.0, 0.10)];

    pub struct Lens {
        root: ContainerVisual,
        /// "on" goes from 0 for flat to 1 for all of its curve.
        p: CompositionPropertySet,
        top: ContainerVisual,
        /// It goes by itself.
        leaves: bool,
    }

    impl Drop for Lens {
        /// What was held may be gone before the finger lets go.
        fn drop(&mut self) {
            if !self.leaves {
                let _ = self.top.Children().and_then(|all| all.Remove(&self.root));
            }
        }
    }

    /// How far light is moved, from the edge (0) to where glass is flat (1). It is
    /// a rounded square that flows into the flat part.
    fn bend(x: f32) -> f32 {
        let left = 1.0 - x.clamp(0.002, 1.0);
        let height = (1.0 - left.powi(4)).powf(0.25);
        let hit = (left / height).powi(3).atan();
        let inside = (hit.sin() / 1.5).asin();
        // The greatest is 1.
        ((hit - inside).tan() * (height + 0.35) / 0.747).min(1.0)
    }

    impl Stage {
        pub fn lens(&self, ui: &Ui, held: &ContainerVisual, outline: &CompositionRoundedRectangleGeometry, most: (f32, f32), bezel: f32) -> Result<Option<Lens>> {
            let c = &ui.c;
            let room = ui.v2((most.0 + ROOM * 2.0, most.1 + ROOM * 2.0));
            let p = c.CreatePropertySet()?;
            p.InsertScalar(&"on".into(), 0.0)?;
            // Where it is comes from all that it lies in, so it stays there while
            // the page moves.
            let mut within = vec![held.cast::<Visual>()?];
            let seen: Visual = self.seen.cast()?;
            loop {
                let next: Visual = within[within.len() - 1].Parent()?.cast()?;
                if next == seen {
                    break;
                }
                if within.len() > 12 {
                    return Err(Error::from_hresult(E_INVALIDARG));
                }
                within.push(next);
            }
            let tie = |on: &CompositionObject, what: &str, how: &str| -> Result<()> {
                let e = c.CreateExpressionAnimationWithExpression(&how.into())?;
                e.SetReferenceParameter(&"p".into(), &p)?;
                on.StartAnimation(&what.into(), &e)
            };
            let from = |what: &str, how: &str| -> Result<()> {
                let e = c.CreateExpressionAnimationWithExpression(&how.into())?;
                e.SetReferenceParameter(&"o".into(), outline)?;
                for (i, v) in within.iter().enumerate() {
                    e.SetReferenceParameter(&format!("v{i}").as_str().into(), v)?;
                }
                p.StartAnimation(&what.into(), &e)
            };
            p.InsertVector3(&"mid".into(), Vector3::default())?;
            p.InsertVector2(&"size".into(), Vector2::default())?;
            p.InsertScalar(&"round".into(), 0.0)?;
            let sum: Vec<_> = (0..within.len()).map(|i| format!("v{i}.Offset")).collect();
            from("mid", &format!("{} + Vector3(o.Size.X * 0.5, o.Size.Y * 0.5, 0)", sum.join(" + ")))?;
            from("size", "Vector2(o.Size.X * v0.Scale.X, o.Size.Y * v0.Scale.Y)")?;
            from("round", "Min(o.CornerRadius.X, o.Size.Y * 0.5) * v0.Scale.Y")?;

            let root = c.CreateContainerVisual()?;
            root.SetSize(room)?;
            tie(&root.cast()?, "Offset", &format!("p.mid - Vector3({}, {}, 0)", room.x / 2.0, room.y / 2.0))?;
            let live = c.CreateVisualSurface()?;
            live.SetSourceVisual(&self.seen)?;
            live.SetSourceSize(room)?;
            tie(&live.cast()?, "SourceOffset", &format!("Vector2(p.mid.X - {}, p.mid.Y - {})", room.x / 2.0, room.y / 2.0))?;
            let brush = c.CreateSurfaceBrushWithSurface(&live)?;
            brush.SetStretch(CompositionStretch::Fill)?;

            // An outline that is smaller by this much on each side, or larger.
            let ring = |less: f32| -> Result<CompositionRoundedRectangleGeometry> {
                let g = c.CreateRoundedRectangleGeometry()?;
                let on = g.cast()?;
                tie(&on, "Size", &format!("Vector2(Max(p.size.X - {0}, 0), Max(p.size.Y - {0}, 0))", less * 2.0))?;
                tie(&on, "Offset", &format!("Vector2({} - p.size.X * 0.5, {} - p.size.Y * 0.5)", room.x / 2.0 + less, room.y / 2.0 + less))?;
                tie(&on, "CornerRadius", &format!("Vector2(Max(p.round - {less}, 0), Max(p.round - {less}, 0))"))?;
                Ok(g)
            };
            // Many faint outlines, for a soft shadow. One that Windows makes needs a
            // layer, which it puts in the wrong place beside the edge of the window.
            let shadow = c.CreateShapeVisual()?;
            shadow.SetSize(room)?;
            shadow.SetOffset(Vector3 { x: 0.0, y: 3.0 * ui.scale, z: 0.0 })?;
            for i in 0..SOFT {
                let shape = c.CreateSpriteShapeWithGeometry(&ring(-(i as f32) * ui.scale)?)?;
                shape.SetFillBrush(&c.CreateColorBrushWithColor(Color { A: 9, R: 0, G: 0, B: 0 })?)?;
                shadow.Shapes()?.Append(&shape)?;
            }
            root.Children()?.InsertAtTop(&shadow)?;
            // Rings, each with the picture a little larger than the one inside of
            // it: that is how glass with a round edge shows what is under it.
            let rings = (bezel / STEP).round() as usize;
            for i in 0..=rings {
                let less = i as f32 * STEP * ui.scale;
                let by = if i == rings { 0.0 } else { BEND * ui.scale * bend((i as f32 + 0.5) / rings as f32) };
                let clipped = c.CreateContainerVisual()?;
                clipped.SetSize(room)?;
                clipped.SetClip(&c.CreateGeometricClipWithGeometry(&ring(less)?)?)?;
                let picture = c.CreateSpriteVisual()?;
                picture.SetSize(room)?;
                picture.SetCenterPoint(Vector3 { x: room.x / 2.0, y: room.y / 2.0, z: 0.0 })?;
                picture.SetBrush(&brush)?;
                let zoom = |side: &str| {
                    let half = format!("Max(p.size.{side} * 0.5 - {less}, 1)");
                    format!("{half} / ({half} / (1 + {ZOOM} * p.on) - Min({by} * p.on, {half} * 0.6))")
                };
                tie(&picture.cast()?, "Scale", &format!("Vector3({}, {}, 1)", zoom("X"), zoom("Y")))?;
                clipped.Children()?.InsertAtTop(&picture)?;
                root.Children()?.InsertAtTop(&clipped)?;
            }

            let light = |stops: &[(f32, f32)], to: (f32, f32)| -> Result<CompositionLinearGradientBrush> {
                let brush = c.CreateLinearGradientBrush()?;
                brush.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
                brush.SetEndPoint(Vector2 { x: to.0, y: to.1 })?;
                for (at, alpha) in stops {
                    let white = Color { A: (alpha * 255.0) as u8, R: 255, G: 255, B: 255 };
                    brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*at, white)?)?;
                }
                Ok(brush)
            };
            let shape = c.CreateSpriteShapeWithGeometry(&ring(0.5 * ui.scale)?)?;
            shape.SetFillBrush(&light(&SHEEN, (0.0, 1.0))?)?;
            shape.SetStrokeBrush(&light(&RIM, (1.0, 1.0))?)?;
            shape.SetStrokeThickness(ui.scale)?;
            let shine = c.CreateShapeVisual()?;
            shine.SetSize(room)?;
            shine.Shapes()?.Append(&shape)?;
            root.Children()?.InsertAtTop(&shine)?;

            root.SetOpacity(0.0)?;
            self.top.Children()?.InsertAtTop(&root)?;
            ui.ease(&root, "Opacity", 1.0, 90)?;
            ui.spring_on(&p, "on", 1.0, 0.0)?;
            Ok(Some(Lens { root, p, top: self.top.clone(), leaves: false }))
        }
    }

    impl Lens {
        /// It becomes flat and goes. After that nothing of it is left.
        pub fn leave(mut self, ui: &Ui) -> Result<()> {
            let gone = ui.c.CreateScopedBatch(CompositionBatchTypes::Animation)?;
            ui.ease(&self.p, "on", 0.0, 240)?;
            let fade = ui.c.CreateScalarKeyFrameAnimation()?;
            fade.InsertKeyFrame(0.45, 1.0)?;
            fade.InsertKeyFrame(1.0, 0.0)?;
            fade.SetDuration(ms(300))?;
            self.root.StartAnimation(&"Opacity".into(), &fade)?;
            gone.End()?;
            // Kept until it is gone: it goes along with what was held only as long
            // as there is something that says where that is.
            let (top, root, p) = (self.top.clone(), self.root.clone(), self.p.clone());
            gone.Completed(&TypedEventHandler::new(move |_, _| {
                let _kept = &p;
                top.Children()?.Remove(&root)
            }))?;
            self.leaves = true;
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::bend;

        #[test]
        fn light_is_moved_most_at_the_edge() {
            let all: Vec<f32> = (0..=20).map(|i| bend(i as f32 / 20.0)).collect();
            assert!(all.windows(2).all(|w| w[0] >= w[1]), "{all:?}");
            assert!(all[0] > 0.9 && all[20] == 0.0, "{all:?}");
        }
    }
}
