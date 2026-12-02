use gpui::{Rgba, rgb};
use logseq_graph::domain::{Priority, TaskMarker};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub(super) canvas: u32,
    pub(super) rail: u32,
    pub(super) panel: u32,
    pub(super) line: u32,
    pub(super) ink: u32,
    pub(super) muted: u32,
    pub(super) faint: u32,
    pub(super) hover: u32,
    pub(super) selected: u32,
    pub(super) rail_ink: u32,
    pub(super) rail_line: u32,
    pub(super) rail_selected: u32,
    pub(super) rail_selected_ink: u32,
    pub(super) blue: u32,
    pub(super) blue_tint: u32,
    pub(super) blue_ink: u32,
    pub(super) button_ink: u32,
    pub(super) red: u32,
    pub(super) priority_a: u32,
    pub(super) priority_c: u32,
    pub(super) link: u32,
    pub(super) green: u32,
    pub(super) amber: u32,
    pub(super) warning_ink: u32,
}

impl Palette {
    pub(super) fn new(dark: bool) -> Self {
        if dark {
            Self {
                canvas: 0x17202d,
                rail: 0x121a26,
                panel: 0x1d2939,
                line: 0x2d3b4d,
                ink: 0xe5ecf6,
                muted: 0xa5b4c8,
                faint: 0x93a4bb,
                hover: 0x1f2c3e,
                selected: 0x243956,
                rail_ink: 0xbdcbe0,
                rail_line: 0x253246,
                rail_selected: 0x263c5c,
                rail_selected_ink: 0xc8ddff,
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
                rail: 0xf2f5fa,
                panel: 0xf7f9fc,
                line: 0xe2e8f0,
                ink: 0x202c40,
                muted: 0x65758b,
                faint: 0x6b7b90,
                hover: 0xf4f7fc,
                selected: 0xeaf1ff,
                rail_ink: 0x475973,
                rail_line: 0xe2e8f0,
                rail_selected: 0xe1eaff,
                rail_selected_ink: 0x2855b0,
                blue: 0x3568d4,
                blue_tint: 0xeaf1ff,
                blue_ink: 0x2855b0,
                button_ink: 0xffffff,
                red: 0xc34148,
                priority_a: 0xc34148,
                priority_c: 0x3568d4,
                link: 0x3568d4,
                green: 0x258477,
                amber: 0xb87512,
                warning_ink: 0x975b09,
            }
        }
    }

    pub(super) fn priority(self, priority: Priority) -> u32 {
        match priority {
            Priority::A => self.priority_a,
            Priority::B => self.amber,
            Priority::C => self.priority_c,
        }
    }

    pub(super) fn status(self, status: TaskMarker) -> u32 {
        match status {
            TaskMarker::Doing | TaskMarker::InProgress | TaskMarker::Now => self.blue,
            TaskMarker::Done => self.green,
            TaskMarker::Wait | TaskMarker::Waiting => self.amber,
            _ => self.faint,
        }
    }

    pub(super) fn pill_border(self, status: TaskMarker) -> u32 {
        match status {
            TaskMarker::Doing
            | TaskMarker::InProgress
            | TaskMarker::Waiting
            | TaskMarker::Wait
            | TaskMarker::Done => mixed_color(self.canvas, self.status(status), 0.4),
            TaskMarker::Now => mixed_color(self.canvas, self.blue, 0.1),
            _ => self.line,
        }
    }
}

pub(super) fn mix(from: u32, to: u32, progress: f32) -> Rgba {
    rgb(mixed_color(from, to, progress))
}

pub(super) fn mixed_color(from: u32, to: u32, progress: f32) -> u32 {
    let channel = |shift: u32| {
        let start = ((from >> shift) & 255u32) as f32;
        let end = ((to >> shift) & 255u32) as f32;
        ((start + (end - start) * progress).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}
