// Each reason the platform gives when a sign-in opened nothing, in the person's words: what
// happened, what was left as it was, and what they can do now.

export type Reason = "sign-in" | "provider" | "not-admin" | "limited" | "act";

export interface Refusal {
  eyebrow: string;
  title: string;
  lead: string;
  next: string;
  nextDetail: string;
  /** Whether the person is still signed in, so the way on is back to the console, not to sign in. */
  retry: "sign-in" | "console";
}

const REFUSALS: Record<Reason, Refusal> = {
  "sign-in": {
    eyebrow: "Sign-in didn’t finish",
    title: "This sign-in can’t be completed",
    lead: "It expired, was already used, or was started somewhere else. Nothing was opened.",
    next: "Start again from this browser.",
    nextDetail: "A sign-in works once, for 10 minutes, in the browser that started it.",
    retry: "sign-in",
  },
  provider: {
    eyebrow: "Sign-in refused",
    title: "Your provider didn’t sign you in",
    lead: "It refused the sign-in, or answered in a way Xor can’t trust. Nothing was opened.",
    next: "Try again in a moment.",
    nextDetail: "If it keeps happening, ask whoever runs your sign-in provider.",
    retry: "sign-in",
  },
  "not-admin": {
    eyebrow: "Sign-in refused",
    title: "This account can’t open this console",
    lead: "Your provider vouched for you, but that account isn’t a project admin of this project. Nothing was opened.",
    next: "Need access? Ask one of the project’s admins to invite you.",
    nextDetail:
      "Only a project admin can name another. An invitation link works once, for one person.",
    retry: "sign-in",
  },
  limited: {
    eyebrow: "Sign-in paused",
    title: "Too many refused sign-ins",
    lead: "This account was refused too many times. Xor stops trying for a while to keep it safe.",
    next: "Try again in an hour.",
    nextDetail: "Nothing about the project changed in the meantime.",
    retry: "sign-in",
  },
  act: {
    eyebrow: "Not confirmed",
    title: "That sign-in didn’t confirm it was you",
    lead: "It came too late, from another account, or after your session ended. Nothing changed.",
    next: "Ask again from the console.",
    nextDetail:
      "Each approval, key and revocation asks you to sign in again, then to act within 5 minutes.",
    retry: "console",
  },
};

export function isReason(value: unknown): value is Reason {
  return typeof value === "string" && Object.hasOwn(REFUSALS, value);
}

export function refusalOf(reason: Reason): Refusal {
  return REFUSALS[reason];
}
