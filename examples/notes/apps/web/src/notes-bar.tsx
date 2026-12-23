// The app's bar: its name, and who is signed in, with signing out.
import { AppBar, Button, Menu, PenGlyph, PersonGlyph, Tile } from "@aikuora/ui";
import type { ReactElement } from "react";

import type { Person } from "./chat/conversation.ts";

export function NotesBar({
  person,
  onSignOut,
}: {
  person?: Person;
  onSignOut?: () => void;
}): ReactElement {
  return (
    <AppBar.Root className="sticky top-0 z-10">
      <AppBar.Brand>
        <Tile.Root size="sm" look="accent">
          <PenGlyph />
        </Tile.Root>
        <AppBar.Name>Notes</AppBar.Name>
      </AppBar.Brand>
      {person ? (
        <AppBar.Tools>
          <Menu.Root>
            <Menu.Trigger
              render={
                <Button.Root variant="ghost" size="sm" aria-label={`${person.email}, signed in`} />
              }
            >
              <span className="max-sm:hidden">{person.email}</span>
              <Tile.Root shape="round" size="xs">
                <PersonGlyph />
              </Tile.Root>
            </Menu.Trigger>
            <Menu.Popup align="end">
              <Menu.Item onClick={onSignOut}>Sign out</Menu.Item>
            </Menu.Popup>
          </Menu.Root>
        </AppBar.Tools>
      ) : null}
    </AppBar.Root>
  );
}
