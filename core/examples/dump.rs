//! Dump a real scan as JSON, for developing the frontend without a Tauri window.
//!
//! `src/lib/api.ts` loads the result as a fixture when it detects it is running in a plain
//! browser rather than under Tauri, which makes `npm run dev` usable on its own and lets the
//! UI be reviewed against real data — two thousand real package names, real sizes, real
//! safety verdicts — instead of invented rows that hide layout problems.
//!
//! ```sh
//! cargo run -p appsmanager-core --example dump > public/fixture.json
//! ```

use appsmanager_core::backend::Registry;
use appsmanager_core::model::Item;

#[derive(serde::Serialize)]
struct Scan {
    items: Vec<Item>,
    backends: Vec<appsmanager_core::backend::BackendStatus>,
    scanned_at: i64,
}

fn main() -> anyhow::Result<()> {
    let registry = Registry::new();
    let mut backends = registry.statuses();
    let mut items = Vec::new();

    for status in &mut backends {
        if !status.health.is_ready() {
            continue;
        }
        if let Some(backend) = registry.get(status.id) {
            if let Ok(found) = backend.list() {
                status.item_count = found.len();
                items.extend(found);
            }
        }
    }

    let scan = Scan {
        items,
        backends,
        scanned_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs() as i64,
    };

    println!("{}", serde_json::to_string(&scan)?);
    Ok(())
}
