// A key once sealed, a system's or a model provider's: its card, and for a system, where the AI
// reaches now that it holds it.
import { ArrowRightGlyph, Button, Status } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { Focus, Heading, You } from "../project/focus.tsx";
import { ReachMap } from "../project/reach.tsx";
import { providerName, whenWords } from "../project/words.ts";
import type { KeyTarget } from "../sealing/info.ts";
import { KeyOf, useEnteredWords } from "./key-card.tsx";
import { keyedOf } from "./keyed.ts";

/** What the page says now: where the next call leaves with the key, and whether the AI is live. */
function sealedWords(
  project: string,
  target: KeyTarget,
  live: boolean,
): { title: string; lead: string } {
  const { name } = target;
  if (target.purpose === "model") {
    return {
      title: `${name}’s key is sealed.`,
      lead: `${project}’s AI asks ${name} for its next answer with this key, added by Xor at the last moment.`,
    };
  }
  return {
    title: `${name}’s key is sealed.${live ? ` ${project}’s AI is live there.` : ""}`,
    lead: `The next call to ${name} leaves with this key, added by Xor at the last moment.`,
  };
}

export function KeySealedPage({ target }: { target: KeyTarget }): ReactElement | null {
  const governed = useProject();
  const { project, systems } = governed;
  const keyed = keyedOf(governed, target);
  const entered = useEnteredWords(keyed);
  if (keyed === undefined) return null;
  const overview = { to: "/$project", params: { project: project.id } };
  const at = keyed.enteredAt ? whenWords(keyed.enteredAt, project.readAt) : null;
  const system = systems.find((each) => each.name === target.name);
  const connector = target.purpose === "connector";
  const words = sealedWords(project.name, target, system?.reach === "live");
  return (
    <Focus
      context={
        <span>
          {project.name} · {target.name}’s key
        </span>
      }
      back={{ label: "Close", ...overview }}
      end={<You provider={providerName(project.person.issuer)} />}
      decision={
        <Button.Root variant="primary" nativeButton={false} render={<Link {...overview} />}>
          Go to Overview
          <Button.Icon>
            <ArrowRightGlyph />
          </Button.Icon>
        </Button.Root>
      }
    >
      <Status.Mark status="success" size="xl" />
      <Heading eyebrow={at ? `Sealed ${at}` : "Sealed"} lead={words.lead}>
        {words.title}
      </Heading>
      <KeyOf
        keyed={keyed}
        state="sealed"
        details={
          <>
            {entered} It can’t be shown again: only replaced, or revoked.
            <br />
            Nothing in this browser kept it. The field was cleared the moment it was sealed.
          </>
        }
      />
      {connector ? (
        <div className="rounded-ui-lg bg-surface-1 px-ui-4 py-ui-5 shadow-ui-1 sm:px-ui-5">
          <ReachMap
            name={project.name}
            systems={systems}
            project={project.id}
            legend={false}
            focus={target.name}
          />
        </div>
      ) : null}
    </Focus>
  );
}
