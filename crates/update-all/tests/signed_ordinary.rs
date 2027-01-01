//! The harness-free binary can itself serve as the signed native Update All fixture.
#[path = "../src/lib.rs"]
mod compiled;
use compiled::*;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() {
    fixture::run();
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod fixture {
    use super::release::{FixtureSource, FIXTURE_SOURCE};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::env;
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};
    use wait_timeout::ChildExt;

    const PRODUCTS: [&str; 4] = ["update-all", "dev-cache", "sync-configs", "skills-sync"];
    const LIST: &str = "https://api.github.com/repos/DevGuyRash/dev-tools/releases?per_page=3";
    const ROOT: &str = "SIGNED_ORDINARY_FIXTURE";
    const SIGNED_BASE: &str = "https://github.com/FutureDevGuys/dev-tools/releases/download/";

    fn public(key: &SigningKey) -> String {
        key.verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn signed(value: Value, key: &SigningKey, id: &str) -> Vec<u8> {
        let signature = key.sign(&serde_jcs::to_vec(&value).unwrap());
        serde_json::to_vec(&json!({"signed":value,"signatures":[{"key_id":id,"signature":STANDARD.encode(signature.to_bytes())}]})).unwrap()
    }

    fn elapsed(phase: &str, duration: Duration) {
        let home = PathBuf::from(env::var_os(ROOT).unwrap());
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("phases"))
            .unwrap();
        let product = env::args().nth(3).unwrap();
        writeln!(log, "{product}/{phase} {}", duration.as_micros()).unwrap();
    }

    fn source(url: &str, limit: u64) -> anyhow::Result<Vec<u8>> {
        let home = PathBuf::from(env::var_os(ROOT).unwrap());
        let name = if url == LIST {
            "page1".to_owned()
        } else if url == format!("{LIST}&page=2") {
            "page2".to_owned()
        } else {
            let rest = url
                .strip_prefix(dev_tools_release::PRODUCT_DOWNLOAD_BASE)
                .or_else(|| url.strip_prefix(SIGNED_BASE))
                .unwrap()
                .replace("%2F", "/");
            assert!(!rest.contains("..") && !rest.starts_with('/'));
            rest
        };
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("requests"))?;
        writeln!(log, "{name}")?;
        if name.ends_with("linux-x86_64") && home.join("interrupt").exists() {
            std::process::exit(130);
        }
        if name.starts_with("page") {
            std::thread::sleep(Duration::from_millis(20));
        }
        let bytes = fs::read(home.join("releases").join(&name))?;
        assert!(bytes.len() as u64 <= limit);
        Ok(bytes)
    }

    fn publish(home: &Path, product: &str, generation: u64) -> PathBuf {
        let version = format!("1.0.{generation}");
        let dir = home.join(format!("releases/{product}/v{version}"));
        fs::create_dir_all(&dir).unwrap();
        let root = SigningKey::from_bytes(&[31; 32]);
        let key = SigningKey::from_bytes(&[32; 32]);
        let root_id = dev_tools_release::root_key_id(&public(&root)).unwrap();
        let id = dev_tools_release::release_key_id(&public(&key)).unwrap();
        let trust = json!({"schema":"dev-tools-root-v1","generation":1,"release_keys":[{"key_id":id,"public_key":public(&key),"revoked":false}]});
        let mut binary = fs::read(if product == "update-all" {
            env::current_exe().unwrap()
        } else {
            home.join("native")
        })
        .unwrap();
        binary.push(0);
        binary.extend_from_slice(format!("{product} {version}").as_bytes());
        let filename = format!("{product}-{version}-linux-x86_64");
        let manifest = json!({"schema":"dev-tools-product-v2","product":product,
            "generation":generation,"version":version,"engine_protocol":1,
            "source_commit":"b".repeat(40),"artifacts":{"linux-x86_64":{
                "url":format!("{SIGNED_BASE}{product}%2Fv{version}/{filename}"),
                "length":binary.len(),"sha256":format!("{:x}",Sha256::digest(&binary))}}});
        for (name, data) in [
            (
                "dev-tools-root.json".to_owned(),
                signed(trust, &root, &root_id),
            ),
            (
                format!("{product}-stable.json"),
                signed(manifest, &key, &id),
            ),
            (filename, binary),
        ] {
            fs::write(dir.join(&name), data).unwrap();
            fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o600)).unwrap();
        }
        dir
    }

    fn invoke(home: &Path, exe: &Path, args: &[&str]) -> Vec<u8> {
        let out = execute(home, exe, args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        out.stdout
    }

    fn execute(home: &Path, exe: &Path, args: &[&str]) -> std::process::Output {
        let stdout = tempfile::tempfile().unwrap();
        let stderr = tempfile::tempfile().unwrap();
        let mut child = Command::new(exe)
            .env_clear()
            .env("HOME", home)
            .env("XDG_STATE_HOME", home.join("state"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env(
                "PATH",
                env::join_paths([home.join("shadow"), home.join(".local/bin")]).unwrap(),
            )
            .env(ROOT, home)
            .env("DEV_TOOLS_RELEASES_URL", LIST)
            .current_dir(home)
            .args(args)
            .stdout(stdout.try_clone().unwrap())
            .stderr(stderr.try_clone().unwrap())
            .spawn()
            .unwrap();
        if child
            .wait_timeout(Duration::from_secs(90))
            .unwrap()
            .is_none()
        {
            let _ = child.kill();
            let _ = child.wait();
            panic!("timed out running {args:?}");
        }
        let captured = |mut file: File| {
            file.rewind().unwrap();
            let mut buf = Vec::new();
            file.read_to_end(&mut buf).unwrap();
            buf
        };
        std::process::Output {
            status: child.wait().unwrap(),
            stdout: captured(stdout),
            stderr: captured(stderr),
        }
    }

    fn verify(home: &Path, product: &str, version: &str) {
        let command = home.join(".local/bin").join(product);
        let expected = home.join(format!(
            "releases/{product}/v{version}/{product}-{version}-linux-x86_64"
        ));
        let bytes = fs::read(&expected).unwrap();
        assert!(fs::read(&command).unwrap() == bytes);
        assert_eq!(
            invoke(home, &command, &["--version"]),
            format!("{product} {version}\n").as_bytes()
        );
        let receipt: Value = serde_json::from_slice(
            &fs::read(home.join(format!(
                "state/dev-tools/products/{product}/installation-receipt-v1.json"
            )))
            .unwrap(),
        )
        .unwrap();
        let active = if product == "update-all" {
            &receipt["installation"]
        } else {
            &receipt
        };
        assert_eq!(active["active_version"], version);
        assert_eq!(
            active["active_identity"]["sha256"],
            format!("{:x}", Sha256::digest(&bytes))
        );
    }

    fn reports(home: &Path) -> std::collections::BTreeSet<PathBuf> {
        fs::read_dir(home.join("state/update-all/runs"))
            .into_iter()
            .flatten()
            .map(|entry| entry.unwrap().path().join("run.json"))
            .filter(|p| p.is_file())
            .collect()
    }

    fn ordinary(home: &Path, args: &[&str], failed: bool) -> (Value, String) {
        let previous = reports(home);
        fs::write(home.join("requests"), "").unwrap();
        fs::write(home.join("phases"), "").unwrap();
        let start = Instant::now();
        let output = execute(home, &home.join(".local/bin/update-all"), args);
        let wall = start.elapsed();
        assert_eq!(output.status.code(), Some(i32::from(failed)), "{output:?}");
        let requests = fs::read_to_string(home.join("requests")).unwrap();
        let new = reports(home);
        let paths = new.difference(&previous).collect::<Vec<_>>();
        assert_eq!(paths.len(), 1);
        let report: Value = serde_json::from_slice(&fs::read(paths[0]).unwrap()).unwrap();
        assert_eq!(report["exit_code"], i32::from(failed));
        crate::ua_errln!(
            "ordinary wall={wall:?} requests={}",
            requests.lines().count()
        );
        let mut totals = std::collections::BTreeMap::<String, u128>::new();
        for line in fs::read_to_string(home.join("phases")).unwrap().lines() {
            let (phase, micros) = line.split_once(' ').unwrap();
            *totals.entry(phase.to_owned()).or_default() += micros.parse::<u128>().unwrap();
        }
        crate::ua_errln!("callback phases (microseconds) {totals:?}");
        if !failed {
            assert!(String::from_utf8_lossy(&output.stderr).contains("fixture diagnostic"));
            assert!(!String::from_utf8_lossy(&output.stdout).contains("fixture diagnostic"));
            for product in PRODUCTS {
                for phase in ["writer_lock", "observation", "discovery", "metadata"] {
                    assert!(totals.contains_key(&format!("{product}/{phase}")));
                }
                for phase in ["payload", "activation"] {
                    assert_eq!(
                        totals.contains_key(&format!("{product}/{phase}")),
                        requests.contains(&format!("{product}-1.0.2-linux-x86_64"))
                    );
                }
            }
        }
        (report, requests)
    }

    pub fn run() {
        if env::args().nth(1).as_deref() == Some("--version") {
            let mut file = File::open(env::current_exe().unwrap()).unwrap();
            file.seek(SeekFrom::End(-16)).unwrap(); // Length of the appended "update-all 1.0.N".
            let mut version = String::new();
            file.read_to_string(&mut version).unwrap();
            crate::ua_outln!("{version}");
            return;
        }
        if let Some(home) = env::var_os(ROOT) {
            assert_eq!(Some(home.clone()), env::var_os("HOME"));
            assert!(Path::new(&home).join("releases").is_dir());
            assert!(FIXTURE_SOURCE
                .set(FixtureSource {
                    root_key: public(&SigningKey::from_bytes(&[31; 32])),
                    elapsed,
                    read: source
                })
                .is_ok());
            if env::args().nth(2).as_deref() == Some("update-if-installed") {
                // Even a JSON diagnostic must stay out of the operation document.
                crate::ua_errln!(r#"{{"warning":"fixture diagnostic"}}"#);
            }
            if let Err(err) = crate::main_entry() {
                if let Some(exit) = err.downcast_ref::<crate::CommonOperationExit>() {
                    std::process::exit(exit.0);
                }
                crate::ua_errln!("{err:#}");
                std::process::exit(1);
            }
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        assert!(Command::new("rustc")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/native_product.rs"
            ))
            .arg("-o")
            .arg(home.join("native"))
            .status()
            .unwrap()
            .success());
        for product in PRODUCTS {
            let old = publish(home, product, 1);
            publish(home, product, 2);
            invoke(
                home,
                &env::current_exe().unwrap(),
                &[
                    "product",
                    "install",
                    product,
                    "--offline",
                    "--json",
                    "--root-document",
                    old.join("dev-tools-root.json").to_str().unwrap(),
                    "--manifest",
                    old.join(format!("{product}-stable.json")).to_str().unwrap(),
                    "--artifact",
                    old.join(format!("{product}-1.0.1-linux-x86_64"))
                        .to_str()
                        .unwrap(),
                ],
            );
            verify(home, product, "1.0.1");
        }
        let index = PRODUCTS.map(|product| {
            json!({
                "tag_name":format!("{product}/v1.0.2"),"draft":false,"prerelease":false,"assets":[]
            })
        });
        for (i, page) in index.chunks(3).enumerate() {
            fs::write(
                home.join(format!("releases/page{}", i + 1)),
                serde_json::to_vec(page).unwrap(),
            )
            .unwrap();
        }
        fs::write(home.join("interrupt"), b"").unwrap();
        let (_, interrupted) = ordinary(
            home,
            &[
                "--plain",
                "--completions",
                "off",
                "--only",
                "builtin/dev-tools-dev-cache",
            ],
            true,
        );
        assert!(interrupted.contains("dev-cache-1.0.2-linux-x86_64"));
        verify(home, "dev-cache", "1.0.1");
        fs::remove_file(home.join("interrupt")).unwrap();
        let shadow = home.join("shadow/dev-cache");
        fs::create_dir(home.join("shadow")).unwrap();
        fs::write(&shadow, b"unmanaged").unwrap();
        fs::set_permissions(&shadow, fs::Permissions::from_mode(0o700)).unwrap();
        let selection = PRODUCTS.map(|p| format!("builtin/dev-tools-{p}")).join(",");
        let args = ["--plain", "--completions", "off", "--only", &selection];
        for repeat in [false, true] {
            if repeat {
                fs::set_permissions(&shadow, fs::Permissions::from_mode(0o600)).unwrap();
            }
            let (report, requests) = ordinary(home, &args, false);
            let tasks = report["tasks"].as_array().unwrap();
            assert_eq!(tasks.len(), 4);
            for product in PRODUCTS {
                verify(home, product, "1.0.2");
                let task = tasks
                    .iter()
                    .find(|t| t["task_id"] == format!("builtin/dev-tools-{product}"))
                    .unwrap();
                let row = &task["report_sections"][0]["rows"][0];
                assert_eq!(row["name"], product);
                if product == "dev-cache" {
                    let visible = if repeat {
                        home.join(".local/bin/dev-cache")
                    } else {
                        shadow.clone()
                    };
                    assert!(
                        row["note"]
                            .as_str()
                            .unwrap()
                            .contains(&format!("PATH {}", visible.display())),
                        "{row}"
                    );
                    assert_eq!(fs::read(&shadow).unwrap(), b"unmanaged");
                }
                assert_eq!(row["before"], if repeat { "1.0.2" } else { "1.0.1" });
                assert_eq!(row["after"], "1.0.2");
                assert_eq!(row["status"], if repeat { "passed" } else { "updated" });
                for asset in [
                    "dev-tools-root.json".to_string(),
                    format!("{product}-stable.json"),
                ] {
                    let name = format!("{product}/v1.0.2/{asset}");
                    assert_eq!(requests.lines().filter(|n| *n == name).count(), 1);
                }
            }
            for page in ["page1", "page2"] {
                assert_eq!(requests.lines().filter(|n| *n == page).count(), 1);
            }
            assert_eq!(
                requests
                    .lines()
                    .filter(|n| n.ends_with("linux-x86_64"))
                    .count(),
                if repeat { 0 } else { 4 }
            );
        }
        // An authentic old release served at a newer tag must not appear current.
        for product in ["update-all", "dev-cache"] {
            let dir = home.join(format!("releases/{product}"));
            std::os::unix::fs::symlink(dir.join("v1.0.2"), dir.join("v1.0.3")).unwrap();
        }
        let page = home.join("releases/page1");
        let original = fs::read_to_string(&page).unwrap();
        fs::write(&page, original.replace("v1.0.2", "v1.0.3")).unwrap();
        let failure = execute(
            home,
            &home.join(".local/bin/update-all"),
            &["product", "update-if-installed", "update-all", "--json"],
        );
        assert_eq!(failure.status.code(), Some(4), "{failure:?}");
        let result: Value = serde_json::from_slice(&failure.stdout).unwrap();
        assert_eq!(result["schema"], "dev-tools-operation-result-v2");
        assert_eq!(result["product"], "update-all");
        assert_eq!(result["operation"], "update_apply");
        assert_eq!(result["exit_code"], 4);
        assert_eq!(result["outcome"], "authenticity_violation");
        assert_eq!(result["changed"], false);
        assert_eq!(result["installed_version"], "1.0.2");
        let (report, requests) = ordinary(
            home,
            &[
                "--plain",
                "--completions",
                "off",
                "--only",
                "builtin/dev-tools-update-all,builtin/dev-tools-dev-cache",
            ],
            true,
        );
        assert_eq!(report["tasks"].as_array().unwrap().len(), 2);
        assert!(report["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|task| task["status"] == "failed"));
        let task = report["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|task| task["task_id"] == "builtin/dev-tools-update-all")
            .unwrap();
        let section = &task["report_sections"][0];
        assert_eq!(section["key"], "operation_results");
        let row = &section["rows"][0];
        assert_eq!(row["name"], "update-all");
        assert_eq!(row["after"], "1.0.2");
        assert_eq!(row["status"], "failed");
        assert!(row["note"]
            .as_str()
            .unwrap()
            .contains("authenticity violation"));
        assert!(requests.contains("update-all/v1.0.3/update-all-stable.json"));
        assert!(requests.contains("dev-cache/v1.0.3/dev-cache-stable.json"));
        assert!(!requests.contains("linux-x86_64"));
        fs::write(page, original).unwrap();
        // A rejected manifest must not discard another selected product's observations.
        fs::write(
            home.join("releases/dev-cache/v1.0.2/dev-cache-stable.json"),
            b"{}",
        )
        .unwrap();
        let subset = PRODUCTS[1..]
            .iter()
            .map(|p| format!("builtin/dev-tools-{p}"))
            .collect::<Vec<_>>()
            .join(",");
        let (report, requests) = ordinary(
            home,
            &[
                "--plain",
                "--completions",
                "off",
                "--only",
                &subset,
                "--exclude",
                "builtin/dev-tools-skills-sync",
            ],
            true,
        );
        assert_eq!(report["tasks"].as_array().unwrap().len(), 2);
        assert!(report["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["task_id"] == "builtin/dev-tools-dev-cache" && t["status"] == "failed"));
        assert!(report["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |t| t["task_id"] == "builtin/dev-tools-sync-configs" && t["status"] == "completed"
            ));
        assert!(!requests.contains("skills-sync") && !requests.contains("update-all"));
        fs::write(home.join("requests"), "").unwrap();
        for product in PRODUCTS {
            verify(home, product, "1.0.2");
            invoke(
                home,
                &home.join(".local/bin/update-all"),
                &["product", "rollback", product, "--json"],
            );
            verify(home, product, "1.0.1");
        }
        assert!(fs::read(home.join("requests")).unwrap().is_empty());
    }
}
