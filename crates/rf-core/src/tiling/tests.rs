use std::time::Instant;

use super::bsp::BspTree;
use super::layout_engine::{
    Direction, Gaps, LayoutKind, LayoutParams, MinSize, Placement, Rect, SplitAxis, WindowId,
    WorkspaceId, compute_linear_layout,
};
use super::window_rules::{RuleAction, WindowDescriptor, WindowRule, WindowRuleEngine};
use super::*;

fn w(id: isize) -> WindowId {
    WindowId(id)
}

fn assert_no_overlaps(placements: &[Placement], bounds: Rect) {
    for (i, p) in placements.iter().enumerate() {
        assert!(p.rect.is_valid(), "invalid rect {:?}", p.rect);
        assert!(
            bounds.covers(p.rect),
            "placement {:?} escaped bounds {:?}",
            p.rect,
            bounds
        );
        for other in &placements[i + 1..] {
            assert!(
                !p.rect.intersects(other.rect),
                "overlap between {:?} ({:?}) and {:?} ({:?})",
                p.window,
                p.rect,
                other.window,
                other.rect
            );
        }
    }
}

#[test]
fn all_seven_layouts_produce_deterministic_non_overlapping_rects() {
    let area = Rect::from_xywh(0, 0, 1920, 1080);
    let gaps = Gaps::uniform(10, 16, false);
    let wins = [w(1), w(2), w(3), w(4), w(5)];
    let params = LayoutParams {
        area,
        gaps,
        min_size: MinSize { width: 120, height: 80 },
        master_ratio: 0.6,
        master_count: 1,
        spiral_ratio: 0.55,
        focused: Some(w(2)),
    };
    let mut out_a = Vec::new();
    let mut out_b = Vec::new();

    for kind in [
        LayoutKind::MasterStack,
        LayoutKind::VerticalColumns,
        LayoutKind::HorizontalRows,
        LayoutKind::Grid,
        LayoutKind::Spiral,
    ] {
        compute_linear_layout(kind, &wins, &params, &mut out_a);
        compute_linear_layout(kind, &wins, &params, &mut out_b);
        assert_eq!(out_a, out_b, "{kind:?} must be deterministic");
        assert_eq!(out_a.len(), wins.len(), "{kind:?} count");
        assert_no_overlaps(&out_a, area);
    }

    // Monocle: every window gets full usable area, only focused window marked focused.
    compute_linear_layout(LayoutKind::Monocle, &wins, &params, &mut out_a);
    assert_eq!(out_a.len(), wins.len());
    assert_eq!(out_a.iter().filter(|p| p.focused).count(), 1);
    assert!(out_a[1].focused);
    assert_eq!(out_a[1].rect, Rect::new(16, 16, 1920 - 16, 1080 - 16));
}

#[test]
fn smart_gaps_removes_margins_for_single_window() {
    let area = Rect::from_xywh(0, 0, 2560, 1440);
    let params = LayoutParams {
        area,
        gaps: Gaps::uniform(12, 20, true),
        min_size: MinSize::default(),
        master_ratio: 0.5,
        master_count: 1,
        spiral_ratio: 0.5,
        focused: Some(w(1)),
    };
    let mut out = Vec::new();
    compute_linear_layout(LayoutKind::MasterStack, &[w(1)], &params, &mut out);
    assert_eq!(out[0].rect, area, "single window with smart_gaps fills work area");

    compute_linear_layout(LayoutKind::MasterStack, &[w(1), w(2)], &params, &mut out);
    assert_eq!(out[0].rect.left, 20);
    assert_eq!(out[1].rect.right, 2560 - 20);
    assert_eq!(out[1].rect.left - out[0].rect.right, 12);
}

#[test]
fn minimum_dimensions_are_enforced_within_work_area() {
    let area = Rect::from_xywh(0, 0, 800, 600);
    let params = LayoutParams {
        area,
        gaps: Gaps::uniform(4, 4, false),
        min_size: MinSize { width: 300, height: 200 },
        master_ratio: 0.5,
        master_count: 1,
        spiral_ratio: 0.5,
        focused: Some(w(1)),
    };
    let mut out = Vec::new();
    let wins: Vec<_> = (1..=6).map(w).collect();
    compute_linear_layout(LayoutKind::VerticalColumns, &wins, &params, &mut out);
    for p in &out {
        assert!(p.rect.width() >= 300, "width {} < 300", p.rect.width());
        assert!(p.rect.height() >= 200, "height {} < 200", p.rect.height());
        assert!(area.covers(p.rect), "must stay inside work area");
    }
}

#[test]
fn bsp_tree_insert_remove_swap_resize_toggle_and_balance() {
    let area = Rect::from_xywh(0, 0, 1920, 1080);
    let mut bsp = BspTree::new();
    assert!(bsp.insert(w(1), None, None, area));
    assert!(bsp.insert(w(2), Some(w(1)), Some(SplitAxis::Vertical), area));
    assert!(bsp.insert(w(3), Some(w(2)), Some(SplitAxis::Horizontal), area));
    assert_eq!(bsp.len(), 3);

    let params = LayoutParams {
        area,
        gaps: Gaps::uniform(8, 8, false),
        min_size: MinSize { width: 100, height: 100 },
        master_ratio: 0.5,
        master_count: 1,
        spiral_ratio: 0.5,
        focused: Some(w(1)),
    };
    let mut out = Vec::new();
    bsp.compute_placements(&params, &mut out);
    assert_eq!(out.len(), 3);
    assert_no_overlaps(&out, area);

    // Resize w(1) right -> w(1) becomes wider.
    let w1_before = out.iter().find(|p| p.window == w(1)).unwrap().rect.width();
    assert!(bsp.resize(w(1), Direction::Right, 0.1));
    bsp.compute_placements(&params, &mut out);
    let w1_after = out.iter().find(|p| p.window == w(1)).unwrap().rect.width();
    assert!(w1_after > w1_before, "expected w(1) to widen: {w1_before} -> {w1_after}");

    // Balance resets back to 50/50.
    assert!(bsp.balance());
    bsp.compute_placements(&params, &mut out);
    let w1_bal = out.iter().find(|p| p.window == w(1)).unwrap().rect.width();
    assert_eq!(w1_bal, w1_before);

    // Swap w(1) and w(3).
    let r1_before = out.iter().find(|p| p.window == w(1)).unwrap().rect;
    let r3_before = out.iter().find(|p| p.window == w(3)).unwrap().rect;
    assert!(bsp.swap(w(1), w(3)));
    bsp.compute_placements(&params, &mut out);
    assert_eq!(out.iter().find(|p| p.window == w(1)).unwrap().rect, r3_before);
    assert_eq!(out.iter().find(|p| p.window == w(3)).unwrap().rect, r1_before);

    // Toggle split orientation on w(2).
    assert!(bsp.toggle_split(w(2)));
    bsp.compute_placements(&params, &mut out);
    assert_no_overlaps(&out, area);

    // Remove w(2) -> sibling w(3) remains cleanly in tree.
    assert!(bsp.remove(w(2)));
    assert_eq!(bsp.len(), 2);
    assert!(!bsp.contains(w(2)));
    bsp.compute_placements(&params, &mut out);
    assert_eq!(out.len(), 2);
    assert_no_overlaps(&out, area);
}

#[test]
fn window_insertion_removal_and_mru_focus_restoration() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "notepad.exe", "One", Rect::from_xywh(0, 0, 500, 400));
    backend.add_window(2, "code.exe", "Two", Rect::from_xywh(50, 50, 500, 400));
    backend.add_window(3, "wt.exe", "Three", Rect::from_xywh(100, 100, 500, 400));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);
    assert_eq!(wm.tracked_windows().len(), 3);

    // Focus 1 -> 2 -> 3, then destroy 3 -> MRU falls back to 2.
    wm.handle_event(WmEvent::WindowFocused(w(2), 20), &mut backend);
    wm.handle_event(WmEvent::WindowFocused(w(3), 30), &mut backend);
    backend.windows.remove(&w(3));
    wm.handle_event(WmEvent::WindowDestroyed(w(3), 40), &mut backend);
    assert_eq!(wm.tracked_windows().len(), 2);
    assert_eq!(wm.status_snapshot().focused_window, Some(w(2)));
}

#[test]
fn workspace_switching_hides_and_restores_cleanly_including_on_shutdown() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "app1.exe", "App 1", Rect::from_xywh(0, 0, 600, 500));
    backend.add_window(2, "app2.exe", "App 2", Rect::from_xywh(100, 100, 600, 500));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);

    // Move window 2 to workspace 2.
    wm.handle_command(WmCommand::MoveWindowToWorkspace(WorkspaceId(2)), &mut backend, 20);
    // Focused window was 1, let's focus 2? No, 1 was focused so move 1 to ws 2.
    assert!(wm.tracked_windows()[&w(1)].hidden_by_wm);
    assert!(backend.hidden.contains(&w(1)));
    assert!(!backend.hidden.contains(&w(2)));

    // Switch to workspace 2 -> w(2) hides, w(1) shows.
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(2)), &mut backend, 30);
    assert!(!backend.hidden.contains(&w(1)));
    assert!(backend.hidden.contains(&w(2)));
    assert_eq!(wm.status_snapshot().active_workspace, WorkspaceId(2));

    // Shutdown restores every hidden window so nothing is ever lost.
    wm.shutdown(&mut backend);
    assert!(backend.hidden.is_empty());
}

#[test]
fn multi_monitor_workspace_swap_and_topology_disconnect_recovery() {
    let mut backend = SimulatedBackend::dual_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "Left", Rect::from_xywh(100, 100, 600, 500));
    backend.add_window(2, "b.exe", "Right", Rect::from_xywh(2000, 100, 600, 500));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);

    assert_eq!(wm.monitors().monitors().len(), 2);
    assert_eq!(wm.tracked_windows()[&w(1)].workspace, WorkspaceId(1));
    assert_eq!(wm.tracked_windows()[&w(2)].workspace, WorkspaceId(2));

    // Switching monitor 1 to workspace 2 swaps workspaces 1 and 2 across monitors (COSMIC style).
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(2)), &mut backend, 20);
    assert_eq!(wm.monitors().monitors()[0].active_workspace, WorkspaceId(2));
    assert_eq!(wm.monitors().monitors()[1].active_workspace, WorkspaceId(1));
    assert!(backend.hidden.is_empty());

    // Disconnect monitor 2 -> windows migrate safely onto monitor 1 without vanishing.
    backend.monitors.pop();
    wm.handle_event(WmEvent::MonitorTopologyChanged(30), &mut backend);
    assert_eq!(wm.monitors().monitors().len(), 1);
    assert_eq!(wm.tracked_windows()[&w(1)].monitor, wm.monitors().monitors()[0].id);
    assert_eq!(wm.tracked_windows()[&w(2)].monitor, wm.monitors().monitors()[0].id);

    // Reconnect monitor 2 -> remembered workspace 1 restores onto display 2.
    backend.monitors.push(MonitorSnapshot {
        name: r"\\.\DISPLAY2".into(),
        rect: Rect::from_xywh(1920, 0, 1920, 1080),
        work_area: Rect::from_xywh(1920, 0, 1920, 1080),
        dpi: 144,
        primary: false,
    });
    wm.handle_event(WmEvent::MonitorTopologyChanged(40), &mut backend);
    assert_eq!(wm.monitors().monitors().len(), 2);
}

#[test]
fn window_exclusion_and_user_override_rules() {
    let engine = WindowRuleEngine::new(vec![
        WindowRule {
            name: "Float Discord".into(),
            enabled: true,
            exe: Some("discord.exe".into()),
            class: None,
            title: None,
            action: RuleAction::Float,
        },
        WindowRule {
            name: "Force tile TaskMgr".into(),
            enabled: true,
            exe: Some("Taskmgr.exe".into()),
            class: None,
            title: None,
            action: RuleAction::Tile,
        },
        WindowRule {
            name: "Workspace 3 for Slack".into(),
            enabled: true,
            exe: Some("*slack*".into()),
            class: None,
            title: None,
            action: RuleAction::Workspace(3),
        },
    ]);

    // User rule floats Discord.
    let v = engine.evaluate(&WindowDescriptor {
        exe: r"C:\Users\u\AppData\Local\Discord\Discord.exe".into(),
        class: "Chrome_WidgetWin_1".into(),
        title: "Discord".into(),
        is_resizable: true,
        ..Default::default()
    });
    assert!(v.managed && v.floating);

    // User Tile rule overrides built-in Taskmgr float.
    let v = engine.evaluate(&WindowDescriptor {
        exe: r"C:\Windows\System32\Taskmgr.exe".into(),
        class: "TaskManagerWindow".into(),
        title: "Task Manager".into(),
        is_resizable: true,
        ..Default::default()
    });
    assert!(v.managed && !v.floating);

    // Built-in shell class is ignored.
    let v = engine.evaluate(&WindowDescriptor {
        exe: r"C:\Windows\explorer.exe".into(),
        class: "Shell_TrayWnd".into(),
        title: "".into(),
        ..Default::default()
    });
    assert!(!v.managed);

    // Elevated window is unmanaged so standard process won't spin.
    let v = engine.evaluate(&WindowDescriptor {
        exe: "regedit.exe".into(),
        class: "RegEdit_RegEdit".into(),
        title: "Registry Editor".into(),
        is_elevated: true,
        is_resizable: true,
        ..Default::default()
    });
    assert!(!v.managed);

    // Glob + workspace assignment.
    let v = engine.evaluate(&WindowDescriptor {
        exe: "slack.exe".into(),
        class: "Chrome_WidgetWin_1".into(),
        title: "Slack".into(),
        is_resizable: true,
        ..Default::default()
    });
    assert_eq!(v.workspace, Some(WorkspaceId(3)));
}

#[test]
fn floating_transitions_preserve_and_restore_floating_bounds() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    let initial = Rect::from_xywh(300, 200, 700, 500);
    backend.add_window(1, "app1.exe", "App 1", initial);
    backend.add_window(2, "app2.exe", "App 2", Rect::from_xywh(0, 0, 500, 500));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);
    let tiled_rect = backend.windows[&w(1)].rect;
    assert_ne!(tiled_rect, initial);

    // Toggle window 1 to floating -> restores its floating bounds, window 2 expands to full area.
    wm.handle_command(WmCommand::ToggleFloating, &mut backend, 20);
    assert!(wm.tracked_windows()[&w(1)].floating);
    assert_eq!(backend.windows[&w(1)].rect, initial);
    assert_eq!(
        backend.windows[&w(2)].rect,
        Rect::new(8, 8, 1920 - 8, 1080 - 8)
    );

    // Toggle back to tiled -> both tiled again.
    wm.handle_command(WmCommand::ToggleFloating, &mut backend, 30);
    assert!(!wm.tracked_windows()[&w(1)].floating);
    assert_ne!(backend.windows[&w(1)].rect, initial);
}

#[test]
fn directional_focus_and_focus_follows_cursor_cooldown() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "A", Rect::from_xywh(0, 0, 500, 500));
    backend.add_window(2, "b.exe", "B", Rect::from_xywh(0, 0, 500, 500));
    backend.foreground = Some(w(1));

    let mut cfg = TilingConfig::default();
    cfg.focus_follows_cursor = true;
    cfg.cursor_follows_focus = true;

    let mut wm = WindowManager::new(cfg);
    wm.sync_desktop(&mut backend, 100);

    // Focus right -> moves focus to window 2 and warps cursor into window 2.
    wm.handle_command(WmCommand::FocusDirection(Direction::Right), &mut backend, 200);
    assert_eq!(backend.foreground, Some(w(2)));
    assert!(backend.windows[&w(2)].rect.contains(backend.cursor.0, backend.cursor.1));

    // Immediate pointer jitter over window 1 within 250ms cooldown is suppressed.
    let (w1x, w1y) = backend.windows[&w(1)].rect.center();
    backend.cursor = (w1x, w1y);
    wm.handle_event(
        WmEvent::PointerMoved {
            x: w1x,
            y: w1y,
            now_ms: 300,
        },
        &mut backend,
    );
    assert_eq!(backend.foreground, Some(w(2)));

    // After cooldown expires (>250ms), pointer over window 1 focuses window 1.
    wm.handle_event(
        WmEvent::PointerMoved {
            x: w1x,
            y: w1y,
            now_ms: 600,
        },
        &mut backend,
    );
    assert_eq!(backend.foreground, Some(w(1)));
}

#[test]
fn feedback_loop_suppression_and_zero_redundant_moves() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    let mut w1 = backend.add_window(1, "a.exe", "A", Rect::from_xywh(0, 0, 500, 500));
    w1.border_insets = BorderInsets {
        left: 7,
        top: 0,
        right: 7,
        bottom: 7,
    };
    backend.windows.insert(w(1), w1);

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 100);
    let calls_after_sync = backend.placement_calls;
    assert_eq!(calls_after_sync, 1);

    // Simulated Windows echo of the exact outer rect (visible + insets) is suppressed.
    let visible = backend.windows[&w(1)].rect;
    let outer = BorderInsets {
        left: 7,
        top: 0,
        right: 7,
        bottom: 7,
    }
    .expand(visible);
    wm.handle_event(WmEvent::LocationChanged(w(1), outer, 150), &mut backend);

    // Retiling when windows are already in place makes ZERO backend calls.
    wm.handle_command(WmCommand::Retile, &mut backend, 200);
    assert_eq!(backend.placement_calls, calls_after_sync);

    // Refused (elevated) window stops retrying after 3 failures.
    backend.refused_windows.insert(w(2));
    backend.add_window(2, "admin.exe", "Admin", Rect::from_xywh(0, 0, 500, 500));
    wm.handle_event(
        WmEvent::WindowCreated(backend.windows[&w(2)].clone(), 300),
        &mut backend,
    );
    for t in [400, 500, 600, 700] {
        wm.handle_command(WmCommand::Retile, &mut backend, t);
    }
    assert_eq!(wm.tracked_windows()[&w(2)].placement_failures, 3);
}

#[test]
fn fullscreen_window_suspends_tiling_until_restored() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "game.exe", "Game", Rect::from_xywh(0, 0, 800, 600));
    backend.add_window(2, "term.exe", "Terminal", Rect::from_xywh(0, 0, 800, 600));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);
    let calls_before = backend.placement_calls;

    // Toggle fullscreen on w(1).
    wm.handle_command(WmCommand::ToggleFullscreen, &mut backend, 20);
    assert_eq!(backend.windows[&w(1)].rect, Rect::from_xywh(0, 0, 1920, 1080));

    // Retile while fullscreen is active must not move or overwrite w(1).
    wm.handle_command(WmCommand::Retile, &mut backend, 30);
    assert_eq!(backend.placement_calls, calls_before + 1);
    assert_eq!(backend.windows[&w(1)].rect, Rect::from_xywh(0, 0, 1920, 1080));

    // Exit fullscreen -> tiling resumes cleanly.
    wm.handle_command(WmCommand::ToggleFullscreen, &mut backend, 40);
    assert_ne!(backend.windows[&w(1)].rect, Rect::from_xywh(0, 0, 1920, 1080));
}

#[test]
fn layout_persistence_roundtrip() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "A", Rect::from_xywh(0, 0, 800, 600));
    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);
    wm.handle_command(WmCommand::SetLayout(LayoutKind::Spiral), &mut backend, 20);
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(2)), &mut backend, 30);
    wm.handle_command(WmCommand::SetLayout(LayoutKind::Grid), &mut backend, 40);

    let json = serde_json::to_string(&wm.snapshot_layouts()).unwrap();
    let restored: PersistedWorkspaces = serde_json::from_str(&json).unwrap();

    let mut wm2 = WindowManager::new(TilingConfig::default());
    wm2.sync_desktop(&mut backend, 50);
    wm2.restore_layouts(&restored);
    assert_eq!(wm2.workspaces().get(WorkspaceId(1)).unwrap().layout, LayoutKind::Spiral);
    assert_eq!(wm2.workspaces().get(WorkspaceId(2)).unwrap().layout, LayoutKind::Grid);
}

#[test]
fn benchmark_layout_recalculation_scaling() {
    let area = Rect::from_xywh(0, 0, 3840, 2160);
    let gaps = Gaps::uniform(8, 8, false);
    let mut out = Vec::with_capacity(256);

    for count in [4usize, 16, 64, 256] {
        let wins: Vec<WindowId> = (1..=count as isize).map(w).collect();
        let mut bsp = BspTree::new();
        for &win in &wins {
            bsp.insert(win, None, None, area);
        }
        let params = LayoutParams {
            area,
            gaps,
            min_size: MinSize { width: 60, height: 40 },
            master_ratio: 0.55,
            master_count: 1,
            spiral_ratio: 0.55,
            focused: Some(w(1)),
        };

        let iters = 1000u32;
        let t0 = Instant::now();
        for _ in 0..iters {
            bsp.compute_placements(&params, &mut out);
        }
        let bsp_ns = t0.elapsed().as_nanos() / u128::from(iters);

        let t1 = Instant::now();
        for _ in 0..iters {
            compute_linear_layout(LayoutKind::MasterStack, &wins, &params, &mut out);
        }
        let ms_ns = t1.elapsed().as_nanos() / u128::from(iters);

        let t2 = Instant::now();
        for _ in 0..iters {
            compute_linear_layout(LayoutKind::Grid, &wins, &params, &mut out);
        }
        let grid_ns = t2.elapsed().as_nanos() / u128::from(iters);

        assert_eq!(out.len(), count);
        eprintln!(
            "bench n={count:>3}: BSP={bsp_ns} ns/iter, MasterStack={ms_ns} ns/iter, Grid={grid_ns} ns/iter"
        );
    }
}

#[test]
fn suppression_survives_monotonic_uptime_after_destroy_and_minimize() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "A", Rect::from_xywh(0, 0, 800, 600));
    backend.add_window(2, "b.exe", "B", Rect::from_xywh(0, 0, 800, 600));

    let mut cfg = TilingConfig::default();
    cfg.gaps = Gaps::uniform(0, 0, false);
    let mut wm = WindowManager::new(cfg);
    wm.sync_desktop(&mut backend, 10_000);

    // Destroy window 2 at t=10_100 -> w(1) retiles to full 1920x1080.
    backend.windows.remove(&w(2));
    wm.handle_event(WmEvent::WindowDestroyed(w(2), 10_100), &mut backend);

    // Echo LocationChanged arrives 50ms later (t=10_150) with 2px DPI rounding tolerance.
    // If suppression timestamp was hardcoded to 0 instead of monotonic time, 10_150 > 300
    // expires suppression and leaks the jitter into tracked rect!
    let jitter_rect = Rect::from_xywh(2, 0, 1920, 1080);
    wm.handle_event(WmEvent::LocationChanged(w(1), jitter_rect, 10_150), &mut backend);
    assert_eq!(wm.tracked_windows()[&w(1)].rect, Rect::from_xywh(0, 0, 1920, 1080));
}

#[test]
fn native_fullscreen_transition_on_existing_window_suspends_and_resumes_tiling() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "vlc.exe", "Player", Rect::from_xywh(0, 0, 800, 600));
    backend.add_window(2, "notepad.exe", "Notes", Rect::from_xywh(0, 0, 800, 600));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 100);

    // Simulate external native fullscreen (F11 / game): backend now reports fullscreen=true.
    let full = Rect::from_xywh(0, 0, 1920, 1080);
    if let Some(bw) = backend.windows.get_mut(&w(1)) {
        bw.fullscreen = true;
        bw.rect = full;
    }
    wm.handle_event(WmEvent::LocationChanged(w(1), full, 500), &mut backend);
    assert!(wm.tracked_windows()[&w(1)].fullscreen);

    // Opening another window while vlc is fullscreen must NOT overwrite vlc's fullscreen rect.
    let calls_before = backend.placement_calls;
    let w3 = backend.add_window(3, "calc.exe", "Extra", Rect::from_xywh(50, 50, 400, 300));
    wm.handle_event(WmEvent::WindowCreated(w3, 600), &mut backend);
    assert_eq!(backend.placement_calls, calls_before);

    // Exit fullscreen -> tiling must resume immediately and tile all 3 windows.
    if let Some(bw) = backend.windows.get_mut(&w(1)) {
        bw.fullscreen = false;
        bw.rect = Rect::from_xywh(50, 50, 900, 700);
    }
    wm.handle_event(
        WmEvent::LocationChanged(w(1), Rect::from_xywh(50, 50, 900, 700), 1000),
        &mut backend,
    );
    assert!(!wm.tracked_windows()[&w(1)].fullscreen);
    assert!(backend.placement_calls > calls_before);
}

#[test]
fn focusing_window_on_inactive_workspace_activates_its_workspace() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "A", Rect::from_xywh(0, 0, 800, 600));
    backend.add_window(2, "b.exe", "B", Rect::from_xywh(0, 0, 800, 600));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);
    // Move w(1) to workspace 2; workspace 1 still active showing w(2).
    wm.handle_command(WmCommand::MoveWindowToWorkspace(WorkspaceId(2)), &mut backend, 20);
    assert!(backend.hidden.contains(&w(1)));
    assert_eq!(wm.status_snapshot().active_workspace, WorkspaceId(1));

    // User clicks w(1) on taskbar -> Windows fires WindowFocused(w(1)).
    wm.handle_event(WmEvent::WindowFocused(w(1), 500), &mut backend);
    assert_eq!(wm.status_snapshot().active_workspace, WorkspaceId(2));
    assert!(!backend.hidden.contains(&w(1)));
    assert!(backend.hidden.contains(&w(2)));
}

#[test]
fn global_workspace_mode_never_assigns_same_workspace_to_two_monitors() {
    let mut backend = SimulatedBackend::dual_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "Left", Rect::from_xywh(100, 100, 600, 500));
    backend.add_window(2, "b.exe", "Right", Rect::from_xywh(2000, 100, 600, 500));
    backend.foreground = Some(w(1));

    let mut cfg = TilingConfig::default();
    cfg.per_monitor_workspaces = false;
    let mut wm = WindowManager::new(cfg);
    wm.sync_desktop(&mut backend, 10);

    // Switching while WS 2 is already active on Monitor 2 must keep workspaces distinct per monitor.
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(2)), &mut backend, 20);
    let m0 = wm.monitors().monitors()[0].active_workspace;
    let m1 = wm.monitors().monitors()[1].active_workspace;
    assert_ne!(m0, m1, "two monitors must never concurrently claim the same workspace");
}

#[test]
fn window_hidden_by_wm_is_not_destroyed_on_workspace_switch() {
    let mut backend = SimulatedBackend::single_monitor(1920, 1080);
    backend.add_window(1, "a.exe", "A", Rect::from_xywh(0, 0, 800, 600));
    backend.add_window(2, "b.exe", "B", Rect::from_xywh(0, 0, 800, 600));
    backend.foreground = Some(w(1));

    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 100);

    // Switch to workspace 2 -> w(1) and w(2) are marked hidden_by_wm and hidden.
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(2)), &mut backend, 200);
    assert!(wm.tracked_windows()[&w(1)].hidden_by_wm);
    assert!(backend.hidden.contains(&w(1)));

    // Windows emits EVENT_OBJECT_HIDE / CLOAKED echoes shortly after SW_HIDE -> MUST NOT destroy!
    wm.handle_event(WmEvent::WindowHidden(w(1), 220), &mut backend);
    wm.handle_event(WmEvent::WindowHidden(w(2), 221), &mut backend);
    assert!(wm.tracked_windows().contains_key(&w(1)));
    assert!(wm.tracked_windows().contains_key(&w(2)));

    // Switch back to workspace 1 -> both windows are unhidden and restored!
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(1)), &mut backend, 400);
    assert!(!wm.tracked_windows()[&w(1)].hidden_by_wm);
    assert!(!backend.hidden.contains(&w(1)));
    assert!(!backend.hidden.contains(&w(2)));

    // If an app hides itself externally (or Virtual Desktop cloaks a visible window), remove it cleanly.
    wm.handle_event(WmEvent::WindowHidden(w(2), 500), &mut backend);
    assert!(!wm.tracked_windows().contains_key(&w(2)));
    assert_eq!(wm.tracked_windows().len(), 1);
}

#[test]
fn stress_open_close_60_windows_and_rapid_workspace_switch() {
    let mut backend = SimulatedBackend::single_monitor(2560, 1440);
    let mut wm = WindowManager::new(TilingConfig::default());
    wm.sync_desktop(&mut backend, 10);

    // Open 60 windows rapidly.
    for i in 1..=60isize {
        let win = backend.add_window(i, "app.exe", "Doc", Rect::from_xywh(10, 10, 400, 300));
        wm.handle_event(WmEvent::WindowCreated(win, 20 + i as u64), &mut backend);
    }
    assert_eq!(wm.tracked_windows().len(), 60);

    // Rapidly bounce across workspaces 1 -> 2 -> 3 -> 1.
    for step in 0..30u64 {
        let target = WorkspaceId((step % 3 + 1) as u32);
        wm.handle_command(WmCommand::SwitchWorkspace(target), &mut backend, 500 + step * 5);
    }
    wm.handle_command(WmCommand::SwitchWorkspace(WorkspaceId(1)), &mut backend, 900);
    assert_eq!(wm.tracked_windows().len(), 60);

    // Close all 60 windows cleanly.
    for i in 1..=60isize {
        backend.windows.remove(&w(i));
        wm.handle_event(WmEvent::WindowDestroyed(w(i), 1000 + i as u64), &mut backend);
    }
    assert!(wm.tracked_windows().is_empty());
}

#[test]
fn benchmark_simulated_coordinator_scaling() {
    let mut cfg = TilingConfig::default();
    cfg.min_size = MinSize { width: 40, height: 30 };

    for count in [4usize, 16, 32, 64, 100] {
        let area = Rect::from_xywh(0, 0, 3840, 2160);
        let mut backend = SimulatedBackend::single_monitor(3840, 2160);
        let mut wm = WindowManager::new(cfg.clone());
        wm.sync_desktop(&mut backend, 10);

        for i in 1..=count as isize {
            let win = backend.add_window(i, "app.exe", "W", Rect::from_xywh(0, 0, 300, 200));
            wm.handle_event(WmEvent::WindowCreated(win, 20 + i as u64), &mut backend);
        }

        // Pure BSP computation benchmark at this N.
        let wins: Vec<WindowId> = (1..=count as isize).map(w).collect();
        let mut bsp = BspTree::new();
        for &win_id in &wins {
            bsp.insert(win_id, None, None, area);
        }
        let params = LayoutParams {
            area,
            gaps: cfg.gaps,
            min_size: cfg.min_size,
            master_ratio: cfg.master_ratio,
            master_count: cfg.master_count,
            spiral_ratio: cfg.spiral_ratio,
            focused: Some(w(1)),
        };
        let mut out = Vec::with_capacity(count);
        let t_pure = Instant::now();
        for _ in 0..500 {
            bsp.compute_placements(&params, &mut out);
        }
        let pure_bsp_ns = t_pure.elapsed().as_nanos() / 500;

        // Simulated CycleLayout + full WindowManager coordinator retile benchmark.
        let t_coord = Instant::now();
        for iter in 0..200u64 {
            wm.handle_command(
                WmCommand::CycleLayout { forward: true },
                &mut backend,
                10_000 + iter * 10,
            );
        }
        let coord_retile_us = t_coord.elapsed().as_micros() as f64 / 200.0;

        // Simulated workspace switch hide/show latency benchmark.
        let t_ws = Instant::now();
        for iter in 0..200u64 {
            let target = WorkspaceId(if iter % 2 == 0 { 2 } else { 1 });
            wm.handle_command(WmCommand::SwitchWorkspace(target), &mut backend, 20_000 + iter * 10);
        }
        let ws_switch_us = t_ws.elapsed().as_micros() as f64 / 200.0;

        eprintln!(
            "coord n={count:>3}: pure_bsp={pure_bsp_ns} ns | sim_retile={coord_retile_us:.2} us | sim_ws_switch={ws_switch_us:.2} us"
        );
    }
}
