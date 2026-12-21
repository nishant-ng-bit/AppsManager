//! Development harness: run a real scan against this machine and print what the engine
//! concluded. Not shipped — it exists so the backends and the safety tiering can be
//! checked against a live system without a graphics stack.
//!
//! ```sh
//! cargo run -p appsmanager-core --example scan
//! cargo run -p appsmanager-core --example scan -- gate 3cpio
//! ```

use appsmanager_core::backend::Registry;
use appsmanager_core::model::{Action, SafetyTier};
use appsmanager_core::safety::gate;

fn main() -> anyhow::Result<()> {
    let registry = Registry::new();

    println!("Backends");
    for s in registry.statuses() {
        println!("  {:10} {:?}", s.label, s.health);
    }

    let mut items = Vec::new();
    for s in registry.statuses().iter().filter(|s| s.health.is_ready()) {
        let Some(b) = registry.get(s.id) else { continue };
        let started = std::time::Instant::now();
        let found = b.list()?;
        println!(
            "\n{}: {} items in {:?}",
            s.label,
            found.len(),
            started.elapsed()
        );
        items.extend(found);
    }

    let count = |t: SafetyTier| items.iter().filter(|i| i.safety.tier == t).count();
    println!("\nSafety");
    println!("  protected {}", count(SafetyTier::Protected));
    println!("  risky     {}", count(SafetyTier::Risky));
    println!("  safe      {}", count(SafetyTier::Safe));

    println!("\nApplications vs supporting packages");
    println!(
        "  applications {}",
        items.iter().filter(|i| i.is_application).count()
    );
    println!(
        "  supporting   {}",
        items.iter().filter(|i| !i.is_application).count()
    );

    let reclaimable: u64 = items
        .iter()
        .filter(|i| i.safety.tier == SafetyTier::Safe)
        .filter_map(|i| i.size_bytes)
        .sum();
    println!("\nSafe to remove: {:.2} GB", reclaimable as f64 / 1e9);

    println!("\nLargest items rated safe");
    let mut safe: Vec<_> = items
        .iter()
        .filter(|i| i.safety.tier == SafetyTier::Safe)
        .collect();
    safe.sort_by_key(|i| std::cmp::Reverse(i.size_bytes.unwrap_or(0)));
    for i in safe.iter().take(8) {
        println!(
            "  {:>9.1} MB  {:<40} {}",
            i.size_bytes.unwrap_or(0) as f64 / 1e6,
            i.display_name.as_deref().unwrap_or(&i.name),
            i.safety.reasons.first().map(String::as_str).unwrap_or("")
        );
    }

    // Spot-check specific packages the old engine got wrong.
    let tiers: gate::TierMap = items
        .iter()
        .map(|i| (i.name.clone(), i.safety.tier))
        .collect();

    // ---- Usage ----------------------------------------------------------------
    let with_usage = items.iter().filter(|i| i.usage.source.is_some()).count();
    let recently = items.iter().filter(|i| i.usage.last_used.is_some()).count();
    println!("\nUsage signals");
    println!("  items a source covers   {with_usage}");
    println!("  with a last-used time   {recently}");
    println!(
        "  no signal available     {}",
        items.len() - with_usage
    );

    println!("\nMost recently used");
    let mut used: Vec<_> = items.iter().filter(|i| i.usage.last_used.is_some()).collect();
    used.sort_by_key(|i| std::cmp::Reverse(i.usage.last_used));
    for i in used.iter().take(6) {
        println!(
            "  {:<28} {:>10}  via {}",
            i.name,
            days_ago(i.usage.last_used),
            i.usage.source.as_deref().unwrap_or("?")
        );
    }

    println!("\nInstalled but never launched, largest first");
    let mut never: Vec<_> = items
        .iter()
        .filter(|i| i.usage.never_used() && i.is_application)
        .collect();
    never.sort_by_key(|i| std::cmp::Reverse(i.size_bytes.unwrap_or(0)));
    if never.is_empty() {
        println!("  (none — every application with usage data has been run)");
    }
    for i in never.iter().take(6) {
        println!(
            "  {:>9.1} MB  {:<28} installed {}",
            i.size_bytes.unwrap_or(0) as f64 / 1e6,
            i.name,
            days_ago(i.usage.installed_at)
        );
    }

    println!("\nRegression spot-checks (old engine rated all of these SAFE)");
    for name in ["accountsservice", "acl", "3cpio", "adduser", "linux-image-generic"] {
        match items.iter().find(|i| i.name == name) {
            Some(i) => println!(
                "  {:<24} {:?} — {}",
                name,
                i.safety.tier,
                i.safety.reasons.first().map(String::as_str).unwrap_or("")
            ),
            None => println!("  {name:<24} not installed"),
        }
    }

    // Optionally simulate a removal and show the gate's verdict.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("gate") {
        let target = args.get(2).map(String::as_str).unwrap_or("3cpio");
        let Some(item) = items.iter().find(|i| i.name == target) else {
            println!("\n{target} is not installed");
            return Ok(());
        };
        let backend = registry.get(item.backend).unwrap();
        let mut plan = backend.plan(Action::Remove, item)?;
        gate::apply(&mut plan, &tiers);

        println!("\nSimulated `remove {target}`");
        println!("  would remove {} packages", plan.will_remove.len());
        for name in &plan.will_remove {
            let tier = tiers.get(name).copied().unwrap_or_default();
            println!("    {tier:?} {name}");
        }
        match &plan.blocked_reason {
            Some(r) => println!("\n  BLOCKED: {r}"),
            None => println!("\n  allowed"),
        }
    }

    Ok(())
}

/// Coarse relative age, for eyeballing whether the usage signals look plausible.
fn days_ago(unix_seconds: Option<i64>) -> String {
    let Some(t) = unix_seconds else {
        return "unknown".into();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = (now - t) / 86_400;
    match days {
        d if d < 1 => "today".into(),
        1 => "yesterday".into(),
        d if d < 60 => format!("{d}d ago"),
        d => format!("{}mo ago", d / 30),
    }
}
