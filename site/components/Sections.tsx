import { DitherSky } from "./DitherSky";
import { LibraryPicture, SpacesPicture } from "./Visuals";
import { WaitlistForm } from "./WaitlistForm";
import { Wordmark } from "./Wordmark";
import { DAWN } from "@/lib/sky";
import styles from "./Sections.module.css";

export function Spaces() {
  return (
    <section className={styles.feature} aria-labelledby="spaces-title">
      <div className={styles.words}>
        <p className={styles.kicker}>Spaces</p>
        <h2 id="spaces-title" className={styles.title}>
          A space for each part of your day.
        </h2>
        <p className={styles.body}>
          Work, home, a trip you&apos;re planning. Each space keeps its own tabs, pinned folders and colors. Swipe
          sideways on the sidebar to move between them.
        </p>
      </div>
      <SpacesPicture />
    </section>
  );
}

export function Library() {
  return (
    <section className={`${styles.feature} ${styles.flip}`} aria-labelledby="library-title">
      <div className={styles.words}>
        <p className={styles.kicker}>The Library</p>
        <h2 id="library-title" className={styles.title}>
          Old tabs tidy themselves away.
        </h2>
        <p className={styles.body}>
          A tab you haven&apos;t looked at for 12 hours moves to the Library, grouped with the pages you opened
          around it. Snooze one for this evening or next week, and it comes back on its own.
        </p>
      </div>
      <LibraryPicture />
    </section>
  );
}

const NUMBERS: Array<{ value: string; label: string }> = [
  { value: "284 MB", label: "of memory with one page open, on Windows" },
  { value: "299 of 300", label: "frames on time while the sidebar scrolls through 5,000 tabs" },
  { value: "22% less", label: "memory than Helium, another Chromium browser, in our Mac test" },
];

export function Engine() {
  return (
    <section className={styles.engine} aria-labelledby="engine-title">
      <div className={styles.engineWords}>
        <p className={styles.kicker}>Chrome underneath</p>
        <h2 id="engine-title" className={styles.title}>
          Your extensions work. The browser stays light.
        </h2>
        <p className={styles.body}>
          jaal runs on Chromium, the code inside Chrome, so sites behave as they do in Chrome and extensions install
          from the Chrome Web Store. The sidebar is drawn natively in Rust instead of as another web page.
        </p>
      </div>
      <dl className={styles.numbers}>
        {NUMBERS.map((number) => (
          <div key={number.value} className={styles.number}>
            <dt className={styles.value}>{number.value}</dt>
            <dd className={styles.label}>{number.label}</dd>
          </div>
        ))}
      </dl>
      <p className={styles.footnote}>
        Medians of 5 runs, measured in November 2026 on development builds. Against Helium: 524 MB and 674 MB on a
        Mac. jaal isn&apos;t finished, so these will change.
      </p>
    </section>
  );
}

const QUESTIONS: Array<[string, string]> = [
  [
    "When can I try it?",
    "Windows comes first, then Mac. When a build is ready for your computer, we'll send you one email.",
  ],
  [
    "Will my Chrome extensions work?",
    "Yes. jaal runs Chromium and installs extensions from the Chrome Web Store, the same way Chrome does.",
  ],
  [
    "Can I bring my bookmarks from Arc or Chrome?",
    "Importing from Chrome and Arc is part of the first release.",
  ],
  [
    "Does it have AI?",
    "Only if you turn it on. You'll be able to connect Codex or Claude, and everything else works without them.",
  ],
  [
    "What does the name mean?",
    "Jaal means net in Hindi. The icon is a kolam, a pattern drawn around a grid of dots with one unbroken line.",
  ],
];

export function Questions() {
  return (
    <section className={styles.questions} aria-labelledby="questions-title">
      <h2 id="questions-title" className={styles.title}>
        Questions
      </h2>
      <div className={styles.list}>
        {QUESTIONS.map(([question, answer]) => (
          <details key={question} className={styles.item}>
            <summary className={styles.question}>{question}</summary>
            <p className={styles.answer}>{answer}</p>
          </details>
        ))}
      </div>
    </section>
  );
}

export function Closing() {
  return (
    <section id="join" className={styles.closing} aria-labelledby="join-title">
      <DitherSky sky={DAWN} />
      <div className={styles.closingInner}>
        <h2 id="join-title" className={styles.closingTitle}>
          Be one of the first to try jaal.
        </h2>
        <WaitlistForm tone="onNight" align="center" />
      </div>
      <footer className={styles.footer}>
        <Wordmark line="#ff8a5c" dots="#2a1d16" />
        <span>A browser for Windows and Mac.</span>
      </footer>
    </section>
  );
}
