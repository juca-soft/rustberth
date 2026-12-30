import { Eye, EyeOff, Minus, Plus } from "lucide-react";
import { useState } from "react";
import type { EnvVar } from "../lib/api";
import { Button, Input } from "./ui";

/** Lê um .env colado ("CHAVE=valor" por linha, ignora comentários e aspas). */
export function parseDotenv(text: string): EnvVar[] {
  const out: EnvVar[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const m = /^(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*)$/.exec(line);
    if (!m) continue;
    let value = m[2].trim();
    if ((value.startsWith('"') && value.endsWith('"')) || (value.startsWith("'") && value.endsWith("'"))) value = value.slice(1, -1);
    out.push({ key: m[1], value, scope: "both", target: "all" });
  }
  return out;
}

/** As coladas substituem as de mesmo nome, mantendo onde cada uma vale. */
function merge(base: EnvVar[], incoming: EnvVar[]): EnvVar[] {
  const out = base.filter((v) => v.key);
  for (const v of incoming) {
    const same = out.findIndex((o) => o.key === v.key);
    if (same >= 0) out[same] = { ...out[same], value: v.value };
    else out.push(v);
  }
  return out;
}

const EMPTY: EnvVar = { key: "", value: "", scope: "both", target: "all" };
/** `environments` mostra em que ambiente cada variável vale. */
export function EnvEditor({ value, onChange, environments }: { value: EnvVar[]; onChange: (v: EnvVar[]) => void; environments?: boolean }) {
  const [show, setShow] = useState(false);
  const rows = value.length ? value : [EMPTY];
  const update = (i: number, patch: Partial<EnvVar>) => onChange(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  // no espaço estreito, chave e valor ficam em cima e as opções embaixo
  const select = "h-9 min-w-0 rounded-md border border-line bg-surface px-2 text-[13px] text-fg @2xl:w-40 @2xl:shrink-0";

  return (
    <div className="@container space-y-3">
      {rows.map((r, i) => (
        <div key={i} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_2.25rem] gap-2 border-b border-line pb-3 @2xl:flex @2xl:border-0 @2xl:pb-0">
          <Input
            mono
            aria-label="Chave"
            placeholder="EXEMPLO_NOME"
            value={r.key}
            onChange={(e) => update(i, { key: e.target.value.replace(/\s/g, "_").toUpperCase() })}
            onPaste={(e) => {
              const text = e.clipboardData.getData("text");
              if (text.includes("=")) {
                const parsed = parseDotenv(text);
                if (parsed.length) {
                  e.preventDefault();
                  onChange(merge(rows, parsed));
                }
              }
            }}
          />
          <Input mono aria-label={`Valor de ${r.key || "nova variável"}`} placeholder="valor" type={show ? "text" : "password"} autoComplete="off" value={r.value} onChange={(e) => update(i, { value: e.target.value })} />
          <select aria-label="Usar em" value={r.scope} onChange={(e) => update(i, { scope: e.target.value as EnvVar["scope"] })} className={select}>
            <option value="both">Build e execução</option>
            <option value="build">Só build</option>
            <option value="runtime">Só execução</option>
          </select>
          {environments && (
            <select aria-label="Ambiente" value={r.target} onChange={(e) => update(i, { target: e.target.value as EnvVar["target"] })} className={select}>
              <option value="all">Todos os ambientes</option>
              <option value="production">Só produção</option>
              <option value="preview">Só preview</option>
            </select>
          )}
          <button
            type="button"
            aria-label="Remover variável"
            onClick={() => onChange(rows.filter((_, j) => j !== i))}
            className="col-start-3 row-start-1 flex h-9 w-9 shrink-0 items-center justify-center rounded-md border border-line text-fg3 hover:bg-raised hover:text-fg"
          >
            <Minus size={16} strokeWidth={1.5} />
          </button>
        </div>
      ))}
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Button type="button" size="sm" icon={<Plus size={16} strokeWidth={1.5} />} onClick={() => onChange([...rows, EMPTY])}>
          Adicionar
        </Button>
        <Button type="button" size="sm" variant="ghost" icon={show ? <EyeOff size={16} strokeWidth={1.5} /> : <Eye size={16} strokeWidth={1.5} />} onClick={() => setShow(!show)}>
          {show ? "Esconder valores" : "Mostrar valores"}
        </Button>
        <span className="text-xs text-fg3">Dica: cole um .env inteiro no campo de chave</span>
      </div>
    </div>
  );
}
