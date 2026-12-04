import type { ConnectionKind } from "../../lib/bindings";

export interface ProviderPreset {
  id: string;
  label: string;
  kind: ConnectionKind;
  baseUrl: string;
  /** A server on this computer: its address can be changed and it needs no key
   *  unless the user set one (decision 0034). */
  local?: boolean;
}

export const CUSTOM_ID = "custom";

export const PROVIDERS: ProviderPreset[] = [
  {
    id: "openai",
    label: "OpenAI",
    kind: "openaiCompat",
    baseUrl: "https://api.openai.com/v1",
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    kind: "openaiCompat",
    baseUrl: "https://openrouter.ai/api/v1",
  },
  {
    id: "groq",
    label: "Groq",
    kind: "openaiCompat",
    baseUrl: "https://api.groq.com/openai/v1",
  },
  {
    id: "deepseek",
    label: "DeepSeek",
    kind: "openaiCompat",
    baseUrl: "https://api.deepseek.com/v1",
  },
  {
    id: "gemini",
    label: "Gemini",
    kind: "openaiCompat",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
  },
  {
    id: "anthropic",
    label: "Anthropic",
    kind: "anthropic",
    baseUrl: "https://api.anthropic.com/v1",
  },
  // Same ids and addresses as LOCAL_SERVERS in src-tauri/src/connections.rs.
  {
    id: "lmstudio",
    label: "LM Studio",
    kind: "openaiCompat",
    baseUrl: "http://127.0.0.1:1234/v1",
    local: true,
  },
  {
    id: "bionic",
    label: "LM Studio Bionic",
    kind: "openaiCompat",
    baseUrl: "http://127.0.0.1:1235/v1",
    local: true,
  },
  {
    id: "jan",
    label: "Jan",
    kind: "openaiCompat",
    baseUrl: "http://127.0.0.1:1337/v1",
    local: true,
  },
];
