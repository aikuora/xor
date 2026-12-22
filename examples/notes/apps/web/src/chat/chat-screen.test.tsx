// The chat as it draws what the person, the assistant and the platform said: every text as React
// text, never as markup, and the controls the person uses by their accessible names.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vite-plus/test";

import { ChatScreen } from "./chat-screen.tsx";
import type { Entry } from "./conversation.ts";

const MARKUP = '<img src="x" onerror="alert(1)"><a href="javascript:alert(2)">open</a>';

function drawn(entries: Entry[], problem: string | null = null): string {
  const none = () => undefined;
  return renderToStaticMarkup(
    <ChatScreen
      person={{ email: MARKUP }}
      entries={entries}
      problem={problem}
      onSend={none}
      onAct={none}
      onRetry={none}
      onSignOut={none}
    />,
  );
}

describe("the chat", () => {
  it("draws every message and the person's name as text, never as markup", () => {
    const html = drawn([
      { kind: "said", id: "m1", by: "person", text: MARKUP },
      { kind: "said", id: "m2", by: "assistant", text: MARKUP },
      { kind: "said", id: "m3", by: "person", text: MARKUP, unsent: true },
    ]);
    expect(html).not.toMatch(/<img|<a\s|href="javascript|onerror="/);
    expect(html.split("&lt;img src=&quot;x&quot;").length - 1).toBeGreaterThanOrEqual(4);
    expect(html).toContain("Not sent");
  });

  it("names its field, its send button and the person's menu", () => {
    const html = drawn([]);
    expect(html).toMatch(/<textarea[^>]* aria-label="Message to the assistant"/);
    expect(html).toMatch(/<button[^>]*aria-label="Send"/);
    expect(html).toMatch(/aria-label="[^"]*, signed in"/);
  });
});
