// A write the assistant asked to make, drawn in the chat from the platform's own tree of its exact
// effect, by the SDK's `Tree` with the app's components; answering names the approval, the action
// node and the tree's version.
import { Tree } from "@aikuora/xor/react";
import type { ActionNode } from "@aikuora/xor/react";
import type { ReactElement } from "react";

import type { Asked } from "../chat/conversation.ts";
import { AnswerContext, NODES } from "./nodes.tsx";

export function Approval({
  asked,
  onAct,
}: {
  asked: Asked;
  onAct: (approval: string, node: ActionNode, version: number) => void;
}): ReactElement {
  return (
    <AnswerContext value={{ answer: asked.answer, at: asked.at, ended: asked.ended }}>
      <Tree
        tree={asked.tree}
        components={NODES}
        onAct={(node, version) => onAct(asked.id, node, version)}
      />
    </AnswerContext>
  );
}
