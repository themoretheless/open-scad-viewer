use super::*;

fn transpose(net: &[Poly]) -> Vec<Poly> {
    (0..net[0].len())
        .map(|j| net.iter().map(|r| r[j].clone()).collect())
        .collect()
}

fn split(mut p: Poly) -> [Poly; 2] {
    let two = int(2);
    debug_assert!(!p.is_empty(), "partitioning expects a non-empty row");
    let mut left = vec![p[0].clone()];
    let mut right = vec![p[p.len() - 1].clone()];
    for n in (1..p.len()).rev() {
        for i in 0..n {
            p[i] = (&p[i] + &p[i + 1]) / &two;
        }
        left.push(p[0].clone());
        right.push(p[n - 1].clone());
    }
    right.reverse();
    [left, right]
}

fn split_v(net: Vec<Poly>) -> [Vec<Poly>; 2] {
    let (l, r) = net
        .into_iter()
        .map(|row| {
            let [l, r] = split(row);
            (l, r)
        })
        .unzip();
    [l, r]
}

fn bisect([lo, hi]: [Q; 2]) -> [[Q; 2]; 2] {
    let mid = (&lo + &hi) / int(2);
    [[lo, mid.clone()], [mid, hi]]
}

impl Panel {
    fn split(self, into: &mut Vec<Panel>) {
        let [u, v] = self.rect.map(bisect);
        for (a, v_net) in v.into_iter().zip(split_v(self.net)) {
            for (b, child) in u.iter().zip(split_v(transpose(&v_net))) {
                into.push(Panel {
                    net: transpose(&child),
                    rect: [b.clone(), a.clone()],
                });
            }
        }
    }

    fn excluded(&self) -> bool {
        self.net.iter().flatten().all(Signed::is_positive)
            || self.net.iter().flatten().all(Signed::is_negative)
    }

    fn direction(&self) -> Option<(usize, Q)> {
        let mut choice: Option<(usize, Q)> = None;
        for axis in [1, 0] {
            let delta = |a: &Q, b: &Q| b - a;
            let slopes: Vec<_> = if axis == 1 {
                self.net
                    .iter()
                    .flat_map(|r| r.windows(2).map(|s| delta(&s[0], &s[1])))
                    .collect()
            } else {
                self.net
                    .windows(2)
                    .flat_map(|s| s[0].iter().zip(&s[1]).map(|(a, b)| delta(a, b)))
                    .collect()
            };
            let min = slopes.iter().min()?;
            let max = slopes.iter().max()?;
            let limit = if min.is_positive() {
                min
            } else if max.is_negative() {
                max
            } else {
                continue;
            };
            let degree = if axis == 1 {
                self.net[0].len() - 1
            } else {
                self.net.len() - 1
            };
            let d = limit * int(degree);
            if choice.as_ref().is_none_or(|(_, prev)| d.abs() > prev.abs()) {
                choice = Some((axis, d));
            }
        }
        choice
    }

    fn oriented(self, (axis, slope): (usize, Q)) -> Strip {
        let mut net = if axis == 1 {
            self.net
        } else {
            transpose(&self.net)
        };
        if slope.is_negative() {
            for v in net.iter_mut().flatten() {
                *v = -&*v;
            }
        }
        let max_x = net
            .windows(2)
            .flat_map(|r| r[0].iter().zip(&r[1]).map(|(a, b)| (b - a).abs()))
            .max()
            .unwrap_or_else(Q::zero)
            * int(net.len() - 1);
        Strip {
            rect: self.rect,
            axis,
            net,
            max_x,
            min_y: slope.abs(),
        }
    }
}

pub(super) fn refine(mut panels: Vec<Panel>, o: Options, work: &mut Work) -> Option<Vec<Strip>> {
    for depth in 0..=o.max_depth.min(10) {
        panels.retain(|p| !p.excluded());
        let mut directions = Vec::new();
        for p in &panels {
            work.charge(1)?;
            if p.net.iter().flatten().all(Zero::is_zero) {
                return None;
            }
            if let Some(d) = p.direction() {
                directions.push(d);
            } else {
                break;
            }
        }
        if panels.len() == directions.len() {
            return Some(
                panels
                    .into_iter()
                    .zip(directions)
                    .map(|(p, d)| p.oriented(d))
                    .collect(),
            );
        }
        if depth == o.max_depth.min(10) || panels.len() > 1024 {
            return None;
        }
        let mut children = Vec::new();
        for p in panels {
            work.charge(p.net.len() * p.net[0].len())?;
            p.split(&mut children);
        }
        panels = children;
    }
    None
}
