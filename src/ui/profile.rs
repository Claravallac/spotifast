//! The signed-in account's profile: its picture and name, then the artists
//! and songs it plays most and the playlists it made.
//!
//! Spotify's Web API no longer serves other people's profiles, so this is
//! the account's own, built from what Home already reads.

use crate::api::models::pick_image;
use crate::app::App;
use crate::i18n::gettext;
use crate::theme::{self, Icon};

use super::{home, widgets};

/// The side of the picture.
const PICTURE: f32 = 150.0;
/// How many of the account's playlists the page shows.
const PLAYLISTS: usize = 20;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let picture = app
        .user
        .as_ref()
        .and_then(|user| pick_image(&user.images, app.art_px(PICTURE)).map(str::to_string));
    let name = app
        .user
        .as_ref()
        .map(|user| user.name().to_string())
        .unwrap_or_default();
    let plan = app
        .user
        .as_ref()
        .and_then(|user| user.product.as_deref())
        .map(|product| match product {
            "premium" => "Spotify Premium".to_string(),
            "free" | "open" => "Spotify Free".to_string(),
            other => other.to_string(),
        });
    let country = app
        .user
        .as_ref()
        .and_then(|user| user.country.clone())
        .filter(|country| !country.is_empty());
    let mine: Vec<_> = match (app.user_id(), app.library.playlists.get()) {
        (Some(id), Some(all)) => all
            .iter()
            .filter(|playlist| playlist.owned_by(id))
            .cloned()
            .collect(),
        _ => Vec::new(),
    };

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        widgets::cover(
            ui,
            &palette,
            picture.as_deref(),
            PICTURE,
            PICTURE / 2.0,
            Icon::User,
        );
        ui.vertical(|ui| {
            ui.add_space(26.0);
            theme::text(
                ui,
                gettext(locale, "Profile"),
                theme::semibold(13.0),
                palette.secondary,
            );
            ui.add_space(4.0);
            theme::text(ui, name, theme::bold(44.0), palette.text);
            ui.add_space(6.0);
            let mut details = Vec::new();
            if let Some(plan) = plan {
                details.push(plan);
            }
            if let Some(country) = country {
                details.push(country);
            }
            if !mine.is_empty() {
                details.push(
                    // Translators: {count} is how many playlists the account made.
                    gettext(locale, "Playlists: {count}")
                        .replace("{count}", &mine.len().to_string()),
                );
            }
            if !details.is_empty() {
                theme::text(
                    ui,
                    details.join("  ·  "),
                    theme::regular(14.0),
                    palette.secondary,
                );
            }
        });
    });
    ui.add_space(24.0);

    home::top_artists(app, ui);
    home::top_tracks(app, ui);
    if !mine.is_empty() {
        let shown: Vec<_> = mine.into_iter().take(PLAYLISTS).collect();
        widgets::shelf(
            ui,
            &palette,
            locale,
            "profile-playlists",
            &gettext(locale, "Your playlists"),
            |ui| home::playlist_cards(app, ui, "profile-playlist-menu", &shown),
        );
    }
}
