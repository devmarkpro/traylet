/// Integer screen rectangle in physical or logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI32 {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Integer 2D size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeI32 {
    pub width: i32,
    pub height: i32,
}

/// Integer 2D point in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointI32 {
    pub x: i32,
    pub y: i32,
}

/// Edge where the OS taskbar or menu bar sits relative to the work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorSide {
    Top,
    Bottom,
    Left,
    Right,
}

/// Detect which edge of the monitor holds the taskbar/menu bar by checking the
/// icon's position relative to `work_area`, falling back to work-area gaps and
/// vertical half when auto-hidden.
pub fn infer_anchor_side(monitor: RectI32, work_area: RectI32, icon_rect: RectI32) -> AnchorSide {
    let icon_cx = icon_rect.x + icon_rect.width / 2;
    let icon_cy = icon_rect.y + icon_rect.height / 2;

    if icon_cy < work_area.y {
        return AnchorSide::Top;
    }
    if icon_cy >= work_area.y + work_area.height {
        return AnchorSide::Bottom;
    }
    if icon_cx < work_area.x {
        return AnchorSide::Left;
    }
    if icon_cx >= work_area.x + work_area.width {
        return AnchorSide::Right;
    }

    let top_gap = work_area.y.saturating_sub(monitor.y);
    let bottom_gap = (monitor.y + monitor.height).saturating_sub(work_area.y + work_area.height);
    let left_gap = work_area.x.saturating_sub(monitor.x);
    let right_gap = (monitor.x + monitor.width).saturating_sub(work_area.x + work_area.width);

    let max_gap = top_gap.max(bottom_gap).max(left_gap).max(right_gap);
    if max_gap > 0 {
        if max_gap == top_gap {
            return AnchorSide::Top;
        }
        if max_gap == bottom_gap {
            return AnchorSide::Bottom;
        }
        if max_gap == left_gap {
            return AnchorSide::Left;
        }
        return AnchorSide::Right;
    }

    // Fallback when taskbar auto-hides: use icon position relative to work_area center.
    let work_cy = work_area.y + work_area.height / 2;
    if icon_cy <= work_cy {
        AnchorSide::Top
    } else {
        AnchorSide::Bottom
    }
}

/// Compute a clamped top-left popover origin inside `work_area` with `edge_margin` clearance.
pub fn compute_popover_origin(
    icon_rect: RectI32,
    popover_size: SizeI32,
    work_area: RectI32,
    side: AnchorSide,
    edge_margin: i32,
) -> PointI32 {
    let margin = edge_margin.max(0);
    let min_x = work_area.x.saturating_add(margin);
    let max_x = (work_area.x + work_area.width)
        .saturating_sub(popover_size.width)
        .saturating_sub(margin)
        .max(min_x);
    let min_y = work_area.y.saturating_add(margin);
    let max_y = (work_area.y + work_area.height)
        .saturating_sub(popover_size.height)
        .saturating_sub(margin)
        .max(min_y);

    let icon_cx = icon_rect.x.saturating_add(icon_rect.width / 2);
    let icon_cy = icon_rect.y.saturating_add(icon_rect.height / 2);

    let (raw_x, raw_y) = match side {
        AnchorSide::Top => (
            icon_cx.saturating_sub(popover_size.width / 2),
            work_area.y.saturating_add(margin),
        ),
        AnchorSide::Bottom => (
            icon_cx.saturating_sub(popover_size.width / 2),
            (work_area.y + work_area.height)
                .saturating_sub(popover_size.height)
                .saturating_sub(margin),
        ),
        AnchorSide::Left => (
            work_area.x.saturating_add(margin),
            icon_cy.saturating_sub(popover_size.height / 2),
        ),
        AnchorSide::Right => (
            (work_area.x + work_area.width)
                .saturating_sub(popover_size.width)
                .saturating_sub(margin),
            icon_cy.saturating_sub(popover_size.height / 2),
        ),
    };

    PointI32 {
        x: raw_x.clamp(min_x, max_x),
        y: raw_y.clamp(min_y, max_y),
    }
}
