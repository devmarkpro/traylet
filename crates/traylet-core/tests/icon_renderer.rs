use traylet_core::icon::{
    render_hindsight_icon, render_neutral_icon, render_workhours_icon, HindsightBadgeStatus,
    HindsightIconState, IconTheme, RgbaIcon, TrayletNeutralIconState, WorkHoursIconState,
};

fn has_red_dominant_pixel(icon: &RgbaIcon) -> bool {
    icon.rgba.as_chunks::<4>().0.iter().any(|px| {
        let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
        a > 120 && r > 180 && r > g.saturating_add(60) && r > b.saturating_add(60)
    })
}

fn mean_alpha(icon: &RgbaIcon) -> f64 {
    let sum: u64 = icon
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| u64::from(px[3]))
        .sum();
    sum as f64 / (icon.width as f64 * icon.height as f64)
}

#[test]
fn workhours_icon_renders_exact_rgba_dimensions_and_varies_by_state() {
    let online = render_workhours_icon(
        32,
        IconTheme::DarkTaskbar,
        WorkHoursIconState {
            progress: 0.5,
            goal_met: false,
            paused: false,
            online: true,
        },
    );
    let paused = render_workhours_icon(
        32,
        IconTheme::DarkTaskbar,
        WorkHoursIconState {
            progress: 0.5,
            goal_met: false,
            paused: true,
            online: false,
        },
    );
    let met = render_workhours_icon(
        32,
        IconTheme::DarkTaskbar,
        WorkHoursIconState {
            progress: 1.0,
            goal_met: true,
            paused: false,
            online: true,
        },
    );

    assert_eq!(online.width, 32);
    assert_eq!(online.height, 32);
    assert_eq!(online.rgba.len(), 32 * 32 * 4);
    assert_ne!(online.rgba, paused.rgba);
    assert_ne!(online.rgba, met.rgba);
}

#[test]
fn hindsight_icon_alarming_draws_red_pixels_and_offline_dims_alpha() {
    let alarm = render_hindsight_icon(
        32,
        IconTheme::DarkTaskbar,
        HindsightIconState {
            status: HindsightBadgeStatus::Alarming,
            queue_count: 0,
            show_queue_badge: true,
        },
    );
    let offline = render_hindsight_icon(
        32,
        IconTheme::DarkTaskbar,
        HindsightIconState {
            status: HindsightBadgeStatus::Offline,
            queue_count: 0,
            show_queue_badge: true,
        },
    );
    let busy_one = render_hindsight_icon(
        32,
        IconTheme::DarkTaskbar,
        HindsightIconState {
            status: HindsightBadgeStatus::Busy,
            queue_count: 1,
            show_queue_badge: true,
        },
    );
    let busy_nine = render_hindsight_icon(
        32,
        IconTheme::DarkTaskbar,
        HindsightIconState {
            status: HindsightBadgeStatus::Busy,
            queue_count: 9,
            show_queue_badge: true,
        },
    );
    let busy_processing_only = render_hindsight_icon(
        32,
        IconTheme::DarkTaskbar,
        HindsightIconState {
            status: HindsightBadgeStatus::Busy,
            queue_count: 0,
            show_queue_badge: false,
        },
    );
    let idle = render_hindsight_icon(
        32,
        IconTheme::DarkTaskbar,
        HindsightIconState {
            status: HindsightBadgeStatus::Idle,
            queue_count: 0,
            show_queue_badge: true,
        },
    );

    assert_eq!(alarm.rgba.len(), 32 * 32 * 4);
    assert!(has_red_dominant_pixel(&alarm));
    assert!(mean_alpha(&offline) < mean_alpha(&alarm));
    assert_ne!(busy_one.rgba, offline.rgba);
    assert_ne!(busy_one.rgba, busy_nine.rgba);
    assert_ne!(busy_processing_only.rgba, idle.rgba);
}

#[test]
fn neutral_icon_renders_at_16_24_32_44px() {
    for size in [16_u32, 24, 32, 44] {
        let icon = render_neutral_icon(
            size,
            IconTheme::LightTaskbar,
            TrayletNeutralIconState::default(),
        );
        assert_eq!(icon.width, size);
        assert_eq!(icon.height, size);
        assert_eq!(icon.rgba.len(), (size * size * 4) as usize);
        assert!(mean_alpha(&icon) > 1.0);
    }
}
