use gpui::{Rgba, rgb};
use logseq_graph::domain::{Priority, TaskMarker};

#[derive(Clone, Copy)]
pub(in crate::ui) struct Palette {
    pub(in crate::ui) canvas: u32,
    pub(in crate::ui) rail: u32,
    pub(in crate::ui) panel: u32,
    pub(in crate::ui) line: u32,
    pub(in crate::ui) ink: u32,
    pub(in crate::ui) muted: u32,
    pub(in crate::ui) faint: u32,
    pub(in crate::ui) hover: u32,
    pub(in crate::ui) selected: u32,
    pub(in crate::ui) rail_ink: u32,
    pub(in crate::ui) rail_line: u32,
    pub(in crate::ui) blue: u32,
    pub(in crate::ui) blue_tint: u32,
    pub(in crate::ui) blue_ink: u32,
    pub(in crate::ui) button_ink: u32,
    pub(in crate::ui) red: u32,
    pub(in crate::ui) priority_a: u32,
    pub(in crate::ui) priority_c: u32,
    pub(in crate::ui) link: u32,
    pub(in crate::ui) green: u32,
    pub(in crate::ui) green_ink: u32,
    pub(in crate::ui) amber: u32,
    pub(in crate::ui) warning_ink: u32,
}

impl Palette {
    pub(in crate::ui) fn new(dark: bool) -> Self {
        if dark {
            Self {
                canvas: 0x1c1c1e,
                rail: 0x252529,
                panel: 0x2c2c2e,
                line: 0x3a3a3e,
                ink: 0xf2f2f7,
                muted: 0xaeaeb2,
                faint: 0x98989e,
                hover: 0x29292c,
                selected: 0x203655,
                rail_ink: 0xe5e5ea,
                rail_line: 0x3a3a3e,
                blue: 0x8db6ff,
                blue_tint: 0x263c5c,
                blue_ink: 0xc8ddff,
                button_ink: 0x17202d,
                red: 0xf66d67,
                priority_a: 0xf66d67,
                priority_c: 0x6da9e7,
                link: 0x9bbfff,
                green: 0x77cbbb,
                green_ink: 0x77cbbb,
                amber: 0xf2af48,
                warning_ink: 0xf2af48,
            }
        } else {
            Self {
                canvas: 0xffffff,
                rail: 0xf0f1f6,
                panel: 0xf5f5f7,
                line: 0xe5e5ea,
                ink: 0x1d1d1f,
                muted: 0x6e6e73,
                faint: 0x8e8e93,
                hover: 0xf6f6f7,
                selected: 0xe7effc,
                rail_ink: 0x1d1d1f,
                rail_line: 0xd8d8de,
                blue: 0x0a64e6,
                blue_tint: 0xe7effc,
                blue_ink: 0x0a64e6,
                button_ink: 0xffffff,
                red: 0xc9302c,
                priority_a: 0xc9302c,
                priority_c: 0x0a64e6,
                link: 0x0a64e6,
                green: 0x2e8b57,
                green_ink: 0x216640,
                amber: 0xb8530a,
                warning_ink: 0xb8530a,
            }
        }
    }

    pub(in crate::ui) fn priority(self, priority: Priority) -> u32 {
        match priority {
            Priority::A => self.priority_a,
            Priority::B => self.amber,
            Priority::C => self.priority_c,
        }
    }

    pub(in crate::ui) fn status(self, status: TaskMarker) -> u32 {
        match status {
            TaskMarker::Doing | TaskMarker::InProgress | TaskMarker::Now => self.blue,
            TaskMarker::Done => self.green,
            TaskMarker::Wait | TaskMarker::Waiting => self.amber,
            _ => self.faint,
        }
    }
}

pub(in crate::ui) fn mix(from: u32, to: u32, progress: f32) -> Rgba {
    rgb(mixed_color(from, to, progress))
}

pub(in crate::ui) fn mixed_color(from: u32, to: u32, progress: f32) -> u32 {
    let channel = |shift: u32| {
        let start = ((from >> shift) & 255u32) as f32;
        let end = ((to >> shift) & 255u32) as f32;
        ((start + (end - start) * progress).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// Visual constants shared across UI files, so the same radius, text size or
/// column width cannot drift between a task row and a calendar chip.
///
/// Values are intentional visual decisions, not layout accidents: changing one
/// changes the whole app, which is the point. Geometry that only one component
/// reads stays in that component (for example `Bullet::STEP`). Nothing here
/// differs between themes, so there is no dark/light split.
pub(in crate::ui) struct Tokens;

impl Tokens {
    // --- corner radius -------------------------------------------------------
    /// Small interactive surfaces: shortcut key caps, date chips, menu items.
    pub const RADIUS_SM: gpui::Pixels = gpui::px(4.);
    /// General elements: task rows, section strips, update banners.
    pub const RADIUS_MD: gpui::Pixels = gpui::px(6.);
    /// Cards and popups: page group cards, day popups.
    pub const RADIUS_LG: gpui::Pixels = gpui::px(8.);
    /// Page group cards and the task details panel.
    pub const RADIUS_XL: gpui::Pixels = gpui::px(12.);

    // --- text scale ----------------------------------------------------------
    /// Status pill marker and fine print.
    pub const TEXT_TINY: gpui::Pixels = gpui::px(9.);
    /// Sidebar version line and calendar chip dates.
    pub const TEXT_XSMALL: gpui::Pixels = gpui::px(10.);
    /// Task meta, navigation small labels, calendar chip titles.
    pub const TEXT_SMALL: gpui::Pixels = gpui::px(11.);
    /// Date fields, calendar day numbers, field labels, section header counts.
    pub const TEXT_BODY: gpui::Pixels = gpui::px(12.);
    /// Section headers, heading subtitles, navigation items.
    pub const TEXT_BODY_MEDIUM: gpui::Pixels = gpui::px(13.);
    /// Nested note body and outline detail text.
    pub const TEXT_DETAIL_SMALL: gpui::Pixels = gpui::px(14.);
    /// Task title.
    pub const TEXT_TITLE: gpui::Pixels = gpui::px(15.);
    /// Task details title.
    pub const TEXT_ZOOM_TITLE: gpui::Pixels = gpui::px(24.);
    /// View headings (`Today`, `Overdue` …).
    pub const TEXT_VIEW_HEADING: gpui::Pixels = gpui::px(28.);
    /// Calendar toolbar month label.
    pub const TEXT_CALENDAR_TOOLBAR: gpui::Pixels = gpui::px(30.);

    // --- spacing -------------------------------------------------------------
    /// Tiny gaps: hover control columns, meta chip separators.
    pub const SPACE_2: gpui::Pixels = gpui::px(2.);
    /// Small gaps: list section gaps, chip padding.
    pub const SPACE_4: gpui::Pixels = gpui::px(4.);
    /// Standard gaps between related items.
    pub const SPACE_6: gpui::Pixels = gpui::px(6.);
    /// Tight gaps between sibling controls.
    pub const SPACE_8: gpui::Pixels = gpui::px(8.);
    /// Comfortable gaps between sections.
    pub const SPACE_10: gpui::Pixels = gpui::px(10.);
    /// Default padding on cards and columns.
    pub const SPACE_12: gpui::Pixels = gpui::px(12.);
    // --- layout --------------------------------------------------------------
    /// Navigation rail width.
    pub const SIDEBAR_WIDTH: gpui::Pixels = gpui::px(240.);
    /// Task list content column width (mirrors the details column).
    pub const LIST_COLUMN_WIDTH: gpui::Pixels = gpui::px(748.);
    /// Task details content column width.
    pub const DETAILS_COLUMN_WIDTH: gpui::Pixels = gpui::px(768.);
    /// Top bar height on macOS.
    pub const TITLEBAR_HEIGHT: gpui::Pixels = gpui::px(34.);
    /// Left inset of the title bar drag region, to leave room for window controls.
    pub const TITLEBAR_LEFT_INSET: gpui::Pixels = gpui::px(80.);
    /// From this window width the Zoom opens beside the list instead of over it: the sidebar, a
    /// list of `ZOOM_LIST_MIN_WIDTH` and a pane wide enough for its field line.
    pub const ZOOM_PANE_MIN_WIDTH: gpui::Pixels = gpui::px(1180.);
    /// Narrowest the list gets beside the Zoom pane before a nested row's words stop fitting.
    pub const ZOOM_LIST_MIN_WIDTH: gpui::Pixels = gpui::px(460.);
    /// Narrowest the side Zoom pane can be dragged or nudged to.
    pub const ZOOM_PANE_MIN_WIDTH_PANE: gpui::Pixels = gpui::px(320.);
    /// Widest the side Zoom pane grows, unless the room or the list minimum is tighter.
    pub const ZOOM_PANE_MAX_WIDTH: gpui::Pixels = gpui::px(760.);
    /// At most this share of the room beside the sidebar goes to the side Zoom pane.
    pub const ZOOM_PANE_MAX_FRACTION: f32 = 0.60;
    /// The default share of the room beside the sidebar the side Zoom pane takes.
    pub const ZOOM_PANE_DEFAULT_FRACTION: f32 = 0.55;
    /// How far one keyboard nudge moves the side Zoom pane divider.
    pub const ZOOM_PANE_KEY_STEP: gpui::Pixels = gpui::px(16.);
    /// Narrow viewport breakpoint: below it, tasks indent less.
    pub const NARROW_VIEWPORT_WIDTH: gpui::Pixels = gpui::px(1040.);
    /// In split mode, the list column is this narrow before deep nesting crowds out the title.
    /// Kept separate from `NARROW_VIEWPORT_WIDTH`, which describes a whole viewport.
    pub const ZOOM_LIST_NARROW_WIDTH: gpui::Pixels = gpui::px(600.);
    /// Narrow column used by the calendar filter area and the opening-graph path hint.
    pub const NARROW_COLUMN_WIDTH: gpui::Pixels = gpui::px(320.);
}
