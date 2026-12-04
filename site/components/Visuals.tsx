import type { CSSProperties } from "react";
import styles from "./Visuals.module.css";

// Small drawings of jaal's parts, in the Lokha design's tokens. Pictures, not controls.

type Row = { letter: string; color: string; title: string; on?: boolean };

const SPACES: Array<{ name: string; hue: number; rows: Row[] }> = [
  {
    name: "Work",
    hue: 250,
    rows: [
      { letter: "L", color: "oklch(0.55 0.16 275)", title: "Sprint board", on: true },
      { letter: "G", color: "oklch(0.3 0.01 270)", title: "Pull requests" },
      { letter: "C", color: "oklch(0.6 0.15 250)", title: "Calendar" },
    ],
  },
  {
    name: "Home",
    hue: 150,
    rows: [
      { letter: "R", color: "oklch(0.6 0.15 150)", title: "Dal makhani recipe", on: true },
      { letter: "B", color: "oklch(0.6 0.15 200)", title: "Electricity bill" },
      { letter: "Y", color: "oklch(0.6 0.2 27)", title: "Kolam for beginners" },
    ],
  },
  {
    name: "Trip",
    hue: 60,
    rows: [
      { letter: "T", color: "oklch(0.62 0.13 200)", title: "Trains to Madurai", on: true },
      { letter: "H", color: "oklch(0.6 0.16 330)", title: "Homestays near the temple" },
      { letter: "M", color: "oklch(0.66 0.16 45)", title: "Map: Meenakshi Amman" },
    ],
  },
];

function Letter({ letter, color }: { letter: string; color: string }) {
  return (
    <span className={styles.letter} style={{ background: color }}>
      {letter}
    </span>
  );
}

export function SpacesPicture() {
  return (
    <div
      className={styles.spaces}
      role="img"
      aria-label="Three spaces side by side, Work in blue, Home in green and Trip in amber, each with its own tabs."
    >
      {SPACES.map((space, index) => (
        <div
          key={space.name}
          className={styles.spaceCard}
          style={{ "--h": space.hue, "--i": index } as CSSProperties}
          aria-hidden="true"
        >
          <div className={styles.spaceName}>
            <svg viewBox="0 0 20 20" className={styles.planet}>
              <circle cx="10" cy="10" r="6" fill={`oklch(0.68 0.14 ${space.hue})`} />
              <path d="M4.8 8.2c2.8 1.3 7 1.3 10.2-.2" fill="none" stroke={`oklch(0.86 0.09 ${space.hue})`} strokeWidth="1.3" strokeLinecap="round" />
            </svg>
            {space.name}
          </div>
          {space.rows.map((row) => (
            <div key={row.title} className={row.on ? `${styles.row} ${styles.on}` : styles.row}>
              <Letter letter={row.letter} color={row.color} />
              <span className={styles.text}>{row.title}</span>
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

const LATER: Array<[string, string]> = [
  ["In 1 hour", "2:40 PM"],
  ["This evening", "6:00 PM"],
  ["Tomorrow", "9:00 AM"],
  ["This weekend", "Sat 9:00 AM"],
  ["Next week", "Mon 9:00 AM"],
];

export function LibraryPicture() {
  return (
    <div
      className={styles.library}
      role="img"
      aria-label="The Library. Closed tabs are grouped into tasks, such as planning a trip to Madurai, each with the page you stopped on. A menu offers to bring a tab back this evening, tomorrow or next week."
    >
      <div className={styles.journal} aria-hidden="true">
        <div className={styles.journalHead}>
          <b>Journal</b>
          <span>Later</span>
          <span>Saved</span>
          <span>Downloads</span>
        </div>
        <p className={styles.day}>Yesterday</p>
        <div className={styles.task}>
          <div className={styles.taskTitle}>
            <b>Trains from Chennai to Madurai</b>
            <span>6 pages</span>
          </div>
          <div className={styles.stack}>
            <Letter letter="T" color="oklch(0.62 0.13 200)" />
            <Letter letter="I" color="oklch(0.55 0.16 275)" />
            <Letter letter="H" color="oklch(0.6 0.16 330)" />
            <Letter letter="M" color="oklch(0.66 0.16 45)" />
          </div>
          <p className={styles.stopped}>You stopped here: Pandian Express, seat availability</p>
        </div>
        <div className={styles.task}>
          <div className={styles.taskTitle}>
            <b>best rice flour for kolam</b>
            <span>3 pages</span>
          </div>
          <div className={styles.stack}>
            <Letter letter="G" color="oklch(0.55 0.15 250)" />
            <Letter letter="Y" color="oklch(0.6 0.2 27)" />
            <Letter letter="R" color="oklch(0.6 0.15 150)" />
          </div>
          <p className={styles.stopped}>You stopped here: Kolam for beginners, part 2</p>
        </div>
      </div>

      <div className={styles.menu} aria-hidden="true">
        <p className={styles.menuHead}>Bring it back</p>
        {LATER.map(([when, time], index) => (
          <div key={when} className={index === 1 ? `${styles.menuRow} ${styles.menuOn}` : styles.menuRow}>
            <span>{when}</span>
            <span className={styles.time}>{time}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
