import type { Detection, DriverKind, Preset } from "./api";

export interface Defaults {
  framework: string;
  driver: DriverKind;
  install_cmd: string;
  build_cmd: string;
  output_dir: string;
  start_cmd: string;
  container_port: number | null;
  note: string | null;
}

/**
 * Comandos sugeridos para um preset. Se for o mesmo framework que o servidor detectou,
 * usa a detecção (gerenciador de pacotes, arquivo de entrada e nome do binário certos).
 */
export function defaultsFor(preset: Preset, detection: Detection | null): Defaults {
  if (detection && detection.framework === preset.id) {
    return {
      framework: preset.id,
      driver: detection.driver,
      install_cmd: detection.install_cmd ?? "",
      build_cmd: detection.build_cmd ?? "",
      output_dir: detection.output_dir,
      start_cmd: detection.start_cmd ?? "",
      container_port: detection.container_port,
      note: detection.note,
    };
  }
  const pm = detection?.package_manager ?? "npm";
  const fill = (s: string | null) =>
    (s ?? "")
      .replaceAll("{pm}", pm)
      .replaceAll("{module}", "main")
      .replaceAll("{entry}", "main.py")
      .replaceAll("{bin}", "app")
      .replaceAll("{run_bin}", "./app")
      .replaceAll("{run_cargo_bin}", "./target/release/app")
      .replaceAll("{php_root}", ".")
      .replaceAll("{name}", "app");
  return {
    framework: preset.id,
    driver: preset.driver,
    install_cmd: fill(preset.install),
    build_cmd: fill(preset.build),
    output_dir: fill(preset.output),
    start_cmd: fill(preset.start),
    container_port: preset.container_port,
    note: preset.note,
  };
}

export const driverLabel: Record<DriverKind, string> = {
  static: "Site estático",
  container: "Container",
  native: "Processo no servidor",
};

/** Presets agrupados por linguagem, na ordem do catálogo. */
export function groupByLanguage(presets: Preset[]): [string, Preset[]][] {
  const groups = new Map<string, Preset[]>();
  for (const p of presets) {
    const k = p.language === "TypeScript" ? "JavaScript" : p.language;
    groups.set(k, [...(groups.get(k) ?? []), p]);
  }
  return [...groups.entries()];
}
