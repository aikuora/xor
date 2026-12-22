// The React adapter: each node drawn with the app's component for its kind and nothing of its own,
// every value drawn as text even when it holds markup, an action answering with its node and the
// tree's version, a tree it cannot draw whole left undrawn, and React needed only by this entry.

import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vite-plus/test";

import { Tree } from "../src/react.ts";
import type { ActionNode, InterfaceTree, TreeComponents, TreeNode } from "../src/react.ts";
import { addNote } from "./trees.ts";

const MARKUP = '<img src="x" onerror="alert(1)">';

/** Components that say what they were given, each in an element named for its kind. */
function components(acts?: Map<string, () => void>): TreeComponents {
  return {
    effect: ({ node, children }) =>
      createElement(
        "section",
        null,
        `${node.tool} ${node.method} ${node.host}${node.path} ${node.write}`,
        children,
      ),
    fact: ({ node, json }) => createElement("dl", null, `${node.name} ${node.in} ${json}`),
    text: ({ node }) => createElement("q", null, node.text),
    action: ({ node, act }) => {
      acts?.set(node.id, act);
      return createElement("button", null, node.action);
    },
  };
}

function drawn(tree: InterfaceTree, acts?: Map<string, () => void>): string {
  return renderToStaticMarkup(
    createElement(Tree, { tree, components: components(acts), onAct: () => undefined }),
  );
}

describe("Tree", () => {
  test("draws each node with the app's component for its kind, as the tree nests them", () => {
    expect(drawn(addNote("hello"))).toBe(
      "<section>add_note POST api.notes.example/notes true" +
        "<q>Adds a note with the given text</q>" +
        "<dl>text body &quot;hello&quot;</dl>" +
        "<button>approve</button><button>reject</button></section>",
    );
  });

  test("gives a fact's value as the JSON text it leaves as, telling a string from a number", () => {
    const tree = addNote("hello");
    const number: TreeNode = { kind: "fact", id: "n", name: "amount", in: "body", value: 180 };
    const html = drawn({ ...tree, root: { ...tree.root, children: [number] } });
    expect(html).toContain("<dl>amount body 180</dl>");
    expect(drawn(addNote("180"))).toContain("<dl>text body &quot;180&quot;</dl>");
  });

  test("draws markup in a builder's text or a fact's value as text, never as markup", () => {
    const html = drawn(addNote(MARKUP, MARKUP));
    expect(html).not.toContain("<img");
    expect(html).toContain("<q>&lt;img src=&quot;x&quot; onerror=&quot;alert(1)&quot;&gt;</q>");
    expect(html).toContain("&lt;img src=\\&quot;x\\&quot;");
  });

  test("answers through onAct with the action's node and the tree's version", () => {
    const acts = new Map<string, () => void>();
    const answered: [ActionNode, number][] = [];
    renderToStaticMarkup(
      createElement(Tree, {
        tree: addNote("hello"),
        components: components(acts),
        onAct: (node, version) => answered.push([node, version]),
      }),
    );
    acts.get("reject")?.();
    acts.get("approve")?.();
    expect(answered).toEqual([
      [{ kind: "action", id: "reject", action: "reject" }, 3],
      [{ kind: "action", id: "approve", action: "approve" }, 3],
    ]);
  });

  test("adds no element, attribute or style of its own", () => {
    const tree: InterfaceTree = {
      id: "t",
      version: 1,
      root: { kind: "text", id: "only", text: "Adds a note" },
    };
    expect(drawn(tree)).toBe("<q>Adds a note</q>");
  });

  test("draws nothing of a tree holding a node of a kind it does not know", () => {
    const tree = addNote("hello");
    // As a newer platform would send it, read from the wire with a kind this version lacks.
    const unknown: TreeNode = JSON.parse('{"kind":"approver","id":"later"}');
    const root = { ...tree.root, children: [...(tree.root.children ?? []), unknown] };
    expect(drawn({ ...tree, root })).toBe("");
  });
});

test("React is needed only by the React entry, so a project of tools alone installs none", () => {
  const manifest: unknown = JSON.parse(
    readFileSync(fileURLToPath(new URL("../package.json", import.meta.url)), "utf8"),
  );
  expect(manifest).toMatchObject({
    exports: { "./react": { default: "./dist/react.js" } },
    peerDependencies: { react: "^19.3.0" },
    peerDependenciesMeta: { react: { optional: true } },
  });
  const source = fileURLToPath(new URL("../src/", import.meta.url));
  const importers = readdirSync(source, { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".ts") && !file.startsWith("generated"))
    .filter((file) =>
      /from "react(-dom)?(\/[^"]*)?"/.test(readFileSync(`${source}${file}`, "utf8")),
    );
  expect(importers).toEqual(["react.ts"]);
});
