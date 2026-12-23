//! The colors of a Pokémon and the change of the colors of a picture: the part takes the colors of the body.

use gen6_modelport::gltf::{Image, Primitive};

/// A color with parts from 0 to 255.
pub type Color = [f32; 3];

/// The number of groups that the colors of a Pokémon are put in.
const GROUPS: usize = 5;

/// Two colors that are this near are shades of the same color.
const SAME: f32 = 70.0;

/// The part of the surface that a second color covers at least.
const LEAST_PART: f32 = 0.03;

/// The part of a detail (the difference of a pixel to its group) that stays in the new color.
const DETAIL: f32 = 0.6;

fn distance(a: Color, b: Color) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The places of a picture that the triangles of a mesh show: the middle of each triangle and three places near its corners, each with
/// the size of the triangle.
pub fn samples(primitive: &Primitive, image: &Image, mirrored: [bool; 2], out: &mut Vec<(Color, f32)>) {
    const PLACES: &[[f32; 3]] = &[[0.34, 0.33, 0.33], [0.7, 0.15, 0.15], [0.15, 0.7, 0.15], [0.15, 0.15, 0.7]];
    for triangle in primitive.indices.chunks_exact(3) {
        let corner = |k: usize| primitive.positions[triangle[k] as usize];
        let (a, b, c) = (corner(0), corner(1), corner(2));
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let area = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
        for weights in PLACES {
            let mut at = [0.0f32; 2];
            for (k, weight) in weights.iter().enumerate() {
                let uv = primitive.uvs.get(triangle[k] as usize).copied().unwrap_or_default();
                at = [at[0] + weight * uv[0], at[1] + weight * uv[1]];
            }
            let place = |value: f32, mirror: bool, size: usize| {
                let turned = if mirror { 1.0 - ((value.rem_euclid(2.0)) - 1.0).abs() } else { value.rem_euclid(1.0) };
                ((turned * size as f32) as usize).min(size.saturating_sub(1))
            };
            let pixel = 4 * (place(at[1], mirrored[1], image.height) * image.width + place(at[0], mirrored[0], image.width));
            if let Some(p) = image.rgba.get(pixel..pixel + 4) {
                if p[3] > 127 {
                    out.push(([f32::from(p[0]), f32::from(p[1]), f32::from(p[2])], area));
                }
            }
        }
    }
}

/// The groups of colors (k-means) with the part of the surface that each one covers, the biggest first.
fn groups(samples: &[(Color, f32)]) -> Vec<(Color, f32)> {
    if samples.is_empty() {
        return Vec::new();
    }
    // The first centres are far from each other, so a small but different color has its own group.
    let mut centres = vec![samples[0].0];
    while centres.len() < GROUPS {
        let far = samples
            .iter()
            .map(|&(color, _)| (color, centres.iter().map(|&c| distance(color, c)).fold(f32::MAX, f32::min)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((color, d)) if d > 1.0 => centres.push(color),
            _ => break,
        }
    }
    let mut weights = vec![0.0; centres.len()];
    for _ in 0..12 {
        let mut sums = vec![[0.0f32; 3]; centres.len()];
        weights = vec![0.0; centres.len()];
        for &(color, area) in samples {
            let near = (0..centres.len()).min_by(|&a, &b| distance(color, centres[a]).total_cmp(&distance(color, centres[b]))).unwrap_or(0);
            weights[near] += area;
            for k in 0..3 {
                sums[near][k] += color[k] * area;
            }
        }
        for (place, centre) in centres.iter_mut().enumerate() {
            if weights[place] > 0.0 {
                *centre = sums[place].map(|s| s / weights[place]);
            }
        }
    }
    let total: f32 = weights.iter().sum::<f32>().max(f32::MIN_POSITIVE);
    let mut found: Vec<(Color, f32)> = centres.into_iter().zip(weights.into_iter().map(|w| w / total)).filter(|(_, part)| *part > 0.0).collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found
}

/// The main color of a Pokémon and its second color: the one that is the most unlike the main one among those that cover enough.
pub fn main_and_accent(samples: &[(Color, f32)]) -> (Color, Color) {
    let groups = groups(samples);
    let Some(&(main, _)) = groups.first() else { return ([128.0; 3], [128.0; 3]) };
    let accent = groups
        .iter()
        .skip(1)
        .filter(|(color, part)| *part >= LEAST_PART && distance(*color, main) > SAME)
        .max_by(|a, b| (distance(a.0, main) * a.1.sqrt()).total_cmp(&(distance(b.0, main) * b.1.sqrt())))
        .map_or(main, |g| g.0);
    (main, accent)
}

/// What each color of the part becomes: its shades of the main color take the main color of the body, the others the second one.
pub fn table(part: &[(Color, f32)], body: (Color, Color)) -> Vec<(Color, Color)> {
    let groups = groups(part);
    let Some(&(main, _)) = groups.first() else { return Vec::new() };
    let other = groups.iter().skip(1).find(|(color, _)| distance(*color, main) > SAME).map_or(main, |g| g.0);
    groups
        .iter()
        .map(|&(color, _)| {
            let (from, to) = if distance(color, main) <= SAME { (main, body.0) } else { (other, body.1) };
            (color, [0, 1, 2].map(|k| (to[k] + (color[k] - from[k]) * 0.3).clamp(0.0, 255.0)))
        })
        .collect()
}

/// A picture in the new colors: each pixel goes where the colors of the table near it go, and keeps a part of its own detail.
pub fn recolour(image: &Image, table: &[(Color, Color)], name: &str) -> Image {
    let mut out = Image { name: name.to_string(), width: image.width, height: image.height, rgba: image.rgba.clone() };
    if table.is_empty() {
        return out;
    }
    for pixel in out.rgba.chunks_exact_mut(4) {
        let color = [f32::from(pixel[0]), f32::from(pixel[1]), f32::from(pixel[2])];
        let (mut from, mut to, mut total) = ([0.0f32; 3], [0.0f32; 3], 0.0f32);
        for &(source, target) in table {
            // The nearest color of the table takes nearly all of the weight.
            let near = 1.0 / (distance(color, source).powi(2) + 30.0).powi(4) * 1e18;
            for k in 0..3 {
                from[k] += source[k] * near;
                to[k] += target[k] * near;
            }
            total += near;
        }
        for k in 0..3 {
            pixel[k] = (to[k] / total + (color[k] - from[k] / total) * DETAIL).clamp(0.0, 255.0).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Color = [60.0, 70.0, 80.0];
    const GOLD: Color = [240.0, 200.0, 60.0];
    const CREAM: Color = [240.0, 225.0, 130.0];
    const ORANGE: Color = [225.0, 130.0, 40.0];

    #[test]
    fn the_part_takes_the_two_colors_of_the_body() {
        let body = main_and_accent(&[(DARK, 9.0), (GOLD, 1.0)]);
        assert!(distance(body.0, DARK) < 1.0 && distance(body.1, GOLD) < 1.0);
        let table = table(&[(CREAM, 8.0), (ORANGE, 2.0)], body);
        let image = Image { name: "a".into(), width: 2, height: 1, rgba: vec![240, 225, 130, 255, 225, 130, 40, 255] };
        let made = recolour(&image, &table, "b");
        let pixel = |k: usize| [f32::from(made.rgba[4 * k]), f32::from(made.rgba[4 * k + 1]), f32::from(made.rgba[4 * k + 2])];
        assert!(distance(pixel(0), DARK) < 12.0, "{:?}", pixel(0));
        assert!(distance(pixel(1), GOLD) < 12.0, "{:?}", pixel(1));
    }
}
