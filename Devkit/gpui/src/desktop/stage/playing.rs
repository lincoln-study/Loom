use super::{Scene, Shape, stage};
use crate::desktop::media::{self, Draw};
use gpui::ImageId;
use std::rc::Rc;

impl Shape {
    fn picture(&self) -> Option<&Draw> {
        match self {
            Shape::Image(draw) => Some(draw),
            Shape::Masked(shape, _) => shape.picture(),
            _ => None,
        }
    }
}

impl Scene {
    fn place(&self, image: ImageId) -> Option<usize> {
        if self.frame.as_ref()?.captured.contains(&image) {
            return None;
        }
        let pictures = || self.items().iter().enumerate().filter_map(|(at, item)| Some((at, item.shape.picture()?)));
        let mut shown = pictures().filter(|(_, draw)| draw.data.id == image);
        let (at, draw) = shown.next()?;
        let item = &self.items()[at];
        let area = draw.bounds.intersect(&item.clip);
        let is_alone = !area.is_empty() && shown.next().is_none() && matches!(item.shape, Shape::Image(_));
        (is_alone && !stage(|s| pictures().any(|(_, other)| other.bounds.intersects(&area) && s.layers.made(&other.data)))).then_some(at)
    }

    pub fn shows_alone(&self, image: ImageId) -> bool {
        self.place(image).is_some()
    }

    pub fn played(&self, pictures: &[(u32, ImageId)], time: f64) -> Option<Self> {
        let places = pictures.iter().map(|&(_, image)| self.place(image)).collect::<Option<Vec<_>>>()?;
        let mut frame = self.frame.as_deref()?.clone();
        for (at, (id, _)) in places.into_iter().zip(pictures) {
            let Shape::Image(draw) = &mut frame.items[at].shape else { return None };
            draw.data = media::played(*id, draw.data.id).filter(|data| data.size(0) == draw.data.size(0))?;
        }
        let mut scene = self.step(time)?;
        scene.frame = Some(Rc::new(frame));
        Some(scene)
    }
}
