export type HydrationCallback = (
  id: number[],
  data: Uint8Array,
  debug_types: string[] | null,
  debug_locations: string[] | null
) => void;
