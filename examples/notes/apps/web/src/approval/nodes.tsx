// How the app draws each node of an approval's tree: the effect as the card that holds the rest,
// each fact as the exact value it sends, a text the developers wrote as their quoted words, and the
// two answers as the card's buttons while the approval waits. The card opens on the question and
// what leaves; the tool, the method and the address fold under its details.
import type {
  ActionProps,
  EffectNode,
  FactNode,
  FactProps,
  NodeProps,
  TextNode,
  TreeComponents,
  TreeNode,
} from "@aikuora/xor/react";
import { ApprovalCard, PenGlyph, Quote, SearchGlyph } from "@aikuora/ui";
import { Children, createContext, isValidElement, use } from "react";
import type { ReactElement, ReactNode } from "react";

import type { Answer, Ended } from "../chat/conversation.ts";

/** Where the approval drawn stands, which every node's look follows. */
export const AnswerContext = createContext<{ answer: Answer; at?: string; ended?: Ended }>({
  answer: "waiting",
});

const open = (answer: Answer): boolean =>
  answer === "waiting" || answer === "approving" || answer === "rejecting";

/** The card's own state: a rejection under way waits, its Reject turning, its Approve off. */
const cardOf = (answer: Answer) => (answer === "rejecting" ? "waiting" : answer);

const TRAVEL: Record<FactNode["in"], string> = {
  body: "Sent in the request’s body",
  query: "Sent in the address’s query",
  path: "Sent in the address",
};

function titleOf(node: EffectNode, answer: Answer, ended?: Ended): string {
  const verb = node.write ? "write to" : "read from";
  if (open(answer)) return `Let the assistant ${verb} ${node.connector}?`;
  if (answer !== "approved" || ended !== undefined) {
    const not = ended === "failed" ? "couldn’t" : "didn’t";
    return `The assistant ${not} ${verb} ${node.connector}`;
  }
  return `The assistant ${node.write ? "wrote to" : "read from"} ${node.connector}`;
}

function statusOf(answer: Answer, at?: string, ended?: Ended): string {
  const when = at ? ` at ${at}` : "";
  if (ended === "cancelled") return `Cancelled${when}`;
  switch (answer) {
    case "waiting":
      return "Waiting for your approval";
    case "approving":
      return "Approving…";
    case "rejecting":
      return "Rejecting…";
    case "approved":
      return `Approved by you${when}`;
    case "rejected":
      return `Rejected by you${when}`;
    case "expired":
      return `Expired${when}`;
  }
}

function leadOf(answer: Answer, ended?: Ended): string {
  if (open(answer)) return "It sends exactly this, and nothing else:";
  if (answer !== "approved") return "What it would have sent:";
  return ended === "failed" ? "What it tried to send:" : "It sent exactly this:";
}

function noteOf(node: EffectNode, answer: Answer, ended?: Ended): string {
  if (ended === "cancelled") return "Its access was revoked, so nothing was sent.";
  if (ended === "failed") return `The call to ${node.host} failed.`;
  switch (answer) {
    case "waiting":
      return "Only you can answer. Nothing is sent until you approve.";
    case "approving":
      return `Sending it to ${node.host}, once, exactly as shown.`;
    case "rejecting":
      return "Nothing is sent.";
    case "approved":
      return `Sent once to ${node.host}, exactly as shown.`;
    case "rejected":
      return "Nothing was sent.";
    case "expired":
      return "No one answered in time, so nothing was sent.";
  }
}

/** The node a child the tree drew stands for. */
function nodeOf(child: ReactNode): TreeNode | undefined {
  return isValidElement<{ node?: TreeNode }>(child) ? child.props.node : undefined;
}

/** The drawn children of `kind`, in the tree's order, but for answers: rejecting comes first. */
function drawnOf(children: ReactNode, kind: TreeNode["kind"]): ReactNode[] {
  const drawn = Children.toArray(children).filter((child) => nodeOf(child)?.kind === kind);
  const rejects = (child: ReactNode) => {
    const node = nodeOf(child);
    return node?.kind === "action" && node.action === "reject" ? 0 : 1;
  };
  return kind === "action" ? drawn.sort((one, other) => rejects(one) - rejects(other)) : drawn;
}

function Effect({ node, children }: NodeProps<EffectNode>): ReactElement {
  const { answer, at, ended } = use(AnswerContext);
  const facts = drawnOf(children, "fact");
  return (
    <ApprovalCard.Root state={cardOf(answer)}>
      <ApprovalCard.Header>
        <ApprovalCard.Icon>{node.write ? <PenGlyph /> : <SearchGlyph />}</ApprovalCard.Icon>
        <ApprovalCard.Status>{statusOf(answer, at, ended)}</ApprovalCard.Status>
        <ApprovalCard.Title>{titleOf(node, answer, ended)}</ApprovalCard.Title>
      </ApprovalCard.Header>
      {facts.length > 0 ? <ApprovalCard.Lead>{leadOf(answer, ended)}</ApprovalCard.Lead> : null}
      <ApprovalCard.Body>
        {facts}
        {drawnOf(children, "text")}
        <ApprovalCard.Details>
          {node.tool} · {node.method} https://{node.host}
          {node.path}
        </ApprovalCard.Details>
        <ApprovalCard.Answers>{drawnOf(children, "action")}</ApprovalCard.Answers>
      </ApprovalCard.Body>
      <ApprovalCard.Note>{noteOf(node, answer, ended)}</ApprovalCard.Note>
    </ApprovalCard.Root>
  );
}

function Fact({ node, json }: FactProps): ReactElement {
  return (
    <ApprovalCard.Value name={node.name} travel={TRAVEL[node.in]}>
      {json}
    </ApprovalCard.Value>
  );
}

function Words({ node }: NodeProps<TextNode>): ReactElement {
  return (
    <Quote.Root>
      <Quote.Text>{node.text}</Quote.Text>
      <Quote.Source>Written by the app’s developers</Quote.Source>
    </Quote.Root>
  );
}

function Action({ node, act }: ActionProps): ReactElement {
  const rejecting = use(AnswerContext).answer === "rejecting";
  return node.action === "approve" ? (
    <ApprovalCard.Approve onClick={act} disabled={rejecting} />
  ) : (
    <ApprovalCard.Reject onClick={act} loading={rejecting} />
  );
}

export const NODES: TreeComponents = { effect: Effect, fact: Fact, text: Words, action: Action };
