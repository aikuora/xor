// The overview's headline in each moment: what the AI does now, and what it waits on.
import type { ProjectData } from "../project/data.ts";
import type { Need, System } from "../project/model.ts";
import { counted, listWords, whenWords } from "../project/words.ts";

export interface Headline {
  title: string;
  lead: string;
}

export function firstWords(project: ProjectData, systems: System[], now: Date): Headline {
  const waiting = project.waiting;
  const deployed = project.versions.find(
    (version) => version.version_id === waiting?.version_id,
  )?.deployed_at;
  const asked = listWords(
    systems.filter((system) => system.waiting.length > 0).map((system) => system.name),
  );
  const when = deployed ? ` ${whenWords(deployed, now)}` : "";
  return {
    title: `${project.name}’s AI is waiting for you.`,
    lead: `Version ${waiting?.version ?? 1} was deployed${when}. It asks to reach ${asked}. Nothing can happen until you approve it and give Xor the keys it needs.`,
  };
}

/** What waiting stops, said by what each need holds back. */
export function needsWords(project: ProjectData, systems: System[], needs: Need[]): Headline {
  const review = needs.find((need) => need.kind === "review");
  const keyless = needs.flatMap((need) => (need.kind === "key" ? [need.system] : []));
  const parts = [
    ...(review ? [`do what version ${review.version} asks`] : []),
    ...(keyless.length > 0 ? [`reach ${listWords(keyless)}, which has no key`] : []),
  ];
  const working = systems.some((system) => system.actions.length > 0 && system.keyState === "live");
  return {
    title: needs.length === 1 ? "1 thing needs you." : `${needs.length} things need you.`,
    lead: `Until you act, ${project.name}’s AI can’t ${listWords(parts)}.${working ? " What it was approved to do keeps working." : ""}`,
  };
}

export function normalWords(project: ProjectData, systems: System[]): Headline {
  const live = systems.filter((system) => system.reach === "live");
  return {
    title: `${project.name}’s AI is live in ${counted(live.length, "system")}. Nothing needs you.`,
    lead: "Every call it makes passes through Xor, which checks it was approved and adds the key at the last moment.",
  };
}

function deployedWords(project: ProjectData, id: string | undefined): string {
  const version = project.versions.find((each) => each.version_id === id);
  return version ? ` · deployed ${whenWords(version.deployed_at, project.readAt)}` : "";
}

function approvedWords(project: ProjectData, id: string | undefined): string {
  const approved = project.versions.find((each) => each.version_id === id)?.approved_at;
  return approved ? `Approved ${whenWords(approved, project.readAt)}.` : "It asked nothing new.";
}

/** The newest version in one line, and whether what it asks waits. */
export function versionWords(project: ProjectData): {
  title: string;
  detail: string;
  waits: boolean;
} {
  const id = project.waiting?.version_id;
  const count = project.waiting?.changes.length ?? 0;
  const waits = count > 0;
  const title = `Version ${project.waiting?.version ?? ""} ${waits ? "arrived" : "is running"}${deployedWords(project, id)}`;
  const detail = waits
    ? `${counted(count, "change")} wait${count === 1 ? "s" : ""} for you`
    : approvedWords(project, id);
  return { title, detail, waits };
}

/** What waits for the person, as the overview's figure says it: "Version 2 and 1 key". */
export function waitingWords(needs: Need[]): string {
  const review = needs.find((need) => need.kind === "review");
  const keys = needs.filter((need) => need.kind === "key").length;
  const parts = [
    ...(review ? [`Version ${review.version}`] : []),
    ...(keys > 0 ? [counted(keys, "key")] : []),
  ];
  return parts.length === 0 ? "Nothing left undecided" : listWords(parts);
}
