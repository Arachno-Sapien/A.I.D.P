use super::client::{CallResult, Client, RemoteTool};
use super::oauth::{self, Credential};
use super::online::{self, Account};
use super::{
    split_name, to_specs, web_address, McpError, ServerConfig, LIST_TIMEOUT, START_TIMEOUT, STDERR_TAIL_BYTES,
};
use crate::gateway::http::Clients;
use crate::gateway::ToolSpec;
use crate::secrets::SecretStore;
use crate::tools::command::{kill_tree, shell_command};
#[cfg(windows)]
use crate::tools::command::Job;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::Child;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

struct Running {
    name: String,
    command: String,
    client: Arc<Client>,
    tools: Vec<RemoteTool>,
    by: RunBy,
    last_used: Instant,
}

/// What a running server's client talks to.
enum RunBy {
    Process(Box<Process>),
    /// An online server (decision 0039): the task that carries messages to it.
    Online(JoinHandle<()>),
}

struct Process {
    child: Child,
    pid: Option<u32>,
    #[cfg(windows)]
    job: Option<Job>,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_task: JoinHandle<()>,
}

/// What online servers need.
#[derive(Clone)]
struct Online {
    http: Clients,
    secrets: Arc<dyn SecretStore>,
}

#[derive(Clone)]
pub struct Hub {
    base: PathBuf,
    online: Option<Online>,
    running: Arc<AsyncMutex<HashMap<u32, Running>>>,
    /// How many times each server was stopped. A start that began before a stop
    /// (Remove or Off pressed while it starts) must not add the server afterwards.
    stops: Arc<Mutex<HashMap<u32, u64>>>,
    /// Servers stopped (turned off or removed) and not turned on since. An agent run
    /// read the server list before it starts each server in turn, so `start` refuses
    /// these. Always locked after `stops`, so a start sees a stop whole or not at all.
    off: Arc<Mutex<HashSet<u32>>>,
    /// One start of a server at a time: a second waits and then uses the first's process.
    starting: Arc<Mutex<HashMap<u32, Arc<AsyncMutex<()>>>>>,
    /// How many agent runs use each server. A held server is never idle: a run can
    /// spend over 10 minutes on commands and approvals between two calls.
    holds: Arc<Mutex<HashMap<u32, usize>>>,
    /// The server and cancel token of each Test and sign-in in flight, by a number
    /// of its own.
    tests: Arc<Mutex<Tests>>,
    /// Cancelled by `stop_all`: the app is quitting, and no start goes on.
    closing: CancellationToken,
}

/// The last Test number given out, and each one in flight: number to (server, token).
type Tests = (u64, HashMap<u64, (u32, CancellationToken)>);

/// Removes a Test's cancel token when the Test ends.
struct TestGuard {
    tests: Arc<Mutex<Tests>>,
    number: u64,
}

impl Drop for TestGuard {
    fn drop(&mut self) {
        let mut guard = self.tests.lock().unwrap_or_else(PoisonError::into_inner);
        guard.1.remove(&self.number);
    }
}

/// Keeps servers from the idle stop while it lives (one agent run).
pub struct Hold {
    holds: Arc<Mutex<HashMap<u32, usize>>>,
    ids: Vec<u32>,
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut guard = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
        for id in &self.ids {
            if let Some(n) = guard.get_mut(id) {
                *n -= 1;
                if *n == 0 {
                    guard.remove(id);
                }
            }
        }
    }
}

impl Hub {
    pub fn hold(&self, ids: &[u32]) -> Hold {
        let mut guard = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
        for id in ids {
            *guard.entry(*id).or_insert(0) += 1;
        }
        Hold {
            holds: Arc::clone(&self.holds),
            ids: ids.to_vec(),
        }
    }

    /// `base` is `<app data dir>/mcp`; each server runs in `base/<name>` (created on start).
    pub fn new(base: PathBuf) -> Self {
        Self {
            base,
            online: None,
            running: Arc::new(AsyncMutex::new(HashMap::new())),
            stops: Arc::new(Mutex::new(HashMap::new())),
            off: Arc::new(Mutex::new(HashSet::new())),
            starting: Arc::new(Mutex::new(HashMap::new())),
            holds: Arc::new(Mutex::new(HashMap::new())),
            tests: Arc::new(Mutex::new((0, HashMap::new()))),
            closing: CancellationToken::new(),
        }
    }

    /// Lets the hub reach online servers, with the user's sign-ins in `secrets`.
    pub fn with_online(mut self, http: reqwest::Client, secrets: Arc<dyn SecretStore>) -> Self {
        self.online = Some(Online { http: Clients::new(http), secrets });
        self
    }

    fn stop_count(&self, id: u32) -> u64 {
        let guard = self.stops.lock().unwrap_or_else(PoisonError::into_inner);
        guard.get(&id).copied().unwrap_or(0)
    }

    /// Drops any start of server `id` in flight, without turning it off.
    fn count_stop(&self, id: u32) {
        let mut guard = self.stops.lock().unwrap_or_else(PoisonError::into_inner);
        *guard.entry(id).or_insert(0) += 1;
    }

    /// The user turned the server on again: agent runs may start it.
    pub fn turn_on(&self, id: u32) {
        self.off.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }

    /// Waits until no other start of server `id` is in progress (or `cancel`).
    async fn start_turn(
        &self,
        id: u32,
        cancel: &CancellationToken,
    ) -> Result<OwnedMutexGuard<()>, McpError> {
        let lock = {
            let mut guard = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(guard.entry(id).or_default())
        };
        tokio::select! {
            turn = lock.lock_owned() => Ok(turn),
            _ = cancel.cancelled() => Err(McpError::Stopped),
        }
    }

    /// Starts the server unless it already runs with the same command and an open stream
    /// (a different command or a closed stream stops the old one first). Returns the number
    /// of tools it offers after `to_specs` filtering. A server stopped since it was last
    /// turned on is refused with `Stopped`.
    pub async fn start(
        &self,
        config: &ServerConfig,
        cancel: &CancellationToken,
    ) -> Result<usize, McpError> {
        let _turn = self.start_turn(config.id, cancel).await?;
        self.start_in_turn(config, cancel, true).await.map(|(count, _)| count)
    }

    /// `start` for the caller holding the server's turn; also says whether it spawned
    /// the process. `respect_off: false` is for Test, which works on a server that is off.
    async fn start_in_turn(
        &self,
        config: &ServerConfig,
        cancel: &CancellationToken,
        respect_off: bool,
    ) -> Result<(usize, bool), McpError> {
        let stops_before = {
            let stops = self.stops.lock().unwrap_or_else(PoisonError::into_inner);
            let off = self.off.lock().unwrap_or_else(PoisonError::into_inner);
            if respect_off && off.contains(&config.id) {
                return Err(McpError::Stopped);
            }
            stops.get(&config.id).copied().unwrap_or(0)
        };
        let existing = {
            let mut guard = self.running.lock().await;
            if let Some(entry) = guard.get_mut(&config.id)
                && entry.command == config.command
                && !entry.client.is_closed()
            {
                entry.last_used = Instant::now();
                return Ok((to_specs(&entry.name, &entry.tools).len(), false));
            }
            guard.remove(&config.id)
        };
        if let Some(old) = existing {
            kill_running(old, false).await;
        }

        if cancel.is_cancelled() || self.closing.is_cancelled() {
            return Err(McpError::Stopped);
        }

        let (client, by) = match web_address(&config.command) {
            Some(url) => self.connect(config.id, url)?,
            None => self.spawn(config).await?,
        };
        let mut entry = Running {
            name: config.name.clone(),
            command: config.command.clone(),
            client: Arc::clone(&client),
            tools: Vec::new(),
            by,
            last_used: Instant::now(),
        };

        let tools_res = tokio::select! {
            res = async {
                client.initialize(START_TIMEOUT, cancel).await?;
                client.list_tools(LIST_TIMEOUT, cancel).await
            } => res,
            _ = self.closing.cancelled() => Err(McpError::Stopped),
        };

        match tools_res {
            Ok(tools) => {
                let count = to_specs(&config.name, &tools).len();
                entry.tools = tools;
                entry.last_used = Instant::now();
                let mut guard = self.running.lock().await;
                // Checked under the lock `stop` takes after counting, so one of the two sees the other.
                if self.stop_count(config.id) != stops_before || self.closing.is_cancelled() {
                    drop(guard);
                    kill_running(entry, false).await;
                    return Err(McpError::Stopped);
                }
                let displaced = guard.insert(config.id, entry);
                drop(guard);
                if let Some(old) = displaced {
                    kill_running(old, false).await;
                }
                Ok((count, true))
            }
            Err(McpError::Closed { .. }) => {
                let tail = kill_running(entry, true).await;
                Err(McpError::Closed { stderr: tail })
            }
            Err(err) => {
                kill_running(entry, false).await;
                Err(online::unmask(err))
            }
        }
    }

    /// The client of an online server.
    fn connect(&self, id: u32, url: reqwest::Url) -> Result<(Arc<Client>, RunBy), McpError> {
        let Some(online) = self.online.clone() else {
            return Err(McpError::Start {
                message: "online servers are not available here".into(),
            });
        };
        let (reader, writer, task) =
            online::connect(Account::new(id, url, online.http, online.secrets));
        Ok((Client::new(reader, writer), RunBy::Online(task)))
    }

    /// Starts a program and the client that talks to it.
    async fn spawn(&self, config: &ServerConfig) -> Result<(Arc<Client>, RunBy), McpError> {
        let dir = self.base.join(&config.name);
        std::fs::create_dir_all(&dir).map_err(|e| McpError::Start {
            message: e.to_string(),
        })?;

        let mut std_cmd = shell_command(&config.command);
        std_cmd.current_dir(&dir);
        std_cmd.stdin(Stdio::piped());
        std_cmd.stdout(Stdio::piped());
        std_cmd.stderr(Stdio::piped());

        let mut cmd = tokio::process::Command::from(std_cmd);
        cmd.kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|e| McpError::Start {
            message: e.to_string(),
        })?;
        let pid = child.id();
        #[cfg(windows)]
        let job = Job::holding(&child);

        let Some(stdin) = child.stdin.take() else {
            kill_tree(pid).await;
            let _ = child.start_kill();
            return Err(McpError::Start {
                message: "failed to capture stdin".into(),
            });
        };
        let Some(stdout) = child.stdout.take() else {
            kill_tree(pid).await;
            let _ = child.start_kill();
            return Err(McpError::Start {
                message: "failed to capture stdout".into(),
            });
        };
        let stderr_pipe = child.stderr.take();
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let stderr_ref = Arc::clone(&stderr);
        let stderr_task = tokio::spawn(async move {
            if let Some(mut reader) = stderr_pipe {
                let mut buf = [0u8; 4096];
                while let Ok(n) = reader.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    let mut guard = stderr_ref.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.extend_from_slice(&buf[..n]);
                    if guard.len() > STDERR_TAIL_BYTES {
                        let excess = guard.len() - STDERR_TAIL_BYTES;
                        guard.drain(..excess);
                    }
                }
            }
        });

        Ok((
            Client::new(stdout, stdin),
            RunBy::Process(Box::new(Process {
                child,
                pid,
                #[cfg(windows)]
                job,
                stderr,
                stderr_task,
            })),
        ))
    }

    /// Signs the user in to an online server: `open` shows a page in their browser, and
    /// the answer comes back to this computer. Ends with `cancel_test` or Remove.
    pub async fn sign_in(
        &self,
        config: &ServerConfig,
        open: impl Fn(&reqwest::Url) -> Result<(), String> + Send + Sync,
    ) -> Result<(), String> {
        let (online, url) = self.online_server(config)?;
        let (_guard, cancel) = self.begin_test(config.id);
        let credential = oauth::sign_in(&online.http, &url, open, &cancel).await?;
        {
            // Held over the save, so once `cancel_test` returns none can follow it.
            let _tests = self.tests.lock().unwrap_or_else(PoisonError::into_inner);
            if cancel.is_cancelled() {
                return Err("Sign-in cancelled.".to_string());
            }
            oauth::save(online.secrets.as_ref(), config.id, &credential)?;
        }
        self.forget_running(config.id).await;
        Ok(())
    }

    /// Uses a token the user made at the service instead of signing in.
    pub async fn use_token(&self, config: &ServerConfig, token: &str) -> Result<(), String> {
        self.online_server(config)?;
        let credential = Credential::from_token(token)?;
        self.save(config.id, &credential).await
    }

    /// Forgets the sign-in or token of server `id`.
    pub async fn sign_out(&self, id: u32) -> Result<(), String> {
        if let Some(online) = &self.online {
            oauth::delete(online.secrets.as_ref(), id)?;
        }
        self.forget_running(id).await;
        Ok(())
    }

    /// Remove in Settings: forgets an online server's sign-in, then stops it. Programs
    /// have none, so they can be removed without a keychain. A failure leaves the
    /// server as it was.
    pub async fn remove(&self, config: &ServerConfig) -> Result<(), String> {
        self.cancel_test(config.id);
        if web_address(&config.command).is_some() {
            self.sign_out(config.id).await?;
        }
        self.stop(config.id).await;
        Ok(())
    }

    /// After the sign-in changed: a server running or starting has the old one.
    async fn forget_running(&self, id: u32) {
        self.count_stop(id);
        self.drop_running(id).await;
    }

    fn online_server(&self, config: &ServerConfig) -> Result<(Online, reqwest::Url), String> {
        match (self.online.clone(), web_address(&config.command)) {
            (Some(online), Some(url)) => Ok((online, url)),
            _ => Err("Only an online server has a sign-in.".to_string()),
        }
    }

    async fn save(&self, id: u32, credential: &Credential) -> Result<(), String> {
        if let Some(online) = &self.online {
            oauth::save(online.secrets.as_ref(), id, credential)?;
        }
        // The next use connects again, with it.
        self.forget_running(id).await;
        Ok(())
    }

    async fn drop_running(&self, id: u32) {
        let entry = self.running.lock().await.remove(&id);
        if let Some(entry) = entry {
            kill_running(entry, false).await;
        }
    }

    /// Registers a Test or a sign-in of server `id`, so `cancel_test` can end it.
    fn begin_test(&self, id: u32) -> (TestGuard, CancellationToken) {
        let cancel = CancellationToken::new();
        let mut guard = self.tests.lock().unwrap_or_else(PoisonError::into_inner);
        guard.0 += 1;
        let number = guard.0;
        guard.1.insert(number, (id, cancel.clone()));
        let test = TestGuard {
            tests: Arc::clone(&self.tests),
            number,
        };
        (test, cancel)
    }

    /// Test in Settings: starts the server (or uses the running one) and returns its
    /// tool names. A server that is turned off is stopped again, because off means
    /// not running; one that is on stays up for the agent run that usually follows.
    /// `config` may be stale (the user turned it on since), so Test stops only a process
    /// it started itself and no agent run holds.
    pub async fn test(&self, config: &ServerConfig) -> Result<Vec<String>, McpError> {
        let (_test, cancel) = self.begin_test(config.id);
        let _turn = self.start_turn(config.id, &cancel).await?;
        let (_, spawned) = self.start_in_turn(config, &cancel, false).await?;
        let names = self
            .specs(&[config.id])
            .await
            .iter()
            .filter_map(|s| split_name(&s.name).map(|(_, tool)| tool.to_string()))
            .collect();
        let held = self
            .holds
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&config.id);
        // Turned off in this session: no run may use it, so a hold doesn't count.
        let off_now = self.is_off(config.id);
        if spawned && (off_now || (!config.enabled && !held)) {
            self.drop_running(config.id).await;
        }
        Ok(names)
    }

    /// Cancel in Settings: ends every Test and sign-in of server `id` in flight.
    pub fn cancel_test(&self, id: u32) {
        let guard = self.tests.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, cancel) in guard.1.values().filter(|(server, _)| *server == id) {
            cancel.cancel();
        }
    }

    /// The tools of the running servers among `ids`, in `id` order.
    pub async fn specs(&self, ids: &[u32]) -> Vec<ToolSpec> {
        let guard = self.running.lock().await;
        let mut active: Vec<(u32, &Running)> = guard
            .iter()
            .filter(|(id, r)| ids.contains(id) && !r.client.is_closed())
            .map(|(id, r)| (*id, r))
            .collect();
        active.sort_by_key(|(id, _)| *id);
        active
            .into_iter()
            .flat_map(|(_, r)| to_specs(&r.name, &r.tools))
            .collect()
    }

    /// Calls `mcp__server__tool` on server `server_id`, the one the run started (ids are
    /// never reused, so a newer server with the same name can't answer). Unknown server
    /// or tool: `Protocol { message: "no such tool" }`.
    pub async fn call(
        &self,
        server_id: u32,
        full_name: &str,
        arguments: serde_json::Value,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<CallResult, McpError> {
        let Some((server, tool)) = split_name(full_name) else {
            return Err(McpError::Protocol {
                message: "no such tool".into(),
            });
        };
        if self.is_off(server_id) {
            return Err(McpError::Protocol {
                message: "no such tool".into(),
            });
        }

        let client = {
            let mut guard = self.running.lock().await;
            let Some(entry) = guard.get_mut(&server_id).filter(|r| r.name == server) else {
                return Err(McpError::Protocol {
                    message: "no such tool".into(),
                });
            };
            let allowed = to_specs(&entry.name, &entry.tools)
                .iter()
                .any(|s| s.name == full_name);
            if !allowed {
                return Err(McpError::Protocol {
                    message: "no such tool".into(),
                });
            }
            entry.last_used = Instant::now();
            Arc::clone(&entry.client)
        };

        match client.call_tool(tool, arguments, timeout, cancel).await {
            Ok(result) => Ok(result),
            Err(McpError::Closed { .. }) => {
                let removed = {
                    let mut guard = self.running.lock().await;
                    if guard
                        .get(&server_id)
                        .is_some_and(|e| Arc::ptr_eq(&e.client, &client))
                    {
                        guard.remove(&server_id)
                    } else {
                        None
                    }
                };
                let stderr = match removed {
                    Some(entry) => kill_running(entry, true).await,
                    None => String::new(),
                };
                Err(McpError::Closed { stderr })
            }
            Err(err) => Err(online::unmask(err)),
        }
    }

    /// Turned off or removed in Settings since it was last turned on.
    fn is_off(&self, id: u32) -> bool {
        self.off
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&id)
    }

    /// Off or Remove in Settings: stops the server, and keeps agent runs from starting
    /// it until `turn_on`.
    pub async fn stop(&self, id: u32) {
        {
            let mut stops = self.stops.lock().unwrap_or_else(PoisonError::into_inner);
            *stops.entry(id).or_insert(0) += 1;
            self.off.lock().unwrap_or_else(PoisonError::into_inner).insert(id);
        }
        self.cancel_test(id);
        let entry = {
            let mut guard = self.running.lock().await;
            guard.remove(&id)
        };
        if let Some(r) = entry {
            kill_running(r, false).await;
        }
    }

    /// For quitting: no start goes on, and every server is ended.
    pub async fn stop_all(&self) {
        self.closing.cancel();
        // A start holds its server's turn until it has cleaned up.
        let turns: Vec<_> = {
            let guard = self.starting.lock().unwrap_or_else(PoisonError::into_inner);
            guard.values().cloned().collect()
        };
        let done = futures_util::future::join_all(turns.into_iter().map(|t| t.lock_owned()));
        let _ = tokio::time::timeout(Duration::from_secs(2), done).await;
        let entries: Vec<Running> = {
            let mut guard = self.running.lock().await;
            guard.drain().map(|(_, r)| r).collect()
        };
        // Together, so quitting waits for the slowest server, not for each in turn.
        futures_util::future::join_all(entries.into_iter().map(|e| kill_running(e, false))).await;
    }

    /// Stops closed servers, and servers no run holds that were not used for `older_than`.
    pub async fn stop_idle(&self, older_than: Duration) {
        let now = Instant::now();
        let entries: Vec<Running> = {
            let mut guard = self.running.lock().await;
            let held: Vec<u32> = {
                let holds = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
                holds.keys().copied().collect()
            };
            let stale: Vec<u32> = guard
                .iter()
                .filter(|(id, r)| {
                    r.client.is_closed()
                        || (!held.contains(id)
                            && now.saturating_duration_since(r.last_used) >= older_than)
                })
                .map(|(id, _)| *id)
                .collect();
            stale.into_iter().filter_map(|id| guard.remove(&id)).collect()
        };
        for entry in entries {
            kill_running(entry, false).await;
        }
    }

    pub async fn is_running(&self, id: u32) -> bool {
        let guard = self.running.lock().await;
        guard.get(&id).is_some_and(|r| !r.client.is_closed())
    }
}

async fn kill_running(entry: Running, collect_stderr: bool) -> String {
    drop(entry.client);
    let mut process = match entry.by {
        RunBy::Process(process) => process,
        RunBy::Online(task) => {
            task.abort();
            return String::new();
        }
    };
    if collect_stderr {
        let _ = tokio::time::timeout(Duration::from_millis(300), &mut process.stderr_task).await;
    }
    kill_tree(process.pid).await;
    #[cfg(windows)]
    drop(process.job);
    let _ = process.child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(2), process.child.wait()).await;
    process.stderr_task.abort();

    if !collect_stderr {
        return String::new();
    }
    format_stderr(&process.stderr)
}

fn format_stderr(buf: &Mutex<Vec<u8>>) -> String {
    let raw = buf.lock().unwrap_or_else(PoisonError::into_inner);
    let s = String::from_utf8_lossy(&raw);
    let trimmed = s.trim();
    let count = trimmed.chars().count();
    if count <= 500 {
        trimmed.to_string()
    } else {
        trimmed.chars().skip(count - 500).collect()
    }
}
