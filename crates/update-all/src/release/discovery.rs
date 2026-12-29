//! Short-lived routing for ordinary product callbacks. No signed metadata,
//! installation state or executable authority crosses this boundary.
use super::*;
use std::sync::Mutex;
use std::time::Instant;

const INPUT: &str = "UPDATE_ALL_RUN_RELEASE_ROUTES_V1";
const WINDOW: Duration = Duration::from_secs(60);
const MAX_BYTES: usize = 4096;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Routes {
    started: u64,
    source: String,
    entries: Vec<(Product, String, String)>,
}

fn explicit_source() -> bool {
    env::var_os("DEV_TOOLS_ROOT_URL").is_some() || env::var_os("DEV_TOOLS_MANIFEST_URL").is_some()
}

fn list_identity() -> String {
    sha256_hex(
        env::var("DEV_TOOLS_RELEASES_URL")
            .unwrap_or_default()
            .as_bytes(),
    )
}

fn canonical_version(product: Product, url: &str, asset: &str) -> Option<Version> {
    let suffix = url
        .strip_prefix(dev_tools_release::PRODUCT_DOWNLOAD_BASE)?
        .strip_prefix(product.id())?
        .strip_suffix(asset)?
        .strip_suffix('/')?;
    let version = Version::parse(
        suffix
            .strip_prefix("%2Fv")
            .or_else(|| suffix.strip_prefix("/v"))?,
    )
    .ok()?;
    version.pre.is_empty().then_some(version)
}

impl Routes {
    fn valid(&self, now: u64) -> bool {
        self.started > 0
            && now
                .checked_sub(self.started)
                .is_some_and(|age| age < WINDOW.as_secs())
            && self.source == list_identity()
            && self.entries.len() <= Product::ALL.len()
            && self
                .entries
                .iter()
                .enumerate()
                .all(|(i, (product, root, manifest))| {
                    let version = canonical_version(*product, root, "dev-tools-root.json");
                    version.is_some()
                        && version
                            == canonical_version(
                                *product,
                                manifest,
                                &format!("{}-stable.json", product.id()),
                            )
                        && self.entries[..i]
                            .iter()
                            .all(|(other, _, _)| other != product)
                })
    }
}

#[derive(Default)]
pub(crate) struct Run(Mutex<Option<(Instant, String)>>);

impl Run {
    pub(crate) fn input(&self, task: &str, args: &[String]) -> Option<(&'static str, String)> {
        let id = task.strip_prefix("builtin/dev-tools-")?;
        if !cfg!(target_os = "linux")
            || explicit_source()
            || args != ["product", "update-if-installed", id, "--json"]
        {
            return None;
        }
        let hint = self
            .0
            .lock()
            .ok()?
            .as_ref()
            .filter(|(start, _)| start.elapsed() < WINDOW)
            .map_or_else(String::new, |(_, bytes)| bytes.clone());
        Some((INPUT, format!("{}:{hint}", std::process::id())))
    }

    pub(crate) fn remember(&self, routes: Routes) {
        if !routes.valid(now_unix()) {
            return;
        }
        if let (Ok(bytes), Ok(mut slot)) = (serde_json::to_string(&routes), self.0.lock()) {
            if bytes.len() <= MAX_BYTES {
                *slot = Some((Instant::now(), bytes));
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Callback {
    pub(super) fetched: Option<Routes>,
}

impl Callback {
    pub(super) fn resolve(&mut self, product: Product) -> Result<ReleaseLocation> {
        #[cfg(test)]
        let _phase = FixturePhase::begin("discovery");
        let Ok(input) = env::var(INPUT) else {
            return resolve_release_urls(product);
        };
        if !cfg!(target_os = "linux") || explicit_source() {
            return resolve_release_urls(product);
        }
        // Scope inherited hints to the immediate ordinary-run parent. Nested
        // or standalone commands always start their own discovery.
        let Some((owner, input)) = input.split_once(':') else {
            return resolve_release_urls(product);
        };
        if !fs::read_to_string("/proc/self/status").is_ok_and(|status| {
            status.lines().any(|line| {
                line.strip_prefix("PPid:")
                    .is_some_and(|pid| pid.trim() == owner)
            })
        }) {
            return resolve_release_urls(product);
        }
        if let Some(routes) = (input.len() <= MAX_BYTES)
            .then(|| serde_json::from_str::<Routes>(&input).ok())
            .flatten()
            .filter(|r| r.valid(now_unix()))
        {
            if let Some((_, root, manifest)) =
                routes.entries.into_iter().find(|(id, _, _)| *id == product)
            {
                let expected = canonical_version(product, &root, "dev-tools-root.json")
                    .context("missing release tag")?;
                return Ok(ReleaseLocation {
                    root_url: root,
                    manifest_url: manifest,
                    expected: Some(expected),
                });
            }
        }
        let list_url = env::var("DEV_TOOLS_RELEASES_URL").ok();
        let mut routes = Routes {
            started: now_unix(),
            source: list_identity(),
            entries: Vec::new(),
        };
        let index =
            dev_tools_release::ProductReleaseIndex::fetch(list_url.as_deref(), |url, limit| {
                Ok(https_get(url, None, limit)?.bytes)
            })?;
        let chosen = index.latest(product.id())?;
        for other in Product::ALL.into_iter().filter(|other| *other != product) {
            let Ok(route) = index.latest(other.id()) else {
                continue;
            };
            if canonical_version(other, &route.root_url, "dev-tools-root.json").as_ref()
                == Some(&route.version)
                && canonical_version(
                    other,
                    &route.manifest_url,
                    &format!("{}-stable.json", other.id()),
                )
                .as_ref()
                    == Some(&route.version)
            {
                routes
                    .entries
                    .push((other, route.root_url, route.manifest_url));
            }
        }
        if serde_json::to_vec(&routes)?.len() <= MAX_BYTES {
            self.fetched = Some(routes);
        }
        Ok(chosen.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_expire_and_cannot_cross_product_or_release_sources() {
        let _guard = crate::test_support::env_guard();
        let base = dev_tools_release::PRODUCT_DOWNLOAD_BASE;
        let root = format!("{base}dev-cache%2Fv1.2.3/dev-tools-root.json");
        let manifest = format!("{base}dev-cache/v1.2.3/dev-cache-stable.json");
        let mut routes = Routes {
            started: 100,
            source: list_identity(),
            entries: vec![(Product::DevCache, root, manifest)],
        };
        assert!(routes.valid(159));
        assert!(!routes.valid(160));
        assert!(!routes.valid(99));
        routes.entries.push(routes.entries[0].clone());
        assert!(!routes.valid(100));
        routes.entries.pop();
        routes.entries[0].0 = Product::UpdateAll;
        assert!(!routes.valid(100));
        routes.entries[0].0 = Product::DevCache;
        routes.entries[0].2 = format!("{base}dev-cache/v1.2.4/dev-cache-stable.json");
        assert!(!routes.valid(100));
        routes.entries[0].2 = format!("{base}dev-cache/v1.2.3/dev-cache-stable.json");
        routes.source = "different listing".into();
        assert!(!routes.valid(100));
    }
}
