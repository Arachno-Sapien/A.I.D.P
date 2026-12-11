import { type FormEvent, useId, useState } from "react";
import { commands, type ServerConfig } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";

const BUTTON =
  "px-2.5 py-1 rounded-lg border border-neutral-800 bg-neutral-900 text-xs text-neutral-200 hover:border-neutral-700 hover:text-white transition-colors cursor-pointer disabled:opacity-60 disabled:cursor-default focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none";

export interface OnlineSignInProps {
  server: ServerConfig;
  /** Signed in, with a token, or signed out. */
  onChange(signedIn: boolean): void;
}

/** Signing in to an online server: in the browser, or with a token (decision 0039). */
export function OnlineSignIn({ server, onChange }: OnlineSignInProps) {
  const tokenId = useId();
  const [busy, setBusy] = useState<"browser" | "token" | null>(null);
  const [token, setToken] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [cancelled, setCancelled] = useState(false);

  async function signIn() {
    setBusy("browser");
    setCancelled(false);
    setError(null);
    const res = await commands.signInMcpServer(server.id);
    setBusy(null);
    if (res.status === "ok") onChange(true);
    else setError(appErrorText(res.error));
  }

  async function saveToken(e: FormEvent) {
    e.preventDefault();
    if (token === null || busy) return;
    setBusy("token");
    setError(null);
    const res = await commands.setMcpServerToken(server.id, token);
    setBusy(null);
    if (res.status === "ok") {
      setToken(null);
      onChange(true);
    } else {
      setError(appErrorText(res.error));
    }
  }

  async function signOut() {
    setError(null);
    const res = await commands.signOutMcpServer(server.id);
    if (res.status === "ok") onChange(false);
    else setError(appErrorText(res.error));
  }

  return (
    <div className="space-y-2">
      {busy === "browser" ? (
        <div className="flex flex-wrap items-center gap-2 text-xs text-neutral-300">
          <span role="status">Finish signing in in your browser.</span>
          <button
            type="button"
            aria-label={`Cancel sign-in to ${server.name}`}
            onClick={() => {
              setCancelled(true);
              void commands.cancelMcpTest(server.id);
            }}
            className={BUTTON}
          >
            Cancel
          </button>
        </div>
      ) : server.signedIn ? (
        <div className="flex flex-wrap items-center gap-2 text-xs text-neutral-300">
          <span>Sign-in saved</span>
          <button
            type="button"
            aria-label={`Sign out of ${server.name}`}
            onClick={() => void signOut()}
            className={BUTTON}
          >
            Sign out
          </button>
        </div>
      ) : token === null ? (
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            aria-label={`Sign in to ${server.name}`}
            onClick={() => void signIn()}
            className={BUTTON}
          >
            Sign in
          </button>
          <button
            type="button"
            aria-label={`Use a token for ${server.name}`}
            onClick={() => {
              setError(null);
              setToken("");
            }}
            className={BUTTON}
          >
            Use a token
          </button>
        </div>
      ) : (
        <form onSubmit={(e) => void saveToken(e)} className="space-y-1">
          <label htmlFor={tokenId} className="block text-xs font-medium text-neutral-200">
            Access token for {server.name}
          </label>
          <div className="flex flex-wrap items-center gap-2">
            <input
              id={tokenId}
              type="password"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              spellCheck={false}
              autoComplete="off"
              autoFocus
              className="flex-1 min-w-40 px-3 py-1.5 bg-neutral-900 border border-neutral-800 rounded-lg font-mono text-xs text-neutral-200 focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
            />
            <button type="submit" disabled={busy !== null || token.trim() === ""} className={BUTTON}>
              Save token
            </button>
            <button
              type="button"
              onClick={() => {
                setError(null);
                setToken(null);
              }}
              className={BUTTON}
            >
              Cancel
            </button>
          </div>
          <p className="text-xs text-neutral-400">
            Make one on the service&apos;s own site, with only the access you want the agent to
            have. It is kept in your system&apos;s keychain.
          </p>
        </form>
      )}
      {error && !cancelled && (
        <p role="alert" className="text-xs text-red-400">
          {error}
        </p>
      )}
    </div>
  );
}
