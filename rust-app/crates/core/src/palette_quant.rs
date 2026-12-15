//! Median-cut RGB555 quantization, HSL filtering, and swatch scoring for [`crate::palette`].

use core::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::palette::{
    AdaptivePalette, PaletteSwatch, approximate_to_rgb888, build_swatch, quant_blue, quant_green,
    quant_red,
};

const MIN_BLACK_LUM: f32 = 0.05;
const MAX_WHITE_LUM: f32 = 0.95;
const SAT_WEIGHT: f64 = 0.24;
const LUM_WEIGHT: f64 = 0.52;
const POP_WEIGHT: f64 = 0.24;

#[must_use]
pub(crate) fn rgb_to_hsl(red: u8, green: u8, blue: u8) -> [f32; 3] {
    let rf = f32::from(red) / 255.0;
    let gf = f32::from(green) / 255.0;
    let bf = f32::from(blue) / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let lum = f32::midpoint(max, min);

    let (mut hue, sat) = if delta.abs() <= f32::EPSILON {
        (0.0, 0.0)
    } else {
        let sat = delta / (1.0 - (2.0 * lum - 1.0).abs());
        let h_raw = if (max - rf).abs() <= f32::EPSILON {
            ((gf - bf) / delta).rem_euclid(6.0)
        } else if (max - gf).abs() <= f32::EPSILON {
            (bf - rf) / delta + 2.0
        } else {
            (rf - gf) / delta + 4.0
        };
        (h_raw * 60.0, sat)
    };
    if hue < 0.0 {
        hue += 360.0;
    }
    [
        hue.clamp(0.0, 360.0),
        sat.clamp(0.0, 1.0),
        lum.clamp(0.0, 1.0),
    ]
}

pub(crate) fn should_ignore_hsl([h, s, l]: [f32; 3]) -> bool {
    if l <= MIN_BLACK_LUM || l >= MAX_WHITE_LUM {
        return true;
    }
    (10.0..=37.0).contains(&h) && s <= 0.82
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorAxis {
    Red,
    Green,
    Blue,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct Vbox {
    lower: usize,
    upper: usize,
    population: u32,
    min_r: u16,
    max_r: u16,
    min_g: u16,
    max_g: u16,
    min_b: u16,
    max_b: u16,
}

impl Vbox {
    fn fit(colors: &[u16], histogram: &[u32], lower: usize, upper: usize) -> Self {
        let (mut min_r, mut max_r) = (u16::MAX, 0_u16);
        let (mut min_g, mut max_g) = (u16::MAX, 0_u16);
        let (mut min_b, mut max_b) = (u16::MAX, 0_u16);
        let mut population = 0_u32;

        for &q in &colors[lower..=upper] {
            let (r, g, b) = (quant_red(q), quant_green(q), quant_blue(q));
            min_r = min_r.min(r);
            max_r = max_r.max(r);
            min_g = min_g.min(g);
            max_g = max_g.max(g);
            min_b = min_b.min(b);
            max_b = max_b.max(b);
            population = population.saturating_add(histogram[usize::from(q)]);
        }

        Self {
            lower,
            upper,
            population,
            min_r,
            max_r,
            min_g,
            max_g,
            min_b,
            max_b,
        }
    }

    fn volume(&self) -> u32 {
        let dr = u32::from(self.max_r.saturating_sub(self.min_r).saturating_add(1));
        let dg = u32::from(self.max_g.saturating_sub(self.min_g).saturating_add(1));
        let db = u32::from(self.max_b.saturating_sub(self.min_b).saturating_add(1));
        dr.saturating_mul(dg).saturating_mul(db)
    }

    const fn can_split(&self) -> bool {
        self.upper > self.lower
    }

    const fn longest_axis(&self) -> ColorAxis {
        let (dr, dg, db) = (
            self.max_r.saturating_sub(self.min_r),
            self.max_g.saturating_sub(self.min_g),
            self.max_b.saturating_sub(self.min_b),
        );
        if dr >= dg && dr >= db {
            ColorAxis::Red
        } else if dg >= dr && dg >= db {
            ColorAxis::Green
        } else {
            ColorAxis::Blue
        }
    }

    fn average_swatch(&self, colors: &[u16], histogram: &[u32]) -> PaletteSwatch {
        let mut r_sum = 0_u64;
        let mut g_sum = 0_u64;
        let mut b_sum = 0_u64;
        let mut total_pop = 0_u64;

        for &q in &colors[self.lower..=self.upper] {
            let pop = u64::from(histogram[usize::from(q)]);
            total_pop = total_pop.saturating_add(pop);
            r_sum = r_sum.saturating_add(pop.saturating_mul(u64::from(quant_red(q))));
            g_sum = g_sum.saturating_add(pop.saturating_mul(u64::from(quant_green(q))));
            b_sum = b_sum.saturating_add(pop.saturating_mul(u64::from(quant_blue(q))));
        }

        if total_pop == 0 {
            return build_swatch(0, 0, 0, 0);
        }
        let r5 = u16::try_from((r_sum / total_pop).min(31)).unwrap_or(0);
        let g5 = u16::try_from((g_sum / total_pop).min(31)).unwrap_or(0);
        let b5 = u16::try_from((b_sum / total_pop).min(31)).unwrap_or(0);
        let (r, g, b) = approximate_to_rgb888((r5 << 10) | (g5 << 5) | b5);
        build_swatch(r, g, b, u32::try_from(total_pop).unwrap_or(u32::MAX))
    }
}

impl Ord for Vbox {
    fn cmp(&self, other: &Self) -> Ordering {
        self.volume().cmp(&other.volume())
    }
}

impl PartialOrd for Vbox {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) fn quantize_median_cut(
    colors: &mut [u16],
    histogram: &[u32],
    max_colors: usize,
) -> Vec<PaletteSwatch> {
    let mut heap = BinaryHeap::new();
    heap.push(Vbox::fit(colors, histogram, 0, colors.len() - 1));

    while heap.len() < max_colors {
        let Some(largest) = heap.pop() else {
            break;
        };
        if !largest.can_split() {
            heap.push(largest);
            break;
        }
        let axis = largest.longest_axis();
        let slice = &mut colors[largest.lower..=largest.upper];
        slice.sort_by_key(|&q| match axis {
            ColorAxis::Red => (quant_red(q), quant_green(q), quant_blue(q)),
            ColorAxis::Green => (quant_green(q), quant_red(q), quant_blue(q)),
            ColorAxis::Blue => (quant_blue(q), quant_red(q), quant_green(q)),
        });

        let mid_component = match axis {
            ColorAxis::Red => u32::from(largest.min_r.saturating_add(largest.max_r)) / 2,
            ColorAxis::Green => u32::from(largest.min_g.saturating_add(largest.max_g)) / 2,
            ColorAxis::Blue => u32::from(largest.min_b.saturating_add(largest.max_b)) / 2,
        };

        let mut split_idx = largest.lower;
        for (offset, &q) in slice.iter().enumerate() {
            let val = match axis {
                ColorAxis::Red => u32::from(quant_red(q)),
                ColorAxis::Green => u32::from(quant_green(q)),
                ColorAxis::Blue => u32::from(quant_blue(q)),
            };
            if val >= mid_component {
                split_idx = (largest.lower + offset).min(largest.upper - 1);
                break;
            }
        }
        if split_idx < largest.lower {
            split_idx = largest.lower;
        }
        if split_idx >= largest.upper {
            split_idx = largest.upper - 1;
        }

        heap.push(Vbox::fit(colors, histogram, largest.lower, split_idx));
        heap.push(Vbox::fit(colors, histogram, split_idx + 1, largest.upper));
    }

    heap.into_iter()
        .map(|vbox| vbox.average_swatch(colors, histogram))
        .collect()
}

#[derive(Debug, Clone, Copy)]
struct TargetBand {
    min_sat: f32,
    target_sat: f32,
    max_sat: f32,
    min_lum: f32,
    target_lum: f32,
    max_lum: f32,
}

impl TargetBand {
    const fn new(
        min_sat: f32,
        target_sat: f32,
        max_sat: f32,
        min_lum: f32,
        target_lum: f32,
        max_lum: f32,
    ) -> Self {
        Self {
            min_sat,
            target_sat,
            max_sat,
            min_lum,
            target_lum,
            max_lum,
        }
    }
}

const TARGET_LIGHT_VIBRANT: TargetBand = TargetBand::new(0.35, 1.0, 1.0, 0.55, 0.74, 1.0);
const TARGET_VIBRANT: TargetBand = TargetBand::new(0.35, 1.0, 1.0, 0.30, 0.50, 0.70);
const TARGET_DARK_VIBRANT: TargetBand = TargetBand::new(0.35, 1.0, 1.0, 0.0, 0.26, 0.45);
const TARGET_LIGHT_MUTED: TargetBand = TargetBand::new(0.0, 0.30, 0.40, 0.55, 0.74, 1.0);
const TARGET_MUTED: TargetBand = TargetBand::new(0.0, 0.30, 0.40, 0.30, 0.50, 0.70);
const TARGET_DARK_MUTED: TargetBand = TargetBand::new(0.0, 0.30, 0.40, 0.0, 0.26, 0.45);

pub(crate) fn score_palette(swatches: Vec<PaletteSwatch>) -> AdaptivePalette {
    let max_pop = swatches
        .iter()
        .map(|s| s.population)
        .max()
        .unwrap_or(1)
        .max(1);
    let dominant = swatches.first().copied();
    let mut used = vec![false; swatches.len()];

    let light_vibrant = pick_best(&swatches, &mut used, &TARGET_LIGHT_VIBRANT, max_pop);
    let vibrant = pick_best(&swatches, &mut used, &TARGET_VIBRANT, max_pop);
    let dark_vibrant = pick_best(&swatches, &mut used, &TARGET_DARK_VIBRANT, max_pop);
    let light_muted = pick_best(&swatches, &mut used, &TARGET_LIGHT_MUTED, max_pop);
    let muted = pick_best(&swatches, &mut used, &TARGET_MUTED, max_pop);
    let dark_muted = pick_best(&swatches, &mut used, &TARGET_DARK_MUTED, max_pop);

    AdaptivePalette {
        swatches,
        dominant,
        vibrant,
        light_vibrant,
        dark_vibrant,
        muted,
        light_muted,
        dark_muted,
    }
}

fn pick_best(
    swatches: &[PaletteSwatch],
    used: &mut [bool],
    band: &TargetBand,
    max_pop: u32,
) -> Option<PaletteSwatch> {
    let mut best_idx = None;
    let mut best_score = 0.0_f64;

    for (idx, swatch) in swatches.iter().enumerate() {
        if used[idx] {
            continue;
        }
        let [_h, s, l] = swatch.hsl;
        if s < band.min_sat || s > band.max_sat || l < band.min_lum || l > band.max_lum {
            continue;
        }
        let sat_score = SAT_WEIGHT * f64::from(1.0 - (s - band.target_sat).abs());
        let lum_score = LUM_WEIGHT * f64::from(1.0 - (l - band.target_lum).abs());
        let pop_score = POP_WEIGHT * (f64::from(swatch.population) / f64::from(max_pop));
        let score = sat_score + lum_score + pop_score;
        if best_idx.is_none() || score > best_score {
            best_score = score;
            best_idx = Some(idx);
        }
    }

    let idx = best_idx?;
    used[idx] = true;
    Some(swatches[idx])
}
