// Every section's frame: one bar across the top with the project, its sections, the inbox with
// how many things need the person, and the person's menu; then the section, as a document.
import { AppBar, Button, Count, InboxGlyph, Menu, PersonGlyph, Tile } from "@aikuora/ui";
import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import type { ReactElement, ReactNode } from "react";

import { signOut } from "../api/generated/platform.ts";
import { Inbox } from "../inbox/inbox.tsx";
import { useProject } from "./context.ts";
import { XorMark } from "./xor-mark.tsx";
import { providerName } from "./words.ts";

export type Section = "overview" | "systems" | "versions" | "apps";

const SECTIONS: {
  id: Section;
  label: string;
  to: "/$project" | "/$project/systems" | "/$project/versions" | "/$project/apps";
}[] = [
  { id: "overview", label: "Overview", to: "/$project" },
  { id: "systems", label: "Systems", to: "/$project/systems" },
  { id: "versions", label: "Versions", to: "/$project/versions" },
  { id: "apps", label: "Apps", to: "/$project/apps" },
];

function PersonMenu(): ReactElement {
  const { project } = useProject();
  const navigate = useNavigate();
  const leave = async () => {
    await signOut(project.id, {});
    await navigate({ to: "/$project", params: { project: project.id }, reloadDocument: true });
  };
  return (
    <Menu.Root>
      <Menu.Trigger
        render={<Button.Root variant="ghost" size="sm" square aria-label="You, project admin" />}
      >
        <Tile.Root shape="round" size="xs">
          <PersonGlyph />
        </Tile.Root>
      </Menu.Trigger>
      <Menu.Popup align="end" className="w-3xs">
        <div className="flex flex-col gap-ui-1 px-ui-3 pt-ui-2 pb-ui-2">
          <span className="text-nav text-ink">You</span>
          <span className="text-meta text-muted">
            Project admin of {project.name} · signed in with {providerName(project.person.issuer)}
          </span>
        </div>
        <Menu.Separator />
        <Menu.Item onClick={() => void leave()}>Sign out</Menu.Item>
      </Menu.Popup>
    </Menu.Root>
  );
}

function InboxButton({ count, onOpen }: { count: number; onOpen: () => void }): ReactElement {
  return (
    <Button.Root
      variant="ghost"
      size="sm"
      onClick={onOpen}
      className={count > 0 ? "text-ink" : undefined}
      aria-label={count > 0 ? `Inbox, ${count} need you` : "Inbox"}
    >
      <InboxGlyph />
      <span className="max-sm:hidden">Inbox</span>
      {count > 0 ? <Count.Root attention>{count}</Count.Root> : null}
    </Button.Root>
  );
}

export function Shell({
  section,
  children,
}: {
  section: Section | null;
  children: ReactNode;
}): ReactElement {
  const { project, needs } = useProject();
  const [inbox, setInbox] = useState(false);
  return (
    <div className="min-h-dvh bg-bg text-ink">
      <AppBar.Root>
        <AppBar.Brand>
          <XorMark title="Xor" />
          <AppBar.Divider />
          <AppBar.Name>{project.name}</AppBar.Name>
        </AppBar.Brand>
        <AppBar.Nav aria-label="Sections">
          {SECTIONS.map((item) => (
            <AppBar.Item
              key={item.id}
              current={section === item.id}
              render={
                <Link
                  to={item.to}
                  params={{ project: project.id }}
                  activeOptions={{ exact: item.id === "overview" }}
                />
              }
            >
              {item.label}
            </AppBar.Item>
          ))}
        </AppBar.Nav>
        <AppBar.Tools>
          <InboxButton count={needs.length} onOpen={() => setInbox(true)} />
          <PersonMenu />
        </AppBar.Tools>
      </AppBar.Root>
      <Inbox open={inbox} onOpenChange={setInbox} />
      <main className="mx-auto box-border flex w-full max-w-6xl flex-col gap-ui-6 px-ui-4 pt-ui-6 pb-ui-9 md:px-ui-6 md:pt-ui-7">
        {children}
      </main>
    </div>
  );
}
