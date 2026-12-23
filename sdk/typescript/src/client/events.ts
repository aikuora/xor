// A session's durable event read from the wire as the platform API's contract describes it: each
// kind with every field it requires, rebuilt from the fields checked, so an app never meets an
// event of a kind this client does not know, or one missing a field, typed as a known one.

import type {
  InterfaceTree,
  SessionEvent,
  SessionEventKind,
  ToolFailure,
  TreeAction,
  TreeNode,
  TreeTravel,
} from "../generated/platform.ts";

type Fields = Record<string, unknown>;
type Kind = SessionEventKind["type"];
type Of<K extends Kind> = Extract<SessionEventKind, { type: K }>;

/** Whether `value` is a JSON object, whose fields can be read by name. */
export function isFields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Whether `value` is a sequence or a turn: a whole number from 1. */
export function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 1;
}

/** Whether `value` is one of `table`'s keys, the values a field's enumeration allows. */
export function oneOf<T extends string>(
  table: { readonly [K in T]: unknown },
  value: unknown,
): value is T {
  return typeof value === "string" && Object.hasOwn(table, value);
}

// Every value of each enumeration, so a value the contract adds fails to type-check here until
// it is read.
const STATES: { readonly [S in Of<"tool_result">["state"]]: true } = {
  succeeded: true,
  failed: true,
};
const REASONS: { readonly [R in Of<"turn_ended">["reason"]]: true } = {
  answered: true,
  too_many_answers: true,
  too_many_tool_calls: true,
  turn_too_long: true,
  output_limit: true,
  key_missing: true,
  key_revoked: true,
  provider_failed: true,
  agent_gone: true,
};

const TRAVELS: { readonly [T in TreeTravel]: true } = { path: true, query: true, body: true };
const ACTIONS: { readonly [A in TreeAction]: true } = { approve: true, reject: true };

type NodeOf<K extends TreeNode["kind"]> = Extract<TreeNode, { kind: K }>;

function isNode(node: TreeNode | undefined): node is TreeNode {
  return node !== undefined;
}

/** An effect, its children each read as a node; `undefined` when one is not. */
function effectNode(id: string, fields: Fields): NodeOf<"effect"> | undefined {
  const { tool, connector, host, method, path, write, children } = fields;
  if (
    typeof tool !== "string" ||
    typeof connector !== "string" ||
    typeof host !== "string" ||
    typeof method !== "string" ||
    typeof path !== "string"
  ) {
    return undefined;
  }
  if (typeof write !== "boolean" || !Array.isArray(children)) {
    return undefined;
  }
  const read = children.map(treeNode);
  return read.every(isNode)
    ? { kind: "effect", id, tool, connector, host, method, path, write, children: read }
    : undefined;
}

/** How each kind of node is read from its id and fields: the node, or `undefined`. */
const NODES: {
  readonly [K in TreeNode["kind"]]: (id: string, fields: Fields) => NodeOf<K> | undefined;
} = {
  effect: effectNode,
  fact: (id, fields) =>
    typeof fields.name === "string" && oneOf(TRAVELS, fields.in) && Object.hasOwn(fields, "value")
      ? { kind: "fact", id, name: fields.name, in: fields.in, value: fields.value }
      : undefined,
  text: (id, { text }) => (typeof text === "string" ? { kind: "text", id, text } : undefined),
  action: (id, { action }) => (oneOf(ACTIONS, action) ? { kind: "action", id, action } : undefined),
};

/**
 * A node of an interface tree, rebuilt from the fields its kind requires, its children each read
 * so; `undefined` when it is of a kind this client does not know, lacks a field, or holds a child
 * that does.
 */
function treeNode(value: unknown): TreeNode | undefined {
  if (!isFields(value) || typeof value.id !== "string" || !oneOf(NODES, value.kind)) {
    return undefined;
  }
  return NODES[value.kind](value.id, value);
}

/** The interface tree an approval is shown in, rebuilt as its nodes are. */
export function interfaceTree(value: unknown): InterfaceTree | undefined {
  if (!isFields(value) || typeof value.id !== "string" || !isCount(value.version)) {
    return undefined;
  }
  const root = treeNode(value.root);
  return root === undefined ? undefined : { id: value.id, version: value.version, root };
}

function isFailure(value: unknown): value is ToolFailure {
  return isFields(value) && typeof value.code === "string" && Object.hasOwn(value, "parameters");
}

/** A tool's result, its `error` and `output` kept only when it has them. */
function toolResult(fields: Fields): Of<"tool_result"> | undefined {
  const { tool_call_id, state, error, output } = fields;
  if (typeof tool_call_id !== "string" || !oneOf(STATES, state)) {
    return undefined;
  }
  if (error !== undefined && error !== null && !isFailure(error)) {
    return undefined;
  }
  return {
    type: "tool_result",
    tool_call_id,
    state,
    ...(error === undefined ? {} : { error }),
    ...(Object.hasOwn(fields, "output") ? { output } : {}),
  };
}

/** A turn's end, its `code` kept only when it has one. */
function turnEnded({ reason, code }: Fields): Of<"turn_ended"> | undefined {
  if (!oneOf(REASONS, reason)) {
    return undefined;
  }
  if (code === undefined) {
    return { type: "turn_ended", reason };
  }
  return code === null || typeof code === "string"
    ? { type: "turn_ended", reason, code }
    : undefined;
}

/** How each kind is read from its fields: the kind, or `undefined` when a field is missing. */
const KINDS: { readonly [K in Kind]: (fields: Fields) => Of<K> | undefined } = {
  message: ({ id, text }) =>
    typeof id === "string" && typeof text === "string" ? { type: "message", id, text } : undefined,
  answer: ({ text, finish }) =>
    typeof text === "string" && typeof finish === "string"
      ? { type: "answer", text, finish }
      : undefined,
  attempt_dropped: ({ session_step }) =>
    typeof session_step === "string" ? { type: "attempt_dropped", session_step } : undefined,
  tool_call: (fields) => {
    const { tool_call_id, tool, input } = fields;
    return typeof tool_call_id === "string" &&
      typeof tool === "string" &&
      Object.hasOwn(fields, "input")
      ? { type: "tool_call", tool_call_id, tool, input }
      : undefined;
  },
  tool_waiting: ({ tool_call_id, approval_id, tree }) => {
    const shown = interfaceTree(tree);
    return typeof tool_call_id === "string" &&
      typeof approval_id === "string" &&
      shown !== undefined
      ? { type: "tool_waiting", tool_call_id, approval_id, tree: shown }
      : undefined;
  },
  tool_result: toolResult,
  turn_ended: turnEnded,
};

/**
 * The durable event `fields` says, with its sequence, turn and time; `undefined` when it is of a
 * kind this client does not know or lacks a field its kind requires.
 */
export function sessionEvent(fields: Fields): SessionEvent | undefined {
  const { seq, turn, at, event } = fields;
  if (!isCount(seq) || !isCount(turn) || typeof at !== "string" || !isFields(event)) {
    return undefined;
  }
  const kind = event.type;
  if (!oneOf(KINDS, kind)) {
    return undefined;
  }
  const read = KINDS[kind](event);
  return read === undefined ? undefined : { seq, turn, at, event: read };
}

/**
 * The durable event `value` holds, read as a stream reads each, for an app whose server relays the
 * stream to its pages; `undefined` when it holds none, or one this client does not know.
 */
export function eventFrom(value: unknown): SessionEvent | undefined {
  return isFields(value) ? sessionEvent(value) : undefined;
}
