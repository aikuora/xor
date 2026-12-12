// The `add_note` tool of the end-to-end test: it takes `{"text": ...}`, asks the notes API to
// create that note through its run's one call, and returns the API's answer as its output.
// A failure is thrown as a string, which ComponentizeJS turns into the export's `err`.

import { call } from "xor:tool/connector@0.1.0";

const CREATED = 201;

function textOf(input: string): string {
  let parsed: unknown;
  try {
    parsed = JSON.parse(input);
  } catch {
    throw "the input is not JSON";
  }
  if (typeof parsed !== "object" || parsed === null || !("text" in parsed)) {
    throw 'the input must be {"text": string}';
  }
  const { text } = parsed;
  if (typeof text !== "string" || text.length === 0) {
    throw "the note's text must be a non-empty string";
  }
  return text;
}

export function run(input: string): string {
  const body = JSON.stringify({ text: textOf(input) });
  let answer;
  try {
    answer = call("POST", "/notes", body);
  } catch (error) {
    const payload: unknown =
      typeof error === "object" && error !== null && "payload" in error ? error.payload : undefined;
    throw typeof payload === "string" ? payload : "the call failed";
  }
  if (answer.status !== CREATED) {
    throw `the notes API answered ${answer.status}`;
  }
  return answer.body;
}
