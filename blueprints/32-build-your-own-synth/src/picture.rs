//! Two drawings of a sound: the oscillator's wave and the filter's curve.
//!
//! Both are computed with the kit's own parts, set as the controls are, so the drawing is what is heard and not a
//! sketch of it.

use cantrips_synth::{Filter, Oscillator, Shape};

use crate::voice::{CUTOFF, KIND, RESONANCE, SHAPE, WIDTH};

/// The lowest and the highest frequency of [`curve`], in Hz.
pub const SPAN: (f32, f32) = (20.0, 20_000.0);

/// Fills `out` with two cycles of the oscillator, as `controls` set its shape and pulse width. From -1 to 1, and a
/// narrow pulse reaches further on its short side.
pub fn wave(controls: &[f32], out: &mut [f32]) {
    // A rate so high that a cycle has hundreds of points, whatever the length of `out`.
    let rate = 192_000;
    let mut osc = Oscillator::new(rate, Shape::Sine);
    osc.set_blend(controls[SHAPE]);
    osc.set_width(controls[WIDTH]);
    let hz = 2.0 * rate as f32 / out.len().max(8) as f32;
    osc.process(hz, out);
}

/// The frequency of point `n` of `points` on [`curve`]'s axis: from 20 Hz to 20 kHz, each octave as wide as the next.
pub fn hz_at(n: usize, points: usize) -> f32 {
    let way = n as f32 / (points.max(2) - 1) as f32;
    SPAN.0 * (SPAN.1 / SPAN.0).powf(way)
}

/// Fills `out` with the filter's gain in dB at `out.len()` frequencies from 20 Hz to 20 kHz, as `controls` set its
/// cutoff, resonance and kind. 0 dB leaves a tone as loud as it was. The envelope and the LFO move the cutoff while a
/// note sounds; this is the curve at rest.
pub fn curve(controls: &[f32], rate: u32, out: &mut [f32]) {
    let mut filter = Filter::new(rate);
    filter.set_blend(controls[KIND]);
    filter.set(controls[CUTOFF], controls[RESONANCE]);
    let points = out.len();
    for (n, point) in out.iter_mut().enumerate() {
        *point = 20.0 * filter.response(hz_at(n, points)).max(1e-6).log10();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::defaults;

    #[test]
    fn the_wave_is_two_cycles_of_the_shape() {
        let mut controls = defaults();
        controls[SHAPE] = 0.0; // a sine
        let mut out = [0.0f32; 400];
        wave(&controls, &mut out);
        // Up in the first quarter of each cycle, down in the third.
        assert!(out[50] > 0.95 && out[150] < -0.95 && out[250] > 0.95 && out[350] < -0.95);
        controls[SHAPE] = 3.0; // a square
        wave(&controls, &mut out);
        assert!(out[50] > 0.9 && out[150] < -0.9);
    }

    #[test]
    fn the_curve_is_flat_below_a_low_pass_and_falls_above_it() {
        let mut controls = defaults();
        controls[CUTOFF] = 1_000.0;
        controls[RESONANCE] = 4.0;
        controls[KIND] = 0.0;
        let mut out = [0.0f32; 301];
        curve(&controls, 48_000, &mut out);
        assert!((hz_at(0, 301) - 20.0).abs() < 1e-3 && (hz_at(300, 301) - 20_000.0).abs() < 1.0);
        // Point 100 of 300 is one of three decades up: 200 Hz. Point 170 is 1 kHz to within a hundredth.
        assert!(out[0].abs() < 0.1 && out[100].abs() < 1.0);
        let at_cutoff = out[170];
        assert!((at_cutoff - 12.0).abs() < 0.5, "{at_cutoff}"); // a resonance of 4 is 12 dB
        // An octave above the cutoff a low pass is about 12 dB down, and it goes on falling.
        assert!(out[200] < -8.0 && out[300] < out[250]);
    }
}
