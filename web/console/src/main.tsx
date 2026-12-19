// console's entry: Aikuora's theme in the person's mode, and the pages.
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { ModeTheme } from "./mode.tsx";
import { makeRouter } from "./router.tsx";

const root = document.getElementById("root");
if (root === null) throw new Error("console's page has no root to draw in");

const router = makeRouter();

createRoot(root).render(
  <StrictMode>
    <ModeTheme>
      <RouterProvider router={router} />
    </ModeTheme>
  </StrictMode>,
);
