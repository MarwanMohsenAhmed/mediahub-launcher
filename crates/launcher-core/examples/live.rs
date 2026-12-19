use launcher_core::engine::mediahub_adapter::MediaHubAdapter;
use launcher_core::{AppSettings, EnginePort};
#[tokio::main]
async fn main() {
    let a = MediaHubAdapter::new();
    let r = a
        .search(
            "El Waili",
            3,
            &AppSettings::default_with_download_dir(".".into()),
        )
        .await
        .unwrap();
    println!(
        "engine={} results={} first={} channel={}",
        a.engine_name(),
        r.len(),
        r[0].title,
        r[0].channel
    );
}
