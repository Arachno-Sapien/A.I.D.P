import { ConfirmDialog } from "./ConfirmDialog";

/** How Rust names any folder in the list of allowed commands (decision 0038). */
export const ANY_FOLDER = "*";

/** What any folder means, wherever the user is asked to allow it. */
export const ANY_FOLDER_RISK =
  "in every folder you open, including projects you download. A command that runs a project's own scripts, like npm test, does whatever that project says.";

export interface AnyFolderDialogProps {
  command: string;
  onConfirm(): void;
  onCancel(): void;
}

/** Asked before a command is allowed in every folder. */
export function AnyFolderDialog({ command, onConfirm, onCancel }: AnyFolderDialogProps) {
  return (
    <ConfirmDialog
      title="Allow this command in any folder?"
      message={`"${command}" will run without asking ${ANY_FOLDER_RISK}`}
      confirmLabel="Allow in any folder"
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}
