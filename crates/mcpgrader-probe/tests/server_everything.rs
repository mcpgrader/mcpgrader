//! Live test against the reference "everything" server. Needs Node and network
//! access for `npx`, so it is ignored by default:
//! `cargo test -p mcpgrader-probe -- --ignored`

use mcpgrader_probe::{ProbeOptions, probe_stdio};

#[tokio::test]
#[ignore = "needs node/npx and network access"]
async fn probes_server_everything() {
    let cmd = ["npx", "-y", "@modelcontextprotocol/server-everything"]
        .map(String::from)
        .to_vec();
    // npx may need to download the package first, so allow a long connect.
    let opts = ProbeOptions {
        connect_timeout: Some(std::time::Duration::from_secs(90)),
        ..ProbeOptions::default()
    };

    let snapshot = probe_stdio(cmd, opts).await.expect("probe should succeed");

    assert!(!snapshot.server.name.is_empty(), "server name is empty");
    assert!(!snapshot.tools.is_empty(), "no tools listed");
    assert!(snapshot.timings.list_ms.contains_key("tools/list"));
    assert!(!snapshot.protocol_version.is_empty());
}

#[tokio::test]
async fn missing_command_is_a_spawn_error() {
    let cmd = vec!["definitely-not-a-real-command-mcpgrader".to_string()];
    let error = probe_stdio(cmd, ProbeOptions::default())
        .await
        .expect_err("spawn should fail");
    assert!(matches!(error, mcpgrader_probe::ProbeError::Spawn { .. }));
}

#[tokio::test]
async fn server_that_exits_immediately_fails_to_connect() {
    let error = probe_stdio(vec!["false".to_string()], ProbeOptions::default())
        .await
        .expect_err("connect should fail");
    assert!(matches!(error, mcpgrader_probe::ProbeError::Connect(_)));
}
