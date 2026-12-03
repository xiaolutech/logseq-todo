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
    pub(in crate::ui) rail_selected: u32,
    pub(in crate::ui) rail_selected_ink: u32,
    pub(in crate::ui) blue: u32,
    pub(in crate::ui) blue_tint: u32,
    pub(in crate::ui) blue_ink: u32,
    pub(in crate::ui) button_ink: u32,
    pub(in crate::ui) red: u32,
    pub(in crate::ui) priority_a: u32,
    pub(in crate::ui) priority_c: u32,
    pub(in crate::ui) link: u32,
    pub(in crate::ui) green: u32,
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
                rail_selected: 0x0a64e6,
                rail_selected_ink: 0xffffff,
                blue: 0x8db6ff,
                blue_tint: 0x263c5c,
                blue_ink: 0xc8ddff,
                button_ink: 0x17202d,
                red: 0xf66d67,
                priority_a: 0xf66d67,
                priority_c: 0x6da9e7,
                link: 0x9bbfff,
                green: 0x77cbbb,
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
                rail_selected: 0x0a64e6,
                rail_selected_ink: 0xffffff,
                blue: 0x0a64e6,
                blue_tint: 0xe7effc,
                blue_ink: 0x0a64e6,
                button_ink: 0xffffff,
                red: 0xc9302c,
                priority_a: 0xc9302c,
                priority_c: 0x0a64e6,
                link: 0x0a64e6,
                green: 0x2e8b57,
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
