// `@aikuora/xor/react`: draws an interface tree the platform gave the app, each node with the
// app's own component for its kind, so the app chooses the whole look and the tree only says what
// is shown. Every value reaches those components as data, which React draws as text, never as
// markup, and an action's component answers through `onAct` with its node and the tree's version.

import { createElement } from "react";
import type { ComponentType, ReactElement, ReactNode } from "react";

interface Node {
  readonly id: string;
  readonly children?: readonly TreeNode[];
}

/** The call a tool asks to make: its tool, the connector and host it reaches, and its request. */
export interface EffectNode extends Node {
  readonly kind: "effect";
  readonly tool: string;
  readonly connector: string;
  readonly host: string;
  readonly method: string;
  readonly path: string;
  /** Whether it changes something outside, rather than only reading. */
  readonly write: boolean;
}

/**
 * A value the call sends, by its name, where it travels, and its value as it will leave: any JSON
 * value, as the platform API's contract has it, so a tree `@aikuora/xor/client` read is drawn as
 * it is.
 */
export interface FactNode extends Node {
  readonly kind: "fact";
  readonly name: string;
  readonly in: "body" | "query" | "path";
  readonly value: unknown;
}

/** A text the project's developers wrote. */
export interface TextNode extends Node {
  readonly kind: "text";
  readonly text: string;
}

/** An answer the person may give. */
export interface ActionNode extends Node {
  readonly kind: "action";
  readonly action: "approve" | "reject";
}

export type TreeNode = EffectNode | FactNode | TextNode | ActionNode;

/** A tree as the platform shows it: answering names one of its actions and its version. */
export interface InterfaceTree {
  readonly id: string;
  readonly version: number;
  readonly root: TreeNode;
}

/** What each of the app's components gets: its node, and its children already drawn. */
export interface NodeProps<N extends TreeNode> {
  readonly node: N;
  readonly children: ReactNode;
}

export interface FactProps extends NodeProps<FactNode> {
  /** The value as JSON text, as it will leave: `"hello"` for a string, `180` for a number. */
  readonly json: string;
}

export interface ActionProps extends NodeProps<ActionNode> {
  /** Answers with this action, naming the version of the tree it was shown in. */
  readonly act: () => void;
}

/** The app's component for each kind of node. */
export interface TreeComponents {
  readonly effect: ComponentType<NodeProps<EffectNode>>;
  readonly fact: ComponentType<FactProps>;
  readonly text: ComponentType<NodeProps<TextNode>>;
  readonly action: ComponentType<ActionProps>;
}

export interface TreeProps {
  readonly tree: InterfaceTree;
  readonly components: TreeComponents;
  readonly onAct: (node: ActionNode, version: number) => void;
}

const KINDS: ReadonlySet<string> = new Set<TreeNode["kind"]>(["effect", "fact", "text", "action"]);

/** Whether every node is of a kind this package draws, so none of it would be left out. */
function drawable(node: TreeNode): boolean {
  return KINDS.has(node.kind) && (node.children ?? []).every(drawable);
}

function draw(node: TreeNode, props: TreeProps): ReactElement {
  const { components, tree, onAct } = props;
  const drawn = (node.children ?? []).map((child) => draw(child, props));
  const base = { key: node.id, children: drawn.length > 0 ? drawn : null };
  switch (node.kind) {
    case "effect":
      return createElement(components.effect, { ...base, node });
    case "fact":
      return createElement(components.fact, { ...base, node, json: JSON.stringify(node.value) });
    case "text":
      return createElement(components.text, { ...base, node });
    case "action":
      return createElement(components.action, {
        ...base,
        node,
        act: () => onAct(node, tree.version),
      });
  }
}

/**
 * Draws `tree` with the app's `components`, adding no element or style of its own. A tree holding
 * a node of a kind this version does not know is not drawn at all, so no answer is offered for an
 * effect shown in part.
 */
export function Tree(props: TreeProps): ReactElement | null {
  return drawable(props.tree.root) ? draw(props.tree.root, props) : null;
}
