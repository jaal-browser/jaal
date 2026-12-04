import type { CSSProperties, ReactNode } from "react";
import { KOLAM_DOTS, KOLAM_LINE } from "./kolam-path";
import styles from "./BrowserWindow.module.css";

// A drawing of the jaal window, built from docs/design/lokha.html: the same sizes, tokens and
// parts. It is a picture, so nothing in it takes focus or clicks.
// TODO(real screenshots): swap for captures of the real window once the Lokha look ships on both
// platforms.

type Props = {
  chrome: "light" | "dark";
  /** The space's hue, which tints the chrome. */
  hue: number;
  className?: string;
};

function Icon({ children, small }: { children: ReactNode; small?: boolean }) {
  return (
    <svg className={small ? styles.iconSmall : styles.icon} viewBox="0 0 16 16">
      {children}
    </svg>
  );
}

// Site icons are letter tiles, as in the app until it loads real favicons.
function Letter({ letter, color }: { letter: string; color: string }) {
  return (
    <span className={styles.letter} style={{ background: color }}>
      {letter}
    </span>
  );
}

function Folder({ color, open }: { color: string; open?: boolean }) {
  return (
    <svg className={styles.icon} viewBox="0 0 16 16" style={{ color }}>
      {open ? (
        <path
          className={styles.solid}
          d="M1.5 4.2c0-.8.6-1.4 1.4-1.4h2.6c.4 0 .8.2 1 .5l.7.9h5c.8 0 1.4.6 1.4 1.4v.6H4.4c-.7 0-1.3.4-1.5 1.1L1.5 11.5V4.2Zm1.3 8.9 1.5-4.6c.1-.3.4-.5.7-.5h9.2c.5 0 .9.5.7 1l-1.2 3.6c-.2.6-.7 1-1.3 1H3.5c-.5 0-.8-.3-.7-.5Z"
        />
      ) : (
        <path
          className={styles.solid}
          d="M1.5 4.2c0-.8.6-1.4 1.4-1.4h2.6c.4 0 .8.2 1 .5l.7.9h5.9c.8 0 1.4.6 1.4 1.4v6.2c0 .8-.6 1.4-1.4 1.4H2.9c-.8 0-1.4-.6-1.4-1.4V4.2Z"
        />
      )}
    </svg>
  );
}

function Planet({ hue, ringed }: { hue: number; ringed?: boolean }) {
  return (
    <svg className={styles.planet} viewBox="0 0 20 20">
      <circle cx="10" cy="10" r="5.5" fill={`oklch(0.7 0.14 ${hue})`} />
      <path d="M5.2 8.4c2.6 1.2 6.4 1.2 9.4-.2" fill="none" stroke={`oklch(0.86 0.09 ${hue})`} strokeWidth="1.3" strokeLinecap="round" />
      {ringed ? (
        <ellipse cx="10" cy="10" rx="8.6" ry="2.6" fill="none" stroke={`oklch(0.8 0.1 ${hue})`} strokeWidth="1.1" transform="rotate(-18 10 10)" />
      ) : null}
    </svg>
  );
}

export function BrowserWindow({ chrome, hue, className }: Props) {
  return (
    <div
      className={`${styles.window} ${className ?? ""}`}
      data-chrome={chrome}
      style={{ "--h": hue } as CSSProperties}
      role="img"
      aria-label="The jaal window. A sidebar holds the address, six favorites, folders of pinned tabs and today's tabs. The page sits beside it as a card."
    >
      <div className={styles.side} aria-hidden="true">
        <div className={styles.top}>
          <span className={styles.lights}>
            <i />
            <i />
            <i />
          </span>
          <span className={styles.grow} />
          <span className={styles.iconButton}>
            <Icon>
              <rect x="2" y="3" width="12" height="10" rx="2.2" />
              <path d="M6 3v10" />
            </Icon>
          </span>
          <span className={styles.iconButton}>
            <Icon>
              <path d="M9.5 4 5.5 8l4 4" />
            </Icon>
          </span>
          <span className={`${styles.iconButton} ${styles.off}`}>
            <Icon>
              <path d="m6.5 4 4 4-4 4" />
            </Icon>
          </span>
          <span className={styles.iconButton}>
            <Icon>
              <path d="M12.6 8a4.6 4.6 0 1 1-1.4-3.3" />
              <path d="M12.8 2.6v2.6h-2.6" />
            </Icon>
          </span>
        </div>

        <div className={styles.url}>
          <span className={styles.text}>
            <b>fieldnotes.example</b>/kolam
          </span>
        </div>

        <div className={styles.favorites}>
          <span className={styles.tile}>
            <Letter letter="M" color="oklch(0.62 0.19 27)" />
          </span>
          <span className={styles.tile}>
            <Letter letter="C" color="oklch(0.6 0.15 250)" />
          </span>
          <span className={styles.tile}>
            <Letter letter="N" color="oklch(0.72 0.14 75)" />
          </span>
          <span className={styles.tile}>
            <Letter letter="G" color="oklch(0.3 0.01 270)" />
          </span>
          <span className={styles.tile}>
            <Letter letter="F" color="oklch(0.6 0.17 295)" />
          </span>
          <span className={styles.tile}>
            <Letter letter="S" color="oklch(0.66 0.15 155)" />
          </span>
        </div>

        <div className={styles.list}>
          <div className={`${styles.row} ${styles.folder}`}>
            <Folder color="var(--f-amber)" />
            <span className={styles.text}>Trip to Madurai</span>
            <span className={styles.count}>4</span>
          </div>
          <div className={`${styles.row} ${styles.folder}`}>
            <Folder color="var(--f-blue)" open />
            <span className={styles.text}>Work</span>
          </div>
          <div className={styles.kids}>
            <div className={styles.row}>
              <Letter letter="L" color="oklch(0.55 0.16 275)" />
              <span className={styles.text}>Sprint board</span>
            </div>
            <div className={styles.row}>
              <Letter letter="G" color="oklch(0.3 0.01 270)" />
              <span className={styles.text}>Pull requests</span>
            </div>
          </div>
          <div className={`${styles.row} ${styles.folder}`}>
            <Folder color="var(--f-green)" />
            <span className={styles.text}>Reading</span>
            <span className={styles.count}>12</span>
          </div>

          <div className={styles.divider}>
            <hr />
            <span>Clear</span>
          </div>

          <div className={`${styles.row} ${styles.quiet}`}>
            <Icon>
              <path d="M8 3.5v9M3.5 8h9" />
            </Icon>
            <span className={styles.text}>New Tab</span>
          </div>
          <div className={`${styles.row} ${styles.on}`}>
            <Letter letter="F" color="oklch(0.55 0.14 40)" />
            <span className={styles.text}>Kolam</span>
            <span className={styles.close}>
              <Icon small>
                <path d="m4.5 4.5 7 7M11.5 4.5l-7 7" />
              </Icon>
            </span>
          </div>
          <div className={styles.row}>
            <Letter letter="T" color="oklch(0.62 0.13 200)" />
            <span className={styles.text}>Trains from Chennai to Madurai</span>
          </div>
          <div className={styles.row}>
            <Letter letter="R" color="oklch(0.66 0.16 45)" />
            <span className={styles.text}>Rice flour, where to buy</span>
          </div>
        </div>

        <div className={styles.foot}>
          <span className={styles.iconButton}>
            <Icon>
              <path d="M3 3v10M6 3v10M9.2 3.6l3 9.2" />
            </Icon>
          </span>
          <span className={styles.grow} />
          <span className={styles.spaces}>
            <span className={`${styles.space} ${styles.on}`}>
              <Planet hue={hue} ringed />
            </span>
            <span className={styles.space}>
              <Planet hue={150} />
            </span>
            <span className={styles.space}>
              <Planet hue={75} />
            </span>
          </span>
          <span className={styles.grow} />
          <span className={styles.iconButton}>
            <Icon>
              <path d="M8 3.5v9M3.5 8h9" />
            </Icon>
          </span>
        </div>
      </div>

      <div className={styles.page} aria-hidden="true">
        <article className={styles.article}>
          <p className={styles.crumb}>Field notes / Patterns</p>
          <h3 className={styles.title}>Kolam</h3>
          <p className={styles.meta}>4 minute read</p>
          <div className={styles.columns}>
            <div>
              <p>
                A kolam is a pattern drawn on the ground at the entrance of a home, with rice flour, each
                morning before sunrise. It is made new every day: feet, rain and wind wear it away, and
                ants and birds eat the flour.
              </p>
              <p>
                Many kolams start from a grid of dots. In the kind shown here, one unbroken line loops
                around every dot and returns to where it began.
              </p>
            </div>
            <figure className={styles.figure}>
              <svg viewBox="8 8 84 84">
                <path d={KOLAM_LINE} fill="none" stroke="#c4502a" strokeWidth="3.4" strokeLinejoin="round" />
                {KOLAM_DOTS.map(([x, y]) => (
                  <circle key={`${x}-${y}`} cx={x} cy={y} r="2.8" fill="#2a1d16" />
                ))}
              </svg>
              <figcaption>A four-petal kolam: one line, four dots.</figcaption>
            </figure>
          </div>
        </article>
      </div>
    </div>
  );
}
