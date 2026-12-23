// A person's tool calls and the approvals of their writes, as the platform API's routes give them
// to the person who asked: asking for a call and reading where it stands, and reading an approval
// with the interface tree it is shown in and answering it with one of that tree's actions and its
// version. Each answer is rebuilt from the fields checked, its tree as a stream's is.

import {
  answerApproval,
  readApproval,
  readToolCall,
  requestToolCall,
} from "../generated/platform.ts";
import type {
  Approval,
  ApprovalState,
  ToolCall,
  ToolCallAccepted,
  ToolCallRequestInput,
  ToolCallState,
} from "../generated/platform.ts";
import { AnswerRefused, NOT_ANSWERABLE, UnexpectedAnswer, refused } from "./errors.ts";
import { interfaceTree, isFields, oneOf } from "./events.ts";
import type { TokenSource } from "./fetch.ts";
import { isUuid, uuid } from "./ids.ts";

// Every value of each enumeration, so a value the contract adds fails to type-check here until
// it is read.
const CALL_STATES: { readonly [S in ToolCallState]: true } = {
  waiting: true,
  queued: true,
  running: true,
  succeeded: true,
  failed: true,
  diverged: true,
  rejected: true,
  expired: true,
};
const APPROVAL_STATES: { readonly [S in ApprovalState]: true } = {
  pending: true,
  approved: true,
  rejected: true,
  expired: true,
  cancelled: true,
};

/** Where the routes are and who calls them. */
export interface Reach {
  readonly platform: string;
  readonly project: string;
  readonly token: TokenSource;
}

/** A person's tool calls, by the routes the platform API gives an app. */
export interface ToolCalls {
  /**
   * Asks for a call of the project's `tool` with `input`, queued at once; each call its run makes
   * that writes waits for the approval of the person the platform token names.
   */
  request(tool: string, input: ToolCallRequestInput): Promise<ToolCallAccepted>;
  /** Where the call stands, its output once it ran, and the approval it waits on, if any. */
  read(id: string): Promise<ToolCall>;
}

/** The approvals of a person's writes, each read and answered only by that person. */
export interface Approvals {
  /** Where the approval stands, and the tree it is shown in. */
  read(id: string): Promise<Approval>;
  /**
   * Answers the approval with the action node `node` of the tree it was shown in, whose version
   * is `version`, as `<Tree>`'s `onAct` gives them; the approval as it stands then. An approval
   * answered, expired or cancelled, another version or a node that is no action of the tree is
   * refused with `AnswerRefused`.
   */
  answer(id: string, node: string, version: number): Promise<Approval>;
}

function nullOr<T>(value: unknown, is: (value: unknown) => value is T): value is T | null {
  return value === null || is(value);
}

const isText = (value: unknown): value is string => typeof value === "string";
const isId = (value: unknown): value is string => isText(value) && isUuid(value);

function toolCallOf(data: unknown): ToolCall {
  if (isFields(data)) {
    const { id, tool, state, output, approval_id } = data;
    if (isId(id) && isText(tool) && oneOf(CALL_STATES, state) && nullOr(output, isText)) {
      if (nullOr(approval_id, isId)) return { id, tool, state, output, approval_id };
    }
  }
  throw new UnexpectedAnswer("the platform answered a tool call outside the contract");
}

/**
 * The approval `value` holds, read as `approvals.read` reads the platform's answer, for an app
 * whose server relays one to its pages; `undefined` when it is not one.
 */
export function approvalFrom(value: unknown): Approval | undefined {
  const tree = isFields(value) ? interfaceTree(value.tree) : undefined;
  if (isFields(value) && isId(value.id) && oneOf(APPROVAL_STATES, value.state) && tree) {
    return { id: value.id, state: value.state, tree };
  }
  return undefined;
}

function approvalOf(data: unknown): Approval {
  const read = approvalFrom(data);
  if (read === undefined) {
    throw new UnexpectedAnswer("the platform answered an approval outside the contract");
  }
  return read;
}

export function toolCalls({ platform, project, token }: Reach): ToolCalls {
  return {
    async request(tool, input) {
      const answer = await requestToolCall(project, { tool, input }, { platform, token });
      if (answer.status !== 202) throw refused(answer.status, answer.data);
      const data: unknown = answer.data;
      if (!isFields(data) || !isId(data.id) || data.state !== "queued") {
        throw new UnexpectedAnswer("the platform answered a tool call without its id");
      }
      return { id: data.id, state: data.state };
    },
    async read(id) {
      const answer = await readToolCall(project, uuid(id, "a tool call's id"), { platform, token });
      if (answer.status !== 200) throw refused(answer.status, answer.data);
      return toolCallOf(answer.data);
    },
  };
}

export function approvals({ platform, project, token }: Reach): Approvals {
  return {
    async read(id) {
      const path = uuid(id, "an approval's id");
      const answer = await readApproval(project, path, { platform, token });
      if (answer.status !== 200) throw refused(answer.status, answer.data);
      return approvalOf(answer.data);
    },
    async answer(id, node, version) {
      const path = uuid(id, "an approval's id");
      const body = { node, tree_version: version };
      const answer = await answerApproval(project, path, body, { platform, token });
      if (answer.status === NOT_ANSWERABLE) throw new AnswerRefused(answer.data);
      if (answer.status !== 200) throw refused(answer.status, answer.data);
      return approvalOf(answer.data);
    },
  };
}
