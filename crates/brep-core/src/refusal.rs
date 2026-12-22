//! Which edges of the input a refusal is about.
//!
//! The shared error carries a code and a text only. A refusal that knows its
//! edges notes them here; the host reads them back for that same error and
//! can mark the edge instead of the whole selection.
use crate::Error;
use std::cell::RefCell;

type Note = (&'static str, String, Vec<usize>);

thread_local! {
    static LAST: RefCell<Option<Note>> = const { RefCell::new(None) };
}

/// Note that `error` is about these edges, indices into `Model::edges`.
pub(crate) fn at_edges(error: Error, edges: impl Into<Vec<usize>>) -> Error {
    LAST.with(|last| {
        *last.borrow_mut() = Some((error.code, error.message.clone(), edges.into()));
    });
    error
}

/// Restate the edges of this error, if it named any, in the caller's numbering.
/// Edges the caller does not know are left out.
pub fn renumber_edges(error: Error, number: impl Fn(usize) -> Option<usize>) -> Error {
    let edges = take_edges(&error);
    restate(error, edges, number)
}

/// `restated` replaces the code and the text of `cause` and is about the same
/// edges, given here in the numbering of the operation that restates it.
pub(crate) fn restate_edges(
    cause: &Error,
    restated: Error,
    number: impl Fn(usize) -> Option<usize>,
) -> Error {
    restate(restated, take_edges(cause), number)
}

fn restate(
    error: Error,
    edges: Option<Vec<usize>>,
    number: impl Fn(usize) -> Option<usize>,
) -> Error {
    match edges {
        Some(edges) => {
            let edges: Vec<_> = edges.into_iter().filter_map(number).collect();
            at_edges(error, edges)
        }
        None => error,
    }
}

/// Take the note of exactly this error. A caller that replaced the code or the
/// text also changed what the refusal is about, so nothing is returned then.
pub fn take_edges(error: &Error) -> Option<Vec<usize>> {
    LAST.with(|last| last.borrow_mut().take())
        .filter(|(code, message, _)| *code == error.code && *message == error.message)
        .map(|(_, _, edges)| edges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_belongs_to_one_error_and_is_read_once() {
        let error = at_edges(Error::new("BREP_INVALID_SELECTION", "edge 3"), [3]);
        assert_eq!(take_edges(&error).unwrap(), [3]);
        assert_eq!(take_edges(&error), None);
        let error = at_edges(Error::new("BREP_INVALID_SELECTION", "edge 2"), [2]);
        let wrapped = Error::new(error.code, format!("wrapped: {}", error.message));
        assert_eq!(take_edges(&wrapped), None);
    }

    #[test]
    fn a_chamfer_names_only_the_edges_it_is_too_large_for() {
        // A 2 mm thin plate: the vertical edge leaves room for 3 mm along the
        // plate, the long edge of the thin side does not.
        let plate = crate::cuboid([0.; 3], [20., 30., 2.]).unwrap();
        let along = |axis: usize| {
            (0..plate.edges.len())
                .find(|&edge| {
                    let [a, b] = plate.edges[edge].vertices.map(|v| plate.vertices[v].point);
                    a[axis] != b[axis]
                })
                .unwrap()
        };
        let long = along(0);
        let error = crate::chamfer_edges(&plate, &[long], 3.).unwrap_err();
        assert_eq!(take_edges(&error).unwrap(), [long]);
        let error = crate::chamfer_edges(&plate, &[long], 3.).unwrap_err();
        let renumbered = renumber_edges(error, |edge| (edge == long).then_some(7));
        assert_eq!(take_edges(&renumbered).unwrap(), [7]);
        assert!(crate::chamfer_edges(&plate, &[along(2)], 3.).is_ok());
    }

    #[test]
    fn exact_features_keep_the_edges_of_the_step_that_refused() {
        // The four corners of a 20 x 30 prism; 12 mm needs 24 mm on the short side.
        let prism = crate::cuboid([0.; 3], [20., 30., 40.]).unwrap();
        let corners: Vec<_> = (0..prism.edges.len())
            .filter(|&edge| {
                let [a, b] = prism.edges[edge].vertices.map(|v| prism.vertices[v].point);
                a[2] != b[2]
            })
            .collect();
        assert_eq!(corners.len(), 4);
        let refused = |edges: &[usize], radius: f64| {
            let error = crate::exact_simple_prism_fillet(&prism, edges, radius).unwrap_err();
            assert_eq!(error.code, "BREP_EXACT_FILLET_REFUSED", "{error:?}");
            let mut edges = take_edges(&error).expect("edges of the refusal");
            edges.sort_unstable();
            edges
        };
        assert_eq!(refused(&corners, 12.), corners);
        assert_eq!(refused(&corners[..1], 21.), corners[..1]);
        let error = crate::exact_convex_chamfer(&prism, &corners[..1], 25.).unwrap_err();
        assert_eq!(error.code, "BREP_EXACT_CHAMFER_REFUSED");
        assert_eq!(take_edges(&error).unwrap(), corners[..1]);
    }
}
