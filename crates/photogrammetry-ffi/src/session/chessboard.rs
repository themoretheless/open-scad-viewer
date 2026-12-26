//! Calibration from the session's photos of a printed chessboard.
use super::*;
use photogrammetry_core::calibration::{
    ChessboardPattern, calibrate_chessboard, detect_chessboard,
};

/// The lens in pixels of the added photos, and which of them show the board.
pub fn chessboard_host(columns: usize, rows: usize) -> Result<Value> {
    PHOTO.with(|session| chessboard(&session.borrow().images, columns, rows))
}

fn chessboard(images: &[Image], columns: usize, rows: usize) -> Result<Value> {
    if !(3..=32).contains(&columns) || !(3..=32).contains(&rows) {
        return Err(input("A chessboard needs 3 to 32 inner corners each way"));
    }
    let first = images
        .first()
        .ok_or_else(|| input("Add photos of the chessboard first"))?;
    let (width, height) = (first.width, first.height);
    if images.iter().any(|i| (i.width, i.height) != (width, height)) {
        return Err(input("Photos of the chessboard must have one size"));
    }
    // The size of a square changes the distances only, not the lens.
    let pattern = ChessboardPattern {
        columns,
        rows,
        square: 1.,
    };
    let found: Vec<_> = images
        .iter()
        .map(|image| detect_chessboard(image, &pattern))
        .collect();
    let views: Vec<_> = found.iter().flatten().cloned().collect();
    if views.len() < 3 {
        return Err(input(format!(
            "The whole {columns} by {rows} chessboard is visible in {} of {} photos; at least 3 are needed",
            views.len(),
            images.len()
        )));
    }
    let result = calibrate_chessboard(&pattern, &views, width, height, &Default::default())?;
    let lens = &result.calibration;
    let mut errors = result.view_rms.iter();
    let photos: Vec<_> = found
        .iter()
        .map(|corners| corners.as_ref().and_then(|_| errors.next()))
        .collect();
    Ok(json!({
        "width": width,
        "height": height,
        "fx": lens.fx, "fy": lens.fy, "cx": lens.cx, "cy": lens.cy,
        "k1": lens.k1, "k2": lens.k2, "k3": lens.k3, "p1": lens.p1, "p2": lens.p2,
        "rms": result.rms,
        "photoRms": photos,
    }))
}
