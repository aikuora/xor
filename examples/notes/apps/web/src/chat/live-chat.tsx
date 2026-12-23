// The chat wired to the app's server: the session's events arrive through the server's relay, read
// by the browser's `EventSource` with the app's cookie, and each message goes to the server, which
// sends it to the assistant as the person. A message that could not reach it is marked, with why,
// and sent again by the same id, so it never starts a second turn. Each write the assistant asks
// for is read again from its approval's route, which says where it stands after a reload and gives
// the tree's version an answer names, and the person's answer goes through the server too.
import type { Approval } from "@aikuora/xor/client";
import type { ActionNode } from "@aikuora/xor/react";
import { useNavigate, useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { ReactElement } from "react";

import { answerOf, approvalOf, send, signOut } from "../api.ts";
import type { Delivery } from "../api.ts";
import { ChatScreen } from "./chat-screen.tsx";
import type { Entry, Person } from "./conversation.ts";
import { streamedOf } from "./frames.ts";
import {
  EMPTY,
  entriesOf,
  isWorking,
  withAnswering,
  withApproval,
  withSent,
  withStreamed,
  withUnsent,
} from "./live.ts";
import type { Conversation } from "./live.ts";

/** Why a message did not reach the assistant, as the chat says it. */
export const PROBLEMS: Readonly<Record<Exclude<Delivery, "sent" | "signed_out">, string>> = {
  not_set_up: "The app isn’t set up to reach your assistant yet. Try again later.",
  turn_under_way: "Your assistant is still answering your last message. Send this once it’s done.",
  unreachable: "Your message didn’t reach the assistant. Check your connection and try again.",
};

/** What the chat says when the person's answer to a write did not reach the platform. */
export const UNANSWERED =
  "Your answer didn’t reach the assistant. Check your connection and try again.";

/** How long the chat waits to open the events again once the app's server refused them. */
export const REOPEN_MS = 3000;

type Change =
  | { kind: "streamed"; data: string }
  | { kind: "sent"; id: string; text: string }
  | { kind: "unsent"; id: string }
  | { kind: "approval"; approval: Approval }
  | { kind: "answering"; id: string; answer: "approving" | "rejecting" | "waiting" };

function changed(conversation: Conversation, change: Change): Conversation {
  switch (change.kind) {
    case "streamed": {
      const streamed = streamedOf(change.data);
      return streamed === undefined ? conversation : withStreamed(conversation, streamed);
    }
    case "sent":
      return withSent(conversation, {
        kind: "said",
        id: change.id,
        by: "person",
        text: change.text,
      });
    case "unsent":
      return withUnsent(conversation, change.id);
    case "approval":
      return withApproval(conversation, change.approval);
    case "answering":
      return withAnswering(conversation, change.id, change.answer);
  }
}

/**
 * The session's events, from the app's server, for as long as the chat is drawn. The browser
 * connects again on its own after a lost connection; once the server refused it, the chat asks
 * again who is signed in, and opens them again a while later if it still is.
 */
function useEvents(change: (change: Change) => void, recheck: () => void): void {
  const [opening, reopen] = useReducer((count: number) => count + 1, 0);
  useEffect(() => {
    const events = new EventSource("/api/events");
    let later: ReturnType<typeof setTimeout> | undefined;
    events.addEventListener("message", (frame) => change({ kind: "streamed", data: frame.data }));
    events.addEventListener("error", () => {
      if (events.readyState !== EventSource.CLOSED) return;
      recheck();
      later = setTimeout(reopen, REOPEN_MS);
    });
    return () => {
      clearTimeout(later);
      events.close();
    };
  }, [change, recheck, opening]);
}

/** Reads once, from its route, where each write that waits stands, with the tree it is shown in. */
function useApprovals(entries: readonly Entry[], change: (change: Change) => void): void {
  const read = useRef(new Set<string>());
  useEffect(() => {
    const waiting = entries.filter(
      (entry) =>
        entry.kind === "approval" && entry.answer === "waiting" && !read.current.has(entry.id),
    );
    for (const { id } of waiting) {
      read.current.add(id);
      void approvalOf(id).then((approval) => approval && change({ kind: "approval", approval }));
    }
  }, [entries, change]);
}

type Problem = { words: string; retry: () => void };

export function LiveChat({ person }: { person: Person }): ReactElement {
  const [conversation, change] = useReducer(changed, EMPTY);
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const router = useRouter();
  const navigate = useNavigate();
  const recheck = useCallback(() => void router.invalidate(), [router]);
  const entries = entriesOf(conversation);
  useEvents(change, recheck);
  useApprovals(conversation.kept, change);
  const deliver = async (text: string, id: string) => {
    change({ kind: "sent", id, text });
    setProblem(null);
    setSending(true);
    const delivery = await send(id, text);
    setSending(false);
    if (delivery === "sent") return;
    if (delivery === "signed_out") return recheck();
    change({ kind: "unsent", id });
    setProblem({ words: PROBLEMS[delivery], retry: () => void deliver(text, id) });
  };
  const answer = async (id: string, node: ActionNode, version: number) => {
    change({
      kind: "answering",
      id,
      answer: node.action === "approve" ? "approving" : "rejecting",
    });
    setProblem(null);
    const answered = await answerOf(id, node.id, version);
    if (answered.kind === "answered")
      return change({ kind: "approval", approval: answered.approval });
    change({ kind: "answering", id, answer: "waiting" });
    if (answered.kind === "signed_out") return recheck();
    if (answered.kind === "unreachable") {
      return setProblem({ words: UNANSWERED, retry: () => void answer(id, node, version) });
    }
    const now = await approvalOf(id);
    if (now !== undefined) change({ kind: "approval", approval: now });
  };
  return (
    <ChatScreen
      person={person}
      entries={entries}
      working={sending || isWorking(conversation)}
      problem={problem?.words ?? null}
      onSend={(text) => void deliver(text, crypto.randomUUID())}
      onAct={(id, node, version) => void answer(id, node, version)}
      onRetry={() => problem?.retry()}
      onSignOut={() => void signOut().then(() => navigate({ to: "/signed-out" }))}
    />
  );
}
