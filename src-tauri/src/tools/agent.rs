use super::approvals::{Answer, Approvals};
use super::command;
use super::risky;
use super::run;
use super::servers::Servers;
use super::{
    agent_system_for, head, hyper_specs, hyper_system, outside_tools_spec, server_specs, USE_OUTSIDE_TOOLS, show_arguments, specs_for, ToolAction,
    ToolOutcome, HYPER_MAX_STEPS, MAX_STEPS, SERVER_WAIT,
};
use crate::connections::{AppError, Services};
use crate::db::commands::ANY_FOLDER;
use crate::gateway::{
    ChatEvent, ChatMessage, ChatRequest, ImageInput, ModelProvider, ProviderError, Role,
    ToolOutput, ToolRound, ToolSpec, Usage,
};
use crate::mcp::hub::Hub;
use crate::mcp::{split_name, McpError, ServerConfig, CALL_TIMEOUT};
use crate::workspace::display_path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;

/// Added to a tool result whose images a model that can't read them doesn't get.
pub const IMAGES_NOT_SENT: &str = "\n[This model is not set to read images, so the images were not sent.]";

pub struct McpAccess<'a> {
    pub hub: &'a Hub,
    pub servers: Vec<ServerConfig>,
}

pub struct AgentRun<'a> {
    pub provider: &'a dyn ModelProvider,
    pub model: String,
    pub messages: Vec<ChatMessage>,
    /// The user's own and the project's instructions, added to the system prompt
    /// (decision 0046); empty means none.
    pub instructions: String,
    pub root: PathBuf,
    pub approvals: &'a Approvals,
    pub out: Channel<ChatEvent>,
    pub cancel: CancellationToken,
    pub command_timeout: Duration,
    pub local: crate::gateway::LocalOptions,
    pub text_limit: usize,
    /// Edits and new files are written without asking; the UI shows them all for
    /// review when the run ends (decision 0028). Commands and outside tools still ask.
    pub review_at_end: bool,
    /// The user let this task's commands run without asking (decision 0030).
    pub run_commands: bool,
    /// Whether the user chose to always allow this exact command in this folder
    /// (decision 0030). Asked per call, so it applies within the same task.
    pub command_allowed: &'a (dyn Fn(&str) -> bool + Send + Sync),
    /// Where start_server keeps its servers; `None` leaves the server tools out.
    pub servers: Option<&'a Servers>,
    /// The model is known to read images; only then do tool images reach it (decision 0031).
    pub vision: bool,
    pub mcp: Option<McpAccess<'a>>,
    /// Hyper Mode (decision 0036): everything but the risky steps goes ahead, whatever
    /// `review_at_end` and `run_commands` say. The caller sets a longer `command_timeout`.
    pub hyper: Option<Hyper<'a>>,
}

pub struct Hyper<'a> {
    /// Where the settings the model may ask to change are kept (decision 0037).
    pub services: &'a Services,
    /// The user's home folder, canonical: writes to its settings folders still ask.
    pub home: PathBuf,
    /// How many characters of this run's own steps the model gets back.
    pub history_limit: usize,
}

/// The longest wait for a rate limit in Hyper Mode, and how many in a row.
const RATE_LIMIT_WAIT: u32 = 120;
const RATE_LIMIT_WAITS: u32 = 5;

/// Once the steps pass `limit` characters, drops the oldest until the rest fit in half of
/// it, so a long run changes its own history rarely. The newest stays. Whole rounds, so no
/// tool call is left without its result. Returns whether it dropped any.
fn trim_rounds(rounds: &mut Vec<ToolRound>, limit: usize) -> bool {
    let size = |r: &ToolRound| {
        r.assistant.to_string().len() + r.results.iter().map(|o| o.content.len()).sum::<usize>()
    };
    if rounds.iter().map(size).sum::<usize>() <= limit {
        return false;
    }
    let mut kept = 0;
    let mut first = rounds.len();
    for (i, round) in rounds.iter().enumerate().rev() {
        kept += size(round);
        if kept > limit / 2 && first < rounds.len() {
            break;
        }
        first = i;
    }
    rounds.drain(..first);
    first > 0
}

/// Takes the thinking out of this run's steps. Claude ties each thinking block to exactly
/// what came before it, so after a change to the tools or to an earlier step, sending one
/// back is refused with a 400 (Opus 5.6, Sonnet 5.6, Fable 5.2). Only Anthropic's blocks
/// have these types; every other provider's steps stay as they are.
// ponytail: the model loses its earlier reasoning at each change. Adding tools with
// `tool_addition` messages would keep it, but needs a beta header and a newer model.
fn forget_thinking(rounds: &mut [ToolRound]) {
    for round in rounds {
        if let Some(blocks) = round.assistant.get_mut("content").and_then(|c| c.as_array_mut()) {
            blocks.retain(|b| {
                let kind = b.get("type").and_then(|t| t.as_str());
                !matches!(kind, Some("thinking" | "redacted_thinking"))
            });
        }
    }
}

/// Whether a command the model asked for waits for the user's answer.
/// `args.messages` is moved before the loop, so it takes the fields it reads.
fn command_asks(
    hyper: bool,
    run_commands: bool,
    review_at_end: bool,
    allowed: &(dyn Fn(&str) -> bool + Send + Sync),
    command: &str,
) -> bool {
    if hyper {
        return risky::command(command);
    }
    // With Review at end the agent may already have changed what a remembered
    // command runs (a package.json script) without the user seeing a diff.
    let remembered = !review_at_end && allowed(command);
    !(run_commands || remembered)
}

/// The user's answer to a step; with no receiver (review at the end, a server or
/// commands set to run without asking) it goes ahead unless the user pressed Stop.
async fn edit_answer(
    approvals: &Approvals,
    id: u32,
    rx: Option<tokio::sync::oneshot::Receiver<bool>>,
    cancel: &CancellationToken,
) -> Answer {
    match rx {
        Some(rx) => approvals.wait(id, rx, cancel).await,
        None if cancel.is_cancelled() => Answer::Stopped,
        None => Answer::Yes,
    }
}

/// A server's output once it prints an address, ends, or `SERVER_WAIT` passes.
async fn first_output(
    servers: &Servers,
    server: u32,
    cancel: &CancellationToken,
) -> super::servers::ServerStatus {
    let started = std::time::Instant::now();
    loop {
        let status = servers.output(server).unwrap_or(super::servers::ServerStatus {
            output: String::new(),
            exit_code: None,
            running: false,
        });
        let address = status.output.contains("http://") || status.output.contains("https://");
        if address || !status.running || started.elapsed() >= SERVER_WAIT || cancel.is_cancelled() {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Shows a call's result on its card and keeps it for the model.
fn finish(
    out: &Channel<ChatEvent>,
    results: &mut Vec<ToolOutput>,
    id: u32,
    call_id: String,
    tool_run: run::ToolRun,
) -> Result<(), ProviderError> {
    out.send(ChatEvent::ToolResult {
        id,
        outcome: tool_run.outcome,
    })
    .map_err(|_| ProviderError::Cancelled)?;
    results.push(ToolOutput {
        call_id,
        content: tool_run.for_model,
        is_error: tool_run.is_error,
    });
    Ok(())
}

/// A card that needs no answer, then its result.
fn card_with_result(
    out: &Channel<ChatEvent>,
    results: &mut Vec<ToolOutput>,
    id: u32,
    call_id: String,
    action: ToolAction,
    tool_run: run::ToolRun,
) -> Result<(), ProviderError> {
    out.send(ChatEvent::ToolCall {
        id,
        action,
        needs_answer: false,
    })
    .map_err(|_| ProviderError::Cancelled)?;
    finish(out, results, id, call_id, tool_run)
}

/// A result the model gets as an error, shown as an error on the card.
fn error_run(message: String) -> run::ToolRun {
    run::ToolRun {
        for_model: message.clone(),
        is_error: true,
        outcome: ToolOutcome::Error { message },
    }
}

/// Why a setting wasn't saved, for the model and the card.
fn settings_error(err: AppError) -> run::ToolRun {
    error_run(match err {
        AppError::InvalidInput { message } => message,
        _ => "A.I.D.P couldn't save that setting.".to_string(),
    })
}

/// A call with an invalid name or arguments: an Invalid card and the error.
fn invalid(
    out: &Channel<ChatEvent>,
    results: &mut Vec<ToolOutput>,
    id: u32,
    name: &str,
    call_id: String,
    err: String,
) -> Result<(), ProviderError> {
    let action = ToolAction::Invalid {
        name: name.to_string(),
    };
    card_with_result(out, results, id, call_id, action, error_run(err))
}

/// A server tool called when this surface has none: the same as any unknown tool.
fn unknown_tool(
    out: &Channel<ChatEvent>,
    id: u32,
    name: &str,
    call_id: String,
    results: &mut Vec<ToolOutput>,
) -> Result<(), ProviderError> {
    invalid(out, results, id, name, call_id, format!("There is no tool named {name}."))
}

pub async fn run(args: AgentRun<'_>) -> Result<Usage, ProviderError> {
    run_with_images(args, Vec::new()).await
}

/// Puts `server`'s tools in `list`, in place of any it had there, so none is there twice.
fn offer(list: &mut Vec<ToolSpec>, server: &str, specs: Vec<ToolSpec>) {
    let its = |s: &ToolSpec| split_name(&s.name).is_some_and(|(own, _)| own == server);
    let at = list.iter().position(its).unwrap_or(list.len());
    list.retain(|s| !its(s));
    list.splice(at..at, specs);
}

/// `run`, with `images[i]` attached to `args.messages[i]` (decision 0019).
pub async fn run_with_images(
    mut args: AgentRun<'_>,
    images: Vec<Vec<ImageInput>>,
) -> Result<Usage, ProviderError> {
    let mut specs_list = specs_for(args.command_timeout);
    if args.servers.is_some() {
        specs_list.extend(server_specs());
    }
    if args.hyper.is_some() {
        specs_list.extend(hyper_specs());
    }
    // Outside tool servers start when the model asks for one (`use_outside_tools`).
    let offered: Vec<(String, String)> = args
        .mcp
        .iter()
        .flat_map(|mcp| mcp.servers.iter().filter(|s| s.enabled))
        .map(|s| (s.name.clone(), crate::mcp::describe(&s.command)))
        .collect();
    if !offered.is_empty() {
        specs_list.push(outside_tools_spec(&offered));
    }
    let builtin_count = specs_list.len();
    let mut started: Vec<u32> = Vec::new();
    // Lives until the run ends, so the idle stop can't take a server away mid-run.
    // Taken before the starts, so a Test in Settings sees this run and leaves them up.
    // Each server started in this run stays held until it ends, so the idle stop
    // can't take one away mid-run.
    let mut holds = Vec::new();

    let outside = !offered.is_empty();
    let mut system = if args.hyper.is_some() {
        hyper_system(&display_path(&args.root), outside)
    } else {
        agent_system_for(outside, args.review_at_end)
    };
    if !args.instructions.is_empty() {
        system = format!("{system}\n\n{}", args.instructions);
    }
    let mut full_messages = vec![ChatMessage {
        role: Role::System,
        content: system,
    }];
    full_messages.extend(args.messages);
    // The system message has no images, so the rest move down one.
    let mut full_images = vec![Vec::new()];
    full_images.extend(images);
    // Shared by every step's request, so a step copies pointers, not the conversation.
    let full_messages: Arc<[ChatMessage]> = full_messages.into();
    let full_images: Arc<[Vec<ImageInput>]> = full_images.into();

    let mut total_usage = Usage::default();
    let mut rounds: Vec<ToolRound> = Vec::new();
    // Dropped for the rest of the run once a provider refuses it (decision 0033).
    let mut local = args.local.clone();
    let max_steps = if args.hyper.is_some() { HYPER_MAX_STEPS } else { MAX_STEPS };
    // Whether a write waits for the user's answer.
    let write_asks = |path: &str| match &args.hyper {
        Some(hyper) => risky::path(&args.root, path, &hyper.home),
        None => !args.review_at_end,
    };

    for step in 1..=max_steps {
        if let Some(hyper) = &args.hyper
            && trim_rounds(&mut rounds, hyper.history_limit)
        {
            forget_thinking(&mut rounds);
        }
        let req = ChatRequest {
            model: args.model.clone(),
            messages: full_messages.clone(),
            images: full_images.clone(),
            tools: specs_list.clone(),
            rounds: rounds.clone(),
            local: local.clone(),
        };

        let mut waits = 0;
        let reply = loop {
            let sent = args
                .provider
                .stream_chat(req.clone(), args.out.clone(), args.cancel.clone())
                .await;
            match sent {
                // A long task outlasts a per-minute limit; a longer one ends the run.
                Err(ProviderError::RateLimited { retry_after_secs })
                    if args.hyper.is_some()
                        && waits < RATE_LIMIT_WAITS
                        && retry_after_secs.unwrap_or(0) <= RATE_LIMIT_WAIT =>
                {
                    waits += 1;
                    let secs = retry_after_secs.unwrap_or(15 * waits);
                    tokio::select! {
                        _ = args.cancel.cancelled() => return Err(ProviderError::Cancelled),
                        _ = tokio::time::sleep(Duration::from_secs(secs.into())) => {}
                    }
                }
                sent => break sent?,
            }
        };

        if let Some(t_in) = reply.usage.tokens_in {
            total_usage.tokens_in = Some(total_usage.tokens_in.unwrap_or(0) + t_in);
        }
        if let Some(t_out) = reply.usage.tokens_out {
            total_usage.tokens_out = Some(total_usage.tokens_out.unwrap_or(0) + t_out);
        }

        if reply.usage.effort_ignored {
            local.effort = None;
            total_usage.effort_ignored = true;
        }

        if reply.tool_calls.is_empty() {
            total_usage.cut_off = reply.usage.cut_off;
            return Ok(total_usage);
        }
        // The last step's results would never reach the model: don't run or ask for them.
        if step == max_steps {
            break;
        }

        let mut results: Vec<ToolOutput> = Vec::new();
        let mut round_images: Vec<ImageInput> = Vec::new();
        let tools_before = specs_list.clone();
        for call in reply.tool_calls {
            let id = args.approvals.next_id();
            if let Some(mcp) = &args.mcp
                && let Some((server, tool)) = split_name(&call.name)
                // Only a tool a started server offered this run; anything else is an unknown tool.
                && specs_list[builtin_count..].iter().any(|s| s.name == call.name)
                // The server this run started, by id: a newer one may have taken its name.
                && let Some(cfg) = mcp.servers.iter().find(|s| s.enabled && s.name == server)
            {
                if !call.input.is_object() {
                    let err = format!(
                        "Invalid arguments for {}: they were not valid JSON.",
                        call.name
                    );
                    invalid(&args.out, &mut results, id, &call.name, call.id, err)?;
                    continue;
                }

                // The user set this server to run without asking (decision 0029).
                let ask = !cfg.auto_approve;
                let rx = ask.then(|| args.approvals.register(id));
                args.out
                    .send(ChatEvent::ToolCall {
                        id,
                        action: ToolAction::McpTool {
                            server: server.to_string(),
                            name: tool.to_string(),
                            arguments: show_arguments(&call.input),
                        },
                        needs_answer: rx.is_some(),
                    })
                    .map_err(|_| ProviderError::Cancelled)?;

                match edit_answer(args.approvals, id, rx, &args.cancel).await {
                    Answer::Yes => {
                        match mcp
                            .hub
                            .call(cfg.id, &call.name, call.input.clone(), CALL_TIMEOUT, &args.cancel)
                            .await
                        {
                            Ok(res) => {
                                let text = head(
                                    &res.text,
                                    crate::tools::OUTPUT_LIMIT.min(args.text_limit),
                                );
                                let mut for_model = text.clone();
                                let outcome = if res.is_error {
                                    ToolOutcome::Error {
                                        message: text,
                                    }
                                } else {
                                    if args.vision {
                                        round_images.extend(res.images.iter().cloned());
                                    } else if !res.images.is_empty() {
                                        for_model.push_str(IMAGES_NOT_SENT);
                                    }
                                    ToolOutcome::Text {
                                        output: text,
                                        images: res.images,
                                    }
                                };
                                let tool_run = run::ToolRun {
                                    for_model,
                                    is_error: res.is_error,
                                    outcome,
                                };
                                finish(&args.out, &mut results, id, call.id, tool_run)?;
                            }
                            Err(McpError::Stopped) => {
                                let _ = args.out.send(ChatEvent::ToolResult {
                                    id,
                                    outcome: ToolOutcome::Stopped,
                                });
                                return Err(ProviderError::Cancelled);
                            }
                            Err(e) => {
                                let msg = head(
                                    &e.to_string(),
                                    crate::tools::OUTPUT_LIMIT.min(args.text_limit),
                                );
                                finish(&args.out, &mut results, id, call.id, error_run(msg))?;
                            }
                        }
                    }
                    Answer::No => {
                        finish(&args.out, &mut results, id, call.id, run::declined(true))?;
                    }
                    Answer::Stopped => {
                        let _ = args.out.send(ChatEvent::ToolResult {
                            id,
                            outcome: ToolOutcome::Stopped,
                        });
                        return Err(ProviderError::Cancelled);
                    }
                }
                continue;
            }

            if call.name == USE_OUTSIDE_TOOLS
                && let Some(mcp) = args.mcp.as_ref()
            {
                let wanted = call.input.get("server").and_then(|v| v.as_str()).unwrap_or("");
                let Some(cfg) = mcp.servers.iter().find(|s| s.enabled && s.name == wanted).cloned() else {
                    let names: Vec<&str> = offered.iter().map(|(n, _)| n.as_str()).collect();
                    let err = format!("There is no outside tool server named {wanted:?}. Connected: {}.", names.join(", "));
                    invalid(&args.out, &mut results, id, &call.name, call.id, err)?;
                    continue;
                };
                let action = ToolAction::McpStart { server: cfg.name.clone() };
                // It may have died, or been signed in to or turned off, since it started.
                if started.contains(&cfg.id) && mcp.hub.is_running(cfg.id).await {
                    let run = run::ToolRun {
                        for_model: "It is started already: call its tools.".to_string(),
                        is_error: false,
                        outcome: ToolOutcome::Ok { summary: "Started already".to_string() },
                    };
                    card_with_result(&args.out, &mut results, id, call.id, action, run)?;
                    continue;
                }
                args.out
                    .send(ChatEvent::ToolCall { id, action, needs_answer: false })
                    .map_err(|_| ProviderError::Cancelled)?;
                holds.push(mcp.hub.hold(&[cfg.id]));
                let run = match mcp.hub.start(&cfg, &args.cancel).await {
                    Ok(n) => {
                        let specs = mcp.hub.specs(&[cfg.id]).await;
                        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
                        let for_model = format!(
                            "Started. Its tools, which you can call from your next step: {}",
                            names.join(", ")
                        );
                        offer(&mut specs_list, &cfg.name, specs);
                        started.push(cfg.id);
                        run::ToolRun {
                            for_model,
                            is_error: false,
                            outcome: ToolOutcome::Ok { summary: format!("{n} tools") },
                        }
                    }
                    Err(McpError::Stopped) if args.cancel.is_cancelled() => {
                        let _ = args.out.send(ChatEvent::ToolResult { id, outcome: ToolOutcome::Stopped });
                        return Err(ProviderError::Cancelled);
                    }
                    Err(McpError::Stopped) => {
                        error_run(format!("{} was stopped in Settings, so it isn't started.", cfg.name))
                    }
                    Err(e) => error_run(head(&e.to_string(), crate::tools::OUTPUT_LIMIT.min(args.text_limit))),
                };
                finish(&args.out, &mut results, id, call.id, run)?;
                continue;
            }
            // A tool of a server the model hasn't started yet.
            if let Some((server, _)) = split_name(&call.name)
                && offered.iter().any(|(name, _)| name == server)
                && !specs_list[builtin_count..]
                    .iter()
                    .any(|s| split_name(&s.name).is_some_and(|(own, _)| own == server))
            {
                let err = format!("Start {server} first with {USE_OUTSIDE_TOOLS}, then call its tools.");
                invalid(&args.out, &mut results, id, &call.name, call.id, err)?;
                continue;
            }

            let parsed = run::parse(&call.name, &call.input);

            let tool_input = match parsed {
                Ok(input) => input,
                Err(err) => {
                    invalid(&args.out, &mut results, id, &call.name, call.id, err)?;
                    continue;
                }
            };

            match tool_input {
                run::ToolInput::ListFiles { path } => {
                    args.out
                        .send(ChatEvent::ToolCall {
                            id,
                            action: ToolAction::ListFiles {
                                path: path.clone(),
                            },
                            needs_answer: false,
                        })
                        .map_err(|_| ProviderError::Cancelled)?;

                    let root = args.root.clone();
                    let p = path.clone();
                    let tool_run = tokio::task::spawn_blocking(move || run::list_files(&root, &p))
                        .await
                        .map_err(|_| ProviderError::Cancelled)?;

                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                }
                run::ToolInput::ReadFile {
                    path,
                    start_line,
                    end_line,
                } => {
                    args.out
                        .send(ChatEvent::ToolCall {
                            id,
                            action: ToolAction::ReadFile {
                                path: path.clone(),
                            },
                            needs_answer: false,
                        })
                        .map_err(|_| ProviderError::Cancelled)?;

                    let root = args.root.clone();
                    let p = path.clone();
                    let limit = args.text_limit;
                    let tool_run = tokio::task::spawn_blocking(move || {
                        run::read_file(&root, &p, start_line, end_line, limit)
                    })
                    .await
                    .map_err(|_| ProviderError::Cancelled)?;

                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                }
                run::ToolInput::Search { query, path } => {
                    args.out
                        .send(ChatEvent::ToolCall {
                            id,
                            action: ToolAction::Search {
                                query: query.clone(),
                                path: path.clone(),
                            },
                            needs_answer: false,
                        })
                        .map_err(|_| ProviderError::Cancelled)?;

                    let root = args.root.clone();
                    let q = query.clone();
                    let p = path.clone();
                    let tool_run =
                        tokio::task::spawn_blocking(move || run::search(&root, &q, &p))
                            .await
                            .map_err(|_| ProviderError::Cancelled)?;

                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                }
                run::ToolInput::EditFile {
                    path,
                    old_text,
                    new_text,
                } => {
                    let root = args.root.clone();
                    let p = path.clone();
                    let ot = old_text.clone();
                    let nt = new_text.clone();
                    let prep = tokio::task::spawn_blocking(move || {
                        run::prepare_edit(&root, &p, &ot, &nt)
                    })
                    .await
                    .map_err(|_| ProviderError::Cancelled)?;

                    match prep {
                        Err(err_run) => {
                            let action = ToolAction::EditFile {
                                path: path.clone(),
                                before: String::new(),
                                after: String::new(),
                            };
                            card_with_result(&args.out, &mut results, id, call.id, action, err_run)?;
                        }
                        Ok(edit) => {
                            let rx = write_asks(&path).then(|| args.approvals.register(id));
                            args.out
                                .send(ChatEvent::ToolCall {
                                    id,
                                    action: ToolAction::EditFile {
                                        path: edit.path.clone(),
                                        before: edit.before.clone(),
                                        after: edit.after.clone(),
                                    },
                                    needs_answer: rx.is_some(),
                                })
                                .map_err(|_| ProviderError::Cancelled)?;

                            let ans = edit_answer(args.approvals, id, rx, &args.cancel).await;
                            match ans {
                                Answer::Yes => {
                                    let root = args.root.clone();
                                    let e = edit.clone();
                                    let tool_run = tokio::task::spawn_blocking(move || {
                                        run::apply_edit(&root, &e)
                                    })
                                    .await
                                    .map_err(|_| ProviderError::Cancelled)?;

                                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                                }
                                Answer::No => {
                                    let tool_run = run::declined(false);
                                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                                }
                                Answer::Stopped => {
                                    let _ = args.out.send(ChatEvent::ToolResult {
                                        id,
                                        outcome: ToolOutcome::Stopped,
                                    });
                                    return Err(ProviderError::Cancelled);
                                }
                            }
                        }
                    }
                }
                run::ToolInput::CreateFile { path, text } => {
                    let root = args.root.clone();
                    let p = path.clone();
                    let t = text.clone();
                    let prep = tokio::task::spawn_blocking(move || {
                        run::prepare_create(&root, &p, &t)
                    })
                    .await
                    .map_err(|_| ProviderError::Cancelled)?;

                    match prep {
                        Err(err_run) => {
                            let action = ToolAction::CreateFile {
                                path: path.clone(),
                                text: text.clone(),
                            };
                            card_with_result(&args.out, &mut results, id, call.id, action, err_run)?;
                        }
                        Ok(new_file) => {
                            let rx = write_asks(&path).then(|| args.approvals.register(id));
                            args.out
                                .send(ChatEvent::ToolCall {
                                    id,
                                    action: ToolAction::CreateFile {
                                        path: new_file.path.clone(),
                                        text: new_file.text.clone(),
                                    },
                                    needs_answer: rx.is_some(),
                                })
                                .map_err(|_| ProviderError::Cancelled)?;

                            let ans = edit_answer(args.approvals, id, rx, &args.cancel).await;
                            match ans {
                                Answer::Yes => {
                                    let root = args.root.clone();
                                    let nf = new_file.clone();
                                    let tool_run = tokio::task::spawn_blocking(move || {
                                        run::apply_create(&root, &nf)
                                    })
                                    .await
                                    .map_err(|_| ProviderError::Cancelled)?;

                                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                                }
                                Answer::No => {
                                    let tool_run = run::declined(false);
                                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                                }
                                Answer::Stopped => {
                                    let _ = args.out.send(ChatEvent::ToolResult {
                                        id,
                                        outcome: ToolOutcome::Stopped,
                                    });
                                    return Err(ProviderError::Cancelled);
                                }
                            }
                        }
                    }
                }
                run::ToolInput::RunCommand { command } => {
                    let rx = command_asks(args.hyper.is_some(), args.run_commands, args.review_at_end, args.command_allowed, &command).then(|| args.approvals.register(id));
                    let folder = display_path(&args.root);
                    args.out
                        .send(ChatEvent::ToolCall {
                            id,
                            action: ToolAction::RunCommand {
                                command: command.clone(),
                                folder,
                            },
                            needs_answer: rx.is_some(),
                        })
                        .map_err(|_| ProviderError::Cancelled)?;

                    let ans = edit_answer(args.approvals, id, rx, &args.cancel).await;
                    match ans {
                        Answer::Yes => {
                            let cmd_res = command::run_command(
                                &args.root,
                                &command,
                                args.command_timeout,
                                &args.cancel,
                                crate::tools::OUTPUT_LIMIT.min(args.text_limit),
                            )
                            .await;

                            match cmd_res {
                                Ok(command::CommandEnd::Finished(res)) => {
                                    let for_model = if res.timed_out {
                                        format!(
                                            "Timed out after {} seconds and was stopped.\n{}",
                                            args.command_timeout.as_secs(),
                                            res.output
                                        )
                                    } else {
                                        let code_str = res
                                            .exit_code
                                            .map(|c| c.to_string())
                                            .unwrap_or_else(|| "none".to_string());
                                        format!("Exit code {}\n{}", code_str, res.output)
                                    };

                                    let outcome = ToolOutcome::Command {
                                        exit_code: res.exit_code,
                                        output: res.output,
                                        timed_out: res.timed_out,
                                    };

                                    let tool_run = run::ToolRun {
                                        for_model,
                                        is_error: false,
                                        outcome,
                                    };
                                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                                }
                                Ok(command::CommandEnd::Stopped) => {
                                    let _ = args.out.send(ChatEvent::ToolResult {
                                        id,
                                        outcome: ToolOutcome::Stopped,
                                    });
                                    return Err(ProviderError::Cancelled);
                                }
                                Err(err) => {
                                    let err_run = run::ToolRun {
                                        is_error: true,
                                        ..run::refused(&err, "")
                                    };
                                    finish(&args.out, &mut results, id, call.id, err_run)?;
                                }
                            }
                        }
                        Answer::No => {
                            finish(&args.out, &mut results, id, call.id, run::declined(true))?;
                        }
                        Answer::Stopped => {
                            let _ = args.out.send(ChatEvent::ToolResult {
                                id,
                                outcome: ToolOutcome::Stopped,
                            });
                            return Err(ProviderError::Cancelled);
                        }
                    }
                }
                run::ToolInput::StartServer { command } => {
                    let Some(servers) = args.servers else {
                        unknown_tool(&args.out, id, &call.name, call.id, &mut results)?;
                        continue;
                    };
                    let rx = command_asks(
                        args.hyper.is_some(),
                        args.run_commands,
                        args.review_at_end,
                        args.command_allowed,
                        &command,
                    )
                    .then(|| args.approvals.register(id));
                    args.out
                        .send(ChatEvent::ToolCall {
                            id,
                            action: ToolAction::StartServer {
                                command: command.clone(),
                                folder: display_path(&args.root),
                            },
                            needs_answer: rx.is_some(),
                        })
                        .map_err(|_| ProviderError::Cancelled)?;

                    match edit_answer(args.approvals, id, rx, &args.cancel).await {
                        Answer::Yes => match servers.start(&args.root, &command).await {
                            // The folder changed while it started (the run was stopped first).
                            Ok(server) if args.cancel.is_cancelled() => {
                                servers.stop(server);
                                let _ = args.out.send(ChatEvent::ToolResult {
                                    id,
                                    outcome: ToolOutcome::Stopped,
                                });
                                return Err(ProviderError::Cancelled);
                            }
                            Ok(server) => {
                                let limit = crate::tools::OUTPUT_LIMIT.min(args.text_limit);
                                let status = first_output(servers, server, &args.cancel).await;
                                let output = command::tail(&status.output, limit);
                                let for_model = if status.running {
                                    format!("Server {server} is running in a terminal tab the user can see.\n{output}")
                                } else {
                                    let code = status
                                        .exit_code
                                        .map(|c| c.to_string())
                                        .unwrap_or_else(|| "none".to_string());
                                    format!("Server {server} exited with code {code}.\n{output}")
                                };
                                let tool_run = run::ToolRun {
                                    for_model,
                                    is_error: !status.running,
                                    outcome: ToolOutcome::Server { server, output },
                                };
                                finish(&args.out, &mut results, id, call.id, tool_run)?;
                            }
                            Err(err) => {
                                let err_run = run::ToolRun {
                                    is_error: true,
                                    ..run::refused(&err, "")
                                };
                                finish(&args.out, &mut results, id, call.id, err_run)?;
                            }
                        },
                        Answer::No => {
                            finish(&args.out, &mut results, id, call.id, run::declined(true))?;
                        }
                        Answer::Stopped => {
                            let _ = args.out.send(ChatEvent::ToolResult {
                                id,
                                outcome: ToolOutcome::Stopped,
                            });
                            return Err(ProviderError::Cancelled);
                        }
                    }
                }
                run::ToolInput::AddServer { name, command } => {
                    let (Some(hyper), Some(mcp)) = (&args.hyper, args.mcp.as_mut()) else {
                        unknown_tool(&args.out, id, &call.name, call.id, &mut results)?;
                        continue;
                    };
                    let action = ToolAction::AddServer {
                        name: name.clone(),
                        command: command.clone(),
                    };
                    if let Err(err) = hyper.services.check_new_mcp_server(&name, &command) {
                        let run = settings_error(err);
                        card_with_result(&args.out, &mut results, id, call.id, action, run)?;
                        continue;
                    }

                    let rx = args.approvals.register(id);
                    args.out
                        .send(ChatEvent::ToolCall { id, action, needs_answer: true })
                        .map_err(|_| ProviderError::Cancelled)?;
                    match args.approvals.wait(id, rx, &args.cancel).await {
                        Answer::Yes => {
                            let config = match hyper.services.add_mcp_server(&name, &command) {
                                Ok(config) => config,
                                Err(err) => {
                                    let run = settings_error(err);
                                    finish(&args.out, &mut results, id, call.id, run)?;
                                    continue;
                                }
                            };
                            holds.push(mcp.hub.hold(&[config.id]));
                            match mcp.hub.start(&config, &args.cancel).await {
                                Ok(n) => {
                                    let specs = mcp.hub.specs(&[config.id]).await;
                                    let names: Vec<&str> =
                                        specs.iter().map(|s| s.name.as_str()).collect();
                                    let run = run::ToolRun {
                                        for_model: format!(
                                            "Added and started. Its tools, which you can call from now on: {}",
                                            names.join(", ")
                                        ),
                                        is_error: false,
                                        outcome: ToolOutcome::Ok {
                                            summary: format!("Added: {n} tools"),
                                        },
                                    };
                                    offer(&mut specs_list, &config.name, specs);
                                    started.push(config.id);
                                    mcp.servers.push(config);
                                    finish(&args.out, &mut results, id, call.id, run)?;
                                }
                                // Nothing is wrong with it: the user signs in to it in Settings.
                                Err(McpError::SignIn) => {
                                    let run = run::ToolRun {
                                        for_model: "Added, but the user has to sign in before anyone can use it. Ask them to open Settings, find it under Outside tools and choose Sign in or Use a token; its tools are there from the next task.".to_string(),
                                        is_error: false,
                                        outcome: ToolOutcome::Ok {
                                            summary: "Added. Now sign in to it: Settings → Outside tools.".to_string(),
                                        },
                                    };
                                    finish(&args.out, &mut results, id, call.id, run)?;
                                }
                                // The user turned it off, so it stays in the settings.
                                Err(McpError::Stopped) if !args.cancel.is_cancelled() => {
                                    let message = "It was added, but stopped in Settings before it started.".to_string();
                                    mcp.servers.push(config);
                                    finish(&args.out, &mut results, id, call.id, error_run(message))?;
                                }
                                Err(err) => {
                                    // Nothing that doesn't start stays in the settings.
                                    mcp.hub.stop(config.id).await;
                                    let _ = hyper.services.delete_mcp_server(config.id);
                                    if err == McpError::Stopped {
                                        let _ = args.out.send(ChatEvent::ToolResult {
                                            id,
                                            outcome: ToolOutcome::Stopped,
                                        });
                                        return Err(ProviderError::Cancelled);
                                    }
                                    let message = head(
                                        &format!("It was not added. {err}"),
                                        crate::tools::OUTPUT_LIMIT.min(args.text_limit),
                                    );
                                    finish(&args.out, &mut results, id, call.id, error_run(message))?;
                                }
                            }
                        }
                        Answer::No => {
                            finish(&args.out, &mut results, id, call.id, run::declined(true))?;
                        }
                        Answer::Stopped => {
                            let _ = args.out.send(ChatEvent::ToolResult {
                                id,
                                outcome: ToolOutcome::Stopped,
                            });
                            return Err(ProviderError::Cancelled);
                        }
                    }
                }
                run::ToolInput::AllowCommand { command, folder } => {
                    let Some(hyper) = &args.hyper else {
                        unknown_tool(&args.out, id, &call.name, call.id, &mut results)?;
                        continue;
                    };
                    let any = folder.as_deref() == Some(ANY_FOLDER);
                    // As the workspace names it, or it would never match there.
                    let dir = args.root.join(folder.as_deref().unwrap_or_default());
                    let found = std::fs::canonicalize(&dir).ok().filter(|d| d.is_dir());
                    let folder = if any {
                        ANY_FOLDER.to_string()
                    } else {
                        display_path(found.as_ref().unwrap_or(&dir))
                    };
                    let action = ToolAction::AllowCommand {
                        command: command.clone(),
                        folder: folder.clone(),
                    };
                    let refused = if any {
                        Services::check_allow(&folder, &command).err().map(settings_error)
                    } else {
                        found.is_none().then(|| error_run(format!("There is no folder {folder}.")))
                    };
                    if let Some(run) = refused {
                        card_with_result(&args.out, &mut results, id, call.id, action, run)?;
                        continue;
                    }

                    let rx = args.approvals.register(id);
                    args.out
                        .send(ChatEvent::ToolCall { id, action, needs_answer: true })
                        .map_err(|_| ProviderError::Cancelled)?;
                    match args.approvals.wait(id, rx, &args.cancel).await {
                        Answer::Yes => {
                            let run = match hyper.services.allow_command(&folder, &command) {
                                Ok(()) => run::ToolRun {
                                    for_model: format!(
                                        "Saved. That exact command now runs without asking in {}.",
                                        if any { "any folder" } else { folder.as_str() }
                                    ),
                                    is_error: false,
                                    outcome: ToolOutcome::Ok {
                                        summary: "Saved".to_string(),
                                    },
                                },
                                Err(err) => settings_error(err),
                            };
                            finish(&args.out, &mut results, id, call.id, run)?;
                        }
                        Answer::No => {
                            finish(&args.out, &mut results, id, call.id, run::declined(true))?;
                        }
                        Answer::Stopped => {
                            let _ = args.out.send(ChatEvent::ToolResult {
                                id,
                                outcome: ToolOutcome::Stopped,
                            });
                            return Err(ProviderError::Cancelled);
                        }
                    }
                }
                run::ToolInput::ServerOutput { server } | run::ToolInput::StopServer { server } => {
                    let Some(servers) = args.servers else {
                        unknown_tool(&args.out, id, &call.name, call.id, &mut results)?;
                        continue;
                    };
                    let stop = call.name == "stop_server";
                    let action = if stop {
                        ToolAction::StopServer { server }
                    } else {
                        ToolAction::ServerOutput { server }
                    };
                    args.out
                        .send(ChatEvent::ToolCall {
                            id,
                            action,
                            needs_answer: false,
                        })
                        .map_err(|_| ProviderError::Cancelled)?;
                    let limit = crate::tools::OUTPUT_LIMIT.min(args.text_limit);
                    let found = if stop {
                        servers.stop(server).then(|| "Stopped.".to_string())
                    } else {
                        servers.output(server).map(|st| {
                            let state = if st.running {
                                "Running.".to_string()
                            } else {
                                format!(
                                    "Exited with code {}.",
                                    st.exit_code.map(|c| c.to_string()).unwrap_or_else(|| "none".to_string())
                                )
                            };
                            format!("{state}\n{}", command::tail(&st.output, limit))
                        })
                    };
                    let tool_run = match found {
                        Some(text) if stop => run::ToolRun {
                            outcome: ToolOutcome::Ok { summary: text.clone() },
                            for_model: text,
                            is_error: false,
                        },
                        Some(text) => run::ToolRun {
                            outcome: ToolOutcome::Text { output: text.clone(), images: Vec::new() },
                            for_model: text,
                            is_error: false,
                        },
                        None => error_run(format!(
                            "There is no server {server}. Start one with start_server."
                        )),
                    };
                    finish(&args.out, &mut results, id, call.id, tool_run)?;
                }
            }
        }

        // Only the newest round's images go with later requests; older rounds keep
        // their `[image ...]` lines. ponytail: keep the last few if models need them.
        let mut changed = specs_list != tools_before;
        if !round_images.is_empty() {
            for old in &mut rounds {
                changed |= !old.images.is_empty();
                old.images = Arc::default();
            }
        }
        rounds.push(ToolRound {
            assistant: reply.assistant,
            results,
            images: round_images.into(),
        });
        if changed {
            forget_thinking(&mut rounds);
        }
    }

    Err(ProviderError::StepLimit { steps: max_steps as u32 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round(text: &str) -> ToolRound {
        ToolRound {
            assistant: json!({"role": "assistant", "content": [
                {"type": "thinking", "thinking": "", "signature": "s"},
                {"type": "tool_use", "id": "t", "name": "read_file", "input": {}},
            ]}),
            results: vec![ToolOutput {
                call_id: "t".to_string(),
                content: text.to_string(),
                is_error: false,
            }],
            images: Arc::default(),
        }
    }

    #[test]
    fn forget_thinking_leaves_calls_and_other_providers_alone() {
        let mut openai = round("a");
        openai.assistant = json!({"role": "assistant", "content": null, "reasoning_content": "r"});
        let mut rounds = vec![round("a"), openai.clone()];
        forget_thinking(&mut rounds);
        assert_eq!(
            rounds[0].assistant["content"],
            json!([{"type": "tool_use", "id": "t", "name": "read_file", "input": {}}])
        );
        assert_eq!(rounds[1], openai);
    }

    #[test]
    fn trimming_waits_for_the_limit_then_drops_to_half() {
        let one = round(&"x".repeat(1000));
        let size = one.assistant.to_string().len() + 1000;
        let mut rounds = vec![one; 4];
        assert!(!trim_rounds(&mut rounds, size * 4));
        assert_eq!(rounds.len(), 4);
        assert!(trim_rounds(&mut rounds, size * 4 - 1));
        assert_eq!(rounds.len(), 1);
        // One step over the limit by itself still stays.
        assert!(!trim_rounds(&mut rounds, 10));
        assert_eq!(rounds.len(), 1);
    }
}
