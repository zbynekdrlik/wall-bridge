//! Panels that are no whole rectangle: black over what of them has no lights.

/// So many lines are looked at in each row of points. Across it is exact.
const LINES: usize = 4;

/// The points of a picture that is black beside the outlines and clear in them, each multiplied. An
/// outline within another one is a hole. The outlines are in parts of the whole, from 0 to 1.
pub fn dark(outlines: &[Vec<[f32; 2]>], [width, height]: [u32; 2]) -> Vec<u8> {
    let [columns, rows] = [width, height].map(|side| side as usize);
    let mut rgba = Vec::with_capacity(columns * rows * 4);
    for row in 0..rows {
        let mut lit = vec![0.0; columns];
        for line in 0..LINES {
            let y = (row as f32 + (line as f32 + 0.5) / LINES as f32) / height as f32;
            for [from, to] in across(outlines, y) {
                light(&mut lit, [from, to].map(|x| x * width as f32));
            }
        }
        let share = |lit: f32| (1.0 - lit / LINES as f32).clamp(0.0, 1.0);
        rgba.extend(
            (lit.into_iter()).flat_map(|lit| [0, 0, 0, (share(lit) * 255.0).round() as u8]),
        );
    }
    rgba
}

/// From where to where a line at this height is inside.
fn across(outlines: &[Vec<[f32; 2]>], y: f32) -> Vec<[f32; 2]> {
    let mut edges: Vec<f32> = Vec::new();
    for outline in outlines {
        let next = outline.iter().cycle().skip(1);
        for (one, other) in outline.iter().zip(next) {
            if (one[1] <= y) != (other[1] <= y) {
                let part = (y - one[1]) / (other[1] - one[1]);
                edges.push(one[0] + (other[0] - one[0]) * part);
            }
        }
    }
    edges.sort_by(f32::total_cmp);
    let pairs = edges.as_chunks::<2>().0.iter();
    pairs.copied().collect()
}

/// Adds to each point how much of it lies between the two.
fn light(lit: &mut [f32], [from, to]: [f32; 2]) {
    let last = (to.ceil() as usize).min(lit.len());
    for (x, lit) in lit.iter_mut().enumerate().take(last).skip(from as usize) {
        let x = x as f32;
        *lit += (to.min(x + 1.0) - from.max(x)).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How dark each point is, from 0 to 255.
    fn points(outlines: &[Vec<[f32; 2]>], size: [u32; 2]) -> Vec<u8> {
        let rgba = dark(outlines, size);
        assert_eq!(rgba.len(), (size[0] * size[1] * 4) as usize);
        let points = rgba.as_chunks::<4>().0.iter();
        points
            .inspect(|point| assert_eq!(point[..3], [0; 3]))
            .map(|point| point[3])
            .collect()
    }

    fn whole() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
    }

    #[test]
    fn a_line_goes_in_and_out_where_it_meets_the_edges() {
        // A triangle that points to the right, and none of its corners is at an end of the whole.
        let triangle = vec![[0.25, 0.25], [0.75, 0.5], [0.25, 0.75]];
        let across = |y: f32| across(std::slice::from_ref(&triangle), y);
        for (y, wanted) in [
            (0.375, [0.25, 0.5]),
            (0.5, [0.25, 0.75]),
            (0.6875, [0.25, 0.375]),
        ] {
            assert_eq!(across(y), [wanted], "{y}");
        }
        assert!(across(0.125).is_empty() && across(0.875).is_empty());
    }

    #[test]
    fn what_has_lights_is_clear_and_the_rest_is_black() {
        assert_eq!(points(&[whole()], [3, 2]), [0; 6]);
        // Without its lower corners.
        let cut = [
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 0.5],
            [0.75, 0.5],
            [0.75, 1.0],
            [0.25, 1.0],
        ];
        let cut = [&cut[..], &[[0.25, 0.5], [0.0, 0.5]]].concat();
        assert_eq!(points(&[cut], [4, 2]), [0, 0, 0, 0, 255, 0, 0, 255]);
    }

    #[test]
    fn an_outline_in_another_one_is_a_hole() {
        let hole = vec![[0.25, 0.0], [0.5, 0.0], [0.5, 1.0], [0.25, 1.0]];
        assert_eq!(points(&[whole(), hole], [4, 1]), [0, 255, 0, 0]);
    }

    #[test]
    fn an_edge_that_goes_through_a_point_covers_a_part_of_it() {
        let most = vec![[0.0, 0.0], [0.625, 0.0], [0.625, 1.0], [0.0, 1.0]];
        assert_eq!(points(&[most], [4, 1]), [0, 0, 128, 255]);
        let upper = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.25], [0.0, 0.25]];
        assert_eq!(points(&[upper], [1, 1]), [191]);
        let triangle = vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let found = points(&[triangle], [2, 2]);
        assert!(found[1] == 255 && found[2] == 0, "{found:?}");
        assert!((found[0] as i32 - 128).abs() < 2 && (found[3] as i32 - 128).abs() < 2);
    }
}
