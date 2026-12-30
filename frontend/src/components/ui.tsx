import { ChevronDown, X } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";
import { NavLink, useLocation } from "react-router";
import type { DeployStatus } from "../lib/api";
import { inProgress, statusLabel } from "../lib/format";
import { useAction } from "../lib/hooks";

const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(" ");
export { cx };

// ---------------------------------------------------------------- botões

type Variant = "primary" | "secondary" | "ghost" | "danger";

export function Button({
  variant = "secondary",
  size = "md",
  icon,
  className,
  children,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: "sm" | "md" | "lg"; icon?: ReactNode }) {
  return (
    <button
      {...rest}
      className={cx(
        "inline-flex shrink-0 items-center justify-center gap-2 rounded-md font-medium whitespace-nowrap",
        "transition-[background-color,border-color,color,transform] duration-150 ease-out active:scale-[0.98]",
        "disabled:pointer-events-none disabled:opacity-50",
        size === "sm" && "h-8 px-3 text-[13px]",
        size === "md" && "h-9 px-4 text-sm",
        size === "lg" && "h-10 px-5 text-sm",
        variant === "primary" && "bg-primary text-on-primary hover:opacity-90",
        variant === "secondary" && "border border-line bg-surface text-fg hover:bg-raised",
        variant === "ghost" && "text-fg2 hover:bg-raised hover:text-fg",
        variant === "danger" && "border border-err/40 text-err hover:bg-err/10",
        className,
      )}
    >
      {icon}
      {children}
    </button>
  );
}

// ---------------------------------------------------------------- campos

export function Input({ className, mono, ...rest }: InputHTMLAttributes<HTMLInputElement> & { mono?: boolean }) {
  return (
    <input
      {...rest}
      className={cx(
        "h-9 w-full rounded-md border border-line bg-surface px-3 text-sm text-fg placeholder:text-fg3",
        "transition-colors duration-150 outline-none focus:border-line-strong focus-visible:outline-none",
        "focus:shadow-[0_0_0_3px_color-mix(in_srgb,var(--c-accent)_25%,transparent)]",
        "disabled:bg-raised disabled:text-fg3",
        mono && "font-mono text-[13px]",
        className,
      )}
    />
  );
}

export function Select({
  value,
  onChange,
  children,
  className,
  label,
}: {
  value: string;
  onChange: (v: string) => void;
  children: ReactNode;
  className?: string;
  label?: string;
}) {
  return (
    <div className={cx("relative", className)}>
      <select
        aria-label={label}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="h-9 w-full appearance-none rounded-md border border-line bg-surface pr-9 pl-3 text-sm text-fg outline-none focus:border-line-strong"
      >
        {children}
      </select>
      <ChevronDown size={16} strokeWidth={1.5} className="pointer-events-none absolute top-2.5 right-3 text-fg3" />
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-2 block text-[13px] text-fg2">{label}</span>
      {children}
      {hint && <span className="mt-2 block text-xs text-fg3">{hint}</span>}
    </label>
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative h-5 w-9 shrink-0 rounded-full border transition-colors duration-150",
        checked ? "border-primary bg-primary" : "border-line-strong bg-raised",
      )}
    >
      <span
        className={cx(
          "absolute top-0.5 left-0.5 size-3.5 rounded-full transition-transform duration-150 ease-out",
          checked ? "translate-x-4 bg-on-primary" : "bg-fg3",
        )}
      />
    </button>
  );
}

export function Checkbox({ checked, onChange, children }: { checked: boolean; onChange: (v: boolean) => void; children: ReactNode }) {
  const id = useId();
  return (
    <label htmlFor={id} className="flex cursor-pointer items-start gap-3 text-sm text-fg">
      <input id={id} type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="mt-0.5 size-4 accent-[var(--c-fg)]" />
      <span>{children}</span>
    </label>
  );
}

// ---------------------------------------------------------------- superfícies

export function Card({ className, children }: { className?: string; children: ReactNode }) {
  return <div className={cx("rounded-xl border border-line bg-surface", className)}>{children}</div>;
}

export function Section({ title, description, children, action }: { title: string; description?: ReactNode; children: ReactNode; action?: ReactNode }) {
  return (
    <Card>
      <div className="flex items-start justify-between gap-4 border-b border-line px-6 py-5 max-sm:flex-wrap max-sm:px-4">
        <div>
          <h3 className="text-base font-semibold">{title}</h3>
          {description && <p className="mt-1 text-[13px] text-fg2">{description}</p>}
        </div>
        {action}
      </div>
      <div className="px-6 py-5 max-sm:px-4">{children}</div>
    </Card>
  );
}

/** Bloco recolhível, como "Build and Output Settings". */
export function Disclosure({ title, defaultOpen, children }: { title: string; defaultOpen?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(!!defaultOpen);
  return (
    <div className="rounded-lg border border-line">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        className="flex h-11 w-full items-center gap-2 px-4 text-sm font-medium text-fg hover:bg-raised/50"
      >
        <ChevronDown size={16} strokeWidth={1.5} className={cx("text-fg3 transition-transform duration-150", !open && "-rotate-90")} />
        {title}
      </button>
      {open && <div className="space-y-4 border-t border-line px-4 py-4">{children}</div>}
    </div>
  );
}

export function Modal({ title, description, onClose, children, footer }: { title: string; description?: string; onClose: () => void; children: ReactNode; footer?: ReactNode }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        onMouseDown={(e) => e.stopPropagation()}
        className="enter flex max-h-[80vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_8px_24px_rgba(0,0,0,0.3)]"
      >
        <div className="flex items-start justify-between gap-4 px-6 pt-6 pb-4">
          <div>
            <h2 className="text-lg font-semibold">{title}</h2>
            {description && <p className="mt-1 text-[13px] text-fg2">{description}</p>}
          </div>
          <button onClick={onClose} aria-label="Fechar" className="rounded-md p-1 text-fg3 hover:bg-raised hover:text-fg">
            <X size={18} strokeWidth={1.5} />
          </button>
        </div>
        <div className="scroll-thin min-h-0 flex-1 overflow-auto">{children}</div>
        {footer && <div className="flex justify-between gap-2 border-t border-line px-4 py-3">{footer}</div>}
      </div>
    </div>
  );
}

/** Botão de ação que muda algo de verdade: abre um aviso com o efeito antes de fazer. */
export function ConfirmButton({
  title,
  effect,
  confirm,
  onConfirm,
  children,
  ...rest
}: Omit<React.ComponentProps<typeof Button>, "title" | "onClick"> & {
  title: string;
  effect: ReactNode;
  confirm: string;
  onConfirm: () => Promise<unknown>;
}) {
  const [open, setOpen] = useState(false);
  const { busy, error, setError, run } = useAction();
  const close = useCallback(() => {
    setOpen(false);
    setError(null);
  }, [setError]);
  return (
    <>
      <Button {...rest} onClick={() => setOpen(true)}>
        {children}
      </Button>
      {open && (
        <Modal
          title={title}
          onClose={close}
          footer={
            <>
              <Button autoFocus onClick={close}>
                Fechar
              </Button>
              <Button
                variant={rest.variant === "danger" ? "danger" : "primary"}
                disabled={!!busy}
                onClick={async () => {
                  if (await run("confirm", onConfirm)) close();
                }}
              >
                {busy ? "Aguarde" : confirm}
              </Button>
            </>
          }
        >
          <div className="space-y-4 px-6 pb-6 text-sm text-fg2">
            <div>{effect}</div>
            {error && <ErrorNote>{error}</ErrorNote>}
          </div>
        </Modal>
      )}
    </>
  );
}

// ---------------------------------------------------------------- status

const dotColor = (s: DeployStatus | null | undefined) =>
  s === "ready"
    ? "bg-ok"
    : s === "failed"
      ? "bg-err"
      : inProgress(s)
        ? "bg-accent"
        : "bg-fg3";

/** A assinatura do painel: ponto de status, pulsando só quando há algo acontecendo. */
export function StatusDot({ status, className }: { status: DeployStatus | null | undefined; className?: string }) {
  return <span aria-hidden className={cx("inline-block size-2 shrink-0 rounded-full", dotColor(status), inProgress(status) && "dot-live", className)} />;
}

export function StatusLabel({ status }: { status: DeployStatus | null | undefined }) {
  if (!status) return <span className="text-fg3">Sem deploy</span>;
  return (
    <span className="inline-flex items-center gap-2">
      <StatusDot status={status} />
      <span className={cx(status === "failed" ? "text-err" : status === "ready" ? "text-fg" : "text-fg2")}>{statusLabel[status]}</span>
    </span>
  );
}

/** Porta interna em mono: o "número do cais" de cada projeto. */
export function Berth({ port, className }: { port: number | null | undefined; className?: string }) {
  if (!port) return null;
  return <span className={cx("font-mono text-xs text-fg3 tabular-nums", className)}>:{port}</span>;
}

export function Kbd({ children }: { children: ReactNode }) {
  return (
    <kbd className="inline-flex h-5 min-w-5 items-center justify-center rounded border border-line bg-raised px-1 font-mono text-[11px] text-fg3">
      {children}
    </kbd>
  );
}

export function Empty({ icon, title, children }: { icon?: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center rounded-xl border border-dashed border-line-strong px-6 py-16 text-center">
      {icon && <div className="mb-4 text-fg3">{icon}</div>}
      <h3 className="text-base font-medium">{title}</h3>
      {children && <div className="mt-2 max-w-md text-sm text-fg2">{children}</div>}
    </div>
  );
}

export function ErrorNote({ children }: { children: ReactNode }) {
  return <div className="rounded-lg border border-err/30 bg-err/5 px-4 py-3 text-sm whitespace-pre-wrap text-err">{children}</div>;
}

export function Note({ children }: { children: ReactNode }) {
  return <div className="rounded-lg border border-line bg-raised px-4 py-3 text-sm text-fg2">{children}</div>;
}

export function Tag({ children, title }: { children: ReactNode; title?: string }) {
  return (
    <span title={title} className="inline-flex h-5 max-w-full shrink-0 items-center gap-1 truncate rounded border border-line bg-raised px-1.5 text-[11px] text-fg2">
      {children}
    </span>
  );
}

/** Código para copiar, com quebra em telas pequenas. */
export function Code({ children }: { children: ReactNode }) {
  return <pre className="scroll-thin overflow-x-auto rounded-md border border-line bg-raised px-3 py-2 font-mono text-[12.5px] text-fg">{children}</pre>;
}

export function PageTitle({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div>
      <h1 className="text-2xl font-semibold tracking-[-0.02em]">{title}</h1>
      {children && <p className="mt-1 text-sm text-fg2">{children}</p>}
    </div>
  );
}

/** Abas de página. No celular rolam para o lado. */
export function Tabs({ items }: { items: { to: string; label: string; end?: boolean }[] }) {
  const nav = useRef<HTMLElement>(null);
  const { pathname } = useLocation();
  useEffect(() => {
    const active = nav.current?.querySelector<HTMLElement>("[aria-current=page]");
    if (nav.current && active) nav.current.scrollLeft = active.offsetLeft - nav.current.offsetLeft - 24;
  }, [pathname]);
  return (
    <nav ref={nav} className="flex gap-6 overflow-x-auto border-b border-line text-sm [scrollbar-width:none]">
      {items.map((t) => (
        <NavLink
          key={t.label}
          to={t.to}
          end={t.end}
          className={({ isActive }) =>
            cx("shrink-0 border-b-2 pb-3 transition-colors duration-150", isActive ? "border-fg text-fg" : "border-transparent text-fg2 hover:text-fg")
          }
        >
          {t.label}
        </NavLink>
      ))}
    </nav>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <div className={cx("rounded-md bg-raised", className)} />;
}
