//! Project both rational coordinates directly from global homogeneous
//! polynomials to each face. Do not convert a rounded UV curve a second time.
use super::*;

pub(in super::super) struct Clocks(Vec<(Rect, bool)>);

impl Clocks {
    pub fn new(inputs: &[&Surface], maps: &[UvEquivalence]) -> Option<Self> {
        inputs
            .iter()
            .zip(maps)
            .map(|(s, m)| {
                let mut r = [
                    [
                        q(s.knots_u[s.degree_u])?,
                        q(s.knots_u[s.control_points.len()])?,
                    ],
                    [
                        q(s.knots_v[s.degree_v])?,
                        q(s.knots_v[s.control_points[0].len()])?,
                    ],
                ];
                if m.transpose {
                    r.swap(0, 1);
                }
                if m.reverse_u {
                    r[0].swap(0, 1);
                }
                if m.reverse_v {
                    r[1].swap(0, 1);
                }
                Some((r, m.transpose))
            })
            .collect::<Option<_>>()
            .map(Self)
    }
    pub fn vector(&self, surface: usize, mut v: [f64; 2]) -> Option<[Q; 2]> {
        let (domain, transpose) = self.0.get(surface)?;
        if *transpose {
            v.swap(0, 1);
        }
        let [[a, b], [c, d]] = domain;
        Some([q(v[0])? / (b - a), q(v[1])? / (d - c)])
    }
    pub fn project(&self, surface: usize, mut p: [f64; 2]) -> Option<[Q; 2]> {
        let (domain, transpose) = self.0.get(surface)?;
        if *transpose {
            p.swap(0, 1);
        }
        let mut result = [Q::zero(), Q::zero()];
        for i in 0..2 {
            let [a, b] = &domain[i];
            let t = (q(p[i])? - a) / (b - a);
            if t.is_negative() || t > Q::one() {
                return None;
            }
            result[i] = t;
        }
        Some(result)
    }
    pub fn lift(&self, h: &[Poly; 3]) -> Option<Vec<Curve>> {
        let n = traces::degree(h.iter())?;
        self.0
            .iter()
            .map(|(domain, transpose)| {
                let mut native = h.clone();
                for i in 0..2 {
                    let [lo, hi] = &domain[i];
                    native[i] = plus(&scale(&h[2], lo), &scale(&h[i], &(hi - lo)));
                }
                if *transpose {
                    native.swap(0, 1);
                }
                traces::bezier(&native, n)
            })
            .collect()
    }
}
