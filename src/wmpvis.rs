//! Visualisations in the manner of Windows Media Player's, drawn with egui
//! shapes from the same spectrum and waveform the other visualisers use.
//!
//! They take MilkDrop's place behind full screen lyrics. They are made in
//! the spirit of the player's families (Bars and Waves, Ambience, Battery, Tunnel),
//! not copies of its effects, which were written for DirectX.

use std::f32::consts::TAU;

use egui::ecolor::Hsva;
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use serde::{Deserialize, Serialize};

/// One of the visualisations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    /// Spectrum bars standing on their own reflection.
    #[default]
    Bars,
    /// A glowing waveform.
    Scope,
    /// Soft coloured lights that drift and swell with the bass.
    Ambience,
    /// Spokes round a ring, turning slowly.
    Battery,
    /// Rings rushing out of the distance, bent by the spectrum.
    Tunnel,
}

impl Style {
    /// The one after `current`, with none (the cover's art) between the last
    /// and the first.
    pub fn next(current: Option<Style>) -> Option<Style> {
        match current {
            None => Some(Style::Bars),
            Some(Style::Bars) => Some(Style::Scope),
            Some(Style::Scope) => Some(Style::Ambience),
            Some(Style::Ambience) => Some(Style::Battery),
            Some(Style::Battery) => Some(Style::Tunnel),
            Some(Style::Tunnel) => None,
        }
    }

    /// The one after `self`, round to the first: for a window that always
    /// shows one.
    pub fn cycle(self) -> Style {
        Style::next(Some(self)).unwrap_or_default()
    }

    /// Whether this is the style a fresh install starts on, so settings
    /// need not write it.
    pub fn is_default(&self) -> bool {
        *self == Style::default()
    }

    /// The visualisation's name, as it is shown: a name, so untranslated.
    pub fn name(self) -> &'static str {
        match self {
            Style::Bars => "Bars",
            Style::Scope => "Scope",
            Style::Ambience => "Ambience",
            Style::Battery => "Battery",
            Style::Tunnel => "Tunnel",
        }
    }
}

/// What a frame is drawn from.
pub struct Frame<'a> {
    /// The spectrum's bands, bass first, each from 0 to 1.
    pub bands: &'a [f32],
    /// Where each band's peak cap hangs, from 0 to 1.
    pub peaks: &'a [f32],
    /// Mono samples, -1 to 1.
    pub wave: &'a [f32],
    /// Seconds, for what drifts and turns.
    pub time: f32,
}

impl Frame<'_> {
    /// The mean level of the bands from the fraction `from` to `to` of the
    /// spectrum.
    fn energy(&self, from: f32, to: f32) -> f32 {
        if self.bands.is_empty() {
            return 0.0;
        }
        let last = self.bands.len();
        let start = ((from * last as f32) as usize).min(last - 1);
        let end = ((to * last as f32) as usize).clamp(start + 1, last);
        let slice = &self.bands[start..end];
        slice.iter().sum::<f32>() / slice.len() as f32
    }
}

pub fn paint(painter: &Painter, rect: Rect, style: Style, frame: &Frame<'_>) {
    match style {
        Style::Bars => bars(painter, rect, frame),
        Style::Scope => scope(painter, rect, frame),
        Style::Ambience => ambience(painter, rect, frame),
        Style::Battery => battery(painter, rect, frame),
        Style::Tunnel => tunnel(painter, rect, frame),
    }
}

/// A colour from a hue turn (0 to 1), vivid, with `alpha` from 0 to 1.
fn hue(turn: f32, value: f32, alpha: f32) -> Color32 {
    let [r, g, b, a] =
        Hsva::new(turn.rem_euclid(1.0), 0.78, value.clamp(0.0, 1.0), alpha).to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A rectangle fading from `top` to `bottom`.
fn gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Bars standing on a line a little below the middle, each with a faint
/// reflection under it and a cap that falls slowly.
fn bars(painter: &Painter, rect: Rect, frame: &Frame<'_>) {
    const COUNT: usize = 48;
    let bands = frame.bands.len().max(1);
    let slot = rect.width() / COUNT as f32;
    let floor = rect.top() + rect.height() * 0.62;
    let reach = rect.height() * 0.5;
    for bar in 0..COUNT {
        // Each bar is the mean of the bands it covers.
        let from = bar * bands / COUNT;
        let to = ((bar + 1) * bands / COUNT).clamp(from + 1, bands);
        let level = frame
            .bands
            .get(from..to)
            .map_or(0.0, |part| part.iter().sum::<f32>() / part.len() as f32);
        let level = level.powf(0.8).clamp(0.0, 1.0);
        let height = (level * reach).max(2.0);
        let turn = 0.55 + 0.25 * bar as f32 / COUNT as f32;
        let x = rect.left() + slot * bar as f32;
        let body = Rect::from_min_max(
            pos2(x + slot * 0.12, floor - height),
            pos2(x + slot * 0.88, floor),
        );
        gradient(
            painter,
            body,
            hue(turn, 1.0, 0.95),
            hue(turn + 0.08, 0.7, 0.8),
        );
        // The reflection: shorter, and fading to nothing.
        let mirror = Rect::from_min_max(
            pos2(body.left(), floor + 2.0),
            pos2(body.right(), floor + 2.0 + height * 0.5),
        );
        gradient(painter, mirror, hue(turn, 0.8, 0.30), hue(turn, 0.5, 0.0));
        let peak = frame
            .peaks
            .get(from)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        if peak > 0.02 {
            let top = floor - (peak.powf(0.8) * reach).max(height) - 4.0;
            painter.rect_filled(
                Rect::from_min_size(pos2(body.left(), top), vec2(body.width(), 2.0)),
                0.0,
                hue(turn, 1.0, 0.9),
            );
        }
    }
    painter.hline(
        rect.x_range(),
        floor,
        Stroke::new(1.0, hue(0.58, 0.9, 0.35)),
    );
}

/// The waveform as a bright line with a glow, and a fainter echo under it.
fn scope(painter: &Painter, rect: Rect, frame: &Frame<'_>) {
    const POINTS: usize = 220;
    let wave = frame.wave;
    let middle = rect.center().y;
    let reach = rect.height() * 0.32;
    let line = |offset: f32, scale: f32| -> Vec<Pos2> {
        (0..POINTS)
            .map(|point| {
                let at = point as f32 / (POINTS - 1) as f32;
                let sample = wave
                    .get((at * (wave.len().saturating_sub(1)) as f32) as usize)
                    .copied()
                    .unwrap_or(0.0);
                // Quiet stays a line; the ends taper to the middle.
                let taper = (at * std::f32::consts::PI).sin().sqrt();
                pos2(
                    rect.left() + at * rect.width(),
                    middle + offset - (sample * 2.0).clamp(-1.0, 1.0) * reach * scale * taper,
                )
            })
            .collect()
    };
    let turn = 0.5 + 0.1 * (frame.time * 0.2).sin();
    for (width, alpha) in [(14.0, 0.06), (7.0, 0.14), (3.0, 0.4), (1.6, 0.95)] {
        painter.add(Shape::line(
            line(0.0, 1.0),
            Stroke::new(width, hue(turn, 1.0, alpha)),
        ));
    }
    painter.add(Shape::line(
        line(reach * 0.9, -0.5),
        Stroke::new(1.4, hue(turn + 0.08, 0.8, 0.22)),
    ));
}

/// Soft lights drifting over the picture, each one swelling with the sound
/// and slowly changing colour.
fn ambience(painter: &Painter, rect: Rect, frame: &Frame<'_>) {
    const LIGHTS: usize = 7;
    let bass = frame.energy(0.0, 0.12).powf(0.7);
    let treble = frame.energy(0.5, 1.0).powf(0.7);
    let size = rect.width().min(rect.height());
    for light in 0..LIGHTS {
        let n = light as f32;
        let drift = vec2(
            (frame.time * (0.11 + 0.017 * n) + n * 1.9).sin() * rect.width() * 0.34,
            (frame.time * (0.09 + 0.013 * n) + n * 2.7).cos() * rect.height() * 0.30,
        );
        let centre = rect.center() + drift;
        let swell = if light % 2 == 0 { bass } else { treble };
        let radius = size * (0.16 + 0.22 * swell + 0.02 * n.min(3.0));
        let turn = frame.time * 0.025 + n * 0.13;
        // Layers from a wide haze to a bright core.
        for layer in 0..8 {
            let t = layer as f32 / 7.0;
            painter.circle_filled(
                centre,
                radius * (1.0 - 0.8 * t),
                hue(turn, 1.0, 0.035 + 0.05 * t * (0.5 + swell)),
            );
        }
    }
}

/// Spokes round a ring, each as long as its band is loud, turning slowly,
/// with a second ring inside that answers the bass.
fn battery(painter: &Painter, rect: Rect, frame: &Frame<'_>) {
    const SPOKES: usize = 96;
    let centre = rect.center();
    let size = rect.width().min(rect.height());
    let bass = frame.energy(0.0, 0.12).powf(0.7);
    let inner = size * (0.16 + 0.03 * bass);
    let reach = size * 0.30;
    let bands = frame.bands.len().max(1);
    let turning = frame.time * 0.12;
    for spoke in 0..SPOKES {
        let at = spoke as f32 / SPOKES as f32;
        // The spectrum mirrored round the ring, so both halves match.
        let mirrored = if at < 0.5 { at * 2.0 } else { (1.0 - at) * 2.0 };
        let band = ((mirrored * (bands - 1) as f32) as usize).min(bands - 1);
        let level = frame.bands.get(band).copied().unwrap_or(0.0).powf(0.8);
        let angle = at * TAU + turning;
        let direction = vec2(angle.cos(), angle.sin());
        let from = centre + direction * inner;
        let to = centre + direction * (inner + (level * reach).max(3.0));
        let turn = 0.58 + 0.35 * mirrored;
        painter.line_segment([from, to], Stroke::new(5.0, hue(turn, 1.0, 0.08)));
        painter.line_segment([from, to], Stroke::new(2.4, hue(turn, 1.0, 0.9)));
    }
    painter.circle_stroke(centre, inner * 0.8, Stroke::new(2.0, hue(0.6, 1.0, 0.5)));
    painter.circle_stroke(
        centre,
        inner * (0.45 + 0.35 * bass),
        Stroke::new(1.5, hue(0.85, 1.0, 0.35 + 0.4 * bass)),
    );
}

/// Rings that rush towards the viewer out of a vanishing point that sways a
/// little, each bent by the spectrum and twisting as it comes, with a glow
/// in the middle that swells with the bass.
fn tunnel(painter: &Painter, rect: Rect, frame: &Frame<'_>) {
    const RINGS: usize = 24;
    const POINTS: usize = 80;
    let size = rect.width().min(rect.height());
    let far = rect.size().length() * 0.62;
    let bass = frame.energy(0.0, 0.12).powf(0.7);
    let bands = frame.bands.len().max(1);
    let sway = vec2((frame.time * 0.7).sin(), (frame.time * 0.9).cos()) * (size * 0.05);
    let centre = rect.center();
    // Nearest last, so the near rings lie over the far ones.
    let mut rings: Vec<f32> = (0..RINGS)
        .map(|ring| (ring as f32 / RINGS as f32 + frame.time * 0.2).fract())
        .collect();
    rings.sort_by(|a, b| a.total_cmp(b));
    for depth in rings {
        let radius = far * depth.powf(2.2) + 2.0;
        let twist = frame.time * 0.3 + (1.0 - depth) * 1.6;
        let here = centre + sway * (1.0 - depth);
        let points: Vec<Pos2> = (0..=POINTS)
            .map(|point| {
                let at = point as f32 / POINTS as f32;
                // The spectrum mirrored round the ring, so both halves match.
                let mirrored = if at < 0.5 { at * 2.0 } else { (1.0 - at) * 2.0 };
                let band = ((mirrored * (bands - 1) as f32) as usize).min(bands - 1);
                let level = frame.bands.get(band).copied().unwrap_or(0.0).powf(0.8);
                let angle = at * TAU + twist;
                let bent = radius * (1.0 + 0.22 * level * (0.4 + depth));
                here + vec2(angle.cos(), angle.sin()) * bent
            })
            .collect();
        let alpha = (depth * 3.0).min(1.0) * (1.0 - 0.8 * depth.powi(6));
        let turn = 0.55 + 0.3 * depth + frame.time * 0.03;
        let width = 1.0 + 3.0 * depth + 2.0 * bass * depth;
        painter.add(Shape::line(
            points.clone(),
            Stroke::new(width * 3.0, hue(turn, 1.0, alpha * 0.10)),
        ));
        painter.add(Shape::line(
            points,
            Stroke::new(width, hue(turn, 1.0, alpha * 0.9)),
        ));
    }
    for glow in 0..4 {
        let t = glow as f32 / 4.0;
        painter.circle_filled(
            centre + sway,
            size * (0.03 + 0.05 * t) * (1.0 + 1.6 * bass),
            hue(0.6 + 0.2 * t, 1.0, 0.10 + 0.12 * bass),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_styles_come_round_through_none() {
        let mut seen = Vec::new();
        let mut current = None;
        for _ in 0..6 {
            current = Style::next(current);
            seen.push(current);
        }
        assert_eq!(
            seen,
            [
                Some(Style::Bars),
                Some(Style::Scope),
                Some(Style::Ambience),
                Some(Style::Battery),
                Some(Style::Tunnel),
                None
            ]
        );
    }

    #[test]
    fn every_style_draws_a_silent_frame_and_a_loud_one() {
        let ctx = egui::Context::default();
        let silent = vec![0.0; 75];
        let loud: Vec<f32> = (0..75).map(|band| 1.0 - band as f32 / 90.0).collect();
        let wave: Vec<f32> = (0..576).map(|at| (at as f32 * 0.2).sin()).collect();
        for style in [
            Style::Bars,
            Style::Scope,
            Style::Ambience,
            Style::Battery,
            Style::Tunnel,
        ] {
            for bands in [&silent, &loud] {
                let frame = Frame {
                    bands,
                    peaks: bands,
                    wave: &wave,
                    time: 3.0,
                };
                let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let rect = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 360.0));
                    paint(ui.painter(), rect, style, &frame);
                });
            }
        }
    }
}
