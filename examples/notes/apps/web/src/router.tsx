// The app's pages: its home, the chat once the person signed in and the sign-in otherwise; the page
// once they signed out; and the pages the app's server sends a sign-in to when it failed, or when
// the provider could not be reached. Each asks the app's server who is signed in before it draws.
import { Outlet, createRootRoute, createRoute, createRouter } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { signedIn } from "./api.ts";
import { LiveChat } from "./chat/live-chat.tsx";
import { SignInScreen } from "./sign-in/sign-in-screen.tsx";
import type { Again } from "./sign-in/sign-in-screen.tsx";

/** The app server's address that starts a sign-in at the provider. */
const SIGN_IN = "/sign-in";

const rootRoute = createRootRoute({ loader: signedIn, component: Outlet });

const homeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  component: function Home(): ReactElement {
    const { provider, person } = rootRoute.useLoaderData();
    return person ? (
      <LiveChat person={person} />
    ) : (
      <SignInScreen provider={provider} signIn={SIGN_IN} />
    );
  },
});

/** A page at `path` that asks the person to sign in again, saying why. */
function againRoute<const P extends string>(path: P, again: Again) {
  return createRoute({
    getParentRoute: () => rootRoute,
    path,
    component: function Again(): ReactElement {
      const { provider } = rootRoute.useLoaderData();
      return <SignInScreen provider={provider} signIn={SIGN_IN} again={again} />;
    },
  });
}

const routeTree = rootRoute.addChildren([
  homeRoute,
  againRoute("signed-out", "signed_out"),
  againRoute("sign-in-failed", "failed"),
  againRoute("sign-in-unavailable", "unavailable"),
]);

export function makeRouter() {
  return createRouter({ routeTree, defaultPendingMinMs: 0 });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof makeRouter>;
  }
}
