"use client";

import { useActionState, useId, useState, useTransition } from "react";
import { choosePlatform, join, type JoinState } from "@/app/actions";
import type { Platform } from "@/lib/waitlist";
import styles from "./WaitlistForm.module.css";

const HINT = "One email when the first build is ready. Nothing else.";

function PlatformQuestion({ email }: { email: string }) {
  const [chosen, setChosen] = useState<Platform | null>(null);
  const [, startSaving] = useTransition();

  const choose = (platform: Platform) => {
    // Show the choice at once; the save follows.
    setChosen(platform);
    startSaving(async () => {
      await choosePlatform(email, platform);
    });
  };

  return (
    <div className={styles.question}>
      <span id="platform-question">Which computer will you use it on?</span>
      <span className={styles.choices} role="group" aria-labelledby="platform-question">
        <button type="button" className={styles.choice} aria-pressed={chosen === "windows"} onClick={() => choose("windows")}>
          Windows
        </button>
        <button type="button" className={styles.choice} aria-pressed={chosen === "mac"} onClick={() => choose("mac")}>
          Mac
        </button>
      </span>
    </div>
  );
}

export function WaitlistForm({ tone, align = "start" }: { tone: "onSky" | "onNight"; align?: "start" | "center" }) {
  const [state, submit, pending] = useActionState<JoinState, FormData>(join, { status: "idle" });
  const inputId = useId();
  const noteId = useId();

  if (state.status === "joined" || state.status === "already") {
    return (
      <div className={styles.form} data-tone={tone} data-align={align}>
        <div className={styles.done} role="status">
          <p className={styles.doneLine}>
            <strong>{state.status === "joined" ? "You're on the list." : "You were already on the list."}</strong>{" "}
            {state.email ? `We'll email ${state.email} when the first build is ready.` : "We'll email you when the first build is ready."}
          </p>
          {state.email ? <PlatformQuestion email={state.email} /> : null}
        </div>
      </div>
    );
  }

  const error = state.status === "error" ? state.message : null;

  return (
    <form
      action={submit}
      className={styles.form}
      data-tone={tone}
      data-align={align}
      // The server answers with the message; the browser's own bubble would cover the field.
      noValidate
      onSubmit={(event) => {
        if (pending) event.preventDefault();
      }}
    >
      <div className={styles.field} data-invalid={error ? "true" : undefined}>
        <label className={styles.label} htmlFor={inputId}>
          Email address
        </label>
        <input
          id={inputId}
          className={styles.input}
          name="email"
          type="email"
          inputMode="email"
          autoComplete="email"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="send"
          placeholder="you@example.com"
          defaultValue={state.status === "error" ? state.typed : ""}
          aria-invalid={error ? true : undefined}
          aria-describedby={noteId}
        />
        {/* Hidden from people; see the "company" check in app/actions.ts. */}
        <input className={styles.trap} name="company" type="text" tabIndex={-1} autoComplete="off" aria-hidden="true" />
        <button className={styles.button} type="submit" aria-disabled={pending || undefined}>
          {pending ? "Joining…" : "Join the waitlist"}
        </button>
      </div>
      <p id={noteId} className={styles.note} data-error={error ? "true" : undefined} role={error ? "alert" : undefined}>
        {error ?? HINT}
      </p>
    </form>
  );
}
