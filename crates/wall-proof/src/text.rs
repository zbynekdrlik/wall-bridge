//! Words painted by the processor into a picture with transparency.

use lettering::{Area, Atlas, Fonts, Setting, lay, shape};
use std::path::Path;

/// White letters, as large as the picture has room for: four numbers a point, multiplied.
pub fn paint(text: &str, font: &Path, [width, height]: [u32; 2]) -> Result<Vec<u8>, String> {
    let named = |why: String| format!("{}: {why}", font.display());
    let file = std::fs::read(font).map_err(|e| named(e.to_string()))?;
    let fonts = Fonts::new(file).ok_or_else(|| named("this is no font".into()))?;
    let face = fonts.fallback();
    let words = text.split_whitespace().map(String::from).collect();
    let lines = shape(&face, &[words]);
    let glyphs = lines.iter().flatten().flat_map(|word| &word.glyphs);
    let keys = glyphs.map(|glyph| (0, glyph.glyph)).collect();
    let atlas = Atlas::new(std::slice::from_ref(&face), keys).map_err(|e| e.to_string())?;
    let size = [width, height].map(|side| side as f32);
    let area = Area {
        centre: size.map(|side| side / 2.0),
        size: size.map(|side| side * 0.9),
        capital: size[1] * 0.25,
    };
    let laid = lay(&lines, &face, 0, &atlas, &area, &Setting::default());

    let mut covered = vec![0.0_f32; (width * height) as usize];
    for glyph in &laid.glyphs {
        let spot = &glyph.spot;
        // `lay` counts upwards, a picture from its top.
        let centre = [glyph.centre[0], size[1] - glyph.centre[1]];
        let corner = [0, 1].map(|i| centre[i] - spot.size[i] * laid.unit / 2.0);
        let from = [
            spot.uv[0] * atlas.width as f32,
            spot.uv[1] * atlas.height as f32,
        ];
        let from = [0, 1].map(|i| from[i] - spot.size[i] / 2.0);
        for y in corner[1].max(0.0) as u32..height {
            for x in corner[0].max(0.0) as u32..width {
                // In the field, from its corner.
                let at = [(x, 0), (y, 1)].map(|(n, i)| (n as f32 + 0.5 - corner[i]) / laid.unit);
                if at[0] >= spot.size[0] || at[1] >= spot.size[1] {
                    break;
                }
                let far = distance(&atlas, [from[0] + at[0], from[1] + at[1]]) * laid.unit;
                let point = &mut covered[(y * width + x) as usize];
                *point = point.max((far + 0.5).clamp(0.0, 1.0));
            }
        }
    }
    Ok(covered
        .iter()
        .flat_map(|share| [(share * 255.0).round() as u8; 4])
        .collect())
}

/// Between the four points around it.
fn distance(atlas: &Atlas, [x, y]: [f32; 2]) -> f32 {
    let from = [x - 0.5, y - 0.5];
    let part = from.map(|n| n - n.floor());
    let at = |right: usize, down: usize| {
        let column = (from[0].max(0.0) as usize + right).min(atlas.width - 1);
        let row = (from[1].max(0.0) as usize + down).min(atlas.height - 1);
        f32::from(atlas.distance[row * atlas.width + column])
    };
    let mix = |a: f32, b: f32, part: f32| a + (b - a) * part;
    let [above, below] = [0, 1].map(|down| mix(at(0, down), at(1, down), part[0]));
    mix(above, below, part[1])
}
