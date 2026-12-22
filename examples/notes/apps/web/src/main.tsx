// The app's entry: its pages, in `@aikuora/ui`'s neutral theme.
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { makeRouter } from "./router.tsx";

const root = document.getElementById("root");
if (root === null) throw new Error("the app's page has no root to draw in");

createRoot(root).render(
  <StrictMode>
    <RouterProvider router={makeRouter()} />
  </StrictMode>,
);
