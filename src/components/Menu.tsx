import { ChevronDown, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

interface MenuProps { label: ReactNode; ariaLabel?: string; icon?: LucideIcon; align?: "start" | "end"; up?: boolean; className?: string; children: ReactNode }

/** Children are <MenuItem>s; anything else is shown as plain text. */
export function Menu({ label, ariaLabel, icon: Icon, align = "start", up, className = "", children }: MenuProps) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const items = () => [...(root.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];

  useEffect(() => {
    if (!open) return;
    items()[0]?.focus();
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("pointerdown", outside);
    return () => window.removeEventListener("pointerdown", outside);
  }, [open]);

  function onKeyDown(event: KeyboardEvent) {
    if (!open) return;
    if (event.key === "Escape") {
      event.stopPropagation();
      setOpen(false);
      button.current?.focus();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const list = items();
      const step = event.key === "ArrowDown" ? 1 : -1;
      list[(list.indexOf(document.activeElement as HTMLElement) + step + list.length) % list.length]?.focus();
    } else if (event.key === "Tab") setOpen(false);
  }

  return (
    <div className="menu" ref={root} onKeyDown={onKeyDown}>
      <button ref={button} type="button" className={`btn btn-plain ${className}`} aria-haspopup="menu" aria-expanded={open} aria-label={ariaLabel} title={ariaLabel} onClick={() => setOpen(!open)}>
        {Icon ? <Icon size={16} aria-hidden /> : null}
        <span className="menu-label">{label}</span>
        <ChevronDown size={15} aria-hidden />
      </button>
      {open ? (
        <div role="menu" className={`menu-list menu-${align} ${up ? "menu-up" : ""}`} onClick={() => setOpen(false)}>
          {children}
        </div>
      ) : null}
    </div>
  );
}

export function MenuItem({ icon: Icon, children, onClick, disabled }: { icon?: LucideIcon; children: ReactNode; onClick: () => void; disabled?: boolean }) {
  return (
    <button type="button" role="menuitem" tabIndex={-1} disabled={disabled} onClick={onClick}>
      {Icon ? <Icon size={16} aria-hidden /> : null}
      {children}
    </button>
  );
}
