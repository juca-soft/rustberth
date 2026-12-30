import { ArrowDown } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { logStream } from "../lib/api";
import { cx } from "./ui";

/** Remove as cores que ferramentas como Vite e npm escrevem. */
export const stripAnsi = (l: string) => l.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "");

/** Log ao vivo via SSE, com rolagem que acompanha o fim até a pessoa rolar para cima. */
export function LogView({ path, height = "h-[480px]", empty = "Aguardando logs", filter = "", onEnd }: { path: string; height?: string; empty?: string; filter?: string; onEnd?: () => void }) {
  const [lines, setLines] = useState<string[]>([]);
  const [follow, setFollow] = useState(true);
  const box = useRef<HTMLDivElement>(null);
  const endRef = useRef(onEnd);
  endRef.current = onEnd;

  useEffect(() => {
    setLines([]);
    let buffer: string[] = [];
    let frame = 0;
    const flush = () => {
      frame = 0;
      const chunk = buffer;
      buffer = [];
      setLines((s) => [...s, ...chunk].slice(-5000));
    };
    const close = logStream(path, {
      // reconectou: o servidor manda tudo de novo
      open: () => {
        buffer = [];
        setLines([]);
      },
      line: (l) => {
        buffer.push(stripAnsi(l));
        if (!frame) frame = requestAnimationFrame(flush);
      },
      end: () => endRef.current?.(),
    });
    return () => {
      close();
      cancelAnimationFrame(frame);
    };
  }, [path]);

  useEffect(() => {
    if (follow) box.current?.scrollTo({ top: box.current.scrollHeight });
  }, [lines, follow]);

  const needle = filter.trim().toLowerCase();
  const shown = lines.map((text, i) => ({ text, n: i + 1 })).filter((l) => !needle || l.text.toLowerCase().includes(needle));

  return (
    <div className="relative">
      <div
        ref={box}
        onScroll={(e) => {
          const el = e.currentTarget;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
        className={cx("scroll-thin overflow-auto rounded-box border border-line bg-side py-3 font-mono text-[12.5px] leading-5", height)}
      >
        {shown.length === 0 ? (
          <p className="px-4 text-fg3">{lines.length ? `Nenhuma linha com "${filter.trim()}"` : empty}</p>
        ) : (
          <table className="w-full border-collapse">
            <tbody>
              {shown.map(({ text: l, n }) => {
                const m = /^\[(\d{2}:\d{2}:\d{2})\] (.*)$/.exec(l);
                const time = m?.[1];
                const text = m ? m[2] : l;
                const err = text.startsWith("✗") || /\berror\b|ERR!/i.test(text);
                const step = text.startsWith("▸");
                return (
                  <tr key={n} className="align-top hover:bg-raised/50">
                    <td className="w-12 pr-3 pl-4 text-right text-fg3 tabular-nums select-none max-sm:hidden">{n}</td>
                    {time !== undefined && <td className="w-20 pr-4 text-fg3 max-sm:pl-4 tabular-nums select-none">{time}</td>}
                    <td className={cx("pr-4 break-all whitespace-pre-wrap", time === undefined && "max-sm:pl-4", err ? "text-err" : step ? "text-fg" : "text-fg2")}>{text}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </div>
      {!follow && (
        <button
          onClick={() => setFollow(true)}
          className="absolute right-4 bottom-4 inline-flex h-8 items-center gap-2 rounded-full border border-line bg-surface px-3.5 text-[13px] font-medium text-fg shadow-sm hover:bg-raised"
        >
          <ArrowDown size={14} strokeWidth={1.5} />
          Ir para o fim
        </button>
      )}
    </div>
  );
}
