# 0042 · Open a local model in a coding agent (harness)

Date: 2026-12-22 · Status: accepted (the human, after seeing Claude Code run on an Ollama model: the launch button first, a gateway for cloud models later if wanted)

## Context

A harness is a coding agent with its own interface, tools and permission prompts: Claude Code, Codex, OpenCode. Ollama can put one on a local model: `ollama launch claude --model <model>` starts Claude Code pointed at Ollama's Anthropic-compatible API.

Tried on the dev machine (2026-12-22, Ollama 0.40.21, Claude Code 2.1.335, RTX 3050 Ti 4 GB, `qwen3.5:2b`):

- As it comes, it fails at once: "the prompt is longer than the context length currently available to the model". Ollama gives a model 4,096 tokens on a GPU under 24 GB; Claude Code's first request is about 14,000.
- Loading the model with a bigger `num_ctx` first doesn't help. The harness's requests carry none, so Ollama reloads it at the default.
- A copy of the model with `num_ctx` 65,536 (`/api/create` with `from`) took 0.7 s and no disk space, kept the model's abilities, and Claude Code finished a task on it.

## Options

1. **Run `ollama launch` in a terminal tab, on a copy with a big context (chosen).**
2. **A local gateway in A.I.D.P** that serves any connected model to a harness. Keys stay in Rust, but it means translating Anthropic's and OpenAI's APIs, tools and streaming both ways, and a port that other programs must not be able to use. Later, if cloud models in harnesses are wanted.
3. **Give the harness the provider's key.** Rejected: a key goes only to its own provider.
4. **Restart Ollama with `OLLAMA_CONTEXT_LENGTH`.** Rejected: it changes every model for every program, and A.I.D.P often didn't start that Ollama.

## Choice

- On the Models screen, a downloaded model that can use tools gets **Open in…**, listing the harnesses found on this computer. It opens the Workspace and a terminal tab of its own in the open folder. With no folder open, the Workspace says what is waiting and starts it once one is opened.
- **Claude Code, Codex and OpenCode** only. Ollama starts these without rewriting the user's own settings: environment variables for Claude Code, an inline config for OpenCode, a separate profile (`~/.codex/ollama-launch.config.toml`, `model.json`) for Codex. Other launchers edit the program's main config.
- The copy is `aidp-harness:<model>`. Its context is 65,536, or the model's Context length setting when that is 32,768 or more, never above the model's maximum. A model whose maximum is under 32,768 is refused with the reason. Ollama cloud models already run at their full context and are used as they are.
- The copy is left out of A.I.D.P's model lists while its model exists, and deleted with it. If the model was removed outside A.I.D.P, the copy shows up in the list and can be deleted there.
- Rust starts the program directly with fixed arguments and a checked model name; no shell reads them. No `--yes` and no flag that skips a harness's permission prompts.
- A harness tab keeps running while the terminal panel is hidden. It ends when its tab is closed, the folder closes or the app quits.
- Starting one closes the AI panel and makes the terminal taller: at the default window size a harness otherwise gets about 49 by 14 characters.
- A line that stays above the harness says it asks for permission itself. Printed in the terminal, it was gone within seconds, because harnesses clear the screen.
- A harness's own first-time setup is left alone, sign-in included. Skipping it would mean editing that program's settings.

## Security

A harness is the user's own program, started by the user's click, like a command typed in the terminal. Its own prompts decide what it may do: A.I.D.P's approval cards, diffs, secret-file filter and one-folder rule don't cover it, and a line above it says so. The model can't start one. No key is involved.

On Windows, `cmd.exe` looks for programs in the current folder first, and npm's `codex.cmd` runs a bare `node`, so an opened folder with its own `node.cmd` would have run it before Codex asked anything (reproduced 2026-12-22). `NoDefaultCurrentDirectoryInExePath=1` stops that. The harness's own commands inherit it: in `cmd.exe`, a script in the folder then needs `.\` in front.
