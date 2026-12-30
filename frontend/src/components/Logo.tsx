import { cx } from "./ui";

/** A marca: uma âncora. O mesmo desenho do favicon e do README. */
export function Logo({ size = 28, className }: { size?: number; className?: string }) {
  return <img src="/favicon.svg" width={size} height={size} alt="" className={cx("shrink-0 select-none", className)} draggable={false} />;
}
