// SPDX-License-Identifier: GPL-3.0-or-later
//! The icon, drawn here so that it needs no image file: a gold coin with a rising chart, or a grey
//! one with a red mark when there is a problem.

/// Width and height in pixels. The system scales it down.
pub const SIZE: u32 = 64;

type Colour = [f32; 3];

const GOLD: [Colour; 3] = [[158.0, 106.0, 22.0], [240.0, 190.0, 62.0], [110.0, 70.0, 10.0]];
const GREY: [Colour; 3] = [[92.0, 96.0, 102.0], [160.0, 165.0, 172.0], [70.0, 74.0, 80.0]];
const RED: Colour = [214.0, 48.0, 49.0];
const WHITE: Colour = [255.0, 255.0, 255.0];

/// Four bytes per pixel: red, green, blue and opacity.
pub fn draw(alert: bool) -> Vec<u8> {
    const STEPS: u32 = 4; // each pixel is the average of 4 x 4 points, which smooths the edges
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for pixel in 0..SIZE * SIZE {
        let (mut sum, mut hits) = ([0.0; 3], 0);
        for step in 0..STEPS * STEPS {
            let at = |pixel: u32, step: u32| pixel as f32 + (step as f32 + 0.5) / STEPS as f32;
            let colour = colour(at(pixel % SIZE, step % STEPS), at(pixel / SIZE, step / STEPS), alert);
            if let Some(colour) = colour {
                hits += 1;
                (0..3).for_each(|n| sum[n] += colour[n]);
            }
        }
        pixels.extend(sum.map(|value| (value / hits.max(1) as f32) as u8));
        pixels.push((hits * 255 / (STEPS * STEPS)) as u8);
    }
    pixels
}

/// The colour of a point, or `None` outside of the picture.
fn colour(x: f32, y: f32, alert: bool) -> Option<Colour> {
    let within = |cx: f32, cy: f32, radius: f32| (x - cx).hypot(y - cy) < radius;
    let bar = |left: f32, top: f32| (left..left + 7.0).contains(&x) && (top..46.0).contains(&y);
    if alert && within(48.0, 48.0, 15.0) {
        let mark = (45.5..50.5).contains(&x) && ((38.0..50.0).contains(&y) || (53.0..58.0).contains(&y));
        return Some(if mark { WHITE } else { RED });
    }
    let [rim, face, chart] = if alert { GREY } else { GOLD };
    if bar(18.5, 36.0) || bar(28.5, 28.0) || bar(38.5, 19.0) {
        Some(chart)
    } else if within(32.0, 32.0, 25.0) {
        Some(face)
    } else {
        within(32.0, 32.0, 31.0).then_some(rim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_a_coin_on_a_transparent_background() {
        for alert in [false, true] {
            let pixels = draw(alert);
            assert_eq!(pixels.len(), (SIZE * SIZE * 4) as usize);
            let opacity = |x: u32, y: u32| pixels[((y * SIZE + x) * 4 + 3) as usize];
            assert_eq!((opacity(0, 0), opacity(SIZE - 1, 0)), (0, 0));
            assert_eq!(opacity(SIZE / 2, SIZE / 2), 255);
        }
    }

    #[test]
    fn problems_are_visible() {
        let (normal, alert) = (draw(false), draw(true));
        let different = normal.chunks(4).zip(alert.chunks(4)).filter(|(a, b)| a != b).count();
        assert!(different > (SIZE * SIZE / 2) as usize, "only {different} pixels differ");
    }
}
