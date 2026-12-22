// A write the assistant asks to make, as the chat draws it from the platform's tree: every text in
// it, the builder's, the model's or the platform's, drawn as React text, never as markup; the card
// named by its question, opening on what leaves with the request folded away; and each state in
// its own words, with the answers offered only while it waits.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vite-plus/test";

import type { Answer, Asked, Ended } from "../chat/conversation.ts";
import { Approval } from "./approval.tsx";
import { addNote } from "./testing.ts";

const MARKUP = '<img src="x" onerror="alert(1)"><a href="javascript:alert(2)">open</a>';

function drawn(answer: Answer, ended?: Ended, tree = addNote()): string {
  const asked: Asked = {
    kind: "approval",
    id: "a1",
    call: "t1/a1/c1",
    tree,
    answer,
    at: "14:06",
    ended,
  };
  return renderToStaticMarkup(<Approval asked={asked} onAct={() => undefined} />);
}

/** How many buttons `html` holds: the details' alone once the answers are gone. */
function buttons(html: string): number {
  return html.split("<button").length - 1;
}

/** The words a page shows of `html`, without its elements. */
function words(html: string): string {
  return html.replaceAll(/<[^>]+>/g, " ").replaceAll(/\s+/g, " ");
}

describe("a write waiting for approval", () => {
  it("draws every text of its tree as text, never as markup", () => {
    const html = drawn(
      "waiting",
      undefined,
      addNote({ words: MARKUP, value: MARKUP, connector: MARKUP }),
    );
    expect(html).not.toMatch(/<img|<a\s|href="|onerror="/);
    expect(html).toContain("&lt;img src=&quot;x&quot; onerror=&quot;alert(1)&quot;&gt;");
  });

  it("is an article named by its question, which opens on the value that leaves", () => {
    const html = drawn("waiting");
    const id = /<article[^>]* aria-labelledby="([^"]+)"/.exec(html)?.[1];
    expect(html).toMatch(
      new RegExp(`<h3[^>]* id="${id}"[^>]*>Let the assistant write to notes\\?</h3>`),
    );
    expect(words(html)).toContain("It sends exactly this, and nothing else:");
    expect(html).toContain("&quot;hello&quot;");
    expect(words(html)).toContain("Details");
    expect(words(html)).not.toContain("POST https://api.notes.example/notes");
    expect(words(html)).toMatch(/Reject .*Approve/);
    expect(buttons(html)).toBe(3);
  });
});

describe("a write once answered or closed", () => {
  const cases: [Answer, Ended | undefined, string, string, string][] = [
    [
      "approving",
      undefined,
      "Approving…",
      "Let the assistant write to notes?",
      "Sending it to api.notes.example, once, exactly as shown.",
    ],
    ["rejecting", undefined, "Rejecting…", "Let the assistant write to notes?", "Nothing is sent."],
    [
      "approved",
      undefined,
      "Approved by you at 14:06",
      "The assistant wrote to notes",
      "Sent once to api.notes.example, exactly as shown.",
    ],
    [
      "approved",
      "failed",
      "Approved by you at 14:06",
      "The assistant couldn’t write to notes",
      "The call to api.notes.example failed.",
    ],
    [
      "rejected",
      undefined,
      "Rejected by you at 14:06",
      "The assistant didn’t write to notes",
      "Nothing was sent.",
    ],
    [
      "expired",
      undefined,
      "Expired at 14:06",
      "The assistant didn’t write to notes",
      "No one answered in time, so nothing was sent.",
    ],
    [
      "expired",
      "cancelled",
      "Cancelled at 14:06",
      "The assistant didn’t write to notes",
      "Its access was revoked, so nothing was sent.",
    ],
  ];

  it.each(cases)("%s (%s) says where it stands", (answer, ended, status, title, note) => {
    const shown = words(drawn(answer, ended));
    for (const said of [status, title, note]) expect(shown).toContain(said);
  });

  it("offers no answer once it was answered or closed", () => {
    for (const [answer, ended] of cases.slice(2)) expect(buttons(drawn(answer, ended))).toBe(1);
  });

  it("turns the answer under way and turns the other off", () => {
    const approving = drawn("approving");
    expect(approving).toMatch(/<button[^>]*disabled=""[^>]*>Reject/);
    expect(approving).toMatch(/<button[^>]*aria-busy="true"[^>]*>.*Approve/s);
    const rejecting = drawn("rejecting");
    expect(rejecting).toMatch(/<button[^>]*aria-busy="true"[^>]*>.*Reject/s);
    expect(rejecting).toMatch(/<button[^>]*disabled=""[^>]*>Approve/);
  });
});
