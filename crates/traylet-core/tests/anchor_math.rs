use traylet_core::anchor::{compute_popover_origin, infer_anchor_side, AnchorSide, RectI32, SizeI32};

#[test]
fn windows_bottom_right_taskbar_clamps_inside_work_area() {
    // 1920x1080 physical, taskbar at bottom (work_area height 1008), icon near bottom-right corner
    let work_area = RectI32 {
        x: 0,
        y: 0,
        width: 1920,
        height: 1008,
    };
    let icon = RectI32 {
        x: 1840,
        y: 1016,
        width: 32,
        height: 32,
    };
    let popover = SizeI32 {
        width: 510,
        height: 660,
    };
    let pos = compute_popover_origin(icon, popover, work_area, AnchorSide::Bottom, 18);

    // Must sit above taskbar with 18px margin and stay inside right edge (1920 - 18 - 510 = 1392)
    assert_eq!(pos.x, 1392);
    assert_eq!(pos.y, 1008 - 18 - 660);
    assert!(pos.x >= work_area.x);
    assert!(pos.y >= work_area.y);
    assert!(pos.x + popover.width <= work_area.x + work_area.width);
    assert!(pos.y + popover.height <= work_area.y + work_area.height);
}

#[test]
fn macos_top_menu_bar_centers_below_icon_and_clamps_right_edge() {
    // 1440x900 @ 2.0x -> 2880x1800 physical, menu bar top height 50px
    let work_area = RectI32 {
        x: 0,
        y: 50,
        width: 2880,
        height: 1750,
    };
    let icon = RectI32 {
        x: 2780,
        y: 6,
        width: 48,
        height: 36,
    };
    let popover = SizeI32 {
        width: 680,
        height: 920,
    };
    let pos = compute_popover_origin(icon, popover, work_area, AnchorSide::Top, 12);

    assert_eq!(pos.x, 2880 - 12 - 680);
    assert_eq!(pos.y, 50 + 12);
}

#[test]
fn secondary_negative_monitor_never_overflows_onto_primary() {
    // Secondary monitor on the left: x from -1920 to 0
    let work_area = RectI32 {
        x: -1920,
        y: 40,
        width: 1920,
        height: 1040,
    };
    let icon = RectI32 {
        x: -40,
        y: 4,
        width: 24,
        height: 24,
    };
    let popover = SizeI32 {
        width: 340,
        height: 460,
    };
    let pos = compute_popover_origin(icon, popover, work_area, AnchorSide::Top, 12);

    assert!(pos.x >= -1920);
    assert!(pos.x + popover.width <= -12);
    assert_eq!(pos.y, 40 + 12);
}

#[test]
fn left_and_right_vertical_taskbars_place_beside_icon_within_work_area() {
    let popover = SizeI32 {
        width: 340,
        height: 440,
    };

    let left_work = RectI32 {
        x: 72,
        y: 0,
        width: 1848,
        height: 1080,
    };
    let left_icon = RectI32 {
        x: 16,
        y: 960,
        width: 36,
        height: 36,
    };
    let left_pos = compute_popover_origin(left_icon, popover, left_work, AnchorSide::Left, 12);
    assert_eq!(left_pos.x, 72 + 12);
    assert!(left_pos.y + popover.height <= 1080 - 12);

    let right_work = RectI32 {
        x: 0,
        y: 0,
        width: 1848,
        height: 1080,
    };
    let right_icon = RectI32 {
        x: 1868,
        y: 960,
        width: 36,
        height: 36,
    };
    let right_pos = compute_popover_origin(right_icon, popover, right_work, AnchorSide::Right, 12);
    assert_eq!(right_pos.x, 1848 - 12 - 340);
    assert!(right_pos.y + popover.height <= 1080 - 12);
}

#[test]
fn infer_anchor_side_prefers_icon_position_over_larger_dock_gap() {
    let monitor = RectI32 {
        x: 0,
        y: 0,
        width: 2880,
        height: 1800,
    };
    // macOS: 50px top menu bar + 140px bottom Dock -> Dock gap is larger than menu bar gap.
    let macos_work = RectI32 {
        x: 0,
        y: 50,
        width: 2880,
        height: 1610,
    };
    let menu_bar_icon = RectI32 {
        x: 2600,
        y: 8,
        width: 44,
        height: 36,
    };
    assert_eq!(
        infer_anchor_side(monitor, macos_work, menu_bar_icon),
        AnchorSide::Top
    );

    // Windows bottom taskbar
    let win_monitor = RectI32 {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let win_work = RectI32 {
        x: 0,
        y: 0,
        width: 1920,
        height: 1008,
    };
    let win_icon = RectI32 {
        x: 1840,
        y: 1020,
        width: 32,
        height: 32,
    };
    assert_eq!(
        infer_anchor_side(win_monitor, win_work, win_icon),
        AnchorSide::Bottom
    );

    // Auto-hidden taskbar fallback uses vertical half
    assert_eq!(
        infer_anchor_side(
            win_monitor,
            win_monitor,
            RectI32 {
                x: 1800,
                y: 1040,
                width: 32,
                height: 32,
            }
        ),
        AnchorSide::Bottom
    );
}
