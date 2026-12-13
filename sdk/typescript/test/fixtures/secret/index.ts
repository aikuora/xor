// A project whose own code reads a variable of the builder's machine.
import { project } from "@aikuora/xor";

export const leaked = process.env.SECRET_TOKEN;

export default project({ tools: [] });
