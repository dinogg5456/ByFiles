import { Eye, EyeOff, Minus, Plus, type LucideIcon } from "lucide-react";
import { useId, useState, type ButtonHTMLAttributes, type ReactNode, type Ref } from "react";
import { useT } from "../i18n";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  kind?: "main" | "plain" | "quiet";
  icon?: LucideIcon;
  ref?: Ref<HTMLButtonElement>;
}
export function Button({ kind = "plain", icon: Icon, className = "", children, type = "button", ...rest }: ButtonProps) {
  return (
    <button type={type} className={`btn btn-${kind} ${className}`} {...rest}>
      {Icon ? <Icon size={16} strokeWidth={2} aria-hidden /> : null}
      {children}
    </button>
  );
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> { icon: LucideIcon; label: string; size?: number }
export function IconButton({ icon: Icon, label, size = 17, className = "", ...rest }: IconButtonProps) {
  return (
    <button type="button" className={`icon-btn ${className}`} aria-label={label} title={label} {...rest}>
      <Icon size={size} strokeWidth={1.9} aria-hidden />
    </button>
  );
}

export interface Choice<T> { value: T; label: ReactNode; hint?: string }
interface ChoicesProps<T> { label: string; value: T; choices: readonly Choice<T>[]; onChange: (value: T) => void; className?: string }

/** Native radios underneath, so arrow keys and screen readers work without extra code. */
export function Segmented<T extends string | number>({ label, value, choices, onChange, className = "" }: ChoicesProps<T>) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} className={`segmented ${className}`}>
      {choices.map((choice) => (
        <label key={choice.value} title={choice.hint}>
          <input type="radio" name={name} checked={choice.value === value} onChange={() => onChange(choice.value)} />
          <span>{choice.label}</span>
        </label>
      ))}
    </div>
  );
}

export function RadioList<T extends string | number>({ label, value, choices, onChange, className = "" }: ChoicesProps<T>) {
  const name = useId();
  return (
    <div role="radiogroup" aria-label={label} className={`radio-list ${className}`}>
      <span className="field-label" aria-hidden>
        {label}
      </span>
      {choices.map((choice) => (
        <label key={choice.value}>
          <input type="radio" name={name} checked={choice.value === value} onChange={() => onChange(choice.value)} />
          <span className="radio-dot" aria-hidden />
          <span className="radio-text">
            {choice.label}
            {choice.hint ? <small>{choice.hint}</small> : null}
          </span>
        </label>
      ))}
    </div>
  );
}

interface ToggleProps { checked: boolean; onChange: (checked: boolean) => void; label: string; disabled?: boolean }
export function Toggle({ checked, onChange, label, disabled }: ToggleProps) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} disabled={disabled} className="toggle" onClick={() => onChange(!checked)}>
      <span />
    </button>
  );
}

interface FieldProps { label: string; hint?: string; error?: string | null; children: (ids: { id: string; "aria-describedby": string | undefined; "aria-invalid": boolean }) => ReactNode }
export function Field({ label, hint, error, children }: FieldProps) {
  const id = useId();
  const note = error ?? hint;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {children({ id, "aria-describedby": note ? `${id}-note` : undefined, "aria-invalid": Boolean(error) })}
      {note ? (
        <p id={`${id}-note`} className={error ? "field-error" : "field-hint"}>
          {note}
        </p>
      ) : null}
    </div>
  );
}

interface PasswordFieldProps { label: string; value: string; onChange: (value: string) => void; error?: string | null; hint?: string }
export function PasswordField({ label, value, onChange, error, hint }: PasswordFieldProps) {
  const t = useT();
  const [visible, setVisible] = useState(false);
  return (
    <Field label={label} error={error} hint={hint}>
      {(ids) => (
        <div className="input-with-action">
          <input {...ids} className="input" type={visible ? "text" : "password"} value={value} autoComplete="off" spellCheck={false} onChange={(event) => onChange(event.target.value)} />
          <IconButton icon={visible ? EyeOff : Eye} label={visible ? t.common.hidePassword : t.common.showPassword} onClick={() => setVisible(!visible)} />
        </div>
      )}
    </Field>
  );
}

interface StepperProps { id?: string; label: string; value: number; min: number; max: number; onChange: (value: number) => void }
export function Stepper({ id, label, value, min, max, onChange }: StepperProps) {
  const t = useT();
  const set = (next: number) => onChange(Math.min(max, Math.max(min, next)));
  return (
    <div className="stepper">
      <IconButton icon={Minus} label={`${label}: ${t.settings.decrease}`} disabled={value <= min} onClick={() => set(value - 1)} />
      <input
        id={id}
        aria-label={label}
        inputMode="numeric"
        value={value}
        onChange={(event) => {
          const next = Number(event.target.value.replace(/\D/g, ""));
          if (Number.isFinite(next)) set(next);
        }}
      />
      <IconButton icon={Plus} label={`${label}: ${t.settings.increase}`} disabled={value >= max} onClick={() => set(value + 1)} />
    </div>
  );
}
