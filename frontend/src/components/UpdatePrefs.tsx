import { api, type ServerSettings } from "../lib/api";
import { useApi } from "../lib/hooks";
import { Select, SwitchRow } from "./ui";

/** Quando procurar e instalar versões novas do RustBerth. */
export function UpdatePrefs({ value: s, onChange, disabled }: { value: ServerSettings; onChange: (p: Partial<ServerSettings>) => void; disabled?: boolean }) {
  const status = useApi(api.update, []).data;
  return (
    <div className="divide-y divide-line">
      <SwitchRow title="Avisar quando houver versão nova" checked={s.update_check} disabled={disabled} onChange={(v) => onChange({ update_check: v, ...(v ? {} : { auto_update: false }) })}>
        Consulta as versões publicadas no GitHub a cada 6 horas
      </SwitchRow>
      <SwitchRow title="Instalar sozinho" checked={s.auto_update} disabled={disabled} onChange={(v) => onChange({ auto_update: v, ...(v ? { update_check: true } : {}) })}>
        {status?.can_roll_back === false ? "O banco é copiado antes. Se a versão nova não responder, a volta é manual" : "Se a versão nova não responder, a anterior volta sozinha"}
      </SwitchRow>
      {s.auto_update && (
        <div className="flex items-center justify-between gap-6 pt-3.5">
          <p className="text-sm">
            Horário <span className="text-fg3">(do servidor)</span>
          </p>
          <Select label="Horário" className="w-28" value={String(s.auto_update_hour)} onChange={(v) => onChange({ auto_update_hour: Number(v) })}>
            {Array.from({ length: 24 }, (_, h) => (
              <option key={h} value={h}>
                {String(h).padStart(2, "0")}:00
              </option>
            ))}
          </Select>
        </div>
      )}
    </div>
  );
}
