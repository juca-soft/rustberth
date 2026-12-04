import { ArrowDown } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { logStream } from "../lib/api";
import { cx } from "./ui";

/** Log ao vivo via SSE, com rolagem que acompanha o fim até a pessoa rolar para cima. */
export function LogView({ path, height = "h-[480px]", empty = "Aguardando logs", onEnd }: { path: string; height?: string; empty?: string; onEnd?: () => void }) {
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
    return logStream(
      path,
      (l) => {
        // remove cores ANSI que ferramentas como Vite e npm escrevem
        buffer.push(l.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, ""));
        if (!frame) frame = requestAnimationFrame(flush);
      },
      () => endRef.current?.(),
    );
  }, [path]);

  useEffect(() => {
    if (follow) box.current?.scrollTo({ top: box.current.scrollHeight });
  }, [lines, follow]);

  return (
    <div className="relative">
      <div
        ref={box}
        onScroll={(e) => {
          const el = e.currentTarget;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
        className={cx("scroll-thin overflow-auto rounded-xl border border-line bg-surface py-3 font-mono text-[12.5px] leading-5", height)}
      >
        {lines.length === 0 ? (
          <p className="px-4 text-fg3">{empty}</p>
        ) : (
          <table className="w-full border-collapse">
            <tbody>
              {lines.map((l, i) => {
                const m = /^\[(\d{2}:\d{2}:\d{2})\] (.*)$/.exec(l);
                const time = m?.[1];
                const text = m ? m[2] : l;
                const err = text.startsWith("✗") || /\berror\b|ERR!/i.test(text);
                const step = text.startsWith("▸");
                return (
                  <tr key={i} className="align-top hover:bg-raised/50">
                    <td className="w-12 pr-3 pl-4 text-right text-fg3 tabular-nums select-none">{i + 1}</td>
                    {time !== undefined && <td className="w-20 pr-4 text-fg3 tabular-nums select-none">{time}</td>}
                    <td className={cx("pr-4 break-all whitespace-pre-wrap", err ? "text-err" : step ? "text-fg" : "text-fg2")}>{text}</td>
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
          className="absolute right-4 bottom-4 inline-flex h-8 items-center gap-2 rounded-md border border-line bg-raised px-3 text-[13px] text-fg hover:bg-hover"
        >
          <ArrowDown size={14} strokeWidth={1.5} />
          Ir para o fim
        </button>
      )}
    </div>
  );
}
