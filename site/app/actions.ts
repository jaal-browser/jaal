"use server";

import { isPlatform, joinWaitlist, normalizeEmail, setPlatform } from "@/lib/waitlist";

export type JoinState =
  | { status: "idle" }
  // The typed text comes back so the field keeps it: React clears a form after its action runs.
  | { status: "error"; typed: string; message: string }
  | { status: "joined" | "already"; email: string };

export async function join(_previous: JoinState, form: FormData): Promise<JoinState> {
  const typed = String(form.get("email") ?? "");

  // People never see the "company" field. A bot that fills it gets a thank-you and nothing saved.
  if (String(form.get("company") ?? "") !== "") {
    return { status: "joined", email: typed.trim() };
  }

  const email = normalizeEmail(typed);
  if (email === null) {
    return {
      status: "error",
      typed,
      message:
        typed.trim() === ""
          ? "Enter your email address to join."
          : "That doesn't look like an email address. Check it and try again.",
    };
  }

  try {
    return { status: await joinWaitlist(email), email };
  } catch (error) {
    console.error("waitlist: could not save a signup", error);
    return { status: "error", typed, message: "We couldn't save that just now. Try again in a minute." };
  }
}

export async function choosePlatform(email: string, platform: string): Promise<boolean> {
  const normalized = normalizeEmail(email);
  if (normalized === null || !isPlatform(platform)) return false;
  try {
    return await setPlatform(normalized, platform);
  } catch (error) {
    console.error("waitlist: could not save a platform", error);
    return false;
  }
}
