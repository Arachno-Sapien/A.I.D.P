//! Its own file, so its own process: ending the running commands ends all of them.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::tools::command::{end_running, run_command};
use common::TempDir;
use std::time::{Duration, Instant};

/// Quitting runs no destructor, so the app ends running commands itself.
#[tokio::test]
async fn quitting_ends_a_running_command() {
    let temp = TempDir::new();
    let root = temp.path().to_path_buf();
    let command = tokio::spawn(async move {
        let cancel = tokio_util::sync::CancellationToken::new();
        run_command(&root, "sleep 60 & touch started; wait", Duration::from_secs(60), &cancel, 100)
            .await
    });
    let start = Instant::now();
    while !temp.path().join("started").exists() {
        assert!(start.elapsed() < Duration::from_secs(10), "never started");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    end_running();
    // The sleep holds the output open, so this ends only when it does.
    tokio::time::timeout(Duration::from_secs(10), command)
        .await
        .expect("the command kept running")
        .unwrap()
        .unwrap();
}
