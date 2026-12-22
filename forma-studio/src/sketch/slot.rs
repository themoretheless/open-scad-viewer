#[derive(Clone, Copy)]
pub struct Slot {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub width: f64,
}

fn bounded(value: f64) -> bool {
    value.abs() <= 1e6
}

impl Slot {
    pub fn center_distance(self) -> Option<f64> {
        if !self
            .a
            .into_iter()
            .chain(self.b)
            .chain([self.width])
            .all(bounded)
            || self.width < 0.02
        {
            return None;
        }
        let distance = (self.b[0] - self.a[0]).hypot(self.b[1] - self.a[1]);
        (distance >= 1e-6).then_some(distance)
    }

    pub fn resize(self, length: Option<f64>, width: Option<f64>) -> Option<Self> {
        let current = self.center_distance()?;
        let length = length.unwrap_or(current + self.width);
        let width = width.unwrap_or(self.width);
        let distance = length - width;
        if !bounded(length) || !bounded(width) || width < 0.02 || distance < 1e-6 {
            return None;
        }
        let b = std::array::from_fn(|i| self.a[i] + (self.b[i] - self.a[i]) / current * distance);
        b.into_iter()
            .all(bounded)
            .then_some(Self { b, width, ..self })
    }
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn slot_center_distance(ax: f64, ay: f64, bx: f64, by: f64, width: f64) -> f64 {
    Slot {
        a: [ax, ay],
        b: [bx, by],
        width,
    }
    .center_distance()
    .unwrap_or(f64::NAN)
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn resize_slot(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    width: f64,
    length: f64,
    new_width: f64,
    flags: u32,
) -> *const f64 {
    thread_local! { static OUTPUT: std::cell::Cell<[f64;3]> = const { std::cell::Cell::new([0.;3]) }; }
    let slot = Slot {
        a: [ax, ay],
        b: [bx, by],
        width,
    };
    let Some(next) = slot.resize(
        (flags & 1 != 0).then_some(length),
        (flags & 2 != 0).then_some(new_width),
    ) else {
        return std::ptr::null();
    };
    OUTPUT.with(|out| {
        out.set([next.b[0], next.b[1], next.width]);
        out.as_ptr().cast()
    })
}
