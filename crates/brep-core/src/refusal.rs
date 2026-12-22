//! Which edges and faces of the input a refusal is about.
//!
//! The shared error carries a code and a text only. A refusal that knows its
//! subshapes notes them here; the host reads them back for that same error and
//! can mark the edge instead of the whole selection.
use crate::Error;
use std::cell::RefCell;

/// Indices into `Model::edges` and `Model::faces` of the refused input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subshapes {
    pub edges: Vec<usize>,
    pub faces: Vec<usize>,
}

thread_local! {
    static LAST: RefCell<Option<(&'static str, String, Subshapes)>> = const { RefCell::new(None) };
}

fn note(error: Error, subshapes: Subshapes) -> Error {
    LAST.with(|last| {
        *last.borrow_mut() = Some((error.code, error.message.clone(), subshapes));
    });
    error
}

pub(crate) fn at_edges(error: Error, edges: impl Into<Vec<usize>>) -> Error {
    note(
        error,
        Subshapes {
            edges: edges.into(),
            faces: Vec::new(),
        },
    )
}

pub(crate) fn at_faces(error: Error, faces: impl Into<Vec<usize>>) -> Error {
    note(
        error,
        Subshapes {
            edges: Vec::new(),
            faces: faces.into(),
        },
    )
}

/// Restate the edges of this error, if it named any, in the caller's numbering.
/// Edges the caller does not know are left out.
pub fn renumber_edges(error: Error, number: impl Fn(usize) -> Option<usize>) -> Error {
    match take_subshapes(&error) {
        Some(mut subshapes) => {
            subshapes.edges = subshapes.edges.into_iter().filter_map(number).collect();
            note(error, subshapes)
        }
        None => error,
    }
}

/// Take the note of exactly this error. A caller that replaced the code or the
/// text also changed what the refusal is about, so nothing is returned then.
pub fn take_subshapes(error: &Error) -> Option<Subshapes> {
    LAST.with(|last| last.borrow_mut().take())
        .filter(|(code, message, _)| *code == error.code && *message == error.message)
        .map(|(_, _, subshapes)| subshapes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_belongs_to_one_error_and_is_read_once() {
        let error = at_edges(Error::new("BREP_INVALID_SELECTION", "edge 3"), [3]);
        assert_eq!(take_subshapes(&error).unwrap().edges, [3]);
        assert_eq!(take_subshapes(&error), None);
        let error = at_faces(Error::new("BREP_INVALID_SELECTION", "face 2"), [2]);
        let wrapped = Error::new(error.code, format!("wrapped: {}", error.message));
        assert_eq!(take_subshapes(&wrapped), None);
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
        assert_eq!(take_subshapes(&error).unwrap().edges, [long]);
        let error = crate::chamfer_edges(&plate, &[long], 3.).unwrap_err();
        let renumbered = renumber_edges(error, |edge| (edge == long).then_some(7));
        assert_eq!(take_subshapes(&renumbered).unwrap().edges, [7]);
        assert!(crate::chamfer_edges(&plate, &[along(2)], 3.).is_ok());
    }
}
