// What stands for each party on a map or a flow: the project's AI, Xor in the middle, and each
// system by its name's first letter, drawn in the theme, never in a brand's colors.
import { SparkGlyph, Tile } from "@aikuora/ui";
import type { TileRootProps } from "@aikuora/ui";
import type { ReactElement } from "react";

import { XorMark } from "./xor-mark.tsx";

type Size = TileRootProps["size"];

export function SystemTile({
  name,
  size,
  status,
}: {
  name: string;
  size?: Size;
  status?: TileRootProps["status"];
}): ReactElement {
  return (
    <Tile.Root size={size} status={status}>
      <span className="font-ui font-semibold uppercase">{name.charAt(0)}</span>
    </Tile.Root>
  );
}

export function AppTile({ size }: { size?: Size }): ReactElement {
  return (
    <Tile.Root size={size}>
      <SparkGlyph />
    </Tile.Root>
  );
}

export function GateTile({ size }: { size?: Size }): ReactElement {
  return (
    <Tile.Root size={size}>
      <XorMark className={size === "lg" || size === "xl" ? "size-7" : "size-5"} />
    </Tile.Root>
  );
}
