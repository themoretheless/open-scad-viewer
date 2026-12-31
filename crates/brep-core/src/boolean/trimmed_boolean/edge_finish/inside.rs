//! The piece in the angle between two finished edges that turn around a corner of the
//! face between them: both new faces go on there until they meet.
use super::*;

impl Tool<'_> {
    /// The piece at a vertex where two runs end at walls of each other.
    pub(super) fn turned_corner(
        &self,
        runs: &[Run],
        cuts: &[Cut],
        vertex: usize,
    ) -> Result<Option<(Model, bool)>> {
        let here: Vec<(usize, usize)> = (0..runs.len())
            .flat_map(|i| [(i, 0), (i, 1)])
            .filter(|&(i, k)| !runs[i].closed && runs[i].tips[k] == vertex)
            .collect();
        let [a, b] = here[..] else {
            return Ok(None);
        };
        let inner = runs[a.0].corner.inner;
        if a.0 == b.0 || runs[b.0].corner.inner != inner {
            return Ok(None);
        }
        for ((i, k), (j, _)) in [(a, b), (b, a)] {
            let ends = self.ends(&runs[i], k)?;
            let [end] = &ends[..] else {
                return Ok(None);
            };
            if (end.turn < 0.) == inner || !runs[j].faces.contains(&end.face) {
                return Ok(None);
            }
        }
        let ways = [a, b].map(|(i, k)| Self::ahead(&runs[i], k));
        let sine = norm(cross(ways[0], ways[1]));
        if sine < super::ends::SLOPE {
            return Err(refused("The edges meet at too flat an angle"));
        }
        let size = [a, b].map(|(i, _)| runs[i].corner.size(&cuts[i]));
        let far = 3. * size[0].max(size[1]) / sine;
        let long = |(i, k): (usize, usize)| -> Result<Model> {
            let (run, cut) = (&runs[i], &cuts[i]);
            let far = far * run.per(cut);
            if run.frame.turned && far > 1.5 {
                return Err(refused("The size is too large for the bend of the edge"));
            }
            let s = if k == 0 { 0. } else { run.extent };
            Self::solid(run, &outline(&run.corner, cut)?, s - far, s + far)
        };
        let mut piece = boolean_by_faces(&long(a)?, &long(b)?, "intersection")?;
        piece.tolerance_mm = piece.tolerance_mm.max(self.model.tolerance_mm);
        // The new faces start from the face between the edges.
        for &face in runs[a.0].faces.intersection(&runs[b.0].faces) {
            let site = self.site(face)?;
            for p in piece.vertices.iter().map(|v| v.point) {
                let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p)?)?;
                if dist(site.carrier.point(uv)?, p) <= self.near && site.holds(uv)? == Some(false) {
                    return Err(too_far());
                }
            }
        }
        Ok(Some((piece, inner)))
    }
}
