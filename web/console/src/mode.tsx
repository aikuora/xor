// Aikuora's theme in the mode the person's system asks for, followed as it changes.
import { Theme } from "@aikuora/ui";
import { useSyncExternalStore } from "react";
import type { ReactElement, ReactNode } from "react";

const LIGHT = "(prefers-color-scheme: light)";

function follow(changed: () => void): () => void {
  const query = window.matchMedia(LIGHT);
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
}

const modeNow = (): "light" | "dark" => (window.matchMedia(LIGHT).matches ? "light" : "dark");

export function ModeTheme({ children }: { children: ReactNode }): ReactElement {
  const mode = useSyncExternalStore(follow, modeNow);
  return (
    <Theme name="aikuora" mode={mode} className="min-h-dvh">
      {children}
    </Theme>
  );
}
