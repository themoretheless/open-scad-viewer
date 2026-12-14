//! Split the polygonal star at exact height and ridge-gap events. For a
//! sector with greatest drop L and adjacent drop K, s=L-K >= 0. A ridge
//! correction is active only in s<w, outside the central paraboloid.
//! There is no circular sampling, tolerance snapping or ordered edge edit.
use super::*;

pub(super) struct Domain {
    pub spec: RidgeStock,
    pub origin: Point,
    pub ring: Ring,
    pub slopes: Vec<Point>,
    pub drops: Vec<Q>,
    pub r2: Q,
}
pub(super) struct Design {
    pub lo: Q,
    pub hi: Q,
    pub beta: Q,
    pub width: Vec<Q>,
    pub clearance: Q,
    pub clipped_ends: Vec<usize>,
}
pub(super) struct Chart {
    pub poly: Ring,
    pub z: Poly,
    pub support: Option<usize>,
    /// Bit i marks a contribution from ridge i on this chart.
    pub active: u16,
}

fn point(p: [f64; 3]) -> Point {
    [q(p[0]), q(p[1])]
}
fn valid(x: f64) -> bool {
    x.is_finite() && x.abs() <= 1e5 && (x == 0. || x.abs() >= 1e-12)
}
impl Domain {
    pub fn new(s: &RidgeStock) -> Result<Self> {
        let n = s.rim.len();
        require(
            (3..=16).contains(&n)
                && s.rim.iter().flatten().chain(&s.apex).copied().all(valid)
                && valid(s.base_z_mm)
                && (1e-9..=1e-3).contains(&s.tolerance_mm),
            "Need 3 to 16 finite ridge endpoints and a bounded stock tolerance",
        )?;
        let origin = point(s.apex);
        let ring: Ring = s.rim.iter().map(|&p| minus(&point(p), &origin)).collect();
        let drops: Vec<_> = s.rim.iter().map(|p| q(s.apex[2]) - q(p[2])).collect();
        let tol = q(s.tolerance_mm * 64.);
        let mut slopes = Vec::new();
        for (i, (a, b)) in edges(&ring).enumerate() {
            let j = (i + 1) % n;
            let det = cross(a, b);
            require(
                det > &tol * &tol && drops[i] > tol && q(s.rim[i][2]) - q(s.base_z_mm) > tol,
                "Apex must lie strictly inside a counterclockwise elevated rim",
            )?;
            let d = minus(b, a);
            require(
                dot(&d, &d) > &tol * &tol,
                "Ridge footprint has a short edge",
            )?;
            let slope = [
                (&drops[i] * &b[1] - &drops[j] * &a[1]) / &det,
                (&drops[j] * &a[0] - &drops[i] * &b[0]) / &det,
            ];
            require(
                dot(&slope, &slope) < int(16384),
                "Ridge support is too close to vertical",
            )?;
            for (k, p) in ring.iter().enumerate() {
                if i != k && j != k {
                    require(
                        orient(a, b, p).is_positive() && dot(&slope, p) < drops[k],
                        "The rim and the supporting roof planes must be strictly convex",
                    )?;
                }
            }
            slopes.push(slope);
        }
        let r2 = ring
            .iter()
            .map(|a| dot(a, a))
            .max()
            .ok_or_else(|| fail("Empty rim"))?;
        Ok(Self {
            spec: s.clone(),
            origin,
            ring,
            slopes,
            drops,
            r2,
        })
    }
    pub fn stock(&self) -> Vec<Chart> {
        edges(&self.ring)
            .enumerate()
            .map(|(i, (a, b))| Chart {
                poly: vec![[int(0), int(0)], a.clone(), b.clone()],
                z: Poly::constant(&q(self.spec.apex[2])).sub(&Poly::linear(&self.slopes[i])),
                support: Some(i),
                active: 0,
            })
            .collect()
    }
    pub fn volume(&self) -> Q {
        let h = q(self.spec.apex[2]) - q(self.spec.base_z_mm);
        edges(&self.ring)
            .enumerate()
            .map(|(i, (a, b))| {
                cross(a, b)
                    * (&h * int(3) - &self.drops[i] - &self.drops[(i + 1) % self.ring.len()])
                    / int(6)
            })
            .sum()
    }
    pub fn design(&self, o: &RidgeFillet) -> Result<Design> {
        let n = self.ring.len();
        let [a, b] = o.transition_mm;
        let tol = self.spec.tolerance_mm;
        require(
            o.radii_mm.len() == n
                && valid(a)
                && valid(b)
                && a > 64. * tol
                && b - a > 64. * tol
                && o.radii_mm.iter().all(|&r| valid(r) && r > 64. * tol),
            "Each ridge needs a positive radius and a clear crown transition interval",
        )?;
        let lo = q(a);
        let hi = q(b);
        let delta = &hi - &lo;
        let beta = if let Some(radius) = o.crown_radius_mm {
            require((tol..=1e12).contains(&radius), "Invalid crown radius")?;
            (int(2) * q(radius)).recip()
        } else {
            &delta / (int(16) * &self.r2)
        };
        // dF/dL = t^3 (10-15t+6t^2 - 140 beta |x|^2 (1-t)^3 / delta).
        // 10-15t+6t² >= 10(1-t)^3 for 0<=t<=1.
        require(
            int(14) * &beta * &self.r2 <= delta,
            "Crown curvature exceeds the nonnegative ridge-correction range",
        )?;
        let mut width = Vec::new();
        for i in 0..n {
            let l = &self.slopes[(i + n - 1) % n];
            let r = &self.slopes[i];
            let m = mul(&plus(l, r), &(int(1) / int(2)));
            let d = minus(l, r);
            let g = int(1) + dot(&m, &m);
            let e = dot(&d, &d) - dot(&d, &m).pow(2) / &g;
            // Nonzero eigenvalue of the shape operator for a graph whose
            // Hessian is 3 dd^T/(4w). Use the full first fundamental form.
            let rate2 = (int(3) * e / int(4)).pow(2) / g;
            let w = real(&rate2)?.sqrt() * o.radii_mm[i];
            require(
                valid(w) && w > 32. * tol,
                "Ridge width below the storage margin",
            )?;
            let w = q(w);
            let radius2 = w.pow(2) / rate2;
            let r = q(o.radii_mm[i]);
            let allowance = q(tol / 8.);
            require(
                (&r - &allowance).pow(2) <= radius2 && radius2 <= (&r + allowance).pow(2),
                "Ridge radius is not representable to the requested tolerance",
            )?;
            width.push(w);
        }
        let maxw = width.iter().max().unwrap();
        let min = self.drops.iter().min().unwrap();
        require(
            &hi + q(tol * 32.) < *min,
            "A ridge does not reach full curvature before its end wall",
        )?;
        // On each adjacent wall restrict m to the exact active interval
        // from the ridge to gap=w (or the next endpoint, whichever is first).
        // The minimum of this affine function occurs at one of the ends.
        let mut clipped_ends = vec![];
        for i in 0..n {
            let prev = (i + n - 1) % n;
            let m = mul(
                &plus(&self.slopes[prev], &self.slopes[i]),
                &(int(1) / int(2)),
            );
            for k in [prev, (i + 1) % n] {
                let endpoint = dot(&m, &self.ring[k]);
                let gap = int(2) * (&self.drops[k] - &endpoint);
                require(gap.is_positive(), "Missing end wall setback")?;
                let t = (&width[i] / gap).min(int(1));
                let last = &self.drops[i] + t * (endpoint - &self.drops[i]);
                if last < hi {
                    require(
                        o.trim_to_walls,
                        "A ridge transition would overrun a side wall",
                    )?;
                    clipped_ends.push(i);
                    break;
                }
            }
        }
        let clearance = q(self.spec.apex[2])
            - q(self.spec.base_z_mm)
            - self.drops.iter().max().unwrap()
            - &beta * &self.r2
            - maxw * int(3) / int(8);
        require(
            clearance > q(tol * 64.),
            "Rounded roof can intersect the base",
        )?;
        Ok(Design {
            lo,
            hi,
            beta,
            width,
            clearance,
            clipped_ends,
        })
    }
    pub fn charts(&self, o: &Design) -> Result<Vec<Chart>> {
        let n = self.ring.len();
        let mut out = Vec::new();
        let top = Poly::constant(&q(self.spec.apex[2]));
        let r2 = Poly::linear(&[int(1), int(0)])
            .series(&[0, 0, 1])
            .plus(&Poly::linear(&[int(0), int(1)]).series(&[0, 0, 1]));
        let crown = r2.scale(&o.beta);
        let inner: Ring = self
            .ring
            .iter()
            .zip(&self.drops)
            .map(|(p, z)| mul(p, &(&o.lo / z)))
            .collect();
        let c = (&o.lo + &o.hi) / int(2);
        out.push(Chart {
            poly: inner.clone(),
            z: top.clone().sub(&Poly::constant(&c)).sub(&crown),
            support: None,
            active: 0,
        });
        for i in 0..n {
            let j = (i + 1) % n;
            let axis = &self.slopes[i];
            let l = Poly::linear(axis);
            let sector = vec![
                inner[i].clone(),
                self.ring[i].clone(),
                self.ring[j].clone(),
                inner[j].clone(),
            ];
            let sides = [(i, (i + n - 1) % n), (j, j)];
            let gaps = sides.map(|(_, k)| minus(axis, &self.slopes[k]));
            // Two corrections may coexist in the sector interior. On the
            // opposite ridge the gap scales linearly with L. At the first
            // station m = L - gap/2 > lo the unwanted correction must be
            // zero through order two. Test at gap=w, its last possible
            // station. This also handles a nonpositive m on the opposite ray.
            for k in 0..2 {
                let w = &o.width[sides[k].0];
                let gap = dot(&gaps[k], &inner[sides[1 - k].0]);
                let twice = &o.lo * int(2);
                require(
                    gap * (&twice + w) >= &twice * w,
                    "A ridge correction crosses a neighbouring centreline",
                )?;
            }
            let regions = split(&sector, axis, &o.hi);
            for (outer, region) in regions.iter().enumerate() {
                if region.is_empty() {
                    continue;
                }
                let field = if outer == 1 {
                    l.clone()
                } else {
                    o.field(&l, &crown)
                };
                let height = top.clone().sub(&field);
                let mut slice = vec![Chart {
                    poly: region.clone(),
                    z: height,
                    support: (outer == 1).then_some(i),
                    active: 0,
                }];
                for k in 0..2 {
                    let (arm, other) = sides[k];
                    let m = mul(&plus(axis, &self.slopes[other]), &(int(1) / int(2)));
                    slice = o.overlay(slice, arm, &gaps[k], &m, &crown);
                }
                out.extend(slice);
            }
        }
        conform(&mut out)?;
        require(
            out.iter().map(|c| area2(&c.poly)).sum::<Q>() == area2(&self.ring),
            "Incomplete ridge footprint",
        )?;
        Ok(out)
    }
}
impl Design {
    fn overlay(
        &self,
        slice: Vec<Chart>,
        arm: usize,
        gap: &Point,
        m: &Point,
        crown: &Poly,
    ) -> Vec<Chart> {
        let w = &self.width[arm];
        let profile = Poly::linear(gap)
            .scale(&w.recip())
            .series(&[3, -8, 6, 0, -1])
            .scale(&(w / int(16)));
        let mut ramp_profile = None;
        let mut out = Vec::new();
        for cell in slice {
            let [band, rest] = split(&cell.poly, gap, w);
            let [early, active] = split(&band, m, &self.lo);
            if active.is_empty() {
                out.push(cell);
                continue;
            }
            for poly in [rest, early] {
                if !poly.is_empty() {
                    out.push(Chart {
                        poly,
                        z: cell.z.clone(),
                        support: cell.support,
                        active: cell.active,
                    });
                }
            }
            let [ramp, full] = split(&active, m, &self.hi);
            let active = cell.active | (1 << arm);
            if !ramp.is_empty() {
                let delta = ramp_profile
                    .get_or_insert_with(|| profile.times(&self.partial(&Poly::linear(m), crown)));
                out.push(Chart {
                    poly: ramp,
                    z: cell.z.clone().sub(delta),
                    support: None,
                    active,
                });
            }
            if !full.is_empty() {
                out.push(Chart {
                    poly: full,
                    z: cell.z.sub(&profile),
                    support: None,
                    active,
                });
            }
        }
        out
    }
    fn station(&self, x: &Poly) -> Poly {
        x.clone()
            .sub(&Poly::constant(&self.lo))
            .scale(&(&self.hi - &self.lo).recip())
    }
    // S5(t)=10t³-15t⁴+6t⁵. F = C + delta integral S5 + crown (1-S7).
    // Value and three derivatives agree at both ends. F >= L and 0<=F'<=1.
    fn field(&self, l: &Poly, crown: &Poly) -> Poly {
        let t = self.station(l);
        t.series(&[0, 0, 0, 0, 5, -6, 2])
            .scale(&((&self.hi - &self.lo) / int(2)))
            .plus(&Poly::constant(&((&self.hi + &self.lo) / int(2))))
            .plus(&crown.times(&t.series(&[1, 0, 0, 0, -35, 84, -70, 20])))
    }
    // Across a ridge the two sector expressions differ by
    // F(m+s/2)-F(m-s/2)-s F'(m) = O(s^3), hence identical second jets.
    // The nonnegative profile w(1-s/w)^3(3+s/w)/16 vanishes through
    // second order at the unchanged planar support.
    fn partial(&self, m: &Poly, crown: &Poly) -> Poly {
        let t = self.station(m);
        t.series(&[0, 0, 0, 10, -15, 6]).sub(
            &crown
                .times(&t.series(&[0, 0, 0, 140, -420, 420, -140]))
                .scale(&(&self.hi - &self.lo).recip()),
        )
    }
}

fn split(poly: &Ring, axis: &Point, bound: &Q) -> [Ring; 2] {
    let mut halves = [vec![], vec![]];
    for (a, b) in edges(poly) {
        let x = dot(a, axis) - bound;
        let y = dot(b, axis) - bound;
        if !x.is_positive() {
            halves[0].push(a.clone())
        }
        if !x.is_negative() {
            halves[1].push(a.clone())
        }
        if x.is_positive() && y.is_negative() || x.is_negative() && y.is_positive() {
            let intersection = plus(a, &mul(&minus(b, a), &(&x / (&x - y))));
            halves[0].push(intersection.clone());
            halves[1].push(intersection);
        }
    }
    halves.map(|v| {
        if v.len() >= 3 && area2(&v).is_positive() {
            v
        } else {
            vec![]
        }
    })
}

fn conform(charts: &mut [Chart]) -> Result<()> {
    let nodes: BTreeSet<_> = charts.iter().flat_map(|c| c.poly.iter().cloned()).collect();
    require(nodes.len() <= 512, "Ridge arrangement budget exceeded")?;
    for cell in charts {
        let mut p = vec![];
        for (a, b) in edges(&cell.poly) {
            let inside =
                |i: usize, x: &Point| (&a[i]).min(&b[i]) <= &x[i] && &x[i] <= (&a[i]).max(&b[i]);
            let mut chain: Vec<_> = nodes
                .iter()
                .filter(|x| *x != b && inside(0, x) && inside(1, x) && orient(a, b, x).is_zero())
                .cloned()
                .collect();
            if a > b {
                chain.reverse()
            }
            p.extend(chain);
        }
        require(
            area2(&p) == area2(&cell.poly),
            "Inconsistent ridge junction",
        )?;
        cell.poly = p;
    }
    Ok(())
}
