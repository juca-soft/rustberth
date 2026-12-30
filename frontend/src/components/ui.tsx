import { Check, ChevronDown, CircleAlert, Copy, Eye, EyeOff, Info, Search, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { Dialog, Switch as RSwitch, Tooltip as RTooltip } from "radix-ui";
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
        "inline-flex shrink-0 items-center justify-center gap-2 rounded-full font-medium whitespace-nowrap",
        "transition-[background-color,border-color,color,transform] duration-150 ease-out active:scale-[0.98]",
        "disabled:pointer-events-none disabled:opacity-50",
        size === "sm" && "h-8 px-3 text-[13px]",
        size === "md" && "h-9 px-4 text-sm",
        size === "lg" && "h-11 px-6 text-sm",
        variant === "primary" && "bg-primary text-on-primary hover:bg-primary-hover",
        variant === "secondary" && "border border-line-strong/70 bg-surface text-fg hover:bg-raised",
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
        "h-10 w-full rounded-field border border-line-strong/70 bg-surface px-3 text-sm text-fg placeholder:text-fg3",
        "transition-colors duration-150 outline-none focus:border-accent focus-visible:outline-none",
        "focus:shadow-[0_0_0_3px_color-mix(in_srgb,var(--c-accent)_20%,transparent)]",
        "disabled:bg-raised disabled:text-fg3",
        mono && "font-mono text-[13px]",
        className,
      )}
    />
  );
}

/** Senha, com botão para conferir o que foi digitado. */
export function PasswordInput(props: InputHTMLAttributes<HTMLInputElement>) {
  const [show, setShow] = useState(false);
  const Icon = show ? EyeOff : Eye;
  return (
    <span className="relative block">
      <Input {...props} type={show ? "text" : "password"} className="pr-11" />
      <button type="button" aria-label={show ? "Esconder senha" : "Mostrar senha"} onClick={() => setShow(!show)} className="absolute top-1 right-1 flex size-8 items-center justify-center rounded-lg text-fg3 hover:text-fg">
        <Icon size={16} strokeWidth={1.75} />
      </button>
    </span>
  );
}

export function SearchInput({ value, onChange, placeholder, className }: { value: string; onChange: (v: string) => void; placeholder: string; className?: string }) {
  return (
    <span className={cx("relative block", className)}>
      <Search size={16} strokeWidth={1.75} className="pointer-events-none absolute top-3 left-3 text-fg3" />
      <Input aria-label={placeholder} value={value} onChange={(e) => onChange(e.target.value)} placeholder={placeholder} className="pl-9" />
    </span>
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
        className="h-10 w-full appearance-none rounded-field border border-line-strong/70 bg-surface pr-9 pl-3 text-sm text-fg outline-none focus:border-accent"
      >
        {children}
      </select>
      <ChevronDown size={16} strokeWidth={1.5} className="pointer-events-none absolute top-3 right-3 text-fg3" />
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-[13px] font-medium text-fg">{label}</span>
      {children}
      {hint && <span className="mt-1.5 block text-xs leading-[18px] text-fg3">{hint}</span>}
    </label>
  );
}

export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <RSwitch.Root
      checked={checked}
      onCheckedChange={onChange}
      disabled={disabled}
      aria-label={label}
      className="relative h-6 w-10 shrink-0 rounded-full bg-line-strong transition-colors duration-200 disabled:opacity-50 data-[state=checked]:bg-primary"
    >
      <RSwitch.Thumb className="block size-5 translate-x-0.5 rounded-full bg-white shadow-sm transition-transform duration-200 ease-out data-[state=checked]:translate-x-[18px]" />
    </RSwitch.Root>
  );
}

/** Opção liga e desliga com explicação ao lado. */
export function SwitchRow({ title, children, ...sw }: { title: string; children?: ReactNode; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <div className="flex items-start justify-between gap-6 py-3.5 first:pt-0 last:pb-0">
      <div className="min-w-0">
        <p className="text-sm font-medium">{title}</p>
        {children && <p className="mt-0.5 text-[13px] text-fg2">{children}</p>}
      </div>
      <Switch {...sw} label={title} />
    </div>
  );
}

export function Checkbox({ checked, onChange, children }: { checked: boolean; onChange: (v: boolean) => void; children: ReactNode }) {
  const id = useId();
  return (
    <label htmlFor={id} className="flex cursor-pointer items-start gap-3 text-sm text-fg">
      <input id={id} type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="mt-0.5 size-4 accent-[var(--c-primary)]" />
      <span>{children}</span>
    </label>
  );
}

// ---------------------------------------------------------------- superfícies

export function Card({ className, children }: { className?: string; children: ReactNode }) {
  return <div className={cx("rounded-box border border-line bg-surface", className)}>{children}</div>;
}

/** Cartão em duas camadas: o título fica na moldura e o conteúdo no miolo. */
export function Section({ title, description, children, action, icon, flush }: { title: string; description?: ReactNode; children: ReactNode; action?: ReactNode; icon?: ReactNode; flush?: boolean }) {
  return (
    <section className="rounded-box bg-frame p-1 ring-1 ring-line ring-inset">
      <div className="flex min-h-13 items-center justify-between gap-4 px-4 py-2.5 max-sm:flex-wrap">
        <div className="flex min-w-0 items-start gap-2.5">
          {icon && <span className="mt-0.5 text-fg3">{icon}</span>}
          <div className="min-w-0">
            <h2 className="text-sm font-semibold">{title}</h2>
            {description && <p className="mt-0.5 text-[13px] text-fg2">{description}</p>}
          </div>
        </div>
        {action}
      </div>
      <div className={cx("overflow-hidden rounded-inner bg-surface ring-1 ring-line", !flush && "p-5 max-sm:p-4")}>{children}</div>
    </section>
  );
}

/** Bloco que abre e fecha, para o que quase ninguém precisa mudar. */
export function Disclosure({ title, defaultOpen, children }: { title: string; defaultOpen?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(!!defaultOpen);
  return (
    <div className="overflow-hidden rounded-inner border border-line">
      <button type="button" onClick={() => setOpen(!open)} aria-expanded={open} className="flex h-11 w-full items-center gap-2 px-4 text-sm font-medium text-fg hover:bg-raised/50">
        <ChevronDown size={16} strokeWidth={1.75} className={cx("text-fg3 transition-transform duration-200", !open && "-rotate-90")} />
        {title}
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}>
            <div className="space-y-4 border-t border-line px-4 py-4">{children}</div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** Janela no centro. No celular, sobe como uma folha. */
export function Modal({ title, description, onClose, children, footer }: { title: string; description?: string; onClose: () => void; children: ReactNode; footer?: ReactNode }) {
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fade fixed inset-0 z-50 bg-black/50 backdrop-blur-[2px]" />
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-4 max-sm:items-end max-sm:p-0">
          <Dialog.Content
            {...(description ? {} : { "aria-describedby": undefined })}
            className="pop-sheet pointer-events-auto flex max-h-[85dvh] w-full max-w-lg flex-col overflow-hidden rounded-[18px] bg-surface shadow-pop outline-none max-sm:max-w-none max-sm:rounded-b-none"
          >
            <div className="flex items-start justify-between gap-4 px-6 pt-5 pb-4">
              <div>
                <Dialog.Title className="text-lg font-semibold tracking-[-0.01em]">{title}</Dialog.Title>
                {description && <Dialog.Description className="mt-1 text-[13px] text-fg2">{description}</Dialog.Description>}
              </div>
              <Dialog.Close aria-label="Fechar" className="-mr-2 flex size-8 items-center justify-center rounded-full text-fg3 hover:bg-raised hover:text-fg">
                <X size={18} strokeWidth={1.75} />
              </Dialog.Close>
            </div>
            <div className="scroll-thin min-h-0 flex-1 overflow-auto">{children}</div>
            {footer && <div className="flex justify-end gap-2 border-t border-line px-5 py-3.5 max-sm:pb-[max(0.875rem,env(safe-area-inset-bottom))]">{footer}</div>}
          </Dialog.Content>
        </div>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

export function Tooltip({ text, children, side = "right" }: { text: string; children: ReactNode; side?: "right" | "top" | "bottom" }) {
  return (
    <RTooltip.Root>
      <RTooltip.Trigger asChild>{children}</RTooltip.Trigger>
      <RTooltip.Portal>
        <RTooltip.Content side={side} sideOffset={8} className="fade z-50 rounded-lg bg-fg px-2.5 py-1.5 text-xs font-medium text-bg">
          {text}
        </RTooltip.Content>
      </RTooltip.Portal>
    </RTooltip.Root>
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
    <span className="inline-flex shrink-0 items-center gap-2 whitespace-nowrap">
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
  return <kbd className="inline-flex h-5 min-w-5 items-center justify-center rounded-md border border-line bg-raised px-1 font-sans text-[11px] text-fg3">{children}</kbd>;
}

export function Empty({ icon, title, children }: { icon?: ReactNode; title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center rounded-box bg-frame px-6 py-16 text-center ring-1 ring-line ring-inset">
      {icon && <div className="mb-4 flex size-12 items-center justify-center rounded-2xl bg-soft text-accent">{icon}</div>}
      <h2 className="text-base font-semibold">{title}</h2>
      {children && <div className="mt-1.5 max-w-md text-sm text-fg2">{children}</div>}
    </div>
  );
}

export function ErrorNote({ children }: { children: ReactNode }) {
  return (
    <div role="alert" className="flex gap-2.5 rounded-inner bg-err/8 px-4 py-3 text-sm text-fg ring-1 ring-err/30 ring-inset">
      <CircleAlert size={16} strokeWidth={1.75} className="mt-0.5 shrink-0 text-err" />
      <div className="min-w-0 break-words whitespace-pre-wrap">{children}</div>
    </div>
  );
}

export function Note({ children }: { children: ReactNode }) {
  return (
    <div className="flex gap-2.5 rounded-inner bg-soft px-4 py-3 text-sm text-fg">
      <Info size={16} strokeWidth={1.75} className="mt-0.5 shrink-0 text-accent" />
      <div className="min-w-0">{children}</div>
    </div>
  );
}

export function Tag({ children, title, tone }: { children: ReactNode; title?: string; tone?: "accent" | "ok" | "warn" }) {
  return (
    <span
      title={title}
      className={cx(
        "inline-flex h-5 max-w-full shrink-0 items-center gap-1 truncate rounded-full px-2 text-[11px] font-medium",
        tone === "accent" ? "bg-soft text-accent" : tone === "ok" ? "bg-ok/12 text-ok" : tone === "warn" ? "bg-warn/12 text-warn" : "bg-raised text-fg2",
      )}
    >
      {children}
    </span>
  );
}

/** Código com botão de copiar. */
export function Code({ children }: { children: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-start gap-1 rounded-field bg-raised">
      <pre className="scroll-thin min-w-0 flex-1 overflow-x-auto px-3 py-2.5 font-mono text-[12.5px] text-fg">{children}</pre>
      <button
        type="button"
        aria-label={copied ? "Copiado" : "Copiar"}
        onClick={() =>
          navigator.clipboard?.writeText(children).then(() => {
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          })
        }
        className="m-1 flex size-8 shrink-0 items-center justify-center rounded-lg text-fg3 hover:bg-hover hover:text-fg"
      >
        {copied ? <Check size={15} strokeWidth={2} className="text-ok" /> : <Copy size={15} strokeWidth={1.75} />}
      </button>
    </div>
  );
}

export function PageTitle({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
      <div className="min-w-0">
        <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.02em]">{title}</h1>
        {children && <p className="mt-1 text-sm text-fg2">{children}</p>}
      </div>
      {action}
    </div>
  );
}

/** Escolha entre poucas opções, em pílula. */
export function Segmented<T extends string>({ value, onChange, items, label }: { value: T; onChange: (v: T) => void; items: [T, string][]; label: string }) {
  const id = useId();
  return (
    <div role="group" aria-label={label} className="inline-flex rounded-full bg-raised p-1 text-[13px]">
      {items.map(([k, text]) => (
        <button key={k} type="button" aria-pressed={value === k} onClick={() => onChange(k)} className={cx("relative h-7 rounded-full px-3.5 font-medium transition-colors", value === k ? "text-fg" : "text-fg2 hover:text-fg")}>
          {value === k && <motion.span layoutId={id} className="absolute inset-0 rounded-full bg-surface shadow-sm ring-1 ring-line" transition={{ type: "spring", bounce: 0.15, duration: 0.35 }} />}
          <span className="relative">{text}</span>
        </button>
      ))}
    </div>
  );
}

/** Abas de página. No celular rolam para o lado. */
export function Tabs({ items }: { items: { to: string; label: string; end?: boolean }[] }) {
  const nav = useRef<HTMLElement>(null);
  const id = useId();
  const { pathname } = useLocation();
  useEffect(() => {
    const active = nav.current?.querySelector<HTMLElement>("[aria-current=page]");
    if (nav.current && active) nav.current.scrollLeft = active.offsetLeft - nav.current.offsetLeft - 24;
  }, [pathname]);
  return (
    <nav ref={nav} className="flex gap-1 overflow-x-auto border-b border-line text-sm [scrollbar-width:none]">
      {items.map((t) => (
        <NavLink key={t.label} to={t.to} end={t.end} className={({ isActive }) => cx("relative shrink-0 px-3 pt-1 pb-3 font-medium transition-colors", isActive ? "text-fg" : "text-fg2 hover:text-fg")}>
          {({ isActive }) => (
            <>
              {t.label}
              {isActive && <motion.span layoutId={id} className="absolute inset-x-3 bottom-0 h-0.5 rounded-full bg-primary" transition={{ type: "spring", bounce: 0.1, duration: 0.4 }} />}
            </>
          )}
        </NavLink>
      ))}
    </nav>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <div className={cx("dot-live rounded-inner bg-raised", className)} />;
}
