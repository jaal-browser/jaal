import { BrowserWindow } from "./BrowserWindow";
import { DitherSky } from "./DitherSky";
import { ScaledWindow } from "./ScaledWindow";
import { WaitlistForm } from "./WaitlistForm";
import { Wordmark } from "./Wordmark";
import { DAY } from "@/lib/sky";
import styles from "./Hero.module.css";

export function Hero() {
  return (
    <header className={styles.hero}>
      <DitherSky sky={DAY} />
      <nav className={styles.nav}>
        <Wordmark line="#ffffff" dots="#ffd9c2" />
        <a className={styles.navLink} href="#join">
          Join the waitlist
        </a>
      </nav>
      <div className={styles.center}>
        <h1 className={styles.headline}>Tabs in a sidebar. Chrome underneath.</h1>
        <p className={styles.lede}>
          jaal is a browser for Windows and Mac. Your tabs sit in a sidebar, sorted into spaces, and every Chrome
          extension works.
        </p>
        <WaitlistForm tone="onSky" align="center" />
      </div>
      <div className={styles.stage}>
        <ScaledWindow minScale={0.62}>
          <BrowserWindow chrome="light" hue={250} />
        </ScaledWindow>
      </div>
    </header>
  );
}
