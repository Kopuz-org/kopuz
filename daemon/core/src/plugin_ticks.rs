//! Calls the integration plugins that listen to `tick` every `tick-ms` their
//! manifest asks for. A tick still running when the next is due makes that one
//! skip, so a slow plugin is called less often rather than piling up.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use plugin_host::Integration;
use plugin_host::manifest::Listen;
use tokio::time::Instant;

use crate::plugin_integrations::PluginIntegrations;

/// The finest a tick can land; the shortest `tick-ms` is a hundred.
const RESOLUTION: Duration = Duration::from_millis(50);

struct Ticking {
    integration: Arc<Integration>,
    every: Duration,
    due: Instant,
    busy: Arc<AtomicBool>,
}

/// Marks a plugin's tick finished when dropped.
struct Idle(Arc<AtomicBool>);

impl Drop for Idle {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn interval(integration: &Integration) -> Option<Duration> {
    let plugin = integration.plugin();
    let spec = plugin.manifest().integration.as_ref()?;
    spec.listens_to(Listen::Tick)
        .then(|| Duration::from_millis(spec.tick_ms.into()))
}

fn sync_ticking(
    ticking: &mut HashMap<String, Ticking>,
    running: Vec<Arc<Integration>>,
    now: Instant,
) {
    let active: Vec<(Arc<Integration>, Duration)> = running
        .into_iter()
        .filter_map(|integration| {
            let every = interval(&integration)?;
            Some((integration, every))
        })
        .collect();
    ticking.retain(|_, held| {
        active
            .iter()
            .any(|(integration, _)| Arc::ptr_eq(integration, &held.integration))
    });
    for (integration, every) in active {
        let id = integration.plugin().id().to_string();
        match ticking.get_mut(&id) {
            Some(held) => {
                if held.every != every {
                    held.every = every;
                    held.due = now + every;
                }
            }
            None => {
                ticking.insert(
                    id,
                    Ticking {
                        integration,
                        every,
                        due: now,
                        busy: Arc::new(AtomicBool::new(false)),
                    },
                );
            }
        }
    }
}

pub fn spawn(plugins: Arc<PluginIntegrations>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticking: HashMap<String, Ticking> = HashMap::new();
        let mut changes = plugins.subscribe_changes();
        let mut dirty = true;
        loop {
            let now = Instant::now();
            if dirty {
                dirty = false;
                sync_ticking(&mut ticking, plugins.running(), now);
            }
            if ticking.is_empty() {
                // Park with zero wakeups while no ticking integration is active.
                if changes.changed().await.is_err() {
                    return;
                }
                dirty = true;
                continue;
            }
            for held in ticking.values_mut() {
                if now < held.due || held.integration.is_closed() {
                    continue;
                }
                held.due = now + held.every;
                if held.busy.swap(true, Ordering::AcqRel) {
                    continue;
                }
                let (integration, busy) = (Arc::clone(&held.integration), Arc::clone(&held.busy));
                tokio::spawn(async move {
                    // Cleared however the tick ends, a panic or a dropped task included,
                    // so one bad tick never stops the next.
                    let _idle = Idle(busy);
                    if let Err(error) = integration.on_tick().await {
                        tracing::warn!(plugin = %integration.plugin().id(), %error, "an integration's tick failed");
                    }
                });
            }
            tokio::select! {
                _ = tokio::time::sleep(RESOLUTION) => {}
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    dirty = true;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugin_host::manifest::Manifest;
    use plugin_host::{Code, Origin, Plugin};

    fn make_plugin(listens: &str, tick_ms: u32) -> Arc<Plugin> {
        let manifest = Manifest::parse(&format!(
            "id = \"ticker\"\nname = \"Ticker\"\nversion = \"1.0.0\"\napi = \"0.2\"\n\
             [integration]\nlistens = [{listens}]\ntick-ms = {tick_ms}\n"
        ))
        .unwrap();
        Arc::new(Plugin::new(manifest, Code::Native, Origin::Installed))
    }

    #[test]
    fn hotswap_updates_tick_interval_and_drops_removed_tick_listener() {
        let now = Instant::now();
        let live = Arc::new(Integration::new(make_plugin("\"tick\"", 200), Vec::new()));
        let mut ticking = HashMap::new();
        sync_ticking(&mut ticking, vec![Arc::clone(&live)], now);
        assert_eq!(ticking["ticker"].every, Duration::from_millis(200));

        // Hot-swap on the same Arc<Integration> with a new tick-ms.
        live.swap(make_plugin("\"tick\"", 500));
        sync_ticking(&mut ticking, vec![Arc::clone(&live)], now);
        assert_eq!(ticking["ticker"].every, Duration::from_millis(500));

        // Hot-swap removing Listen::Tick must drop it from `ticking`.
        live.swap(make_plugin("", 500));
        sync_ticking(&mut ticking, vec![Arc::clone(&live)], now);
        assert!(ticking.is_empty());
    }
}
