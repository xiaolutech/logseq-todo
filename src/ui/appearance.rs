#[cfg(any(test, target_os = "macos"))]
mod about;
mod bindings;
mod chrome;
mod heading;
mod list;
mod release_notes;
mod settings;

use super::Group;

pub(in crate::ui) const MACOS_TITLEBAR: bool = cfg!(target_os = "macos");

fn page_label(task: &logseq_todo::tasks::Task, locale: crate::locale::Locale) -> String {
    task.journal_date()
        .map_or_else(|| task.page().to_owned(), |date| locale.journal(date))
}

/// A graph path as the app writes it down: `~` stands for the home directory.
pub(in crate::ui) fn home_path(root: &std::path::Path) -> String {
    directories::BaseDirs::new()
        .and_then(|base| root.strip_prefix(base.home_dir()).ok())
        .map_or_else(
            || root.display().to_string(),
            |path| std::path::Path::new("~").join(path).display().to_string(),
        )
}

pub(super) fn apply_theme(dark: bool, window: &mut gpui::Window, cx: &mut gpui::App) {
    use crate::ui::theme::{Palette, Tokens, mixed_color};
    use gpui::rgb;
    use gpui_component::{Theme, ThemeMode};

    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        Some(window),
        cx,
    );
    let p = Palette::new(dark);
    Theme::update(cx, |theme| {
        theme.radius = Tokens::RADIUS_MD;
        let colors = &mut theme.colors;
        colors.background = rgb(p.canvas).into();
        colors.foreground = rgb(p.ink).into();
        colors.border = rgb(p.line).into();
        colors.input = rgb(p.line).into();
        colors.muted = rgb(p.panel).into();
        colors.muted_foreground = rgb(p.muted).into();
        colors.accent = rgb(p.selected).into();
        colors.accent_foreground = rgb(p.blue_ink).into();
        colors.primary = rgb(p.blue).into();
        colors.primary_foreground = rgb(p.button_ink).into();
        colors.primary_hover = rgb(mixed_color(p.blue, p.ink, 0.12)).into();
        colors.primary_active = rgb(mixed_color(p.blue, p.ink, 0.22)).into();
        colors.button_primary = colors.primary;
        colors.button_primary_foreground = colors.primary_foreground;
        colors.button_primary_hover = colors.primary_hover;
        colors.button_primary_active = colors.primary_active;
        colors.button = rgb(p.canvas).into();
        colors.button_foreground = rgb(p.ink).into();
        colors.button_hover = rgb(p.hover).into();
        colors.button_active = rgb(p.selected).into();
        colors.popover = rgb(p.canvas).into();
        colors.popover_foreground = rgb(p.ink).into();
        colors.list = rgb(p.canvas).into();
        colors.list_hover = rgb(p.hover).into();
        colors.list_active = rgb(p.selected).into();
        colors.ring = rgb(p.blue).into();
        colors.selection = rgb(p.selected).into();
        colors.link = rgb(p.link).into();
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Section {
        section: Group,
        first: usize,
        count: usize,
        gap: bool,
    },
    Activity {
        known: bool,
        gap: bool,
    },
    Task {
        index: usize,
    },
    Completed(usize),
}

impl Entry {
    pub(super) fn task_index(self) -> Option<usize> {
        match self {
            Self::Task { index } => Some(index),
            _ => None,
        }
    }

    /// The task index this entry stands for, and whether it stands for a section header.
    pub(super) fn anchor(self) -> Option<(usize, bool)> {
        match self {
            Self::Task { index } => Some((index, false)),
            Self::Section { first, .. } => Some((first, true)),
            _ => None,
        }
    }
}
