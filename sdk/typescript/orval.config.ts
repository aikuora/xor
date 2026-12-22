// The client's types and requests, generated from the platform API that conductor writes from its
// own code, so the two cannot differ; only the token, tool-call, approval and session routes an app
// uses, and the schemas they read and write, including the live text a stream carries.
import { defineConfig } from "orval";

const MUTATORS = "src/client/fetch.ts";

export default defineConfig({
  platform: {
    input: {
      target: "../../contracts/external/platform.openapi.json",
      // The sealed credential's format, published beside the platform API, which refers to it.
      parserOptions: { externalRefs: { allow: ["../external/sealed.schema.json"] } },
      filters: {
        operationIds: [
          "exchangeToken",
          "revokeToken",
          "requestToolCall",
          "readToolCall",
          "readApproval",
          "answerApproval",
          "openSession",
          "sendMessage",
          "streamSession",
        ],
        schemas: [
          "TokenRequest",
          "IssuedToken",
          "RevokeRequest",
          "TokenError",
          "ToolCallRequest",
          "ToolCallAccepted",
          "ToolCall",
          "Approval",
          "AnswerRequest",
          "SessionRequest",
          "SessionCreated",
          "MessageRequest",
          "MessageAccepted",
          "SessionEvent",
          "SessionEventKind",
          "InterfaceTree",
          "TreeNode",
          "TreeTravel",
          "TreeAction",
          "ToolFailure",
          "LiveText",
          "Error",
        ],
      },
    },
    output: {
      target: "src/generated/platform.ts",
      client: "fetch",
      mode: "single",
      override: {
        mutator: { path: MUTATORS, name: "platformFetch", extension: ".ts" },
        // The stream's reader takes the raw answer, which it reads as it arrives.
        operations: {
          streamSession: { mutator: { path: MUTATORS, name: "platformStream", extension: ".ts" } },
        },
      },
    },
  },
});
