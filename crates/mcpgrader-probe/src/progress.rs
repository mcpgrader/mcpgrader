use std::sync::Arc;

/// Where a probe is, for a caller that wants to show progress. The probe crate only
/// reports the phase; drawing it is the caller's business.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Starting a server command, or sending the first request to an HTTP server.
    Starting,
    /// Connecting to an HTTP server.
    Connecting,
    /// An `mcp-remote` command may wait for a browser login this many seconds.
    WaitingForLogin {
        secs: u64,
    },
    /// Listing tools. `count` is how many have arrived (0 before the first page).
    ListingTools {
        count: usize,
    },
    ListingPromptsAndResources,
    RawProbes,
    /// Probing a command-line tool: the command being probed (1-based) of the
    /// `total` known so far. The total can grow while subcommands are found.
    CliCommand {
        index: usize,
        total: usize,
    },
}

/// A callback that gets each [`Phase`] as the probe enters it. It runs on the probe's
/// thread, so it must be quick and must not block.
#[derive(Clone)]
pub struct Progress(Arc<dyn Fn(Phase) + Send + Sync>);

impl Progress {
    pub fn new(callback: impl Fn(Phase) + Send + Sync + 'static) -> Self {
        Self(Arc::new(callback))
    }

    pub(crate) fn report(progress: &Option<Self>, phase: Phase) {
        if let Some(progress) = progress {
            (progress.0)(phase);
        }
    }
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Progress")
    }
}
