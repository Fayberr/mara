//! Turns normalized variation coordinates back into axis values, which is what DirectWrite
//! takes: the inverse of the `avar` mapping, then of the `fvar` normalization.

use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider, Tag};

/// One `(tag, value)` pair per axis of the font, in axis order. Axes beyond `coords` are at
/// their default.
pub(super) fn design_values(face: &FontRef<'_>, coords: &[i16]) -> Vec<(Tag, f32)> {
    let avar = face.avar().ok();
    face.axes()
        .iter()
        .enumerate()
        .map(|(i, axis)| {
            let mut n = f32::from(coords.get(i).copied().unwrap_or(0)) / 16384.0;
            let map = avar
                .as_ref()
                .and_then(|a| a.axis_segment_maps().iter().nth(i))
                .and_then(Result::ok);
            if let Some(map) = map {
                let points: Vec<(f32, f32)> = map
                    .axis_value_maps()
                    .iter()
                    .map(|m| (m.from_coordinate().to_f32(), m.to_coordinate().to_f32()))
                    .collect();
                n = invert(&points, n);
            }
            let reach = if n < 0.0 {
                axis.default_value() - axis.min_value()
            } else {
                axis.max_value() - axis.default_value()
            };
            (axis.tag(), axis.default_value() + n * reach)
        })
        .collect()
}

/// Finds the input of a rising piecewise linear map that gives `output`.
fn invert(points: &[(f32, f32)], output: f32) -> f32 {
    points
        .windows(2)
        .find(|pair| output <= pair[1].1 && pair[1].1 > pair[0].1)
        .map_or(output, |pair| {
            let [(x0, y0), (x1, y1)] = [pair[0], pair[1]];
            x0 + (output - y0).max(0.0) * (x1 - x0) / (y1 - y0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_survive_normalizing_and_back() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/test-fonts/InterVariable.ttf"
        );
        let data = std::fs::read(path).expect("test font");
        let face = FontRef::new(&data).expect("valid font");
        for weight in [100.0, 250.0, 400.0, 550.0, 700.0, 900.0] {
            let location = face.axes().location([("wght", weight)]);
            let coords: Vec<i16> = location.coords().iter().map(|c| c.to_bits()).collect();
            let values = design_values(&face, &coords);
            let wght = values.iter().find(|(tag, _)| *tag == Tag::new(b"wght"));
            let back = wght.expect("weight axis").1;
            assert!((back - weight).abs() < 0.5, "{weight} became {back}");
        }
    }
}
