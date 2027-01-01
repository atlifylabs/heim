use std::process::Command;

fn heim(dir: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_heim"));
    cmd.env("HEIM_DATA_DIR", dir)
        .env_remove("HEIM_QUOTA_MB")
        .env_remove("HEIM_LOCAL_ONLY")
        .env_remove("HEIM_BIND");
    cmd
}

#[test]
fn display_output_is_aggregate_only_and_never_initializes_an_identity() {
    let dir = tempfile::tempdir().unwrap();
    let node = dir.path().join("node");
    let missing = heim(&node).args(["status", "--json"]).output().unwrap();
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(!node.exists());

    let bad = heim(&node).args(["allow", "invalid"]).output().unwrap();
    assert!(!bad.status.success());
    assert!(!node.exists());

    let peer = iroh::SecretKey::generate().public().to_string();
    assert!(
        heim(&node)
            .args(["allow", &peer, "--label", "personal phone"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let out = heim(&node)
        .args(["status", "--json", "--quota-mb", "8"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let snapshot: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        snapshot,
        serde_json::json!({
            "schema_version": 1, "authorized_peers": 1, "envelope_count": 0,
            "blob_count": 0, "total_bytes": 0, "quota_bytes": 8 * 1024 * 1024
        })
    );
    assert!(!node.join("node.key").exists());
}

#[test]
fn pairing_tickets_use_fresh_random_values() {
    let dir = tempfile::tempdir().unwrap();
    let pair = || {
        let out = heim(dir.path()).arg("pair").output().unwrap();
        assert!(out.status.success());
        let text = std::str::from_utf8(&out.stdout).unwrap();
        atlify_identity::AtlifyTicket::decode_and_verify(
            text.trim(),
            atlify_identity::now_epoch_ms(),
        )
        .unwrap()
        .payload
    };
    let a = pair();
    let b = pair();
    assert_eq!(a.endpoint_id, b.endpoint_id);
    assert_eq!(a.secret.len(), 16);
    assert_ne!(a.secret, b.secret);
}

#[test]
fn explicit_bind_only_runs_in_direct_mode() {
    let dir = tempfile::tempdir().unwrap();
    let result = heim(dir.path())
        .args(["start", "--bind", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("--local-only"));
    assert!(!dir.path().join("node.key").exists());
}
