"use client";

import { useLayoutEffect, useRef, type ReactNode } from "react";
import styles from "./ScaledWindow.module.css";

const WIDTH = 1120;
const HEIGHT = 700;

/**
 * Shows the 1120 by 700 window at the width it is given. Below `minScale` the window stops
 * shrinking and is cropped from the right instead, so the sidebar stays readable on a phone.
 */
export function ScaledWindow({ children, minScale = 0.6 }: { children: ReactNode; minScale?: number }) {
  const frameRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const frame = frameRef.current;
    if (!frame) return;
    const fit = () => {
      const scale = Math.min(1, Math.max(minScale, frame.clientWidth / WIDTH));
      frame.style.setProperty("--scale", String(scale));
      frame.style.height = `${Math.round(HEIGHT * scale)}px`;
    };
    const resizes = new ResizeObserver(fit);
    resizes.observe(frame);
    fit();
    return () => resizes.disconnect();
  }, [minScale]);

  return (
    <div ref={frameRef} className={styles.frame}>
      <div className={styles.window}>{children}</div>
    </div>
  );
}
