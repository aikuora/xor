// Where the project's AI reaches: from the app, through Xor, to each system, each line drawn by
// its state. Its words say the state of each system as the person needs it.
import { ConnectionMap } from "@aikuora/ui";
import type { ConnectionMapTarget } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import type { System } from "./model.ts";
import { AppTile, GateTile, SystemTile } from "./tiles.tsx";

const STATE_LABELS: Record<System["reach"], string> = {
  live: "Live",
  waiting: "Waits for you",
  pending: "Waits for you",
  blocked: "No key",
  off: "Nothing approved",
};

/** What a system's line says: what it carries now. */
function onLineOf(system: System): string {
  if (system.reach === "pending") return "Not approved yet";
  if (system.reach === "waiting") return "Something new waits";
  if (system.reach === "blocked") return "Stopped at Xor";
  return system.reach === "live" ? "Ready" : "No calls";
}

function captionOf(system: System): string {
  return system.host ?? "Its address comes with its first version";
}

/** The one place the map links a system's page: the router's link keeps the visit in place. */
const pageOf = (project: string, system: string): ReactElement => (
  <Link to="/$project/systems/$connector" params={{ project, connector: system }} />
);

export function targetsOf(
  systems: System[],
  project: string,
  focus?: string,
): ConnectionMapTarget[] {
  return systems.map((system) => ({
    id: system.name,
    name: system.name,
    caption: captionOf(system),
    tile: <SystemTile name={system.name} />,
    state: system.reach,
    stateLabel: STATE_LABELS[system.reach],
    onLine: onLineOf(system),
    render: pageOf(project, system.name),
    focus: focus === system.name,
  }));
}

const LEGEND = [
  { state: "live", label: "Live: calls go through" },
  { state: "waiting", label: "Waits for you" },
  { state: "blocked", label: "Blocked: no key" },
] as const;

export function ReachMap({
  name,
  systems,
  project,
  legend = true,
  focus,
}: {
  name: string;
  systems: System[];
  project: string;
  legend?: boolean;
  focus?: string;
}): ReactElement {
  return (
    <ConnectionMap.Root
      label={`Where ${name}’s AI reaches`}
      source={{ name, caption: "Its AI asks to act", tile: <AppTile /> }}
      hub={{ name: "Xor", caption: "Checks every call and holds the keys", tile: <GateTile /> }}
      targets={targetsOf(systems, project, focus)}
      legend={legend ? LEGEND : undefined}
    />
  );
}
