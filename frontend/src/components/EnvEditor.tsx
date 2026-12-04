import { Minus, Plus } from "lucide-react";
import type { EnvVar } from "../lib/api";
import { Button, cx, Input } from "./ui";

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
    out.push({ key: m[1], value, scope: "both" });
  }
  return out;
}

function merge(base: EnvVar[], incoming: EnvVar[]): EnvVar[] {
  const map = new Map(base.filter((v) => v.key).map((v) => [v.key, v]));
  for (const v of incoming) map.set(v.key, { ...v, scope: map.get(v.key)?.scope ?? v.scope });
  return [...map.values()];
}

export function EnvEditor({ value, onChange }: { value: EnvVar[]; onChange: (v: EnvVar[]) => void }) {
  const rows = value.length ? value : [{ key: "", value: "", scope: "both" as const }];
  const update = (i: number, patch: Partial<EnvVar>) => onChange(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));

  return (
    <div className="space-y-3">
      <div className="grid grid-cols-[1fr_1.4fr_9rem_2.25rem] gap-2 text-[13px] text-fg2 max-sm:hidden">
        <span>Chave</span>
        <span>Valor</span>
        <span>Usar em</span>
      </div>
      {rows.map((r, i) => (
        <div key={i} className="grid grid-cols-[1fr_1.4fr_9rem_2.25rem] gap-2 max-sm:grid-cols-[1fr_2.25rem]">
          <Input
            mono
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
          <Input mono placeholder="valor" type="password" autoComplete="off" value={r.value} onChange={(e) => update(i, { value: e.target.value })} className="max-sm:col-start-1" />
          <select
            value={r.scope}
            onChange={(e) => update(i, { scope: e.target.value as EnvVar["scope"] })}
            className="h-9 rounded-md border border-line bg-surface px-2 text-[13px] text-fg max-sm:col-start-1"
          >
            <option value="both">Build e execução</option>
            <option value="build">Só build</option>
            <option value="runtime">Só execução</option>
          </select>
          <button
            type="button"
            aria-label="Remover variável"
            onClick={() => onChange(rows.filter((_, j) => j !== i))}
            className={cx("flex h-9 items-center justify-center rounded-md border border-line text-fg3 hover:bg-raised hover:text-fg max-sm:row-start-1 max-sm:col-start-2")}
          >
            <Minus size={16} strokeWidth={1.5} />
          </button>
        </div>
      ))}
      <div className="flex items-center justify-between gap-4">
        <Button type="button" size="sm" icon={<Plus size={16} strokeWidth={1.5} />} onClick={() => onChange([...rows, { key: "", value: "", scope: "both" }])}>
          Adicionar
        </Button>
        <span className="text-xs text-fg3">Dica: cole um .env inteiro no campo de chave</span>
      </div>
    </div>
  );
}
