//! A-B repeat: loops one stretch of the song that is playing.
//!
//! The button in the player bar marks the start (A), then the end (B), then
//! lets go. The marks live with the egui context, for the one song they were
//! made on, and are cleared when another song starts.

use std::time::{Duration, Instant};

use egui::{Context, Id};

use crate::app::{App, NowPlaying};
use crate::model::Action;

/// A press of the button this close to A is not an end: the loop would be
/// too short to hear.
const MIN_LOOP_MS: u32 = 500;
/// After jumping back, the position is left alone this long, for the seek to
/// show in it.
const SETTLE: Duration = Duration::from_millis(600);
/// How early the jump is made, for the time the seek takes.
const LEAD_MS: u32 = 120;
/// How often the position is looked at while a loop runs.
const WATCH: Duration = Duration::from_millis(30);

/// The marks of one song.
#[derive(Clone, Default)]
pub struct AbLoop {
    uri: String,
    /// Where the loop starts, in milliseconds.
    pub a: Option<u32>,
    /// Where the loop ends, in milliseconds.
    pub b: Option<u32>,
    jumped: Option<Instant>,
}

fn id() -> Id {
    Id::new("spotifast-ab-loop")
}

fn load(ctx: &Context) -> AbLoop {
    ctx.data(|data| data.get_temp::<AbLoop>(id())).unwrap_or_default()
}

fn store(ctx: &Context, state: AbLoop) {
    ctx.data_mut(|data| data.insert_temp(id(), state));
}

/// The marks made on the song `uri`: none if they were made on another.
pub fn state(ctx: &Context, uri: &str) -> AbLoop {
    let state = load(ctx);
    if state.uri == uri {
        state
    } else {
        AbLoop::default()
    }
}

/// What a press of the button does: mark A, then B, then clear both.
pub fn press(ctx: &Context, now: &NowPlaying) {
    let mut state = state(ctx, &now.uri);
    state.uri = now.uri.clone();
    let here = now.position_ms;
    match (state.a, state.b) {
        (None, _) => state.a = Some(here),
        (Some(a), None) => {
            if here >= a.saturating_add(MIN_LOOP_MS) {
                state.b = Some(here);
                state.jumped = None;
            }
        }
        (Some(_), Some(_)) => state = AbLoop::default(),
    }
    store(ctx, state);
}

/// Sends the song back to A when it reaches B. Called every frame.
pub fn keep(app: &mut App, ctx: &Context) {
    let state = load(ctx);
    if !app.settings.ab_repeat {
        // Turned off in the settings: nothing is marked or kept.
        if state.a.is_some() {
            store(ctx, AbLoop::default());
        }
        return;
    }
    let (Some(a), Some(b)) = (state.a, state.b) else {
        return;
    };
    let Some(now) = app.now_playing() else {
        return;
    };
    if now.uri != state.uri {
        // Another song: the marks belonged to the last.
        store(ctx, AbLoop::default());
        return;
    }
    if !now.playing {
        return;
    }
    ctx.request_repaint_after(WATCH);
    let settled = state.jumped.is_none_or(|at| at.elapsed() >= SETTLE);
    if settled && now.position_ms >= b.saturating_sub(LEAD_MS) {
        app.actions.push(Action::Seek(a));
        store(
            ctx,
            AbLoop {
                jumped: Some(Instant::now()),
                ..state
            },
        );
    }
}
