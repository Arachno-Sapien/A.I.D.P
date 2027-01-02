// @vitest-environment jsdom

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({
  commands: {
    listConnections: vi.fn(),
    chatModels: vi.fn(),
    testConnection: vi.fn(),
    replaceKey: vi.fn(),
    deleteConnection: vi.fn(),
    availableModels: vi.fn(),
    setModels: vi.fn(),
    setDefaultModel: vi.fn(),
    setModelVision: vi.fn(),
    setModelEffort: vi.fn(),
    addConnection: vi.fn(),
    detectLocalServers: vi.fn(),
    stoppedLocalApps: vi.fn(),
    startLocalApp: vi.fn(),
    installedHarnesses: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
  },
}));

const conn = (id: number, label: string) => ({
  id,
  kind: "openaiCompat" as const,
  label,
  baseUrl: "https://api.com",
  keyHint: "1234",
  lastTestedAt: null,
  lastTestOk: null,
});

import { commands } from "../../lib/bindings";
import { useWorkspaceStore } from "../workspace/store";
import { useModelsStore } from "./store";
import { ModelsScreen } from "./ModelsScreen";

describe("ModelsScreen", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    // LocalPanel asks Ollama again when it opens; that is its own test's business.
    useModelsStore.setState({
      loadError: null,
      foundServers: [],
      stoppedApps: [],
      refreshOllama: vi.fn().mockResolvedValue(undefined),
    });
    vi.mocked(commands.detectLocalServers).mockResolvedValue({ status: "ok", data: [] });
    vi.mocked(commands.stoppedLocalApps).mockResolvedValue({ status: "ok", data: [] });
  });

  it("shows what is known of LM Studio and Jan at once, and corrects it when the new look is in", async () => {
    let answer = (_: { status: "ok"; data: ("lmStudio" | "jan")[] }) => {};
    vi.mocked(commands.stoppedLocalApps).mockReturnValue(new Promise((resolve) => (answer = resolve)));
    useModelsStore.setState({ stoppedApps: ["lmStudio", "jan"] });
    render(<ModelsScreen />);

    // Without waiting for anything.
    expect(screen.getByRole("heading", { name: "LM Studio" })).toBeDefined();
    expect(screen.getByRole("button", { name: "Open Jan" })).toBeDefined();

    answer({ status: "ok", data: ["jan"] });
    await waitFor(() => expect(screen.queryByRole("heading", { name: "LM Studio" })).toBeNull());
    expect(screen.getByRole("button", { name: "Open Jan" })).toBeDefined();
  });

  it("offers Start for LM Studio installed with its server off, then checks again", async () => {
    vi.mocked(commands.stoppedLocalApps).mockResolvedValue({ status: "ok", data: ["lmStudio"] });
    vi.mocked(commands.startLocalApp).mockResolvedValue({ status: "ok", data: null });
    render(<ModelsScreen />);

    fireEvent.click(await screen.findByRole("button", { name: "Start" }));

    expect(commands.startLocalApp).toHaveBeenCalledWith("lmStudio");
    await waitFor(() => expect(commands.stoppedLocalApps).toHaveBeenCalledTimes(2));
    expect(commands.detectLocalServers).toHaveBeenCalledTimes(2);
  });

  afterEach(() => {
    cleanup();
  });

  it("offers a local server found running, and Add opens the dialog set to it", async () => {
    vi.mocked(commands.detectLocalServers).mockResolvedValue({
      status: "ok",
      data: [
        {
          preset: "bionic",
          label: "LM Studio Bionic",
          baseUrl: "http://127.0.0.1:1235/v1",
          models: 1,
          needsKey: false,
        },
      ],
    });
    useModelsStore.setState({ connections: [], chatModels: [], selected: null, loaded: true });
    render(<ModelsScreen />);

    expect(await screen.findByText("Running on this computer")).toBeDefined();
    expect(screen.getByText(/LM Studio Bionic/)).toBeDefined();
    expect(screen.getByText(/1 model\b/)).toBeDefined();

    fireEvent.click(screen.getByRole("button", { name: "Add LM Studio Bionic" }));
    const dialog = screen.getByRole("dialog", { name: "Add a model" });
    expect(dialog).toBeDefined();
    expect((screen.getByLabelText("Provider") as HTMLSelectElement).value).toBe("bionic");
    expect((screen.getByLabelText("Base URL") as HTMLInputElement).value).toBe(
      "http://127.0.0.1:1235/v1",
    );
  });

  it("says a found server needs its key", async () => {
    vi.mocked(commands.detectLocalServers).mockResolvedValue({
      status: "ok",
      data: [
        { preset: "jan", label: "Jan", baseUrl: "http://127.0.0.1:1337/v1", models: 0, needsKey: true },
      ],
    });
    useModelsStore.setState({ connections: [], chatModels: [], selected: null, loaded: true });
    render(<ModelsScreen />);
    expect(await screen.findByText(/needs the key set in its server settings/)).toBeDefined();
  });

  it("a connection with no key says so instead of a masked key", () => {
    useModelsStore.setState({
      connections: [{ ...conn(5, "Jan"), baseUrl: "http://127.0.0.1:1337/v1", keyHint: "" }],
      chatModels: [],
      selected: null,
      loaded: true,
    });
    render(<ModelsScreen onAddClick={vi.fn()} />);
    expect(screen.getByText("No key")).toBeDefined();
    expect(screen.queryByText("••••••••")).toBeNull();
    expect(screen.getByRole("button", { name: "Add a key" })).toBeDefined();
  });

  it("masks the key and shows only the hint", () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "OpenRouter",
          baseUrl: "https://openrouter.ai/api/v1",
          keyHint: "1234",
          lastTestedAt: 100,
          lastTestOk: true,
        },
      ],
      chatModels: [],
      selected: null,
      loaded: true,
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    expect(screen.getByText("••••••••1234")).toBeDefined();
  });

  it("asks before deleting", async () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "To Delete",
          baseUrl: "https://api.com",
          keyHint: "1234",
          lastTestedAt: 100,
          lastTestOk: true,
        },
      ],
      chatModels: [],
      selected: null,
      loaded: true,
    });

    vi.mocked(commands.deleteConnection).mockResolvedValue({
      status: "ok",
      data: null,
    });
    vi.mocked(commands.listConnections).mockResolvedValue({
      status: "ok",
      data: [],
    });
    vi.mocked(commands.chatModels).mockResolvedValue({
      status: "ok",
      data: [],
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    expect(commands.deleteConnection).not.toHaveBeenCalled();
    expect(
      screen.getByText("Delete this connection and its key?"),
    ).toBeDefined();

    fireEvent.click(screen.getByRole("button", { name: "Confirm delete" }));

    await waitFor(() => {
      expect(commands.deleteConnection).toHaveBeenCalledWith(1);
    });
  });

  it("shows the test result", async () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "Test Conn",
          baseUrl: "https://api.com",
          keyHint: "1234",
          lastTestedAt: null,
          lastTestOk: null,
        },
      ],
      chatModels: [],
      selected: null,
      loaded: true,
    });

    vi.mocked(commands.testConnection).mockResolvedValue({
      status: "error",
      error: {
        kind: "provider",
        error: { kind: "invalidKey" },
      },
    });
    vi.mocked(commands.listConnections).mockResolvedValue({
      status: "ok",
      data: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "Test Conn",
          baseUrl: "https://api.com",
          keyHint: "1234",
          lastTestedAt: 200,
          lastTestOk: false,
        },
      ],
    });
    vi.mocked(commands.chatModels).mockResolvedValue({
      status: "ok",
      data: [],
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Test" }));

    await waitFor(() => {
      expect(
        screen.getByText(
          "The provider rejected the API key. Check the key and try again.",
        ),
      ).toBeDefined();
    });
  });

  it("choose models starts with the current picks ticked", async () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "OpenRouter",
          baseUrl: "https://openrouter.ai/api/v1",
          keyHint: "1234",
          lastTestedAt: 100,
          lastTestOk: true,
        },
      ],
      chatModels: [
        {
          connectionId: 1,
          connectionLabel: "OpenRouter",
          modelId: "m1",
          displayName: "Model 1",
          isDefault: true,
          isLocal: false,
          contextTokens: null,
        },
        {
          connectionId: 1,
          connectionLabel: "OpenRouter",
          modelId: "m2",
          displayName: "Model 2",
          isDefault: false,
          isLocal: false,
          contextTokens: null,
        },
      ],
      selected: null,
      loaded: true,
    });

    vi.mocked(commands.availableModels).mockResolvedValue({
      status: "ok",
      data: [
        { id: "m1", displayName: "Model 1", contextWindow: null, supportsTools: null, effortSupport: null },
        { id: "m2", displayName: "Model 2", contextWindow: null, supportsTools: null, effortSupport: null },
        { id: "m3", displayName: "Model 3", contextWindow: null, supportsTools: null, effortSupport: null },
      ],
    });
    vi.mocked(commands.setModels).mockResolvedValue({
      status: "ok",
      data: null,
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Choose models" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Model 1")).toBeDefined();
    });

    const m1Checkbox = screen.getByLabelText("Model 1") as HTMLInputElement;
    const m2Checkbox = screen.getByLabelText("Model 2") as HTMLInputElement;
    const m3Checkbox = screen.getByLabelText("Model 3") as HTMLInputElement;

    expect(m1Checkbox.checked).toBe(true);
    expect(m2Checkbox.checked).toBe(true);
    expect(m3Checkbox.checked).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(commands.setModels).toHaveBeenCalledWith(1, [
        { id: "m1", displayName: "Model 1", contextWindow: null, supportsTools: null, effortSupport: null },
        { id: "m2", displayName: "Model 2", contextWindow: null, supportsTools: null, effortSupport: null },
      ]);
    });
  });

  it("a failed delete shows the error and keeps the card", async () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "To Delete",
          baseUrl: "https://api.com",
          keyHint: "1234",
          lastTestedAt: 100,
          lastTestOk: true,
        },
      ],
      chatModels: [],
      selected: null,
      loaded: true,
    });

    vi.mocked(commands.deleteConnection).mockResolvedValue({
      status: "error",
      error: { kind: "keychain", message: "locked" },
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm delete" }));

    await waitFor(() => {
      expect(
        screen.getByText(
          "Couldn't use the system keychain: locked. On Linux this needs GNOME Keyring or KWallet.",
        ),
      ).toBeDefined();
    });

    expect(screen.getByText("To Delete")).toBeDefined();
  });

  it("a failed model list shows the error", async () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "openaiCompat",
          label: "Test Conn",
          baseUrl: "https://api.com",
          keyHint: "1234",
          lastTestedAt: null,
          lastTestOk: null,
        },
      ],
      chatModels: [],
      selected: null,
      loaded: true,
    });

    vi.mocked(commands.availableModels).mockResolvedValue({
      status: "error",
      error: {
        kind: "provider",
        error: { kind: "invalidKey" },
      },
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Choose models" }));

    await waitFor(() => {
      expect(
        screen.getByText(
          "The provider rejected the API key. Check the key and try again.",
        ),
      ).toBeDefined();
    });
  });

  it("hides Ollama from cloud connections", () => {
    useModelsStore.setState({
      connections: [
        {
          id: 1,
          kind: "ollama",
          label: "Ollama (local)",
          baseUrl: "http://127.0.0.1:11434",
          keyHint: "",
          lastTestedAt: 100,
          lastTestOk: true,
        },
        {
          id: 2,
          kind: "openaiCompat",
          label: "Cloud OpenAI",
          baseUrl: "https://api.openai.com/v1",
          keyHint: "9999",
          lastTestedAt: 100,
          lastTestOk: true,
        },
      ],
      chatModels: [],
      selected: null,
      loaded: true,
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    expect(screen.getByText("Cloud OpenAI")).toBeDefined();
    expect(screen.queryByText("Ollama (local)")).toBeNull();
  });

  it("Cancel on Choose models after a saved add shows the new connection", async () => {
    useModelsStore.setState({ connections: [], chatModels: [], selected: null, loaded: true, loadError: null });
    vi.mocked(commands.addConnection).mockResolvedValue({
      status: "ok",
      data: { connection: conn(7, "New Conn"), available: [] },
    });
    vi.mocked(commands.listConnections).mockResolvedValue({ status: "ok", data: [conn(7, "New Conn")] });
    vi.mocked(commands.chatModels).mockResolvedValue({ status: "ok", data: [] });

    render(<ModelsScreen startAdding />);
    fireEvent.change(screen.getByLabelText("Provider"), { target: { value: "openrouter" } });
    fireEvent.change(screen.getByLabelText("API key"), { target: { value: "sk-...XXXX" } });
    fireEvent.click(screen.getByRole("button", { name: "Test and add" }));
    await screen.findByText(/The connection is saved/);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(await screen.findByText("New Conn")).toBeDefined();
  });

  it("a successful key replace clears the old test error", async () => {
    useModelsStore.setState({ connections: [conn(1, "Test Conn")], chatModels: [], selected: null, loaded: true, loadError: null });
    vi.mocked(commands.testConnection).mockResolvedValue({
      status: "error",
      error: { kind: "provider", error: { kind: "invalidKey" } },
    });
    vi.mocked(commands.replaceKey).mockResolvedValue({ status: "ok", data: conn(1, "Test Conn") });
    vi.mocked(commands.listConnections).mockResolvedValue({ status: "ok", data: [conn(1, "Test Conn")] });
    vi.mocked(commands.chatModels).mockResolvedValue({ status: "ok", data: [] });
    const errText = "The provider rejected the API key. Check the key and try again.";

    render(<ModelsScreen onAddClick={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Test" }));
    expect(await screen.findByText(errText)).toBeDefined();

    fireEvent.click(screen.getByRole("button", { name: "Replace key" }));
    fireEvent.change(screen.getByPlaceholderText("New API key (sk-...)"), { target: { value: "sk-...XXXX" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(screen.queryByText(errText)).toBeNull());
  });

  it("a finished Test does not re-enable another one still running", async () => {
    useModelsStore.setState({ connections: [conn(1, "A"), conn(2, "B")], chatModels: [], selected: null, loaded: true, loadError: null });
    let finishA: (v: { status: "ok"; data: null }) => void = () => {};
    vi.mocked(commands.testConnection).mockImplementation((id) =>
      id === 1 ? new Promise((r) => { finishA = r; }) : new Promise(() => {}),
    );
    vi.mocked(commands.listConnections).mockResolvedValue({ status: "ok", data: [conn(1, "A"), conn(2, "B")] });
    vi.mocked(commands.chatModels).mockResolvedValue({ status: "ok", data: [] });

    render(<ModelsScreen onAddClick={vi.fn()} />);
    const [testA, testB] = screen.getAllByRole("button", { name: "Test" });
    fireEvent.click(testA);
    fireEvent.click(testB);
    finishA({ status: "ok", data: null });

    await waitFor(() => expect(commands.listConnections).toHaveBeenCalled());
    expect(screen.getByRole("button", { name: "Testing..." })).toBeDefined();
  });

  it("a load error keeps the Ollama panel and hides the empty state", () => {
    useModelsStore.setState({
      connections: [],
      chatModels: [],
      selected: null,
      loaded: true,
      loadError: "Couldn't read or write the local database: locked",
      ollama: null,
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    expect(screen.getByText("Couldn't read or write the local database: locked")).toBeDefined();
    expect(screen.getByText("Ollama (local models)")).toBeDefined();
    expect(screen.queryByText("No cloud models yet")).toBeNull();
  });

  it("marks a cloud model as reading images", async () => {
    const cloud = {
      id: 1,
      kind: "openaiCompat" as const,
      label: "OpenRouter",
      baseUrl: "https://openrouter.ai/api/v1",
      keyHint: "1234",
      lastTestedAt: 100,
      lastTestOk: true,
    };
    const model = {
      connectionId: 1,
      connectionLabel: "OpenRouter",
      modelId: "anthropic/claude",
      displayName: "Claude",
      isDefault: true,
      supportsTools: true,
      isLocal: false,
      contextTokens: null,
    };
    useModelsStore.setState({
      connections: [cloud],
      chatModels: [model],
      selected: null,
      loaded: true,
    });
    vi.mocked(commands.setModelVision).mockResolvedValue({ status: "ok", data: null });
    vi.mocked(commands.listConnections).mockResolvedValue({ status: "ok", data: [cloud] });
    vi.mocked(commands.chatModels).mockResolvedValue({
      status: "ok",
      data: [{ ...model, supportsVision: true }],
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);

    const select = screen.getByRole("combobox", {
      name: "Claude reads images",
    }) as HTMLSelectElement;
    expect(select.value).toBe("unknown");

    fireEvent.change(select, { target: { value: "yes" } });

    await waitFor(() => {
      expect(commands.setModelVision).toHaveBeenCalledWith(1, "anthropic/claude", true);
      expect(select.value).toBe("yes");
    });

    fireEvent.change(select, { target: { value: "unknown" } });
    await waitFor(() => {
      expect(commands.setModelVision).toHaveBeenLastCalledWith(1, "anthropic/claude", null);
    });
  });

  it("sets a cloud model's effort", async () => {
    const cloud = {
      id: 1,
      kind: "openaiCompat" as const,
      label: "OpenRouter",
      baseUrl: "https://openrouter.ai/api/v1",
      keyHint: "1234",
      lastTestedAt: 100,
      lastTestOk: true,
    };
    const model = {
      connectionId: 1,
      connectionLabel: "OpenRouter",
      modelId: "anthropic/claude",
      displayName: "Claude",
      isDefault: true,
      supportsTools: true,
      isLocal: false,
      contextTokens: null,
    };
    useModelsStore.setState({ connections: [cloud], chatModels: [model], selected: null, loaded: true });
    vi.mocked(commands.setModelEffort).mockResolvedValue({ status: "ok", data: null });
    vi.mocked(commands.listConnections).mockResolvedValue({ status: "ok", data: [cloud] });
    vi.mocked(commands.chatModels).mockResolvedValue({
      status: "ok",
      data: [{ ...model, effort: "medium" as const }],
    });

    render(<ModelsScreen onAddClick={vi.fn()} />);
    const select = screen.getByRole("combobox", { name: "Claude effort" }) as HTMLSelectElement;
    fireEvent.change(select, { target: { value: "medium" } });
    await waitFor(() => {
      expect(commands.setModelEffort).toHaveBeenCalledWith(1, "anthropic/claude", "medium");
      expect(select.value).toBe("medium");
    });
    fireEvent.change(select, { target: { value: "" } });
    await waitFor(() => {
      expect(commands.setModelEffort).toHaveBeenLastCalledWith(1, "anthropic/claude", null);
    });
  });
});

describe("ModelsScreen: a cloud model in a coding agent", () => {
  const model = (connectionId: number, modelId: string, supportsTools: boolean | null) => ({
    connectionId,
    connectionLabel: "",
    modelId,
    displayName: modelId,
    isDefault: false,
    supportsTools,
    isLocal: false,
    contextTokens: null,
  });
  const button = (id: string) => screen.queryByRole("button", { name: `Open ${id} in a coding agent` });
  const offered = () => screen.getAllByRole("menuitem").map((i) => i.textContent);

  beforeEach(() => {
    vi.clearAllMocks();
    useWorkspaceStore.setState({ pendingHarness: null });
    useModelsStore.setState({
      loadError: null,
      refreshOllama: vi.fn().mockResolvedValue(undefined),
      connections: [
        conn(1, "Router"),
        { ...conn(2, "Claude"), kind: "anthropic" },
        { ...conn(3, "Home server"), keyHint: "" },
      ],
      chatModels: [model(1, "gpt", null), model(1, "no-tools", false), model(2, "opus", true), model(3, "qwen", true)],
    });
    vi.mocked(commands.detectLocalServers).mockResolvedValue({ status: "ok", data: [] });
    vi.mocked(commands.stoppedLocalApps).mockResolvedValue({ status: "ok", data: [] });
    vi.mocked(commands.installedHarnesses).mockResolvedValue({ status: "ok", data: ["claudeCode", "codex"] });
  });

  afterEach(cleanup);

  it("is offered unless the model has no tools, and says who is billed", async () => {
    const onOpenWorkspace = vi.fn();
    render(<ModelsScreen onOpenWorkspace={onOpenWorkspace} />);
    await waitFor(() => expect(button("gpt")).not.toBeNull());
    expect(button("no-tools")).toBeNull();
    expect(commands.installedHarnesses).toHaveBeenCalledTimes(1);

    fireEvent.click(button("gpt")!);
    expect(offered()).toEqual(["Claude Code", "Codex"]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Codex" }));
    expect(useWorkspaceStore.getState().pendingHarness).toEqual({
      harness: "codex",
      model: "gpt",
      connectionId: 1,
      billedTo: "Router",
    });
    expect(onOpenWorkspace).toHaveBeenCalled();

    fireEvent.click(button("qwen")!);
    fireEvent.click(screen.getByRole("menuitem", { name: "Claude Code" }));
    expect(useWorkspaceStore.getState().pendingHarness).toMatchObject({ connectionId: 3, billedTo: null });
  });

  it("leaves Codex out for Anthropic, and the button too when nothing is left", async () => {
    render(<ModelsScreen />);
    await waitFor(() => expect(button("opus")).not.toBeNull());
    fireEvent.click(button("opus")!);
    expect(offered()).toEqual(["Claude Code"]);
    cleanup();

    vi.mocked(commands.installedHarnesses).mockResolvedValue({ status: "ok", data: ["codex"] });
    render(<ModelsScreen />);
    await waitFor(() => expect(button("gpt")).not.toBeNull());
    expect(button("opus")).toBeNull();
  });

  it("is absent with no coding agent, or when the look fails", async () => {
    vi.mocked(commands.installedHarnesses).mockRejectedValue(new Error("no"));
    render(<ModelsScreen />);
    await waitFor(() => expect(commands.installedHarnesses).toHaveBeenCalled());
    expect(button("gpt")).toBeNull();
  });
});

describe("ModelsScreen dialogs and delete question", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useModelsStore.setState({
      loadError: null,
      foundServers: [],
      stoppedApps: [],
      chatModels: [],
      selected: null,
      loaded: true,
      refreshOllama: vi.fn().mockResolvedValue(undefined),
    });
    vi.mocked(commands.detectLocalServers).mockResolvedValue({ status: "ok", data: [] });
    vi.mocked(commands.stoppedLocalApps).mockResolvedValue({ status: "ok", data: [] });
  });
  afterEach(() => {
    cleanup();
  });

  it("Choose models scrolls, takes focus and closes on Escape", async () => {
    useModelsStore.setState({ connections: [conn(1, "One")] });
    vi.mocked(commands.availableModels).mockResolvedValue({
      status: "ok",
      data: [{ id: "m1", displayName: "Model One", contextWindow: null, supportsTools: null, effortSupport: null }],
    });
    render(<ModelsScreen />);
    const opener = screen.getByRole("button", { name: "Choose models" });
    opener.focus();
    fireEvent.click(opener);

    const dialog = await screen.findByRole("dialog", { name: "Choose models" });
    expect(dialog.classList.contains("overflow-y-auto")).toBe(true);
    expect(dialog.firstElementChild?.classList.contains("m-auto")).toBe(true);
    expect(document.activeElement).toBe(screen.getByPlaceholderText("Filter models..."));

    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("warns that an open coding agent keeps the key, only when there is one", () => {
    const note = "A coding agent already open on it can still use the key until you close its tab.";
    useModelsStore.setState({ connections: [conn(1, "Keyed"), { ...conn(2, "Keyless"), keyHint: "" }] });
    render(<ModelsScreen />);
    const [keyed, keyless] = screen.getAllByRole("button", { name: "Delete" });

    fireEvent.click(keyed);
    expect(screen.getByText(note, { exact: false })).toBeDefined();
    fireEvent.click(keyless);
    expect(screen.queryByText(note, { exact: false })).toBeNull();
  });
});
