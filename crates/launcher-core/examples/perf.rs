//! Performance probe: core startup, mock search latency, queue/progress overhead, RSS.
//! Run: cargo run --release -p launcher-core --example perf
use launcher_core::engine::mock::MockEngine;
use launcher_core::models::{DownloadFormat, EnqueueRequest, SearchQuery};
use launcher_core::LauncherService;
use std::sync::Arc;
use std::time::Instant;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .map(|l| l.to_string())
        })
        .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse().ok()))
        .unwrap_or(0)
}
fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p) as usize]
}

#[tokio::main]
async fn main() {
    let dir = std::env::temp_dir().join("mediahub-launcher-perf");
    let _ = std::fs::remove_dir_all(&dir);
    // startup: 20 cold service constructions
    let mut starts = vec![];
    for _ in 0..20 {
        let t = Instant::now();
        let svc = LauncherService::new(
            dir.clone(),
            "/tmp/dl".into(),
            Arc::new(MockEngine::default()),
        )
        .await;
        starts.push(t.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(svc.engine_name());
    }
    println!(
        "core_startup_ms p50={:.3} p95={:.3}",
        pct(starts.clone(), 0.5),
        pct(starts, 0.95)
    );

    let svc = LauncherService::new(
        dir.clone(),
        "/tmp/dl".into(),
        Arc::new(MockEngine::default()),
    )
    .await;
    let mut searches = vec![];
    for _ in 0..100 {
        let t = Instant::now();
        let r = svc
            .search(SearchQuery {
                text: "rust".into(),
                limit: 10,
            })
            .await
            .unwrap();
        searches.push(t.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(r.len());
    }
    println!(
        "mock_search_ms p50={:.3} p95={:.3}",
        pct(searches.clone(), 0.5),
        pct(searches, 0.95)
    );

    // queue: enqueue 50 jobs, drain progress events, measure overhead + event count
    let mut rx = svc.subscribe();
    let t = Instant::now();
    for i in 0..50 {
        svc.enqueue(EnqueueRequest {
            media_id: format!("id{i}"),
            title: format!("T{i}"),
            channel: "c".into(),
            source_url: "https://example.invalid/v".into(),
            format: DownloadFormat::Video720p,
            estimated_size_bytes: 10_000_000,
        })
        .await
        .unwrap();
    }
    let enqueue_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut events = 0u64;
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    loop {
        match tokio::time::timeout(std::time::Duration::from_millis(500), rx.recv()).await {
            Ok(Ok(_)) => events += 1,
            _ => {
                let snap = svc.get_queue_snapshot().await;
                if snap.summary.active_jobs == 0 && snap.summary.queued_jobs == 0 {
                    break;
                }
                if Instant::now() > deadline {
                    break;
                }
            }
        }
    }
    let total_s = t.elapsed().as_secs_f64();
    let snap = svc.get_queue_snapshot().await;
    println!(
        "queue_50jobs enqueue_ms={:.1} wall_s={:.2} events={} completed={} events_per_job={:.1}",
        enqueue_ms,
        total_s,
        events,
        snap.summary.completed_jobs,
        events as f64 / 50.0
    );
    // snapshot cost (UI refresh path)
    let mut snaps = vec![];
    for _ in 0..200 {
        let t = Instant::now();
        std::hint::black_box(svc.get_queue_snapshot().await.jobs.len());
        snaps.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "snapshot_50jobs_ms p50={:.3} p95={:.3}",
        pct(snaps.clone(), 0.5),
        pct(snaps, 0.95)
    );
    println!("rss_mb={:.1}", rss_kb() as f64 / 1024.0);
}
