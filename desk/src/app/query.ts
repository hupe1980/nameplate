import { keepPreviousData, QueryClient } from "@tanstack/react-query";

// A travelling planner moves the Stichtag a lot: the last answer stays on screen
// until the next one arrives, so the page does not blink.
export const queries = new QueryClient({
  defaultOptions: {
    queries: { staleTime: 30_000, placeholderData: keepPreviousData, retry: 1 },
  },
});
