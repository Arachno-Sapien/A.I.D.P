import type { ChatHooks, ToolStep } from "../chat/store";
import { noteInstructionsWrite, useWorkspaceStore } from "./store";

export const agentHooks: ChatHooks = {
  reviewAtEndOn: () => useWorkspaceStore.getState().reviewAtEnd,

  onToolCall: (step: ToolStep) => {
    if (!step.needsAnswer) return;

    if (step.action.tool === "editFile") {
      useWorkspaceStore
        .getState()
        .showToolProposal(
          step.id,
          step.action.path,
          step.action.before,
          step.action.after,
        );
    } else if (step.action.tool === "createFile") {
      useWorkspaceStore
        .getState()
        .showToolProposal(step.id, step.action.path, "", step.action.text);
    }
  },

  onToolResult: (step: ToolStep) => {
    const store = useWorkspaceStore.getState();
    if (store.proposal?.toolId === step.id) {
      useWorkspaceStore.setState({ proposal: null, needsGitConfirm: false });
    }

    if (step.outcome?.status === "server") {
      store.showServer(step.outcome.server);
    } else if (step.action.tool === "stopServer" && step.outcome?.status === "ok") {
      if (store.serverTab === step.action.server) store.setServerTab(null);
      store.refreshServers();
    }

    if (step.outcome?.status === "ok") {
      // Written without asking (review at the end): kept for the review.
      if (!step.needsAnswer) {
        if (step.action.tool === "editFile") {
          store.noteAgentWrite(step.action.path, step.action.before, step.action.after);
        } else if (step.action.tool === "createFile") {
          store.noteAgentWrite(step.action.path, null, step.action.text);
        }
      }
      if (
        step.action.tool === "editFile" ||
        step.action.tool === "createFile"
      ) {
        noteInstructionsWrite(step.action.path);
        void store.reloadIfClean(step.action.path);
        void store.refreshTree();
      }
    }
  },
};
