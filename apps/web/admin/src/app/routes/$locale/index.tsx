import { createFileRoute, redirect } from "@tanstack/react-router";

/** The admin panel has no landing page: `/{locale}` is the overview. */
export const Route = createFileRoute("/$locale/")({
  beforeLoad: ({ context }) => {
    redirect({ href: `/${context.locale}/admin`, replace: true, throw: true });
  },
});
