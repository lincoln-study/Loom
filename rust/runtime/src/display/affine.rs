use crate::model::Frame;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Affine {
    pub fn moved(tx: f64, ty: f64) -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx, ty }
    }

    pub fn scaled(x: f64, y: f64) -> Self {
        Self { a: x, b: 0.0, c: 0.0, d: y, tx: 0.0, ty: 0.0 }
    }

    pub fn turned(angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self { a: cos, b: sin, c: -sin, d: cos, tx: 0.0, ty: 0.0 }
    }

    pub fn then(self, next: Self) -> Self {
        Self {
            a: self.a * next.a + self.b * next.c,
            b: self.a * next.b + self.b * next.d,
            c: self.c * next.a + self.d * next.c,
            d: self.c * next.b + self.d * next.d,
            tx: self.tx * next.a + self.ty * next.c + next.tx,
            ty: self.tx * next.b + self.ty * next.d + next.ty,
        }
    }

    pub fn inverse(self) -> Option<Self> {
        let k = self.a * self.d - self.b * self.c;
        if !k.is_finite() || k.abs() < 1e-12 {
            return None;
        }
        Some(Self {
            a: self.d / k,
            b: -self.b / k,
            c: -self.c / k,
            d: self.a / k,
            tx: (self.c * self.ty - self.d * self.tx) / k,
            ty: (self.b * self.tx - self.a * self.ty) / k,
        })
    }

    pub fn magnitude(self) -> f64 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }

    pub fn bends_boxes(self) -> bool {
        let Self { a, b, c, d, .. } = self;
        b.abs() > 1e-9 || c.abs() > 1e-9 || (a.abs() - d.abs()).abs() > a.abs() * 1e-4
    }

    pub fn detail(self) -> f64 {
        self.a.hypot(self.b).max(self.c.hypot(self.d)).min(1.).max(self.magnitude())
    }

    pub fn bounds(self, frame: Frame) -> Frame {
        let place = |x: f64, y: f64| [self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty];
        let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
        let mut low = place(frame.x, frame.y);
        let mut high = low;
        for corner in [place(right, frame.y), place(frame.x, bottom), place(right, bottom)] {
            low = [low[0].min(corner[0]), low[1].min(corner[1])];
            high = [high[0].max(corner[0]), high[1].max(corner[1])];
        }
        Frame { x: low[0], y: low[1], width: high[0] - low[0], height: high[1] - low[1] }
    }
}
