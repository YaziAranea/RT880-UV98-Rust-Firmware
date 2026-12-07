use super::*;
use core::num::NonZeroU32;
use uv98_spectrum::compact::{HeldSample, Plot};

#[test]
fn spectrum_listen_moves_measured_history_and_returns_to_the_same_grid() {
    use render::color::{ACCENT, BACKGROUND};

    const WATERFALL_TOP: usize = 190;
    const WATERFALL_END: usize = 254;
    const GRAPH_START: usize = 12;
    const GRAPH_END: usize = 228;
    const HELD_START: usize = GRAPH_START + (GRAPH_END - GRAPH_START) * 4 / 5;
    let capture = Rc::new(RefCell::new(CapturedFrame::new()));
    let history = || -> [[u16; render::WIDTH]; 16] {
        core::array::from_fn(|age| spectrum_row(&capture, WATERFALL_TOP + age * 4))
    };
    let marker = || {
        (WATERFALL_TOP..WATERFALL_TOP + 16)
            .find(|row| capture.borrow().pixels[row * render::WIDTH + 5] == ACCENT)
    };
    let panel = Panel {
        capture: Some(capture.clone()),
        ..Panel::default()
    };
    let writes = panel.observed_writes.clone();
    let mut app = App::new(
        Memory::new(),
        panel,
        NoDelay,
        Timing::new(30, 600).unwrap(),
        PRESERVED_CALIBRATION_SHA256,
    );
    app.start(0).unwrap();
    menu(&mut app, controller::MenuItem::Spectrum);
    let mut snapshot = SpectrumSnapshot {
        state: SpectrumState::Sweeping,
        window_id: 1,
        start_10hz: 43_200_000,
        center_10hz: 43_202_500,
        step_10hz: 1250,
        len: 5,
        plot: Plot::EMPTY,
    };
    snapshot.plot.sweep = 1;
    snapshot.plot.display_floor = Some(128);
    snapshot.plot.latest[..5].copy_from_slice(&[134, 144, 154, 164, 174]);
    snapshot.plot.valid[0] = 0b11101;
    assert!(app.set_spectrum(snapshot).unwrap());
    drain_spectrum_rows(&mut app);
    let first_sweep = spectrum_row(&capture, WATERFALL_TOP);
    assert_eq!(first_sweep[60], BACKGROUND);
    assert_ne!(first_sweep[160], BACKGROUND);

    snapshot.plot.sweep += 1;
    snapshot.plot.latest[..5].copy_from_slice(&[174, 164, 154, 144, 134]);
    snapshot.plot.valid[0] = 0b10111;
    assert!(app.set_spectrum(snapshot).unwrap());
    drain_spectrum_rows(&mut app);
    let before_listen = history();
    let wide = before_listen[0];
    assert_ne!(wide[60], BACKGROUND);
    assert_eq!(wide[160], BACKGROUND);
    assert_ne!(wide[HELD_START], first_sweep[HELD_START]);

    event(&mut app, InputEvent::Short(Key::Down));
    event(&mut app, InputEvent::Short(Key::Down));
    drain_spectrum_rows(&mut app);
    let bin = app.status.view.spectrum_cursor;
    assert_eq!(bin, 4);
    assert_eq!(
        event(&mut app, InputEvent::Short(Key::Digit6)).request,
        Some(Request::ListenSpectrum { bin })
    );
    assert!(app.confirm_spectrum_listen(bin).unwrap());
    drain_spectrum_rows(&mut app);

    // A broad sweep and the first confirmed Listen sample may arrive together.
    // Non-held bins advance for the broad sweep only.
    snapshot.state = SpectrumState::Listening;
    snapshot.plot.sweep += 1;
    snapshot.plot.held_sample = Some(HeldSample {
        sequence: NonZeroU32::MIN,
        bin,
        raw: 180,
    });
    assert!(app.set_spectrum(snapshot).unwrap());
    let mut next = snapshot;
    next.plot.held_sample.as_mut().unwrap().sequence = NonZeroU32::new(2).unwrap();
    next.plot.held_sample.as_mut().unwrap().raw = 136;
    assert!(
        !app.set_spectrum(next).unwrap(),
        "queued rows use one sample"
    );
    drain_spectrum_rows(&mut app);
    let strong = spectrum_row(&capture, WATERFALL_TOP);
    let strong_reading: [_; 7] = core::array::from_fn(|row| spectrum_row(&capture, 255 + row));
    let assert_neighbors_unchanged = || {
        for y in WATERFALL_TOP..WATERFALL_END {
            let age = (y - WATERFALL_TOP) / 4;
            assert_eq!(
                spectrum_row(&capture, y)[GRAPH_START..HELD_START],
                before_listen[age.saturating_sub(1)][GRAPH_START..HELD_START],
                "non-held bins moved in LCD row {y}"
            );
        }
    };
    assert_neighbors_unchanged();
    assert_ne!(strong[HELD_START], wide[HELD_START]);
    assert!(strong[HELD_START..GRAPH_END]
        .iter()
        .all(|&ink| ink == strong[HELD_START]));
    assert_eq!(history()[1][HELD_START], wide[HELD_START]);
    assert_eq!(history()[3][HELD_START], first_sweep[HELD_START]);
    let first_history = history();
    assert!(app.set_spectrum(snapshot).unwrap());
    assert!(
        !app.render_pending(),
        "publishing the same sample is a no-op"
    );
    assert_eq!(history(), first_history);

    assert!(app.set_spectrum(next).unwrap());
    assert_eq!(
        drain_spectrum_rows(&mut app),
        64 + 7,
        "held-only changes update the waterfall and RSSI without repainting the graph"
    );
    let weak = spectrum_row(&capture, WATERFALL_TOP);
    assert_ne!(
        weak[HELD_START], strong[HELD_START],
        "held RSSI sets waterfall color"
    );
    let weak_reading: [_; 7] = core::array::from_fn(|row| spectrum_row(&capture, 255 + row));
    assert_ne!(
        weak_reading, strong_reading,
        "held RSSI updates the readout"
    );
    assert_eq!(history()[1][HELD_START], strong[HELD_START]);
    assert_neighbors_unchanged();
    assert_matches_complete_frame(&mut app, &capture);

    for sequence in 3..=20 {
        next.plot.held_sample.as_mut().unwrap().sequence = NonZeroU32::new(sequence).unwrap();
        let before = marker();
        let start = writes.get();
        assert!(app.set_spectrum(next).unwrap());
        let rows = drain_spectrum_rows(&mut app);
        assert_neighbors_unchanged();
        if sequence >= 18 {
            assert_eq!(rows, 16, "steady carrier updates only the marker band");
            let bytes = writes.get() - start;
            std::println!("steady {rows} rows {bytes} bytes");
            assert_eq!(bytes, 16 * 3 * 2 + 3 * 11);
            assert_ne!(before, marker(), "marker advances at steady RSSI");
            assert!(marker().is_some());
        }
    }
    for row in history() {
        assert_eq!(row[HELD_START..GRAPH_END], weak[HELD_START..GRAPH_END]);
    }
    assert_matches_complete_frame(&mut app, &capture);

    event(&mut app, InputEvent::Short(Key::Menu));
    assert!(app.status.view.spectrum_menu);
    drain_spectrum_rows(&mut app);
    next.plot.held_sample.as_mut().unwrap().sequence = NonZeroU32::new(21).unwrap();
    next.plot.held_sample.as_mut().unwrap().raw = 180;
    assert!(app.set_spectrum(next).unwrap());
    assert!(
        !app.render_pending(),
        "overlay covers held RSSI and history"
    );
    event(&mut app, InputEvent::Short(Key::Exit));
    assert_matches_complete_frame(&mut app, &capture);
    assert_neighbors_unchanged();
    assert_eq!(history()[0][HELD_START], strong[HELD_START]);

    assert_eq!(
        event(&mut app, InputEvent::Short(Key::Exit)).request,
        Some(Request::StopListenSpectrum)
    );
    app.set_spectrum_listening(false).unwrap();
    drain_spectrum_rows(&mut app);
    assert_eq!(marker(), None);
    assert_matches_complete_frame(&mut app, &capture);
    let held = history();

    snapshot.state = SpectrumState::Sweeping;
    snapshot.window_id += 1;
    snapshot.plot.sweep = 1;
    snapshot.plot.held_sample = None;
    assert!(app.set_spectrum(snapshot).unwrap());
    drain_spectrum_rows(&mut app);
    assert_eq!(spectrum_row(&capture, WATERFALL_TOP), wide);
    for (row, previous) in history()[1..].iter().zip(&held) {
        assert_eq!(
            row[GRAPH_START..GRAPH_END],
            previous[GRAPH_START..GRAPH_END]
        );
    }

    snapshot.start_10hz += snapshot.step_10hz;
    snapshot.center_10hz += snapshot.step_10hz;
    snapshot.window_id += 1;
    snapshot.plot = Plot::EMPTY;
    assert!(app.set_spectrum(snapshot).unwrap());
    assert_matches_complete_frame(&mut app, &capture);
    for row in WATERFALL_TOP..WATERFALL_END {
        assert_eq!(spectrum_row(&capture, row), [BACKGROUND; render::WIDTH]);
    }
}

fn drain_spectrum_rows(app: &mut App<Memory, Panel, NoDelay>) -> u16 {
    let mut rows = 0;
    while app.render_pending() {
        rows += app.render_step(6).unwrap().rows;
    }
    rows
}

fn spectrum_row(capture: &RefCell<CapturedFrame>, row: usize) -> [u16; render::WIDTH] {
    let row = row * render::WIDTH;
    capture.borrow().pixels[row..row + render::WIDTH]
        .try_into()
        .unwrap()
}

#[test]
fn automatic_capture_at_the_edge_preserves_the_manual_cursor_and_its_arrow() {
    let capture = Rc::new(RefCell::new(CapturedFrame::new()));
    let panel = Panel {
        capture: Some(capture.clone()),
        ..Panel::default()
    };
    let mut app = App::new(
        Memory::new(),
        panel,
        NoDelay,
        Timing::new(30, 600).unwrap(),
        PRESERVED_CALIBRATION_SHA256,
    );
    app.start(0).unwrap();
    menu(&mut app, controller::MenuItem::Spectrum);
    let mut grid = SpectrumSnapshot {
        state: SpectrumState::Sweeping,
        window_id: 1,
        start_10hz: 86_802_500,
        center_10hz: 86_807_500,
        step_10hz: 2_500,
        len: 5,
        plot: Plot::EMPTY,
    };
    grid.plot.valid[0] = 0b11111;
    grid.plot.sweep = 1;
    grid.plot.latest[..5].copy_from_slice(&[103, 54, 50, 51, 52]);
    assert!(app.set_spectrum(grid).unwrap());
    drain_spectrum_rows(&mut app);
    let arrow = spectrum_row(&capture, 176);
    assert_eq!(app.status.view.spectrum_cursor, 2);
    assert_eq!(arrow[120], render::color::ACCENT);

    grid.plot.sweep = 2;
    grid.plot.trigger_bin = Some(0);
    grid.plot.held_bin = Some(0);
    assert!(app.set_spectrum(grid).unwrap());
    drain_spectrum_rows(&mut app);
    assert!(app.begin_spectrum_peak_listen(0).unwrap());
    assert!(!app.confirm_spectrum_listen(2).unwrap());
    assert!(app.confirm_spectrum_listen(0).unwrap());
    assert_eq!(app.status.view.spectrum_rx_bin(), 0);
    drain_spectrum_rows(&mut app);
    grid.state = SpectrumState::Listening;
    grid.plot.held_sample = Some(HeldSample {
        bin: 0,
        raw: 57,
        sequence: NonZeroU32::MIN,
    });
    assert!(app.set_spectrum(grid).unwrap());
    drain_spectrum_rows(&mut app);
    assert_eq!(app.status.view.spectrum_cursor, 2);
    assert_eq!(spectrum_row(&capture, 176), arrow);
    assert_eq!(
        event(&mut app, InputEvent::Short(Key::Star)).request,
        Some(Request::AcceptSpectrum { bin: 0 })
    );
    app.set_spectrum_listening(false).unwrap();
    assert_eq!(app.status.view.spectrum_rx_bin(), 2);
}

// Count command/address bytes as well as RGB565 data at the display bus.
#[test]
fn spectrum_spi_budget_and_full_frame_equivalence() {
    let capture = Rc::new(RefCell::new(CapturedFrame::new()));
    let panel = Panel {
        capture: Some(capture.clone()),
        ..Panel::default()
    };
    let writes = panel.observed_writes.clone();
    let mut app = App::new(
        Memory::new(),
        panel,
        NoDelay,
        Timing::new(30, 600).unwrap(),
        PRESERVED_CALIBRATION_SHA256,
    );
    app.start(0).unwrap();
    menu(&mut app, controller::MenuItem::Spectrum);
    let mut snapshot = SpectrumSnapshot {
        state: SpectrumState::Sweeping,
        window_id: 1,
        start_10hz: 43_200_000,
        center_10hz: 43_250_000,
        step_10hz: 1250,
        len: 81,
        plot: Plot::EMPTY,
    };
    snapshot.plot.sweep = 1;
    snapshot.plot.display_floor = Some(128);
    snapshot.plot.latest.fill(144);
    snapshot.plot.valid.fill(255);
    snapshot.plot.valid[10] = 1;
    assert!(app.set_spectrum(snapshot).unwrap());
    drain_spectrum_rows(&mut app);
    let mut check = |frame, expected, name| {
        let before = writes.get();
        assert!(app.set_spectrum(frame).unwrap());
        let rows = drain_spectrum_rows(&mut app);
        let bytes = writes.get() - before;
        std::println!("{name} {rows} rows {bytes} bytes");
        assert_eq!(rows, expected, "{name}");
        assert!(bytes <= usize::from(rows) * (2 * render::WIDTH + 11));
        let cap = match name {
            "trigger" => 51,
            "repeat" => 5177,
            "peak" | "peak removed" => 15,
            "peak moved" | "fresh" | "stale" => 19,
            "sample removed" | "sample restored" => 6857,
            "floor" => 26_030,
            "changed" => 10_600,
            _ => 3382,
        };
        assert!(bytes <= cap, "{name}: {bytes} bytes");
        assert_matches_complete_frame(&mut app, &capture);
    };
    snapshot.plot.elapsed_ms = 123;
    check(snapshot, 7, "elapsed");
    snapshot.plot.sweep += 1;
    check(snapshot, 11, "repeat");
    snapshot.plot.trigger_bin = Some(80);
    check(snapshot, 4, "trigger");
    snapshot.plot.peaks[80] = 171;
    snapshot.plot.peak_valid[10] = 1;
    check(snapshot, 1, "peak");
    snapshot.plot.peaks[80] += 1;
    check(snapshot, 2, "peak moved");
    snapshot.plot.fresh[10] = 1;
    check(snapshot, 2, "fresh");
    snapshot.plot.fresh[10] = 0;
    check(snapshot, 2, "stale");
    snapshot.plot.valid[10] = 0;
    check(snapshot, 29, "sample removed");
    snapshot.plot.valid[10] = 1;
    check(snapshot, 29, "sample restored");
    snapshot.plot.peak_valid[10] = 0;
    check(snapshot, 1, "peak removed");
    snapshot.plot.peaks[80] -= 1;
    snapshot.plot.peak_valid[10] = 1;
    check(snapshot, 1, "peak");
    snapshot.plot.display_floor = None;
    check(snapshot, 60, "floor");
    snapshot.plot.display_floor = Some(136);
    check(snapshot, 0, "equivalent floor");
    snapshot.plot.sweep += 1;
    snapshot.plot.latest[0] = 187;
    check(snapshot, 62, "changed");

    // A new window can retain both geometry and sweep number. Queue two
    // complete passes behind one pending row, then publish the newest.
    snapshot.window_id += 1;
    assert!(app.set_spectrum(snapshot).unwrap());
    assert_eq!(app.render_step(1).unwrap().rows, 1);
    for raw in [151, 192] {
        snapshot.plot.sweep += 1;
        snapshot.plot.latest[80] = raw;
        assert!(!app.set_spectrum(snapshot).unwrap());
    }
    drain_spectrum_rows(&mut app);
    assert!(app.set_spectrum(snapshot).unwrap());
    assert_matches_complete_frame(&mut app, &capture);
    assert_ne!(
        spectrum_row(&capture, 190)[227],
        spectrum_row(&capture, 194)[227]
    );

    snapshot.plot.elapsed_ms += 1;
    assert!(app.set_spectrum(snapshot).unwrap());
    assert_eq!(app.render_step(1).unwrap().rows, 1);
    event(&mut app, InputEvent::Short(Key::Menu));
    assert!(app.status.view.spectrum_menu);
    app.render_step(1).unwrap();
    event(&mut app, InputEvent::Short(Key::Exit));
    assert!(!app.status.view.spectrum_menu);
    assert_matches_complete_frame(&mut app, &capture);
}

#[test]
fn sparse_sweeps_match_full_frames_across_wrap_queue_and_overlays() {
    let capture = Rc::new(RefCell::new(CapturedFrame::new()));
    let panel = Panel {
        capture: Some(capture.clone()),
        ..Panel::default()
    };
    let writes = panel.observed_writes.clone();
    let mut app = App::new(
        Memory::new(),
        panel,
        NoDelay,
        Timing::new(30, 600).unwrap(),
        PRESERVED_CALIBRATION_SHA256,
    );
    app.start(0).unwrap();
    menu(&mut app, controller::MenuItem::Spectrum);
    let mut snapshot = SpectrumSnapshot {
        state: SpectrumState::Sweeping,
        window_id: 1,
        start_10hz: 43_200_000,
        center_10hz: 43_250_000,
        step_10hz: 1250,
        len: 81,
        plot: Plot::EMPTY,
    };
    snapshot.plot.valid.fill(255);
    snapshot.plot.valid[10] = 1;
    snapshot.plot.display_floor = Some(128);
    snapshot.plot.latest.fill(144);
    for i in 1..=85u32 {
        snapshot.plot.sweep = i;
        if i > 20 {
            snapshot.plot.trigger_bin = match i % 4 {
                0 => Some(0),
                1 => Some(80),
                2 => Some(40),
                _ => None,
            };
            snapshot.plot.latest[0] = if i % 5 == 0 { 178 } else { 144 };
            snapshot.plot.latest[80] = if i % 7 == 0 { 157 } else { 144 };
            snapshot.plot.elapsed_ms = i as _;
        }
        if i == 49 {
            snapshot.window_id += 1;
            snapshot.start_10hz += 1250;
            snapshot.center_10hz += 1250;
        }
        let start = writes.get();
        assert!(app.set_spectrum(snapshot).unwrap());
        if i == 35 {
            let idle = RadioView {
                state: render::RadioState::Receiving,
                ..RadioView::OFF
            };
            let name = controller::RadioName::from_payload(*b"QRST UVWXYZ 0123").unwrap();
            loop {
                let progress = app.render_step(1).unwrap();
                assert!(progress.pending);
                let frame = capture.borrow();
                if (116..176).contains(&frame.y0) {
                    assert_eq!((frame.x0, frame.x1), (12, 226));
                    break;
                }
            }
            app.set_radio_view(RadioView {
                radio_name: Some(render::NameReception::new(Slot::B, name)),
                ..idle
            })
            .unwrap();
            assert_eq!(app.spectrum_clip.columns(116, 117), 0..render::WIDTH);
            assert_matches_complete_frame(&mut app, &capture);
            app.set_radio_view(idle).unwrap();
        }
        if i == 28 || i == 62 {
            app.render_step(1).unwrap();
            event(&mut app, InputEvent::Short(Key::Menu));
            assert_matches_complete_frame(&mut app, &capture);
            event(&mut app, InputEvent::Short(Key::Exit));
        }
        while app.render_pending() {
            app.render_step((i % 6 + 1) as u16).unwrap();
        }
        if i == 20 {
            assert_eq!(
                writes.get() - start,
                7 * 480 + 3 * 11,
                "steady sweep only changes its counter"
            );
        }
        assert_matches_complete_frame(&mut app, &capture);
    }
}

#[cfg(feature = "lcd-bench")]
#[test]
fn startup_benchmark_repaints_home_after_six_identical_size_graphs() {
    let capture = Rc::new(RefCell::new(CapturedFrame::new()));
    let panel = Panel {
        capture: Some(capture.clone()),
        ..Panel::default()
    };
    let writes = panel.observed_writes.clone();
    let mut app = App::new(
        Memory::new(),
        panel,
        NoDelay,
        Timing::new(30, 600).unwrap(),
        PRESERVED_CALIBRATION_SHA256,
    );
    app.start(0).unwrap();
    app.set_lower_side_mapped(true).unwrap();
    let old = capture.borrow().pixels.clone();
    let start = Cell::new(0);
    let mut windows = 0;
    app.benchmark_graph(
        || start.set(writes.get()),
        || {
            assert_eq!(writes.get() - start.get(), 60 * 216 * 2 + 15 * 11);
            windows += 1;
        },
    )
    .unwrap();
    assert_eq!(windows, 6);
    assert_eq!(old, capture.borrow().pixels);
    assert!(!app.render_pending());
    assert!(app.spectrum_view().is_none());
}
