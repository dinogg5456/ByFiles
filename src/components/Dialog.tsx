import { X } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useT } from "../i18n";
import { Button, IconButton, PasswordField } from "./controls";

interface DialogProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  /** Makes Enter submit. */
  onSubmit?: () => void;
  wide?: boolean;
}

/** Built on <dialog>: the browser traps focus, makes the rest inert, handles Esc and gives focus back. */
export function Dialog({ title, onClose, children, footer, onSubmit, wide }: DialogProps) {
  const t = useT();
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const dialog = ref.current!;
    const opener = document.activeElement;
    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-autofocus] input, footer button")?.focus();
    return () => {
      dialog.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={wide ? "dialog dialog-wide" : "dialog"}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <form
        className="dialog-box"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit?.();
        }}
      >
        <header>
          <h2 id={titleId}>{title}</h2>
          <IconButton icon={X} label={t.common.close} onClick={onClose} />
        </header>
        <div className="dialog-body">{children}</div>
        {footer ? <footer>{footer}</footer> : null}
      </form>
    </dialog>
  );
}

interface ConfirmProps { title: string; body: string; note?: string; confirm: string; cancel?: string; onConfirm: () => void; onClose: () => void }
export function ConfirmDialog({ title, body, note, confirm, cancel, onConfirm, onClose }: ConfirmProps) {
  const t = useT();
  return (
    <Dialog
      title={title}
      onClose={onClose}
      onSubmit={onConfirm}
      footer={
        <>
          <Button onClick={onClose}>{cancel ?? t.common.cancel}</Button>
          <Button kind="main" type="submit">
            {confirm}
          </Button>
        </>
      }
    >
      <p>{body}</p>
      {note ? <p>{note}</p> : null}
    </Dialog>
  );
}

export function PasswordDialog({ name, onSubmit, onClose }: { name: string; onSubmit: (password: string) => void; onClose: () => void }) {
  const t = useT();
  const [password, setPassword] = useState("");
  return (
    <Dialog
      title={t.password.title}
      onClose={onClose}
      onSubmit={() => {
        if (password) onSubmit(password);
      }}
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button kind="main" type="submit" disabled={!password}>
            {t.password.unlock}
          </Button>
        </>
      }
    >
      <p>{t.password.body(name)}</p>
      <div data-autofocus>
        <PasswordField label={t.common.password} value={password} onChange={setPassword} />
      </div>
    </Dialog>
  );
}
