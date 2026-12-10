// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage: unknown = null;
  },
}));

vi.mock("../../lib/bindings", () => ({
  commands: {
    runAgent: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    sendMessage: vi.fn().mockResolvedValue({ status: "ok", data: null }),
    listConversations: vi.fn().mockResolvedValue({ status: "ok", data: [] }),
    createConversation: vi.fn().mockResolvedValue({
      status: "ok",
      data: { id: 1, title: "t", workspacePath: null, updatedAt: 1 },
    }),
    appendMessage: vi.fn().mockResolvedValue({ status: "ok", data: 1 }),
    answerTool: vi.fn().mockResolvedValue(true),
  },
}));

import { commands } from "../../lib/bindings";
import { useModelsStore } from "../models/store";
import { ChatScreen } from "./ChatScreen";
import { useChatStore } from "./store";

const model = {
  connectionId: 1,
  connectionLabel: "C",
  modelId: "m",
  displayName: "M",
  isLocal: false,
  supportsTools: true as boolean | null,
};

function setModel(supportsTools: boolean | null) {
  useModelsStore.setState({
    chatModels: [{ ...model, supportsTools }] as never,
    selected: { connectionId: 1, modelId: "m" },
    loaded: true,
    loadError: null,
  });
}

const hyperSwitch = () => screen.getByRole("switch", { name: "Hyper Mode" });

function send(text: string) {
  fireEvent.change(screen.getByRole("textbox", { name: "Message" }), {
    target: { value: text },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
}

describe("Hyper Mode in Chat", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useChatStore.setState({
      messages: [],
      streaming: false,
      hyper: false,
      opened: true,
      conversationId: null,
    });
    setModel(true);
  });
  afterEach(() => cleanup());

  it("is off, and asks before it turns on", () => {
    render(<ChatScreen />);
    expect(hyperSwitch().getAttribute("aria-checked")).toBe("false");

    fireEvent.click(hyperSwitch());
    expect(screen.getByRole("dialog", { name: "Turn on Hyper Mode?" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(hyperSwitch().getAttribute("aria-checked")).toBe("false");

    fireEvent.click(hyperSwitch());
    fireEvent.click(screen.getByRole("button", { name: "Turn on" }));
    expect(hyperSwitch().getAttribute("aria-checked")).toBe("true");

    // Turning it off needs no question.
    fireEvent.click(hyperSwitch());
    expect(hyperSwitch().getAttribute("aria-checked")).toBe("false");
  });

  it("sends the message as a Hyper Mode task only while it is on", async () => {
    useChatStore.setState({ hyper: true });
    render(<ChatScreen />);
    send("Install Git");
    await vi.waitFor(() => expect(commands.runAgent).toHaveBeenCalled());
    const [surface, , , , options] = vi.mocked(commands.runAgent).mock.calls[0];
    expect(surface).toBe("chat");
    expect(options).toEqual({ reviewAtEnd: false, runCommands: false, hyper: true });
    expect(commands.sendMessage).not.toHaveBeenCalled();

    cleanup();
    useChatStore.setState({ hyper: false, streaming: false });
    render(<ChatScreen />);
    send("Hello");
    await vi.waitFor(() => expect(commands.sendMessage).toHaveBeenCalled());
    expect(commands.runAgent).toHaveBeenCalledTimes(1);
  });

  it("is not available to a model without tools, even if it was on", async () => {
    useChatStore.setState({ hyper: true });
    setModel(false);
    render(<ChatScreen />);
    expect((hyperSwitch() as HTMLButtonElement).disabled).toBe(true);
    expect(hyperSwitch().getAttribute("aria-checked")).toBe("false");

    send("Hello");
    await vi.waitFor(() => expect(commands.sendMessage).toHaveBeenCalled());
    expect(commands.runAgent).not.toHaveBeenCalled();
  });

  it("shows a risky command in the chat and sends the answer", () => {
    useChatStore.setState({
      messages: [
        {
          id: "a",
          role: "assistant",
          text: "",
          status: "streaming",
          parts: [
            {
              kind: "step",
              step: {
                id: 7,
                action: { tool: "runCommand", command: "del x.txt", folder: "C:/Users/me" },
                needsAnswer: true,
                hyper: true,
              },
            },
          ],
        },
      ],
      streaming: true,
    });
    render(<ChatScreen />);

    expect(screen.getByText("del x.txt")).toBeTruthy();
    expect(screen.getByText(/Hyper Mode asks before this one/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Always allow" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Deny" }));
    expect(commands.answerTool).toHaveBeenCalledWith(7, false);
  });

  it("asks for a risky file on its card, with what will be written", () => {
    useChatStore.setState({
      messages: [
        {
          id: "a",
          role: "assistant",
          text: "",
          status: "streaming",
          parts: [
            {
              kind: "step",
              step: {
                id: 8,
                action: { tool: "createFile", path: ".bashrc", text: "alias x=y" },
                needsAnswer: true,
                hyper: true,
              },
            },
          ],
        },
      ],
      streaming: true,
    });
    render(<ChatScreen />);

    expect(screen.getByText("alias x=y")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Accept" }));
    expect(commands.answerTool).toHaveBeenCalledWith(8, true);
  });
});
