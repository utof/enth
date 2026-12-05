//! **Owner: lane PUI** (the Create view, feature `create`). Lane SK3 wrote a minimal panel here for freeze point F2s;
//! lane PUI replaced it with the view.
//!
//! The panel takes a column at the window's right edge while it is open (`size.create.pane`), under the layout's top
//! row; the layout, Learn's included, places the rest beside it (`frame.rs`, `beside`; docs/editor.md, "The Create
//! view"). Top to bottom, on `surface.card`:
//!
//! - the title, **Create from sound**, and **×** (Close);
//! - **the drop zone** ([`super::drop_zone`]): what to drop, or the chosen file and its length and note;
//! - **Browse…** (the folder browser) and **Start** (a run again; a drop or a pick starts by itself), with **the mode
//!   switch** at the row's right (lane CRE, S2b): **Flash** (a result in under 5 minutes, today's create) or
//!   **Quality** (up to 15 minutes, stopped at any time with the best so far), for the next Start; then the last
//!   refusal in the bad-score ink;
//! - either **the folder browser** ([`super::browser`]), or the job: **what the intake found**
//!   ([`super::drop_zone::findings`]), **the progress** with Cancel and the rungs ([`super::progress`]), **the K
//!   tiles** ([`super::tiles`]), **the compare area** for the selected tile ([`super::audition`]) and, last, the
//!   shell's notes on the job (the objective, the k-NN bank, the cap), in the dimmed ink.
//!
//! The column scrolls if its content does not fit (the frame report lists it as `create`); at 1200 × 800 a job with
//! K = 8 and its notes fits (`tests/create_view.rs`). Every control has an accessible name, so kittest drives it by
//! label. It asks for no frames of its own: the shell's posts wake the editor, and nothing in it animates.

use egui::{
    Align, Button, FontId, Galley, Label, Layout, Rect, Response, RichText, Role, ScrollArea, Ui,
    UiBuilder, WidgetInfo, vec2,
};

use enth_session::create::CreateMode;

use super::state::{Create, CreateIntent};
use crate::Theme;
use crate::editor::cards::{Intent, Intents};
use crate::theme::glyph;

/// Names a widget for screen readers and tests as a button, whatever its text shows.
pub(crate) fn named(response: &Response, label: &str) {
    labeled(response, Role::Button, label);
}

/// Names a widget for screen readers and tests with `role`.
pub(crate) fn labeled(response: &Response, role: Role, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(role, enabled, label));
}

/// A button with `text`, named `label`, enabled when `enabled`; pushes `intent` when clicked.
pub(crate) fn button(
    ui: &mut Ui,
    t: &Theme,
    text: &str,
    label: &str,
    enabled: bool,
    intent: CreateIntent,
    out: &mut Intents,
) -> Response {
    let response = ui.add_enabled(
        enabled,
        Button::new(RichText::new(text).font(t.text.body.clone())),
    );
    named(&response, label);
    if response.clicked() {
        out.push(Intent::Create(intent));
    }
    response
}

/// `text` cut to `width` in `font`, ending with "…" when it was cut.
pub(crate) fn elided(ui: &Ui, text: &str, font: &FontId, width: f32) -> String {
    let fits = |s: &str| -> bool {
        let g: std::sync::Arc<Galley> =
            ui.painter()
                .layout_no_wrap(s.to_owned(), font.clone(), ui.visuals().text_color());
        g.size().x <= width
    };
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + glyph::MENU;
        if fits(&candidate) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + glyph::MENU
}

/// Draws the panel into `rect` from `create`; `hovering`: files are being dragged over the window. Returns how far its
/// content reached past `rect` (it scrolls; the frame report lists it).
pub(crate) fn show(
    create: &mut Create,
    ui: &mut Ui,
    t: &Theme,
    rect: Rect,
    hovering: bool,
    out: &mut Intents,
) -> egui::Vec2 {
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min))
            .id_salt("enth.create.panel"),
    );
    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
    ui.painter()
        .rect_filled(rect, t.radius.medium, t.color.surface.card);
    let inner = rect.shrink2(vec2(t.space.gap, t.space.gap));
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    // The floating bar gets a lane of its own while the column scrolls (the room a solid bar would take), so it never
    // covers the last letter of a full-width line (lane UIP); a column that fits reserves nothing.
    let bar = &mut col.spacing_mut().scroll;
    bar.floating_allocated_width = bar.bar_inner_margin + bar.bar_width + bar.bar_outer_margin;
    let shown = ScrollArea::vertical()
        .id_salt("enth.create.scroll")
        .auto_shrink([false, false])
        .show(&mut col, |ui| {
            ui.spacing_mut().item_spacing = vec2(t.space.gap, t.space.tight);
            body(create, ui, t, hovering, out);
        });
    let over = shown.content_size - shown.inner_rect.size();
    vec2(over.x.max(0.0), over.y.max(0.0))
}

/// The mode switch (lane CRE): **Flash** and **Quality** as two selectable buttons, the current one selected; drawn
/// right to left, so Quality comes first. A click sets the next Start's mode at once (a running job keeps its own).
fn mode_switch(mode: CreateMode, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    ui.spacing_mut().item_spacing.x = t.space.tight;
    for (m, text, hover) in [
        (
            CreateMode::Quality,
            "Quality",
            "Quality: up to 15 minutes for a closer match; Stop at any time keeps the best so far",
        ),
        (
            CreateMode::Flash,
            "Flash",
            "Flash: a result in under 5 minutes (60 s by default)",
        ),
    ] {
        let response =
            ui.add(Button::new(RichText::new(text).font(t.text.label.clone())).selected(mode == m));
        named(&response, &format!("{text} mode"));
        if response.on_hover_text(hover).clicked() && mode != m {
            out.push(Intent::Create(CreateIntent::Mode(m)));
        }
    }
}

/// Where an absolute path starts in `text` at byte `i`: a `/`, or a drive letter with `:\` or `:/`, at the start of the
/// text or after a space or an opening bracket.
fn path_starts(text: &str, i: usize) -> bool {
    let b = text.as_bytes();
    let rest = &b[i..];
    let at_start = i == 0 || matches!(b[i - 1], b' ' | b'(');
    at_start
        && (rest[0] == b'/'
            || (rest.len() >= 3
                && rest[0].is_ascii_alphabetic()
                && rest[1] == b':'
                && matches!(rest[2], b'/' | b'\\')))
}

/// A shell note with every absolute path to a `.bin` file (the banks and the proposal model) cut to its file name:
/// "S2a bank: /home/u/Documents/enth/Models/enth-bank-v2.bin (20000 entries)" reads "S2a bank: enth-bank-v2.bin (20000
/// entries)", so a real job's notes take a line each and the panel does not scroll for them (lane UIP). `None` when
/// the note names no such path. Only what the view shows changes: the note itself, in the session's read model, is
/// as the shell wrote it, and the view puts it in the hover. A note that lists the places a file was looked for
/// ("looked in …") keeps its paths: they are what it says.
pub(crate) fn short_note(note: &str) -> Option<String> {
    if note.contains("looked in") {
        return None;
    }
    let mut out = String::with_capacity(note.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = note[from..].find(".bin") {
        let end = from + found + ".bin".len();
        from = end;
        // Not "enth-bank.binary": the extension must end the word.
        if note[end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
        {
            continue;
        }
        // The path is what follows the last place one could start since the text last copied.
        let Some(start) = (copied..end)
            .rev()
            .filter(|&i| note.is_char_boundary(i))
            .find(|&i| path_starts(note, i))
        else {
            continue;
        };
        let name_at = note[start..end]
            .rfind(['/', '\\'])
            .map_or(start, |i| start + i + 1);
        out.push_str(&note[copied..start]);
        out.push_str(&note[name_at..end]);
        copied = end;
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&note[copied..]);
    Some(out)
}

fn body(create: &mut Create, ui: &mut Ui, t: &Theme, hovering: bool, out: &mut Intents) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Create from sound")
                .font(t.text.title.clone())
                .color(t.color.text.primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            button(
                ui,
                t,
                glyph::CLOSE,
                "Close create",
                true,
                CreateIntent::Toggle,
                out,
            )
            .on_hover_text("Close the panel (a running job goes on)");
        });
    });
    super::drop_zone::zone(create, ui, t, hovering);
    let running = create.running();
    ui.horizontal(|ui| {
        let browsing = create.browsing();
        let from = create.browse_from();
        let response = ui.add(
            Button::new(RichText::new("Browse…").font(t.text.body.clone())).selected(browsing),
        );
        named(&response, "Browse files");
        if response.clicked() {
            out.push(Intent::Create(if browsing {
                CreateIntent::CloseBrowser
            } else {
                CreateIntent::Browse(from)
            }));
        }
        button(
            ui,
            t,
            "Start",
            "Start create",
            create.file().is_some() && !running,
            CreateIntent::Start,
            out,
        )
        .on_hover_text("Make patches from the chosen sound (again: new candidates)")
        .on_disabled_hover_text(if running {
            "A job runs: cancel it first, or wait for it"
        } else {
            "Drop or choose a sound file first"
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            mode_switch(create.mode(), ui, t, out);
        });
    });
    if let Some(said) = create.said() {
        let text = format!("{} {said}", glyph::BAD);
        let shown = ui.add(
            Label::new(
                RichText::new(&text)
                    .font(t.text.label.clone())
                    .color(t.color.score.bad),
            )
            .wrap(),
        );
        labeled(&shown, Role::Label, &text);
    }
    if create.browsing() {
        super::browser::show(create, ui, t, out);
        return;
    }
    let Some(view) = create.view().cloned() else {
        return;
    };
    super::drop_zone::findings(&view, ui, t);
    ui.add_space(t.space.tight);
    super::progress::show(create, &view, ui, t, out);
    if !view.candidates.is_empty() {
        ui.add_space(t.space.tight);
        super::tiles::show(&view, create.selected(), ui, t, out);
        if let Some(branch) = create.selected() {
            ui.add_space(t.space.tight);
            super::audition::show(&view, branch, create.has_intake(), ui, t, out);
        }
    }
    if !view.notes.is_empty() {
        ui.add_space(t.space.tight);
        for note in &view.notes {
            // A model or bank path is cut to its file name; the note as the shell wrote it is the hover (lane UIP).
            let short = short_note(note);
            let shown = ui.add(
                Label::new(
                    RichText::new(short.as_deref().unwrap_or(note))
                        .font(t.text.label.clone())
                        .color(t.color.text.dimmed),
                )
                .wrap(),
            );
            if short.is_some() {
                shown.on_hover_text(note);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::short_note;

    #[test]
    fn a_banks_and_a_models_path_is_cut_to_its_file_name() {
        for (note, short) in [
            (
                "k-NN bank: /home/u/Documents/enth/Models/enth-bank-v1.bin",
                "k-NN bank: enth-bank-v1.bin",
            ),
            (
                "S2a bank: /home/u/Documents/enth/Models/enth-bank-v2.bin (20000 entries)",
                "S2a bank: enth-bank-v2.bin (20000 entries)",
            ),
            (
                "model: propose-v0-b from /home/u/.clap/enth-model-propose-v0-b.bin (8 hypotheses, output layout 1, 0.48 GFLOP per inference)",
                "model: propose-v0-b from enth-model-propose-v0-b.bin (8 hypotheses, output layout 1, 0.48 GFLOP per inference)",
            ),
            (
                "the model file /m/a.bin was refused (bank_format: x): y",
                "the model file a.bin was refused (bank_format: x): y",
            ),
        ] {
            assert_eq!(short_note(note).as_deref(), Some(short), "{note}");
        }
    }

    #[test]
    fn folders_with_spaces_and_windows_paths_are_cut_too() {
        assert_eq!(
            short_note("k-NN bank: /home/u/My Documents/enth/Models/enth-bank-v1.bin").as_deref(),
            Some("k-NN bank: enth-bank-v1.bin")
        );
        assert_eq!(
            short_note("S2a bank: C:\\Users\\me\\Documents\\enth\\enth-bank-v2.bin (7 entries)")
                .as_deref(),
            Some("S2a bank: enth-bank-v2.bin (7 entries)")
        );
        assert_eq!(
            short_note("two: (/a/b/x.bin) and /c d/y.bin.").as_deref(),
            Some("two: (x.bin) and y.bin.")
        );
    }

    #[test]
    fn other_notes_are_left_as_they_are() {
        for note in [
            "objective: logmel-pool85-robust-guard/1",
            "mode: quality (at most 128000 renders and 900 s)",
            "stopped at the time cap: the candidates are the best so far",
            // A file name alone, a longer extension and a folder have no path to cut.
            "no S2a bank (enth-bank-v2.bin) found: the starts hold no S2a neighbours",
            "see /home/u/enth-bank.binary",
            "looked at /home/u/Documents/enth/Models",
            // The places a file was looked for are what the note says.
            "no k-NN bank (enth-bank-v1.bin) found (looked in /home/u/.clap/enth-bank-v1.bin, /home/u/Documents/enth/Models/enth-bank-v1.bin): running on the heuristic and the templates",
            "",
        ] {
            assert_eq!(short_note(note), None, "{note}");
        }
    }
}
