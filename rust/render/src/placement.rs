#[path = "checkmark.rs"]
mod checkmark;
use crate::{
    Frame,
    drawing::TileImage,
    geometry::Affine,
    list::{BoxShape, ColorStop, Command, DisplayList, Error, Gradient, Layer, Picture, Quad, frame_ok},
    runtime::Size,
};
pub use checkmark::checkbox_size;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Placement {
    #[default]
    Fit,
    Fill,
    Stretch,
    Center,
    Slice([f64; 4]),
    Viewport(Frame),
}

impl Placement {
    pub fn parse(mode: &str) -> Option<Self> {
        match mode {
            "fit" | "aspect" => Some(Self::Fit),
            "fill" | "aspectFill" => Some(Self::Fill),
            "stretch" | "resize" => Some(Self::Stretch),
            "center" => Some(Self::Center),
            _ => {
                let mut v = [0.; 4];
                if let Some(args) = mode.strip_prefix("viewport") {
                    let mut fields = args
                        .split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|f| !f.is_empty());
                    for dst in &mut v {
                        *dst = loom_runtime::number::parse_double(fields.next()?)?
                    }
                    let [x, y, width, height] = v;
                    if fields.next().is_some()
                        || !v.iter().all(|n| n.is_finite())
                        || width <= 0.
                        || height <= 0.
                    {
                        return None;
                    }
                    return Some(Self::Viewport(Frame {
                        x,
                        y,
                        width,
                        height,
                    }));
                }
                let args = mode
                    .strip_prefix("slice")
                    .or_else(|| mode.strip_prefix("nine"))?;
                let mut count = 0;
                for value in args.split([' ', ',']).filter_map(loom_runtime::number::parse_double) {
                    if count == 4 {
                        return Some(Self::Slice([0.; 4]));
                    }
                    v[count] = value.max(0.);
                    count += 1;
                }
                Some(Self::Slice(match count {
                    1 => [v[0]; 4],
                    2 => [v[0], v[1], v[0], v[1]],
                    4 => v,
                    _ => [0.; 4],
                }))
            }
        }
    }

    pub fn undivided(self) -> Self {
        match self {
            Self::Slice(_) | Self::Viewport(_) => Self::Fill,
            other => other,
        }
    }

    pub fn clips(self) -> bool {
        matches!(self, Self::Fill | Self::Center)
    }

    pub fn rect(self, source: Size, frame: Frame) -> Frame {
        if source.width <= 0. || source.height <= 0. || self == Self::Stretch {
            return frame;
        }
        let picture = if self == Self::Center {
            source
        } else {
            let x = frame.width / source.width;
            let y = frame.height / source.height;
            let scale = if self == Self::Fit { x.min(y) } else { x.max(y) };
            Size { width: source.width * scale, height: source.height * scale }
        };
        Frame {
            x: frame.x + frame.width / 2. - picture.width / 2.,
            y: frame.y + frame.height / 2. - picture.height / 2.,
            width: picture.width,
            height: picture.height,
        }
    }

    pub fn slice_parts(
        self,
        source: Size,
        frame: Frame,
        mut snap: impl FnMut(f64, f64) -> (f64, f64),
    ) -> Vec<(Frame, Frame)> {
        if source.width <= 0. || source.height <= 0. {
            return vec![(frame, self.rect(source, frame))];
        }
        let Self::Slice([top, left, bottom, right]) = self else {
            return vec![(frame, self.rect(source, frame))];
        };
        let (w, h) = (source.width, source.height);
        let left = left.min(w);
        let right = right.min(w - left);
        let top = top.min(h);
        let bottom = bottom.min(h - top);
        let sx = [0., left, w - right, w];
        let sy = [0., top, h - bottom, h];
        let (x, y, far_x, far_y) = (frame.x, frame.y, frame.x + frame.width, frame.y + frame.height);
        let near = snap(x + left, y + top);
        let far = snap(far_x - right, far_y - bottom);
        let dx = [
            x,
            if left > 0. { x.max(near.0) } else { x },
            if right > 0. { far_x.min(far.0) } else { far_x },
            far_x,
        ];
        let dy = [
            y,
            if top > 0. { y.max(near.1) } else { y },
            if bottom > 0. { far_y.min(far.1) } else { far_y },
            far_y,
        ];
        let mut parts = Vec::with_capacity(9);
        for row in 0..3 {
            for col in 0..3 {
                let (sw, sh) = (sx[col + 1] - sx[col], sy[row + 1] - sy[row]);
                let (dw, dh) = (dx[col + 1] - dx[col], dy[row + 1] - dy[row]);
                if sw <= 0. || sh <= 0. || dw <= 0. || dh <= 0. {
                    continue;
                }
                let (kx, ky) = (dw / sw, dh / sh);
                parts.push((
                    Frame { x: dx[col], y: dy[row], width: dw, height: dh },
                    Frame {
                        x: dx[col] - sx[col] * kx,
                        y: dy[row] - sy[row] * ky,
                        width: w * kx,
                        height: h * ky,
                    },
                ));
            }
        }
        parts
    }

    pub fn parts(
        self,
        source: Size,
        frame: Frame,
        place: Affine,
        scale: f64,
        viewport: Option<Affine>,
        mut visit: impl FnMut(Frame, Frame),
    ) -> Result<(), Error> {
        if !frame_ok(frame)
            || !place.is_finite()
            || !source.width.is_finite()
            || !source.height.is_finite()
            || !scale.is_finite()
            || scale <= 0.
        {
            return Err(Error::Geometry);
        }
        if let Self::Viewport(attached) = self {
            let mut image = frame;
            if let Some(scroll) = viewport.and_then(Affine::inverse) {
                let area = place.then(scroll).bounds(frame);
                if area.width > 0. && area.height > 0. {
                    let x = frame.width / area.width;
                    let y = frame.height / area.height;
                    image = Frame {
                        x: frame.x - (area.x - attached.x) * x,
                        y: frame.y - (area.y - attached.y) * y,
                        width: attached.width * x,
                        height: attached.height * y,
                    };
                }
            }
            if !frame_ok(image) {
                return Err(Error::Geometry);
            }
            visit(frame, image);
            return Ok(());
        }
        let Size {
            width: w,
            height: h,
        } = source;
        if w <= 0. || h <= 0. || self == Self::Stretch {
            visit(frame, frame);
            return Ok(());
        }
        let Self::Slice([top, left, bottom, right]) = self else {
            let x = frame.width / w;
            let y = frame.height / h;
            let ratio = match self {
                Self::Fit => x.min(y),
                Self::Center => 1.,
                _ => x.max(y),
            };
            let (width, height) = (w * ratio, h * ratio);
            let image = Frame {
                x: frame.x + frame.width / 2. - width / 2.,
                y: frame.y + frame.height / 2. - height / 2.,
                width,
                height,
            };
            if !frame_ok(image) {
                return Err(Error::Geometry);
            }
            visit(frame, image);
            return Ok(());
        };
        if [top, left, bottom, right]
            .iter()
            .any(|v| v.is_nan() || *v < 0.)
        {
            return Err(Error::Geometry);
        }
        let left = left.min(w);
        let right = right.min(w - left);
        let top = top.min(h);
        let bottom = bottom.min(h - top);
        let sx = [0., left, w - right, w];
        let sy = [0., top, h - bottom, h];
        let x = frame.x;
        let y = frame.y;
        let far_x = x + frame.width;
        let far_y = y + frame.height;
        let near = place.snapped(x + left, y + top, scale);
        let far = place.snapped(far_x - right, far_y - bottom, scale);
        let dx = [
            x,
            if left > 0. { x.max(near.0) } else { x },
            if right > 0. { far_x.min(far.0) } else { far_x },
            far_x,
        ];
        let dy = [
            y,
            if top > 0. { y.max(near.1) } else { y },
            if bottom > 0. { far_y.min(far.1) } else { far_y },
            far_y,
        ];
        for row in 0..3 {
            for col in 0..3 {
                let (sw, sh) = (sx[col + 1] - sx[col], sy[row + 1] - sy[row]);
                let (width, height) = (dx[col + 1] - dx[col], dy[row + 1] - dy[row]);
                if sw <= 0. || sh <= 0. || width <= 0. || height <= 0. {
                    continue;
                }
                let (kx, ky) = (width / sw, height / sh);
                let target = Frame {
                    x: dx[col],
                    y: dy[row],
                    width,
                    height,
                };
                let image = Frame {
                    x: dx[col] - sx[col] * kx,
                    y: dy[row] - sy[row] * ky,
                    width: w * kx,
                    height: h * ky,
                };
                if !frame_ok(target) || !frame_ok(image) {
                    return Err(Error::Geometry);
                }
                visit(target, image);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct ImageDrawing {
    pictures: Vec<Picture>,
    placeholder: Option<Box<(Quad, [ColorStop; 2])>>,
    attached: Vec<(usize, Frame)>,
    commands: Vec<Command>,
    layers: Vec<Layer>,
    sampling: crate::sampling::Sampling,
}

impl ImageDrawing {
    pub fn prepare(
        &mut self,
        bitmap: Picture,
        mode: Placement,
        source: Size,
        place: Affine,
        scale: f64,
        viewport: Option<Affine>,
    ) -> Result<(), Error> {
        self.clear();
        self.append(bitmap, mode, source, place, scale, viewport)
    }

    pub(crate) fn prepare_region(&mut self, handle: u32, size: Size, part: Frame, frame: Frame) -> Result<(), Error> {
        let tile = TileImage { image: 0, part, frame, turn: None, opacity: 1. };
        self.prepare_tiles(&[tile], &[Some((handle, size))])
    }

    pub(crate) fn prepare_tiles(&mut self, tiles: &[TileImage], images: &[Option<(u32, Size)>]) -> Result<(), Error> {
        self.clear();
        self.sampling = crate::sampling::Sampling::Nearest;
        for &TileImage { image, part, frame, turn, opacity } in tiles {
            let Some(&Some((handle, size))) = images.get(image as usize) else { continue };
            if !frame_ok(part) || part.width <= 0. || part.height <= 0. || part.x < 0. || part.y < 0.
                || part.x + part.width > size.width || part.y + part.height > size.height
            {
                continue;
            }
            let (x, y) = (frame.width / part.width, frame.height / part.height);
            let image = Frame { x: frame.x - part.x * x, y: frame.y - part.y * y, width: size.width * x, height: size.height * y };
            if !frame_ok(image) { continue; }
            if let Some(t) = turn {
                self.commands.push(Command::Group { layer: self.layers.len() as u32, children: 1 });
                self.layers.push(Layer::Transform(Affine { a: t.a, b: t.b, c: t.c, d: t.d, tx: t.tx, ty: t.ty }));
            }
            self.commands.push(Command::Picture(self.pictures.len() as u32));
            self.pictures.push(Picture { handle, time: 0., shape: BoxShape { frame, ..Default::default() }, image, tint: None, opacity, grows: 0. });
        }
        self.list().validate()
    }

    pub(crate) fn set_time(&mut self, handle: u32, time: f64) -> bool {
        let mut found = false;
        for picture in &mut self.pictures {
            if picture.handle == handle {
                picture.time = time;
                found = true;
            }
        }
        found
    }

    pub(crate) fn prepare_gradient(&mut self, mut shape: BoxShape, [top, bottom]: [u32; 2]) -> Result<(), Error> {
        self.clear();
        if shape.radii == [0.; 4] && (shape.frame.width - shape.frame.height).abs() < 1. {
            shape.radii = [(shape.frame.width / 2.) as f32; 4];
        }
        let gradient = Gradient { angle: 180., stops: crate::TableRange { start: 0, count: 2 } };
        self.placeholder = Some(Box::new((
            Quad { shape, gradient: Some(gradient), ..Default::default() },
            [ColorStop { at: 0., color: top }, ColorStop { at: 1., color: bottom }],
        )));
        self.commands.push(Command::Quad(0));
        self.list().validate()
    }

    pub(crate) fn clear(&mut self) {
        self.placeholder = None;
        self.pictures.clear();
        self.attached.clear();
        self.commands.clear();
        self.layers.clear();
        self.sampling = Default::default();
    }

    pub(crate) fn crossfade(
        &mut self,
        (progress, rate): (f32, f32),
        mut paint: impl FnMut(&mut Self, bool) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.clear();
        if progress < 1. {
            paint(self, true)?;
        }
        let before = self.commands.len() as u32;
        if progress > 0. {
            paint(self, false)?;
        }
        if progress > 0. && progress < 1. && !self.commands.is_empty() {
            self.commands.insert(
                0,
                Command::Group {
                    layer: self.layers.len() as u32,
                    children: self.commands.len() as u32,
                },
            );
            self.layers.push(Layer::CrossFade { before, progress, rate });
        }
        self.list().validate()
    }

    pub(crate) fn append(
        &mut self,
        bitmap: Picture,
        mode: Placement,
        source: Size,
        place: Affine,
        scale: f64,
        viewport: Option<Affine>,
    ) -> Result<(), Error> {
        let start = self.commands.len();
        let shape = bitmap.shape;
        let sliced = matches!(mode, Placement::Slice(_)) && source.width > 0.;
        mode.parts(
            source,
            shape.frame,
            place,
            scale,
            viewport,
            |target, image| {
                let shape = if sliced {
                    BoxShape {
                        frame: target,
                        ..Default::default()
                    }
                } else {
                    shape
                };
                if let Placement::Viewport(area) = mode {
                    self.attached.push((self.pictures.len(), area));
                }
                self.commands
                    .push(Command::Picture(self.pictures.len() as u32));
                self.pictures.push(Picture {
                    shape,
                    image,
                    ..bitmap
                });
            },
        )?;
        if sliced && self.commands.len() > start {
            self.commands.insert(
                start,
                Command::Group {
                    layer: self.layers.len() as u32,
                    children: (self.commands.len() - start) as u32,
                },
            );
            self.layers.push(if shape.radii == [0.; 4] {
                Layer::Clip(shape.frame)
            } else {
                Layer::RoundedClip(shape)
            });
        }
        self.list().validate()
    }

    pub(crate) fn sample(&mut self, sampling: crate::sampling::Sampling, mode: Placement) {
        if !matches!(mode, Placement::Slice(_)) {
            self.sampling = sampling;
        }
    }

    pub fn list(&self) -> DisplayList<'_> {
        DisplayList {
            commands: &self.commands,
            pictures: &self.pictures,
            quads: self.placeholder.as_deref().map_or(&[], |(quad, _)| std::slice::from_ref(quad)),
            stops: self.placeholder.as_deref().map_or(&[], |(_, stops)| stops.as_slice()),
            sampling: self.sampling,
            attached: &self.attached,
            layers: &self.layers,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_reads_its_numbers_as_swift_reads_a_double() {
        let viewport = |x, y, width, height| Some(Placement::Viewport(Frame { x, y, width, height }));
        for (mode, placement) in [
            ("slice 0x10", Some(Placement::Slice([16.; 4]))),
            ("nine 0x8 0x4", Some(Placement::Slice([8., 4., 8., 4.]))),
            ("slice 0x1p3", Some(Placement::Slice([8.; 4]))),
            ("slice 0x.8", Some(Placement::Slice([0.5; 4]))),
            ("slice 8 0x4", Some(Placement::Slice([8., 4., 8., 4.]))),
            ("slice -0x10", Some(Placement::Slice([0.; 4]))),
            ("slice 0x", Some(Placement::Slice([0.; 4]))),
            ("slice 8 4 2 1", Some(Placement::Slice([8., 4., 2., 1.]))),
            ("slice 1e1", Some(Placement::Slice([10.; 4]))),
            ("slice 8pt", Some(Placement::Slice([0.; 4]))),
            ("viewport 0 0 0x10 0x20", viewport(0., 0., 16., 32.)),
            ("viewport 0x1 0x2 0x10 0x20", viewport(1., 2., 16., 32.)),
            ("viewport 0 0 100 50", viewport(0., 0., 100., 50.)),
            ("viewport 0 0 nan(0x1) 5", None),
            ("viewport 0 0 100 abc", None),
        ] {
            assert_eq!(Placement::parse(mode), placement, "{mode:?}");
        }
    }

    #[test]
    fn missing_portraits_round_only_square_frames_without_explicit_corners() {
        let mut drawing = ImageDrawing::default();
        let colors = [0x82b1ffff, 0x665fffff];
        for (height, radius, expected) in [(24., 0., 12.), (25., 0., 0.), (24., 3., 3.)] {
            let frame = Frame { x: 2., y: 5., width: 24., height };
            let shape = BoxShape { frame, radii: [radius; 4], smooth: true };
            drawing.prepare_gradient(shape, colors).unwrap();
            let list = drawing.list();
            assert_eq!(list.quads[0].shape.radii, [expected; 4]);
            assert_eq!(list.quads[0].gradient.unwrap().angle, 180.);
            assert_eq!([list.stops[0].color, list.stops[1].color], colors);
            assert!(list.pictures.is_empty());
        }
        drawing.clear();
        assert!(drawing.list().quads.is_empty());
        assert!(drawing.list().stops.is_empty());
    }

    #[test]
    fn attachments_refer_to_a_picture_with_a_finite_positive_viewport() {
        let mut drawing = ImageDrawing::default();
        let area = Frame { x: 0., y: 0., width: 32., height: 32. };
        let draw = |drawing: &mut ImageDrawing, width| drawing.prepare(
            Picture {
                handle: 1,
                time: 0.,
                shape: BoxShape { frame: Frame { width, ..area }, ..Default::default() },
                image: area,
                tint: None,
                opacity: 1.,
                grows: 0.,
            },
            Placement::Viewport(area),
            Size::default(),
            Affine::IDENTITY,
            1.,
            None,
        );
        assert_eq!(draw(&mut drawing, -1.), Err(Error::Geometry));
        assert!(drawing.list().attached.is_empty());
        draw(&mut drawing, 16.).unwrap();
        let list = drawing.list();
        assert_eq!(DisplayList { attached: &[(1, area)], ..list }.validate(), Err(Error::Index));
        for width in [0., -1., f64::NAN, f64::INFINITY] {
            let invalid = Frame { width, ..area };
            assert_eq!(DisplayList { attached: &[(0, invalid)], ..list }.validate(), Err(Error::Geometry));
        }
    }

    #[test]
    fn fade_keeps_both_nine_slice_clips_intact_and_releases_the_old_image() {
        let mut drawing = ImageDrawing::default();
        let frame = Frame {
            x: 4.,
            y: 7.,
            width: 32.,
            height: 48.,
        };
        let paint = |drawing: &mut ImageDrawing, old| {
            drawing.append(
                Picture {
                    handle: if old { 1 } else { 2 },
                    time: 0.,
                    shape: BoxShape {
                        frame,
                        ..Default::default()
                    },
                    image: frame,
                    tint: None,
                    opacity: 1.,
                    grows: 0.,
                },
                Placement::Slice([3.; 4]),
                Size {
                    width: 16.,
                    height: 16.,
                },
                Affine::IDENTITY,
                2.,
                None,
            )
        };
        drawing.crossfade((0., 0.), paint).unwrap();
        assert!(drawing.pictures.iter().all(|p| p.handle == 1));
        drawing.crossfade((0.5, 0.), paint).unwrap();
        assert!(matches!(
            drawing.layers.as_slice(),
            [
                Layer::Clip(_),
                Layer::Clip(_),
                Layer::CrossFade {
                    before: 10,
                    progress: 0.5,
                    rate: 0.
                }
            ]
        ));
        assert_eq!(drawing.pictures.len(), 18);
        drawing.crossfade((1., 0.), paint).unwrap();
        assert_eq!(drawing.pictures.len(), 9);
        assert!(drawing.pictures.iter().all(|p| p.handle == 2));
    }

    #[test]
    fn every_name_of_an_image_mode() {
        let viewport = |x, y, width, height| Some(Placement::Viewport(Frame { x, y, width, height }));
        let slice = |t, l, b, r| Some(Placement::Slice([t, l, b, r]));
        for (name, expected) in [
            ("fit", Some(Placement::Fit)), ("aspect", Some(Placement::Fit)),
            ("fill", Some(Placement::Fill)), ("aspectFill", Some(Placement::Fill)),
            ("stretch", Some(Placement::Stretch)), ("resize", Some(Placement::Stretch)),
            ("center", Some(Placement::Center)),
            ("", None), ("original", None), ("aspectFit", None), ("Fill", None),
            ("slice", slice(0., 0., 0., 0.)), ("slice 3", slice(3., 3., 3., 3.)),
            ("slice 3 5", slice(3., 5., 3., 5.)), ("slice 3 5 7", slice(0., 0., 0., 0.)),
            ("slice 3 5 3 15", slice(3., 5., 3., 15.)), ("slice 1 2 3 4 5", slice(0., 0., 0., 0.)),
            ("nine 0,4, 0.5,17", slice(0., 4., 0.5, 17.)), ("nine -4", slice(0., 0., 0., 0.)),
            ("slice -2 3", slice(0., 3., 0., 3.)), ("nine 2 -3 2 4", slice(2., 0., 2., 4.)),
            ("viewport 0 -30 600 860", viewport(0., -30., 600., 860.)),
            ("viewport 0.5,-30.25, 600.0, 860", viewport(0.5, -30.25, 600., 860.)),
            ("viewport", None), ("viewport 0 -30 600", None), ("viewport 0 -30 0 860", None),
            ("viewport 0 -30 600 -1", None), ("viewport a b c d", None), ("viewport 0 0 inf 1", None),
        ] {
            assert_eq!(Placement::parse(name), expected, "{name}");
        }
    }

    #[test]
    fn a_picture_lies_in_its_frame_and_handles_small_orientations() {
        let frame = Frame { x: 10., y: 20., width: 40., height: 40. };
        let size = Size { width: 80., height: 40. };
        let covering = Frame { x: -10., y: 20., width: 80., height: 40. };
        for (placement, rect, clips) in [
            (Placement::Fit, Frame { x: 10., y: 30., width: 40., height: 20. }, false),
            (Placement::Fill, covering, true),
            (Placement::Stretch, frame, false),
            (Placement::Center, covering, true),
            (Placement::Slice([0.; 4]), covering, false),
            (Placement::Viewport(frame), covering, false),
        ] {
            assert_eq!(placement.rect(size, frame), rect);
            assert_eq!(placement.rect(Size { width: 80., height: 0. }, frame), frame);
            assert_eq!(placement.clips(), clips);
        }
        assert_eq!(Placement::Center.rect(Size { width: 10., height: 6. }, frame), Frame { x: 25., y: 37., width: 10., height: 6. });
        let box_frame = Frame { x: 0., y: 0., width: 40., height: 40. };
        let wide = Size { width: 20., height: 10. };
        let tall = Size { width: 10., height: 20. };
        assert_eq!(Placement::Center.rect(wide, box_frame), Frame { x: 10., y: 15., width: 20., height: 10. });
        assert_eq!(Placement::Center.rect(tall, box_frame), Frame { x: 15., y: 10., width: 10., height: 20. });
        assert_eq!(Placement::Fit.rect(wide, box_frame), Frame { x: 0., y: 10., width: 40., height: 20. });
        assert_eq!(Placement::Fit.rect(tall, box_frame), Frame { x: 10., y: 0., width: 20., height: 40. });
        assert_eq!(Placement::Fill.rect(wide, box_frame), Frame { x: -20., y: 0., width: 80., height: 40. });
        assert_eq!(Placement::Fill.rect(tall, box_frame), Frame { x: 0., y: -20., width: 40., height: 80. });
        assert_eq!(Placement::parse("resize").unwrap().rect(wide, box_frame), box_frame);
        for name in ["left", "right", "top", "bottom", "topLeft", "topRight", "bottomLeft", "bottomRight"] {
            assert!(Placement::parse(name).is_none());
        }
    }

    #[test]
    fn a_sliced_picture_keeps_its_corners_snaps_inner_edges_and_omits_empty_parts() {
        let frame = Frame { x: 10., y: 20., width: 70., height: 40. };
        let size = Size { width: 40., height: 20. };
        let parts = Placement::Slice([2., 3., 4., 5.]).slice_parts(size, frame, |x, y| (x, y));
        let targets: Vec<_> = parts.iter().map(|p| p.0).collect();
        assert_eq!(targets, vec![
            Frame { x: 10., y: 20., width: 3., height: 2. }, Frame { x: 13., y: 20., width: 62., height: 2. }, Frame { x: 75., y: 20., width: 5., height: 2. },
            Frame { x: 10., y: 22., width: 3., height: 34. }, Frame { x: 13., y: 22., width: 62., height: 34. }, Frame { x: 75., y: 22., width: 5., height: 34. },
            Frame { x: 10., y: 56., width: 3., height: 4. }, Frame { x: 13., y: 56., width: 62., height: 4. }, Frame { x: 75., y: 56., width: 5., height: 4. },
        ]);
        assert_eq!(parts[0].1, Frame { x: 10., y: 20., width: 40., height: 20. });
        assert_eq!(parts[8].1, Frame { x: 40., y: 40., width: 40., height: 20. });
        assert!((parts[4].1.x - (13. - 3. * 62. / 32.)).abs() < 1e-9);
        assert!((parts[4].1.height - 20. * 34. / 14.).abs() < 1e-9);

        let f2 = Frame { x: 0.25, y: 0.5, width: 41., height: 23. };
        let s2 = Size { width: 20., height: 10. };
        for mode in [Placement::Fit, Placement::Fill, Placement::Stretch, Placement::Center] {
            let p = mode.slice_parts(s2, f2, |_, _| panic!("unexpected snap"));
            assert_eq!(p, vec![(f2, mode.rect(s2, f2))]);
        }

        let snap_frame = Frame { x: 0.25, y: 0.25, width: 50., height: 50. };
        let sq = Size { width: 20., height: 20. };
        let snap = |x: f64, y: f64| (x.round(), y.round());
        assert_eq!(
            Placement::Slice([3., 0., 3., 0.]).slice_parts(sq, snap_frame, snap).into_iter().map(|p| p.0).collect::<Vec<_>>(),
            vec![
                Frame { x: 0.25, y: 0.25, width: 50., height: 2.75 },
                Frame { x: 0.25, y: 3., width: 50., height: 44. },
                Frame { x: 0.25, y: 47., width: 50., height: 3.25 },
            ]
        );
        assert_eq!(
            Placement::Slice([0., 3., 0., 3.]).slice_parts(sq, snap_frame, snap).into_iter().map(|p| p.0).collect::<Vec<_>>(),
            vec![
                Frame { x: 0.25, y: 0.25, width: 2.75, height: 50. },
                Frame { x: 3., y: 0.25, width: 44., height: 50. },
                Frame { x: 47., y: 0.25, width: 3.25, height: 50. },
            ]
        );

        let thin = Frame { x: 0.4, y: 0.4, width: 30.2, height: 30.2 };
        let thin_parts = Placement::Slice([0.05; 4]).slice_parts(sq, thin, snap);
        assert!(!thin_parts.is_empty());
        for (target, _) in thin_parts {
            assert!(target.x >= thin.x && target.y >= thin.y && target.x + target.width <= thin.x + thin.width + 1e-12 && target.y + target.height <= thin.y + thin.height + 1e-12);
        }

        let wide = Frame { x: 0., y: 0., width: 12., height: 8. };
        let sz = Size { width: 6., height: 8. };
        let targets_of = |insets, s, f| Placement::Slice(insets).slice_parts(s, f, |x, y| (x, y)).into_iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(targets_of([0.; 4], sz, wide), vec![wide]);
        assert_eq!(targets_of([0., 3., 0., 3.], sz, wide), vec![Frame { x: 0., y: 0., width: 3., height: 8. }, Frame { x: 9., y: 0., width: 3., height: 8. }]);
        assert_eq!(targets_of([0., 9., 0., 9.], sz, wide), vec![Frame { x: 0., y: 0., width: 6., height: 8. }]);
        assert_eq!(targets_of([0., 2., 0., 2.], sz, Frame { x: 0., y: 0., width: 3., height: 8. }), vec![Frame { x: 0., y: 0., width: 2., height: 8. }, Frame { x: 1., y: 0., width: 2., height: 8. }]);
        assert_eq!(targets_of([0., 3., 0., 3.], Size { width: 0., height: 0. }, wide), vec![wide]);
        assert_eq!(Placement::Fit.slice_parts(sz, wide, |x, y| (x, y))[0].1, Frame { x: 3., y: 0., width: 6., height: 8. });
    }

    #[test]
    fn raster_plan_sizes_flips_and_cuts_pixels_within_limits() {
        let rect = Frame { x: 10., y: 20., width: 30.5, height: 40. };
        assert_eq!(raster_plan(rect, 2.), Some((61, 80)));
        assert_eq!(raster_plan(Frame { x: 0., y: 0., width: 10.1, height: 0.4 }, 1.), Some((11, 1)));
        assert!(raster_plan(rect, 0.).is_none());
        assert!(raster_plan(rect, -1.).is_none());
        assert!(raster_plan(Frame { x: 0., y: 0., width: 0., height: 10. }, 1.).is_none());
        assert!(raster_plan(Frame { x: 2e9, y: 0., width: 10., height: 10. }, 1.).is_none());
        assert!(raster_plan(Frame { x: 0., y: 0., width: 8193., height: 10. }, 1.).is_none());
        assert!(raster_plan(Frame { x: 0., y: 0., width: f64::NAN, height: 10. }, 1.).is_none());

        let place = |flipped, x, y| {
            let [sx, sy, tx, ty] = raster_place(rect, 2., flipped);
            (x * sx + tx, y * sy + ty)
        };
        assert_eq!(place(false, 10., 20.), (0., 0.));
        assert_eq!(place(false, 40.5, 60.), (61., 80.));
        assert_eq!(place(true, 10., 60.), (0., 0.));
        assert_eq!(place(true, 10., 20.), (0., 80.));
        assert_eq!(place(true, 40.5, 60.), (61., 0.));

        let canvas = Size { width: 100., height: 50. };
        assert_eq!(raster_cut(Frame { x: 10., y: 20., width: 30., height: 5. }, canvas, 2.), Some([20, 40, 60, 10]));
        assert_eq!(raster_cut(Frame { x: 10.3, y: 20.7, width: 1., height: 1. }, canvas, 1.), Some([10, 20, 2, 2]));
        assert_eq!(raster_cut(Frame { x: 0.1 + 0.2, y: 0., width: 0.7, height: 1. }, canvas, 10.), Some([3, 0, 7, 10]));

        let small = Size { width: 8., height: 8. };
        assert!(raster_cut(Frame { x: 0.25, y: 1., width: 0., height: 1. }, small, 2.).is_none());
        assert!(raster_cut(Frame { x: 1., y: 0.25, width: 1., height: 0. }, small, 2.).is_none());
        assert_eq!(raster_cut(Frame { x: 0.25, y: 0.25, width: 0.25, height: 0.25 }, small, 2.), Some([0, 0, 1, 1]));

        assert_eq!(raster_cut(Frame { x: -20., y: 40., width: 500., height: 500. }, canvas, 1.), Some([0, 40, 100, 10]));
        assert!(raster_cut(Frame { x: 100., y: 0., width: 10., height: 10. }, canvas, 1.).is_none());
        assert!(raster_cut(Frame { x: 5., y: 5., width: 0., height: 10. }, canvas, 1.).is_none());
        assert!(raster_cut(Frame { x: f64::INFINITY, y: f64::INFINITY, width: 0., height: 0. }, canvas, 1.).is_none());
        assert!(raster_cut(Frame { x: 0., y: 0., width: 1e12, height: 1. }, canvas, 1.).is_none());
        assert!(raster_cut(Frame { x: 0., y: 0., width: 9., height: 9. }, canvas, 0.).is_none());
    }

    #[test]
    fn symbol_style_clamps_scales_and_fits_symbols() {
        assert_eq!(symbol_clamp_size(5000.), 1024.);
        assert_eq!(symbol_clamp_size(-12.), 0.);
        assert_eq!(symbol_clamp_size(f64::NAN), 0.);
        assert_eq!(symbol_clamp_size(16.), 16.);

        assert_eq!(symbol_natural_size(12., Size { width: 24., height: 24. }), Some(Size { width: 12., height: 12. }));
        assert_eq!(symbol_natural_size(12., Size { width: 10., height: 20. }), Some(Size { width: 6., height: 12. }));
        assert_eq!(symbol_natural_size(12., Size { width: 6., height: 3. }), Some(Size { width: 12., height: 6. }));
        assert!(symbol_natural_size(12., Size { width: 0., height: 0. }).is_none());
        assert!(symbol_natural_size(12., Size { width: f64::INFINITY, height: 1. }).is_none());
        assert!(symbol_natural_size(0., Size { width: 24., height: 24. }).is_none());

        assert!(symbol_raster_size(Size { width: 10.2, height: 10.2 }, "", false, 2.).is_none());
        assert!(symbol_raster_size(Size { width: 10.2, height: 10.2 }, "fit", true, 2.).is_none());
        assert!(symbol_raster_size(Size { width: 10.2, height: 10.2 }, "fit", false, 0.).is_none());
        assert_eq!(symbol_raster_size(Size { width: 10.1, height: 10.6 }, "fit", false, 2.), Some(Size { width: 10.5, height: 11. }));

        assert_eq!(
            symbol_draw_rect(Size { width: 10., height: 20. }, Size { width: 40., height: 40. }, false),
            Frame { x: 10., y: 0., width: 20., height: 40. }
        );
        assert_eq!(
            symbol_draw_rect(Size { width: 10., height: 20. }, Size { width: 40., height: 40. }, true),
            Frame { x: 15., y: 10., width: 10., height: 20. }
        );
    }
}

pub fn raster_plan(rect: Frame, scale: f64) -> Option<(usize, usize)> {
    if !crate::context::codec::is_sane_frame(rect) || !(scale > 0.) {
        return None;
    }
    crate::context::codec::bitmap_dimensions(rect.width, rect.height, scale)
}

pub fn raster_place(rect: Frame, scale: f64, flipped: bool) -> [f64; 4] {
    if flipped {
        [scale, -scale, -rect.x * scale, (rect.height + rect.y) * scale]
    } else {
        [scale, scale, -rect.x * scale, -rect.y * scale]
    }
}

pub fn raster_cut(rect: Frame, canvas: Size, scale: f64) -> Option<[usize; 4]> {
    if !crate::context::codec::is_sane_frame(rect) || rect.width <= 0. || rect.height <= 0. || !(scale > 0.) {
        return None;
    }
    let (whole_w, whole_h) = crate::context::codec::bitmap_dimensions(canvas.width, canvas.height, scale)?;
    let edge = |value: f64, up: bool, limit: usize| -> usize {
        let pixels = value * scale;
        let near = pixels.round();
        let chosen = if (pixels - near).abs() < 0.001 { near } else if up { pixels.ceil() } else { pixels.floor() };
        (chosen as isize).clamp(0, limit as isize) as usize
    };
    let x = edge(rect.x, false, whole_w);
    let y = edge(rect.y, false, whole_h);
    let width = edge(rect.x + rect.width, true, whole_w).saturating_sub(x);
    let height = edge(rect.y + rect.height, true, whole_h).saturating_sub(y);
    (width > 0 && height > 0).then_some([x, y, width, height])
}

pub fn symbol_clamp_size(size: f64) -> f64 {
    if size.is_finite() { size.clamp(0., 1024.) } else { 0. }
}

pub fn symbol_raster_size(natural: Size, mode: &str, has_slice_or_nine: bool, scale: f64) -> Option<Size> {
    if mode.is_empty() || has_slice_or_nine || !(scale > 0.) {
        return None;
    }
    Some(Size {
        width: (natural.width * scale).ceil() / scale,
        height: (natural.height * scale).ceil() / scale,
    })
}

pub fn symbol_natural_size(size: f64, art: Size) -> Option<Size> {
    let side = art.width.max(art.height);
    if !(size > 0. && side > 0. && side.is_finite()) {
        return None;
    }
    Some(Size { width: art.width * size / side, height: art.height * size / side })
}

pub fn symbol_draw_rect(natural: Size, in_size: Size, shrink_only: bool) -> Frame {
    let fit = (in_size.width / natural.width.max(1.)).min(in_size.height / natural.height.max(1.));
    let f = if shrink_only { fit.min(1.) } else { fit };
    let (w, h) = (natural.width * f, natural.height * f);
    Frame { x: (in_size.width - w) / 2., y: (in_size.height - h) / 2., width: w, height: h }
}
