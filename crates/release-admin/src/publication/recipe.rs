//! One product, two independent candidates, one admitted publication.
use super::*;
use crate::{
    inspect_clean_checkout, read_public_key_text, require_canonical_directory, run_git, set_build,
    set_compare,
};
use dev_tools_release::{latest_product_release, verify_root_bytes, VerifiedRelease};
use semver::Version;

const TARGET: &str = "linux-x86_64";

#[derive(Debug, Args)]
pub(crate) struct ReleaseArgs {
    product: String,
    /// Full commit at HEAD, already merged into origin/main.
    source_commit: String,
    /// Reviewed host paths and public signing identity, outside the checkout.
    #[arg(long)]
    settings: PathBuf,
    /// Override the candidate directory, for example after an incomplete build.
    #[arg(long)]
    workspace: Option<PathBuf>,
    /// Publish only after comparing and authenticating both candidates.
    #[arg(long)]
    publish: bool,
    /// Recheck two retained candidates without building or signing again.
    #[arg(long)]
    resume: bool,
    /// Use a local signed predecessor for an offline rehearsal only.
    #[arg(long, conflicts_with = "publish")]
    previous_manifest: Option<PathBuf>,
    /// Independently qualified MSVC artifact for this product.
    #[arg(long, conflicts_with = "resume")]
    windows_artifact: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    workspace: PathBuf,
    cargo: PathBuf,
    cargo_home: PathBuf,
    git: PathBuf,
    trusted_root_public_key: PathBuf,
    signer_profile: String,
    dev_auth_command: PathBuf,
    git_command: PathBuf,
    gh_command: PathBuf,
    git_signing_public_key: String,
}

pub(super) fn check_remote(commands: &mut impl PublicationCommands, commit: &str) -> Result<()> {
    ensure_admitted(commands)?;
    if !ensure_source(commands, commit, "origin", REPOSITORY)? {
        bail!("set release requires an HTTPS origin for fetch and push");
    }
    let output = require_success(
        commands.git(&os_args([
            "ls-remote",
            "--refs",
            "origin",
            "refs/heads/main",
        ]))?,
        "inspect remote main",
    )?;
    let head = one_line(&output.stdout, "remote main")?
        .strip_suffix("\trefs/heads/main")
        .filter(|oid| valid_lower_hex(oid, 40))
        .context("expected one remote main commit")?;
    require_success(
        commands.git(&os_args(["merge-base", "--is-ancestor", commit, head]))?,
        "source must be merged into current remote main; fetch origin before retrying",
    )?;
    Ok(())
}

pub(super) struct Predecessor {
    release: VerifiedRelease,
    targets: BTreeSet<String>,
}

impl Predecessor {
    fn require_coverage(&self, targets: &BTreeSet<String>) -> Result<()> {
        if let Some(missing) = self.targets.difference(targets).next() {
            bail!("cannot drop previously published target {missing}");
        }
        Ok(())
    }
}

pub(super) fn predecessor(
    product: &str,
    trusted: &str,
    root: &[u8],
    local: Option<&Path>,
) -> Result<Predecessor> {
    let (manifest, expected) = if let Some(path) = local {
        (read_bounded_file(path, METADATA_LIMIT)?, None)
    } else {
        let policy = product_https_policy("release-admin".into());
        let latest = latest_product_release(product, None, |url, limit| {
            Ok(fetch_https(url, &policy, limit, None)?.bytes)
        })?;
        let published = fetch_https(&latest.root_url, &policy, METADATA_LIMIT, None)?.bytes;
        let current = verify_root_bytes(root, trusted)?;
        let live = verify_root_bytes(&published, trusted)?;
        if current.generation < live.generation
            || (current.generation == live.generation && current.sha256 != live.sha256)
        {
            bail!("checkout release root is stale or conflicts with the published root");
        }
        (
            fetch_https(&latest.manifest_url, &policy, METADATA_LIMIT, None)?.bytes,
            Some(latest.version),
        )
    };
    let releases = verify_release_set_metadata(
        &ReleaseMetadata {
            root: root.to_vec(),
            manifest,
        },
        &ReleaseAuthority {
            trusted_root_key: trusted.to_owned(),
            product: product.to_owned(),
            accepted_manifest_schemas: crate::manifest_policy::accepted_schemas(product),
            target: TARGET.into(),
            artifact_url: product_artifact_url_policy(),
            require_source_commit: true,
            engine_protocol: 1,
        },
    )?;
    let targets = releases.iter().map(|r| r.target.clone()).collect();
    let release = releases
        .into_iter()
        .find(|r| r.target == TARGET)
        .context("missing Linux predecessor")?;
    if expected.is_some_and(|version| version != release.version) {
        bail!("published tag and signed version disagree");
    }
    crate::manifest_policy::require_publishable(
        product,
        &release.version.to_string(),
        &release.manifest_schema,
    )?;
    Ok(Predecessor { release, targets })
}

fn next_generation(previous: &VerifiedRelease, version: &Version) -> Result<u64> {
    if version.cmp_precedence(&previous.version).is_le() {
        bail!("selected version must be newer than the published release");
    }
    previous
        .manifest_generation
        .checked_add(1)
        .context("manifest generation exhausted")
}

pub(crate) fn release(args: ReleaseArgs) -> Result<()> {
    let product = args.product;
    let commit = args.source_commit;
    require_accepted_target(&product, TARGET)?;
    if !valid_lower_hex(&commit, 40) {
        bail!("expected a full source commit");
    }
    let settings: Settings = toml::from_str(std::str::from_utf8(&read_bounded_file(
        &args.settings,
        64 * 1024,
    )?)?)
    .map_err(|_| anyhow::anyhow!("invalid release settings"))?;
    let source = require_canonical_directory(&std::env::current_dir()?, false)?;
    let workspace = require_canonical_directory(
        args.workspace.as_deref().unwrap_or(&settings.workspace),
        true,
    )?;
    if workspace.starts_with(&source) {
        bail!("the release workspace must be outside the checkout");
    }
    let git = HeldExecutable::open(&settings.git)?;
    let check = || -> Result<()> {
        inspect_clean_checkout(&git, &settings.git, &source, &commit)?;
        run_git(
            &git,
            &settings.git,
            &[
                "merge-base".into(),
                "--is-ancestor".into(),
                commit.clone().into(),
                "refs/remotes/origin/main".into(),
            ],
            &source,
        )
        .context("source must be merged into the fetched origin/main")?;
        Ok(())
    };
    check()?;
    let versions = set_build::product_versions(&source, &[&product])?;
    let version = Version::parse(&versions[&product])?;
    let root_document = source.join("release-trust/dev-tools-root.json");
    let root = read_bounded_file(&root_document, METADATA_LIMIT)?;
    let trusted = read_public_key_text(&settings.trusted_root_public_key)?;
    let verified = verify_root_bytes(&root, &trusted)?;
    let first = workspace.join(format!("{product}-{commit}-a"));
    let second = workspace.join(format!("{product}-{commit}-b"));
    let publication = SetPublishArgs {
        source_root: source.clone(),
        source_commit: commit.clone(),
        release_root: first.join("releases"),
        trusted_root_public_key: settings.trusted_root_public_key.clone(),
        repository: REPOSITORY.into(),
        remote: "origin".into(),
        dev_auth_command: settings.dev_auth_command.clone(),
        git_command: settings.git_command,
        gh_command: settings.gh_command,
        git_signing_public_key: settings.git_signing_public_key,
        format: PublishFormat::Human,
    };
    let mut publisher = if args.publish {
        let key = ssh_key_identity(&publication.git_signing_public_key)?;
        let mut commands = open_commands(&publication, source.clone())?;
        check_remote(&mut commands, &commit)?;
        Some((commands, key))
    } else {
        None
    };
    let prior = || predecessor(&product, &trusted, &root, args.previous_manifest.as_deref());
    if !args.resume {
        if verified.active_release_keys != 1 {
            bail!("set release requires one active signing key; select one explicitly with set build during rotation");
        }
        let envelope: Value = serde_json::from_slice(&root)?;
        let key_id = envelope["signed"]["release_keys"]
            .as_array()
            .and_then(|keys| keys.iter().find(|key| key["revoked"] == false))
            .and_then(|key| key["key_id"].as_str())
            .context("missing active signing key")?;
        if first.try_exists()? || second.try_exists()? {
            bail!(
                "candidate already exists; use --resume with a complete pair or a fresh workspace"
            );
        }
        let previous = prior()?;
        let mut targets = BTreeSet::from([TARGET.to_owned()]);
        if args.windows_artifact.is_some() {
            targets.insert(WINDOWS_X86_64.to_owned());
        }
        previous.require_coverage(&targets)?;
        let generation = next_generation(&previous.release, &version)?;
        for output in [&first, &second] {
            set_build::construct(set_build::SetBuildArgs {
                source_root: source.clone(),
                source_commit: commit.clone(),
                git: settings.git.clone(),
                cargo: settings.cargo.clone(),
                cargo_home: settings.cargo_home.clone(),
                target: TARGET.into(),
                products: vec![product.clone()],
                windows_artifacts: args
                    .windows_artifact
                    .iter()
                    .map(|path| format!("{product}={}", path.display()))
                    .collect(),
                manifest_generations: vec![generation.to_string()],
                root_document: root_document.clone(),
                trusted_root_public_key: settings.trusted_root_public_key.clone(),
                release_key_id: key_id.to_owned(),
                signer: fs::canonicalize(&settings.dev_auth_command)?,
                signer_profile: settings.signer_profile.clone(),
                output: output.clone(),
            })?;
        }
    }
    set_compare::compare(&first, &second)?;
    let release_root = canonical_directory(&publication.release_root, "release root")?;
    let releases = load_release_set(&release_root, &trusted, &commit)?;
    let [selected] = releases.as_slice() else {
        bail!("expected one product in the candidate")
    };
    if selected.product != product
        || selected.version != version.to_string()
        || read_bounded_file(
            &release_root.join(&product).join("dev-tools-root.json"),
            METADATA_LIMIT,
        )? != root
    {
        bail!("candidate does not match the selected product, version and root");
    }
    // Refresh after construction. A retry may be finishing an already-visible upload.
    validate_candidate(prior()?, selected, args.publish && args.resume)?;
    check()?;
    if let Some((commands, key)) = &mut publisher {
        check_remote(commands, &commit)?;
        publish_verified(&publication, commands, key, &releases)
    } else {
        println!("Verified {product} {version} generation {} from {commit}. Candidates retained at {} and {}. No publication requested.", selected.generation, first.display(), second.display());
        Ok(())
    }
}

pub(super) fn validate_candidate(
    previous: Predecessor,
    selected: &ProductRelease,
    resume_publication: bool,
) -> Result<()> {
    previous.require_coverage(&selected.targets)?;
    let previous = previous.release;
    let product = &selected.product;
    let version = Version::parse(&selected.version)?;
    if resume_publication && previous.version == version {
        if !selected.assets.iter().any(|a| {
            a.path.ends_with(format!("{product}-stable.json"))
                && a.sha256 == previous.manifest_sha256
        }) {
            bail!("published version conflicts with retained candidate");
        }
    } else if selected.generation != next_generation(&previous, &version)? {
        bail!("candidate generation no longer follows the published release");
    }
    Ok(())
}
