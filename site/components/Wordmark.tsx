import { KOLAM_DOTS, KOLAM_LINE } from "./kolam-path";
import styles from "./Wordmark.module.css";

/** The kolam and the name. The line and dots take `line` and `dots`; the name takes the text color. */
export function Wordmark({ line, dots }: { line: string; dots: string }) {
  return (
    <span className={styles.wordmark}>
      <svg className={styles.mark} viewBox="10 10 80 80" aria-hidden="true">
        <path d={KOLAM_LINE} fill="none" stroke={line} strokeWidth="6.4" strokeLinejoin="round" />
        {KOLAM_DOTS.map(([x, y]) => (
          <circle key={`${x}-${y}`} cx={x} cy={y} r="4.6" fill={dots} />
        ))}
      </svg>
      jaal
    </span>
  );
}
