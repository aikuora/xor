// `@aikuora/xor`: what a project's code declares. The build is `@aikuora/xor/vite`.

export { connector } from "./connector.ts";
export type {
  Connector,
  ConnectorDeclaration,
  CredentialKind,
  Effect,
  Endpoint,
  EndpointDeclaration,
  Fact,
  Method,
  Travel,
} from "./connector.ts";
export { FORMAT, manifestOf, project } from "./project.ts";
export type { Project } from "./project.ts";
export { tool } from "./tool.ts";
export type { Answer, Call, CallRequest, Tool, ToolDeclaration } from "./tool.ts";
export type { ProjectManifest } from "./generated/project.ts";
