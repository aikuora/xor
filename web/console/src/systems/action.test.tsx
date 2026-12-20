// What a builder wrote reaches the page only as text: markup in a tool's description is shown as
// the characters it is made of, and never becomes an element, an attribute or a script.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vite-plus/test";

import { BuilderWords, Sends } from "./action.tsx";

const ATTACK = `Adds a note.<img src=x onerror="alert(1)"><script>alert(2)</script><a href="javascript:alert(3)">here</a>`;

describe("the builder's words", () => {
  it("are text, never markup", () => {
    const html = renderToStaticMarkup(<BuilderWords description={ATTACK} />);
    expect(html).not.toContain("<img");
    expect(html).not.toContain("<script");
    expect(html).not.toContain("<a ");
    expect(html).toContain("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;");
    expect(html).toContain("&lt;script&gt;alert(2)&lt;/script&gt;");
  });

  it("say so when the newest version has none", () => {
    expect(renderToStaticMarkup(<BuilderWords description={null} />)).toContain(
      "No words of its own",
    );
  });

  it("include the names of the facts it sends, as text", () => {
    const action = {
      tool: "add_note",
      description: null,
      grant: null,
      endpoint: {
        connector: "notes",
        name: "create",
        method: "POST",
        path: "/notes",
        effect: "write",
        facts: { "<b>text</b>": "body" },
      },
    };
    const html = renderToStaticMarkup(<Sends action={action} />);
    expect(html).not.toContain("<b>");
    expect(html).toContain("&lt;b&gt;text&lt;/b&gt;");
    expect(html).toContain("In what it sends");
  });
});
