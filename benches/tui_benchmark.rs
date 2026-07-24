use criterion::{Criterion, criterion_group, criterion_main};
use ratatui::{Terminal, backend::TestBackend};
use std::sync::{Arc, RwLock};
use sysman::app::{App, Tab};
use sysman::collectors::Snapshot;

fn benchmark_tui(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();

    let snapshot = Arc::new(RwLock::new(Snapshot::default()));
    let backend = TestBackend::new(120, 40);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut app = App::new(snapshot.clone());

    c.bench_function("view_model_update", |b| {
        b.iter(|| {
            let snap = snapshot.read().unwrap();
            app.view_model.update(
                &app.ui,
                app.refresh_count,
                &snap,
            );
        })
    });

    c.bench_function("tui_draw_overview", |b| {
        app.ui.active_tab = Tab::Overview;
        b.iter(|| {
            terminal.draw(|f| app.draw(f)).unwrap();
        })
    });

    c.bench_function("tui_draw_processes", |b| {
        app.ui.active_tab = Tab::Processes;
        b.iter(|| {
            terminal.draw(|f| app.draw(f)).unwrap();
        })
    });
}

criterion_group!(benches, benchmark_tui);
criterion_main!(benches);
