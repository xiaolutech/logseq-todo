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
                canvas: 0x121416,
                rail: 0x0d0e11,
                panel: 0x191b1d,
                line: 0x252729,
                ink: 0xe3e5e8,
                muted: 0x8c8f95,
                faint: 0x8c8f95,
                hover: 0x191b1d,
                selected: 0x1a2532,
                rail_ink: 0xccced1,
                rail_line: 0x1c1d1f,
                rail_selected: 0x202225,
                rail_selected_ink: 0xeceff2,
                blue: 0x64a1ee,
                blue_tint: 0x202f42,
                blue_ink: 0xbddaff,
                button_ink: 0x0f1216,
                red: 0xf66d67,
                priority_a: 0xf66d67,
                priority_c: 0x6da9e7,
                link: 0x7eb1f3,
                green: 0x72c298,
                amber: 0xf2af48,
                warning_ink: 0xf2af48,
            }
        } else {
            Self {
                canvas: 0xfdfcf9,
                rail: 0xf7f5f1,
                panel: 0xffffff,
                line: 0xe6e4e1,
                ink: 0x221e1a,
                muted: 0x75716b,
                faint: 0x75716b,
                hover: 0xf6f5f2,
                selected: 0xe6effc,
                rail_ink: 0x312d28,
                rail_line: 0xe6e4e1,
                rail_selected: 0xe7e4df,
                rail_selected_ink: 0x191511,
                blue: 0x2971c6,
                blue_tint: 0xe2ecf9,
                blue_ink: 0x0e3a6d,
                button_ink: 0xfcfcfc,
                red: 0xd02c2a,
                priority_a: 0xd73431,
                priority_c: 0x347ec4,
                link: 0x2063b0,
                green: 0x31835d,
                amber: 0xdd881b,
                warning_ink: 0x8c420b,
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
