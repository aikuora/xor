// The local run's test model provider, by its control port, which `run.sh ports` names: a test
// scripts a model's answers, releases the one it holds, and reads what the model was asked.

/** The counters an answer tells, each only when present, as rig reads them. */
export interface Usage {
  input_tokens?: number;
  output_tokens?: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
}

/** One answer of a model, as the test model provider's README describes its members. */
export interface Answer {
  text?: string[];
  choices?: { tool: string; input: unknown }[];
  usage?: Usage;
  hold_after?: number;
}

/** A request the model received. */
export interface Asked {
  method: string;
  path: string;
  headers: [string, string][];
  body: string;
}

export class TestModel {
  readonly control: string;
  readonly model: string;

  constructor(control: string, model: string) {
    this.control = control;
    this.model = model;
  }

  /** Queues `answers`, one per request to the model, after any already queued. */
  async script(...answers: Answer[]): Promise<void> {
    const body = JSON.stringify({ model: this.model, answers });
    const headers = { "content-type": "application/json" };
    const answer = await fetch(`${this.control}/script`, { method: "POST", headers, body });
    if (answer.status !== 204) {
      throw new Error(`the test model provider refused the script: ${await answer.text()}`);
    }
  }

  /** Releases the answer the model holds. */
  async release(): Promise<void> {
    const model = encodeURIComponent(this.model);
    const answer = await fetch(`${this.control}/release?model=${model}`, { method: "POST" });
    if (answer.status !== 204) throw new Error(`the model held no answer: ${answer.status}`);
  }

  /** Every request the model received, in order. */
  async requests(): Promise<Asked[]> {
    const answer = await fetch(`${this.control}/requests?model=${encodeURIComponent(this.model)}`);
    const asked: unknown = await answer.json();
    if (!Array.isArray(asked)) throw new Error("the test model provider gave no requests");
    return asked as Asked[];
  }
}
