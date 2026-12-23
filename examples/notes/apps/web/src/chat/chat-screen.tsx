// The chat with the assistant: what was said, each write it asks to make drawn where it asked, a
// sign while it works, and the field to write in, held while an answer is under way or waits for the
// person; when the app cannot reach the assistant, why, and a way to try again.
import { AlertGlyph, Button, Notice } from "@aikuora/ui";
import type { ActionNode } from "@aikuora/xor/react";
import { useState } from "react";
import type { ReactElement } from "react";

import { Approval } from "../approval/approval.tsx";
import { NotesBar } from "../notes-bar.tsx";
import { Composer } from "./composer.tsx";
import type { Held } from "./composer.tsx";
import type { Entry, Person } from "./conversation.ts";
import { AssistantTurn, AssistantWords, PersonMessage, Working } from "./messages.tsx";

/** How the person answers a write: the approval's id, its action node and the tree's version. */
type Act = (approval: string, node: ActionNode, version: number) => void;

const SUGGESTIONS = ["Add a note: call the dentist on Friday", "List my notes"];

function Intro({ onPick }: { onPick: (text: string) => void }): ReactElement {
  return (
    <AssistantTurn>
      <AssistantWords text="I keep your notes. Ask me to add one, or to list the ones you have. Before I add anything, I show you exactly what I’ll send, and nothing is written until you approve it." />
      <div className="flex flex-wrap gap-ui-2">
        {SUGGESTIONS.map((text) => (
          <Button.Root key={text} size="sm" onClick={() => onPick(text)}>
            {text}
          </Button.Root>
        ))}
      </div>
    </AssistantTurn>
  );
}

/**
 * The entries as the chat reads them: each of the person's messages alone, and the assistant's
 * words and the writes it asks for, in a row, under one mark.
 */
function turnsOf(entries: Entry[]): Entry[][] {
  const turns: Entry[][] = [];
  for (const entry of entries) {
    const last = turns.at(-1);
    const mine = entry.kind === "said" && entry.by === "person";
    const lastMine = last?.[0]?.kind === "said" && last[0].by === "person";
    if (last && !mine && !lastMine) last.push(entry);
    else turns.push([entry]);
  }
  return turns;
}

function Turn({ turn, onAct }: { turn: Entry[]; onAct: Act }): ReactElement {
  const [first] = turn;
  if (first?.kind === "said" && first.by === "person") return <PersonMessage said={first} />;
  return (
    <AssistantTurn>
      {turn.map((entry) =>
        entry.kind === "approval" ? (
          <Approval key={entry.id} asked={entry} onAct={onAct} />
        ) : (
          <AssistantWords key={entry.id} text={entry.text} />
        ),
      )}
    </AssistantTurn>
  );
}

/** Whether the person may write now: not while the assistant works, nor while it waits on them. */
function heldOf(entries: Entry[], working: boolean): Held {
  const answers = entries.flatMap((entry) => (entry.kind === "approval" ? [entry.answer] : []));
  if (working || answers.includes("approving") || answers.includes("rejecting")) return "working";
  return answers.includes("waiting") ? "waiting" : null;
}

function Problem({ words, onRetry }: { words: string; onRetry: () => void }): ReactElement {
  return (
    <Notice.Root status="failure" role="alert" className="items-center">
      <Notice.Icon>
        <AlertGlyph />
      </Notice.Icon>
      <span className="min-w-0 flex-1">{words}</span>
      <Button.Root size="sm" onClick={onRetry}>
        Try again
      </Button.Root>
    </Notice.Root>
  );
}

export function ChatScreen({
  person,
  entries,
  working = false,
  problem = null,
  onSend,
  onAct,
  onRetry,
  onSignOut,
}: {
  person: Person;
  entries: Entry[];
  working?: boolean;
  /** Why the last message or answer could not reach the assistant, if it could not. */
  problem?: string | null;
  onSend: (text: string) => void;
  onAct: Act;
  onRetry: () => void;
  onSignOut: () => void;
}): ReactElement {
  const [draft, setDraft] = useState("");
  const send = (text: string) => {
    onSend(text);
    setDraft("");
  };
  return (
    <div className="flex min-h-dvh flex-col bg-bg text-ink">
      <NotesBar person={person} onSignOut={onSignOut} />
      <main className="mx-auto box-border flex w-full max-w-2xl flex-1 flex-col gap-ui-6 px-ui-4 pt-ui-6 pb-ui-6">
        <h1 className="sr-only">Your assistant</h1>
        {entries.length === 0 ? <Intro onPick={setDraft} /> : null}
        {turnsOf(entries).map((turn) => (
          <Turn key={turn[0]?.id} turn={turn} onAct={onAct} />
        ))}
        {working ? <Working /> : null}
      </main>
      <footer className="sticky bottom-0 border-0 border-t border-solid border-rule bg-bg">
        <div className="mx-auto box-border flex w-full max-w-2xl flex-col gap-ui-3 px-ui-4 py-ui-3">
          {problem ? <Problem words={problem} onRetry={onRetry} /> : null}
          <Composer
            draft={draft}
            held={heldOf(entries, working)}
            onDraft={setDraft}
            onSend={send}
          />
        </div>
      </footer>
    </div>
  );
}
