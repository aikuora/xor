// The project a section draws, read once by its route for every section under it.
import { createContext, use } from "react";

import type { ProjectData } from "./data.ts";
import type { Moment, Need, System } from "./model.ts";

export interface Governed {
  project: ProjectData;
  systems: System[];
  needs: Need[];
  moment: Moment;
  /** Reads the project again, after an act changed it. */
  reload: () => Promise<void>;
}

export const ProjectContext = createContext<Governed | null>(null);

export function useProject(): Governed {
  const governed = use(ProjectContext);
  if (governed === null) throw new Error("a section is drawn outside its project");
  return governed;
}
