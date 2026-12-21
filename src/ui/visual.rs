//! The Media Player style visualisations, drawn from the player's sound and
//! shown where MilkDrop used to be: behind full screen lyrics, in a window of
//! their own, and in the mini player's panel.

use egui::{Color32, Context, Key, Painter, Rect, Sense, ViewportBuilder, ViewportCommand};

use crate::app::App;
use crate::model::Action;
use crate::vis;
use crate::wmpvis::{self, Style};

/// `style` filling `rect`, on a dark ground, from the sound after the
/// equalizer and before the volume. Returns whether it is still moving, and
/// asks for the frames it needs.
pub(crate) fn paint(
    app: &mut App,
    ctx: &Context,
    painter: &Painter,
    rect: Rect,
    style: Style,
) -> bool {
    let now = app.now_playing();
    let sounding = app.visualizer_sounding(now.as_ref());
    let (spectrum, wave) = if sounding {
        (
            app.winamp
                .tap
                .window(vis::WIDE_SAMPLES, app.visualizer_lag()),
            app.winamp
                .tap
                .window(vis::SCOPE_SAMPLES, app.visualizer_lag()),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let bands = app.wmp_analyser.step(&spectrum, std::time::Instant::now());
    let peaks = app.wmp_analyser.peaks();
    painter.rect_filled(rect, 0.0, Color32::from_rgb(5, 6, 12));
    wmpvis::paint(
        &painter.with_clip_rect(rect),
        rect,
        style,
        &wmpvis::Frame {
            bands: &bands,
            peaks: &peaks,
            wave: &wave,
            time: ctx.input(|input| input.time) as f32,
        },
    );
    let moving = sounding || !app.wmp_analyser.settled();
    if moving {
        crate::theme::visualiser_frame(ctx, app.visualiser_fps());
    }
    moving
}

/// The visualiser's window, when it is open and nothing else shows it: not
/// in the mini player's panel, and not behind full screen lyrics. Click
/// changes the visualisation, double click goes full screen, Esc closes.
pub(crate) fn window(app: &mut App, ctx: &Context) {
    if !app.plain_milkdrop_wanted() {
        return;
    }
    let builder = ViewportBuilder::default()
        .with_title("Spotifast+")
        .with_inner_size([640.0, 400.0])
        .with_min_inner_size([240.0, 160.0]);
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of("spotifast-visualizer"),
        builder,
        |ui, _class| {
            let ctx = ui.ctx().clone();
            let rect = ui.max_rect();
            let style = app.settings.visual_style;
            paint(app, &ctx, ui.painter(), rect, style);
            let response = ui
                .interact(rect, ui.id().with("visualizer-body"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.double_clicked() {
                let full = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
            } else if response.clicked() {
                app.actions.push(Action::CycleVisualStyle);
            }
            let closing = ctx.input(|input| {
                input.viewport().close_requested() || input.key_pressed(Key::Escape)
            });
            if closing {
                app.actions.push(Action::ToggleWinampMilkdrop);
            }
        },
    );
}
