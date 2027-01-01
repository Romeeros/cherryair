use super::{OverlayMode, OverlaySize};
use windows_sys::Win32::Foundation::RECT;

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub origin: (i32, i32),
    pub anchor: (i32, i32),
    pub size: OverlaySize,
    pub diameter: i32,
    pub opens_up: bool,
}

impl Placement {
    pub fn anchor_at(self, (x, y): (i32, i32)) -> (i32, i32) {
        (
            self.anchor.0 + (x - self.origin.0),
            self.anchor.1 + (y - self.origin.1),
        )
    }
}

pub(super) fn layout(
    mode: OverlayMode,
    work: RECT,
    scale: f64,
    anchor: Option<(i32, i32)>,
) -> Placement {
    let px = |logical: f64| ((logical * scale).round() as i32).max(1);
    let (width, height, diameter) = match mode {
        OverlayMode::Expanded => (480., 592., 42.),
        OverlayMode::Compact => (308., 50., 50.),
        OverlayMode::Logo => (50., 50., 50.),
        OverlayMode::Player => (320., 50., 34.),
    };
    let work_width = (work.right - work.left).max(1);
    let work_height = (work.bottom - work.top).max(1);
    let right = work.left + work_width;
    let bottom = work.top + work_height;
    let mut width = px(width).min(work_width);
    let mut height = px(height).min(work_height);
    if mode == OverlayMode::Logo {
        width = width.min(height);
        height = width;
    }
    let header_height = px(50.).min(work_height);
    let badge_width = header_height.min(work_width);
    let (anchor_x, anchor_y) = anchor.unwrap_or((work.left + work_width / 2, work.top + px(12.)));
    let anchor_x = anchor_x.clamp(work.left + badge_width / 2, right - (badge_width + 1) / 2);
    let anchor_y = anchor_y.clamp(work.top, bottom - header_height);
    let below = bottom - anchor_y;
    let above = anchor_y - work.top + header_height;
    let opens_up = mode == OverlayMode::Expanded && height > below && above > below;
    height = height.min(if opens_up { above } else { below });
    let x = (anchor_x - width / 2).clamp(work.left, right - width);
    let y = if opens_up {
        anchor_y + header_height - height
    } else {
        anchor_y
    };
    Placement {
        origin: (x, y),
        anchor: (anchor_x, anchor_y),
        size: OverlaySize { width, height },
        diameter: px(diameter).min(width).min(height),
        opens_up,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    #[test]
    fn logo_is_square_at_windows_display_scales() {
        for (scale, expected) in [(1.0, 50), (1.25, 63), (1.5, 75), (2.0, 100)] {
            let logo = layout(OverlayMode::Logo, WORK, scale, None);
            assert_eq!(
                logo.size,
                OverlaySize {
                    width: expected,
                    height: expected
                }
            );
            assert_eq!(logo.diameter, expected);
        }
    }

    #[test]
    fn opening_below_the_dragged_badge_preserves_its_position() {
        let logo = layout(OverlayMode::Logo, WORK, 1.0, None);
        let dragged = (400, 320);
        let opened = layout(
            OverlayMode::Expanded,
            WORK,
            1.0,
            Some(logo.anchor_at(dragged)),
        );
        assert!(!opened.opens_up);
        assert_eq!(opened.origin, (185, 320));
        assert_eq!(opened.size.height, 592);
        let closed = layout(
            OverlayMode::Logo,
            WORK,
            1.0,
            Some(opened.anchor_at(opened.origin)),
        );
        assert_eq!(closed.origin, dragged);
    }

    #[test]
    fn opening_near_the_bottom_keeps_the_header_at_the_badge() {
        let badge = (100, 950);
        let opened = layout(OverlayMode::Expanded, WORK, 1.0, Some(badge));
        assert!(opened.opens_up);
        assert_eq!(opened.origin.0, WORK.left);
        assert_eq!(opened.origin.1 + opened.size.height - 50, badge.1);
        let closed = layout(
            OverlayMode::Logo,
            WORK,
            1.0,
            Some(opened.anchor_at(opened.origin)),
        );
        assert_eq!(closed.origin, (75, 950));
    }

    #[test]
    fn the_music_capsule_expands_width_without_moving_the_badge_anchor() {
        let anchor = Some((120, 990));
        let logo = layout(OverlayMode::Logo, WORK, 1.0, anchor);
        let player = layout(OverlayMode::Player, WORK, 1.0, Some(logo.anchor));
        assert_eq!(
            player.size,
            OverlaySize {
                width: 320,
                height: 50
            }
        );
        assert_eq!(player.anchor, logo.anchor);
        assert_eq!(player.origin.1, logo.origin.1);
        assert_eq!(
            layout(OverlayMode::Logo, WORK, 1.0, Some(player.anchor)).origin,
            logo.origin
        );
    }

    #[test]
    fn panel_is_clamped_to_the_dragged_monitor_at_high_dpi() {
        let work = RECT {
            left: -1280,
            top: -90,
            right: 0,
            bottom: 510,
        };
        let frame = layout(OverlayMode::Expanded, work, 1.5, Some((-160, 360)));
        assert!(frame.opens_up);
        assert_eq!(frame.origin, (-720, -90));
        assert_eq!(
            frame.size,
            OverlaySize {
                width: 720,
                height: 525
            }
        );
        let logo = layout(OverlayMode::Logo, work, 1.5, Some(frame.anchor));
        assert_eq!(logo.origin, (-197, 360));
    }
}
