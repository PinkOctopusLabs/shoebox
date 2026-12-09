//! Develop's straighten line (EDITING-SPEC, Geometry; Lightroom's
//! Straighten tool): drag a line along something that should be level or
//! vertical, and the photo turns so it is (`crop::straightened`), as one
//! step, the crop following as the Angle slider's does. While it's on, the
//! photo shows turned but uncropped, so a horizon outside the crop can be
//! reached. One line, then it's off; Escape or Cancel leave it.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, vec2};

use super::develop::{chip, rotate};
use crate::app::ShoeboxApp;

/// The straighten tool's state.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tool {
    pub active: bool,
    /// The line being drawn: where it starts, and where it's got to
    /// (screen points).
    from: Option<Pos2>,
    to: Option<Pos2>,
}

/// The straighten line on or off.
pub fn set_active(app: &mut ShoeboxApp, on: bool) {
    if on {
        if app.develop.read_only || app.develop.doc.is_none() {
            return;
        }
        // One tool on the photo at a time.
        super::develop::finish_crop(app, true);
        super::guided::set_active(app, false);
        super::spots::set_active(app, false);
        let st = &mut app.develop;
        st.local.selected = None;
        st.local.placing = false;
        st.points.picking = false;
        st.picking = false;
        st.lens_blur.picking = false;
        st.zoom = None;
    }
    app.develop.straighten = Tool {
        active: on,
        ..Default::default()
    };
    app.develop.last_step_done();
}

/// The line over the photo (`target`: where the turned, uncropped frame is
/// drawn); `photo` is the view's own response, whose drag draws it.
pub fn on_photo(
    app: &mut ShoeboxApp,
    ui: &mut egui::Ui,
    photo: &egui::Response,
    painter: &egui::Painter,
    target: Rect,
) {
    if !app.develop.straighten.active || app.develop.read_only {
        return;
    }
    if photo.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    let pointer = photo.interact_pointer_pos();
    match app.develop.straighten.from {
        None => {
            if photo.drag_started()
                && let Some(from) = ui
                    .input(|i| i.pointer.press_origin())
                    .filter(|p| target.contains(*p))
            {
                app.develop.straighten.from = Some(from);
                app.develop.straighten.to = pointer;
            }
        }
        Some(from) if photo.dragged() => {
            if let Some(to) = pointer {
                app.develop.straighten.to = Some(to);
                painter.line_segment([from, to], Stroke::new(4.0, Color32::from_black_alpha(140)));
                painter.line_segment([from, to], Stroke::new(2.0, Color32::WHITE));
                for p in [from, to] {
                    painter.circle(
                        p,
                        4.0,
                        Color32::WHITE,
                        Stroke::new(1.5, Color32::from_black_alpha(180)),
                    );
                }
            }
        }
        Some(from) => {
            // Let go: turn by the line, unless it was too short to mean
            // anything (then draw again).
            let to = pointer.or(app.develop.straighten.to);
            app.develop.straighten.from = None;
            app.develop.straighten.to = None;
            let rotate_now = app
                .develop
                .doc
                .as_ref()
                .map_or(0.0, |d| d.settings().geometry.rotate);
            if let Some(v) = to.and_then(|to| super::crop::straightened(rotate_now, from, to)) {
                app.develop.last_step_done();
                rotate(app, "straighten", format!("Straighten {v:+.1}°"), v, |_| {});
                set_active(app, false);
                return;
            }
        }
    }
    chip(
        painter,
        target.left_bottom() + vec2(10.0, -30.0),
        "Drag along something that should be level or vertical",
    );
}

/// The bar over the photo while straightening: Cancel.
pub fn bar(app: &mut ShoeboxApp, ui: &mut egui::Ui, at: Rect) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Straighten").color(Color32::WHITE));
            if ui
                .button("Cancel")
                .on_hover_text("Leave it as it was (Escape)")
                .clicked()
            {
                set_active(app, false);
            }
        });
    });
}
