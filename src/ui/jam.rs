//! The Jam window: start one, join one with its link, see who is in it.

use std::sync::atomic::Ordering;

use egui::{Align, CornerRadius, Frame, Layout, Margin, Stroke};

use crate::app::App;
use crate::i18n::gettext;
use crate::jam;
use crate::theme::{self, Icon};

/// Opens the window and asks Spotify which Jam this account is in.
pub fn open(ctx: &egui::Context) {
    jam::set_repaint(ctx);
    jam::OPEN.store(true, Ordering::Relaxed);
    jam::refresh();
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !jam::OPEN.load(Ordering::Relaxed) {
        return;
    }
    let palette = app.palette;
    let locale = app.locale;
    let view = jam::view();
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let title = gettext(locale, "Jam");
    let frame = Frame::new()
        .fill(palette.overlay)
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(theme::RADIUS + 4))
        .inner_margin(Margin::same(24))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 40,
            spread: 0,
            color: palette.shadow,
        });
    let link_id = egui::Id::new("spotifast-jam-link");
    egui::Window::new(title.as_ref())
        .id(egui::Id::new("spotifast-jam"))
        .title_bar(false)
        .resizable(false)
        .auto_sized()
        .frame(frame)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_width(420.0_f32.min((ctx.content_rect().width() - 64.0).max(240.0)));
            ui.horizontal(|ui| {
                theme::text(ui, title.as_ref(), theme::bold(20.0), palette.text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= theme::icon_button(
                        ui,
                        Icon::X,
                        18.0,
                        palette.secondary,
                        palette.text,
                        &gettext(locale, "Close"),
                    )
                    .clicked();
                });
            });
            ui.add_space(12.0);
            match &view.jam {
                None => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(gettext(
                                locale,
                                "Listen together with friends. Everyone in a Jam can add songs and control what plays.",
                            ))
                            .font(theme::regular(14.0))
                            .color(palette.secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(14.0);
                    ui.add_enabled_ui(!view.busy, |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Start a Jam"), true)
                            .clicked()
                        {
                            jam::start();
                        }
                    });
                    ui.add_space(18.0);
                    theme::text(
                        ui,
                        gettext(locale, "Join a Jam"),
                        theme::semibold(14.0),
                        palette.text,
                    );
                    ui.add_space(6.0);
                    let mut link: String = ui
                        .data(|data| data.get_temp::<String>(link_id))
                        .unwrap_or_default();
                    let hint = gettext(locale, "Paste the invitation link");
                    let response = super::widgets::text_edit(
                        ui,
                        locale,
                        egui::TextEdit::singleline(&mut link)
                            .hint_text(hint.as_ref())
                            .desired_width(f32::INFINITY),
                    );
                    let enter = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    ui.data_mut(|data| data.insert_temp(link_id, link.clone()));
                    ui.add_space(8.0);
                    ui.add_enabled_ui(!view.busy && !link.trim().is_empty(), |ui| {
                        if theme::pill_button(ui, &palette, &gettext(locale, "Join"), false)
                            .clicked()
                            || enter
                        {
                            jam::join(&link);
                        }
                    });
                }
                Some(current) => {
                    if let Some(url) = &current.link {
                        theme::text(
                            ui,
                            gettext(locale, "Invitation link"),
                            theme::semibold(14.0),
                            palette.text,
                        );
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(url)
                                    .font(theme::regular(13.0))
                                    .color(palette.secondary),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                        if theme::soft_button(
                            ui,
                            &palette,
                            Some(Icon::Copy),
                            &gettext(locale, "Copy link"),
                            false,
                        )
                        .clicked()
                        {
                            ctx.copy_text(url.clone());
                            app.toast(gettext(locale, "Link copied").into_owned());
                        }
                        ui.add_space(16.0);
                    }
                    theme::text(
                        ui,
                        gettext(locale, "In this Jam"),
                        theme::semibold(14.0),
                        palette.text,
                    );
                    ui.add_space(6.0);
                    for member in &current.members {
                        ui.horizontal(|ui| {
                            let mut name = member.name.clone();
                            if member.you {
                                name = format!("{name} ({})", gettext(locale, "you"));
                            }
                            theme::text(ui, name, theme::regular(14.0), palette.text);
                            if member.host {
                                theme::text(
                                    ui,
                                    gettext(locale, "Host"),
                                    theme::regular(12.0),
                                    palette.accent,
                                );
                            }
                            if current.owner && !member.you {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if theme::soft_button(
                                        ui,
                                        &palette,
                                        None,
                                        &gettext(locale, "Remove"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        jam::kick(member.id.clone());
                                    }
                                });
                            }
                        });
                    }
                    ui.add_space(16.0);
                    let label = if current.owner {
                        gettext(locale, "End the Jam")
                    } else {
                        gettext(locale, "Leave the Jam")
                    };
                    ui.add_enabled_ui(!view.busy, |ui| {
                        if theme::pill_button(ui, &palette, &label, false).clicked() {
                            jam::leave();
                        }
                    });
                }
            }
            if view.busy {
                ui.add_space(10.0);
                theme::spinner(ui, 16.0, palette.accent);
            }
            if let Some(error) = &view.error {
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(error.as_str())
                            .font(theme::regular(13.0))
                            .color(palette.danger),
                    )
                    .wrap(),
                );
            }
        });
    if close {
        jam::OPEN.store(false, Ordering::Relaxed);
    }
}
