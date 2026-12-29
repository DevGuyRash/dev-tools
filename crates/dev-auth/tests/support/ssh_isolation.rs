//! Workload Git authenticates over SSH with the workload's agent only.
use super::*;

const CASE: &str = "ssh_isolation::workload_git_ignores_personal_ssh_identities";

#[test]
fn workload_git_ignores_personal_ssh_identities() {
    let user = nix::unistd::User::from_uid(nix::unistd::Uid::effective())
        .unwrap()
        .unwrap();
    if user.name == "dev-auth-test" {
        run_installed_user_only_validation_child(Some(exercise));
        return;
    }
    let sandbox = NativeUserSandbox::new();
    sandbox.install_binary(&sandbox.root.join("product"));
    let _store = enrolled_store::EnrolledStore::start(
        &sandbox.runtime,
        std::collections::BTreeMap::from([
            ("automation".into(), "fixture-enrollment-one".into()),
            ("secondary".into(), "fixture-enrollment-two".into()),
        ]),
    );
    let output = bounded_output_with_timeout(
        sandbox
            .command(&std::env::current_exe().unwrap(), &sandbox.home)
            .args(["--exact", CASE, "--test-threads=1", "--nocapture"]),
        Duration::from_secs(120),
        "workload SSH isolation fixture",
    );
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn exercise(paths: &dev_auth::setup::SetupPaths, root: &Path) {
    let user = nix::unistd::User::from_uid(nix::unistd::Uid::effective())
        .unwrap()
        .unwrap();
    // OpenSSH reads the account's own files whatever HOME says.
    let personal = user.dir.join(".ssh");
    fs::create_dir(&personal).unwrap();
    fs::set_permissions(&personal, fs::Permissions::from_mode(0o700)).unwrap();
    let personal_config = personal.join("config");
    fs::write(
        &personal_config,
        "Host *\n  IdentityAgent ~/personal-agent.sock\n  IdentityFile ~/personal-key\n  IdentitiesOnly yes\n",
    )
    .unwrap();
    fs::set_permissions(&personal_config, fs::Permissions::from_mode(0o600)).unwrap();

    // Records what the real OpenSSH would use for the arguments Git passes.
    let ssh = root.join("recording ssh");
    let effective = root.join("effective-ssh-configuration");
    let offered = root.join("offered-agent-keys");
    fs::write(
        &ssh,
        format!(
            "#!/bin/sh\n/usr/bin/ssh -G \"$@\" >> '{}'\n/usr/bin/ssh-add -L >> '{}'\nexit 1\n",
            effective.display(),
            offered.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    fs::copy("/usr/bin/git", root.join("native-tool")).unwrap();
    // The first Git is told to use another SSH command. The second starts after
    // the settings Git considers local to one repository are gone, as in a hook.
    fs::write(
        root.join("generic-worker"),
        r#"#!/bin/sh
git -c core.sshCommand=/usr/bin/false ls-remote ssh://git@direct.invalid/fixture.git
git -c alias.nested='!unset $(git rev-parse --local-env-vars); git ls-remote ssh://git@nested.invalid/fixture.git' nested
"#,
    )
    .unwrap();
    let policy_path = user.dir.join(".config/dev-auth/policy-v3.toml");
    let mut policy: toml::Value =
        toml::from_str(&fs::read_to_string(&policy_path).unwrap()).unwrap();
    policy["programs"]["ssh"] = ssh.to_str().unwrap().into();
    let workload_key = policy["workload_caps"]["worker"]["operations"]["ssh"]["ssh"]["public_key"]
        .as_str()
        .unwrap()
        .to_owned();
    fs::write(&policy_path, toml::to_string_pretty(&policy).unwrap()).unwrap();

    let output = bounded_output(
        Command::new(paths.bin_dir.join("dev-auth"))
            .args([
                "workload",
                "launch",
                "generic-worker",
                "--non-interactive",
                "--",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .current_dir(root),
    );
    let effective = fs::read_to_string(&effective).unwrap_or_else(|error| {
        panic!(
            "workload Git did not start SSH: {error}; stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    let mut settings = effective
        .lines()
        .filter(|line| {
            [
                "hostname ",
                "identitiesonly ",
                "identityagent ",
                "identityfile ",
                "preferredauthentications ",
            ]
            .iter()
            .any(|setting| line.starts_with(setting))
        })
        .collect::<Vec<_>>();
    settings.sort_unstable();
    assert_eq!(
        settings,
        [
            "hostname direct.invalid",
            "hostname nested.invalid",
            "identitiesonly no",
            "identitiesonly no",
            "identityfile none",
            "identityfile none",
            "preferredauthentications publickey",
            "preferredauthentications publickey",
        ],
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let offered = fs::read_to_string(&offered).unwrap();
    let offered = offered
        .lines()
        .map(|line| line.split(' ').take(2).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let workload_key = workload_key.split(' ').take(2).collect::<Vec<_>>();
    assert_eq!(offered, [workload_key.clone(), workload_key]);
}
