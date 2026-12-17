use std::f32::consts::PI;

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Sprite {
    center: [f32; 2],
    size: f32,
    angle: f32,
    squash: f32,
    tile: u32,
    clip: f32,
    padding: f32,
}

struct Bot {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    radius: f32,
    angle: f32,
    spin: f32,
    squash: f32,
    blink: f32,
}

pub struct Rain {
    width: f32,
    height: f32,
    bots: Vec<Bot>,
    elapsed: f32,
}

const STEP: f32 = 1. / 120.;
pub const MAX_BOTS: usize = 72;

fn progress(t: f32) -> f32 {
    t.clamp(0., 1.)
}

impl Rain {
    pub fn new([width, height]: [f32; 2]) -> Self {
        let size = (width / 7.).min(height / 7.4).min(108.);
        let count = (0.35 * width * height / size.powi(2)).round() as usize;
        let bots = (0..count.min(MAX_BOTS))
            .map(|_| {
                let radius = size * (0.34 + fastrand::f32() * 0.28);
                Bot {
                    radius,
                    x: radius + fastrand::f32() * (width - 2. * radius),
                    y: -2. * radius,
                    vx: (fastrand::f32() - 0.5) * size * 3.,
                    vy: height * 0.5,
                    angle: fastrand::f32() - 0.5,
                    spin: fastrand::f32() * 4. - 2.,
                    squash: 0.,
                    blink: 0.7 + fastrand::f32(),
                }
            })
            .collect();
        Self { width, height, bots, elapsed: 0. }
    }

    fn step(&mut self) {
        self.elapsed += STEP;
        let count = self.bots.len();
        let active = (self.elapsed * count as f32 / 0.98).ceil() as usize;
        let h = self.height;
        for i in 0..active.min(count) {
            let (earlier, rest) = self.bots.split_at_mut(i);
            let a = &mut rest[0];
            a.vy += h * 6.4 * STEP;
            a.vx *= 0.993;
            a.x += a.vx * STEP;
            a.y += a.vy * STEP;
            a.angle += a.spin * STEP;
            a.spin -= (a.angle * 19. + a.spin * 4.) * STEP;
            a.squash *= 0.86;
            for b in earlier {
                let dx = a.x - b.x;
                let dy = a.y - b.y;
                let distance = dx.hypot(dy);
                let overlap = a.radius + b.radius - distance;
                if overlap <= 0. || distance == 0. {
                    continue;
                }
                let nx = dx / distance;
                let ny = dy / distance;
                let share = b.radius.powi(2) / (a.radius.powi(2) + b.radius.powi(2));
                let impulse = ((b.vx - a.vx) * nx + (b.vy - a.vy) * ny).max(0.) * 1.32;
                a.x += nx * overlap * share;
                a.y += ny * overlap * share;
                b.x -= nx * overlap * (1. - share);
                b.y -= ny * overlap * (1. - share);
                a.vx += nx * impulse * share;
                a.vy += ny * impulse * share;
                b.vx -= nx * impulse * (1. - share);
                b.vy -= ny * impulse * (1. - share);
                let turn = nx * (impulse / h - 0.33).max(0.) * 0.78;
                a.spin += turn;
                b.spin -= turn;
            }
            if a.x < a.radius || a.x > self.width - a.radius {
                a.x = a.x.clamp(a.radius, self.width - a.radius);
                a.vx *= -0.5;
            }
            if a.y > h - a.radius {
                a.y = h - a.radius;
                a.squash = a.squash.max((a.vy / (h * 15.)).min(0.21));
                a.vy *= -0.38;
                a.vx *= 0.9;
            }
        }
    }

    pub fn draw(&mut self, sprites: &mut [Sprite], time: f32, ready: f32, sweep: f32) -> usize {
        while self.elapsed < time.min(2.) {
            self.step();
        }
        let (w, h) = (self.width, self.height);
        let mut count = 0;
        for (i, bot) in self.bots.iter().enumerate() {
            let Bot { x, y, radius: r, angle, squash, blink, .. } = *bot;
            if y < -r {
                continue;
            }
            let cheer = progress((ready - 0.19 * x / w) / 0.28);
            let side = if x < w / 2. { -1. } else { 1. };
            let delay = 0.52 * (x - w / 2.).hypot(h - y) / (w / 2.).hypot(h);
            let t = progress((sweep - delay) / 0.56);
            let hop = (cheer * PI).sin() * r * 0.33 + (t * PI).sin() * (0.52 - (x / w - 0.5).abs()) * h;
            let id = (i % 11) as u32;
            let expression = if cheer > 0. || squash > 0.04 {
                12
            } else if (blink..blink + 0.09).contains(&time) {
                24
            } else {
                0
            };
            sprites[count] = Sprite {
                center: [x + side * (w / 2. + 2. * r) * t, y + squash * r - hop],
                size: 2.68 * r,
                angle: angle + side * t * 4.,
                squash,
                tile: id + u32::from(id >= 7) + expression,
                clip: h,
                padding: 0.,
            };
            count += 1;
        }
        let rise = progress((time - 0.96) / 0.31);
        let exit = progress((sweep - 0.12) / 0.22);
        if rise > 0. && exit < 1. {
            let size = (h * 0.16).min(98.);
            let top = h * 0.33 - 21.;
            let hop = (PI * progress(ready / 0.35)).sin();
            sprites[count] = Sprite {
                center: [w / 2., top + ((1. - rise).powi(2) + exit.powi(2) - 0.18 - hop * 0.26) * size],
                size,
                angle: -0.1 + 0.13 * (time / 0.22).sin(),
                tile: if ready >= 0. {
                    19
                } else if (1.43..1.53).contains(&(time % 2.2)) {
                    31
                } else {
                    7
                },
                clip: top + 1.,
                ..Sprite::zeroed()
            };
            count += 1;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crowned_mascot_peeks_over_the_badge_then_leaves_with_the_split() {
        let mut rain = Rain::new([1440., 900.]);
        let mut sprites = [Sprite::zeroed(); MAX_BOTS + 1];
        assert_eq!(rain.draw(&mut sprites, 0., -1., 0.), 0);
        let n = rain.draw(&mut sprites, 2., -1., 0.);
        assert_eq!(n, rain.bots.len() + 1);
        assert_eq!(sprites[n - 1].tile, 7);
        let n = rain.draw(&mut sprites, 2., 0., 0.);
        assert_eq!(sprites[n - 1].tile, 19);
        assert_eq!(rain.draw(&mut sprites, 2., 0.8, 0.5), rain.bots.len());
    }

    #[test]
    fn a_large_display_still_fits_the_shader_sprite_array() {
        let mut rain = Rain::new([6016., 3384.]);
        let mut sprites = [Sprite::zeroed(); MAX_BOTS + 1];
        let count = rain.draw(&mut sprites, 2., -1., 0.);
        assert_eq!(count, 73);
    }
}
