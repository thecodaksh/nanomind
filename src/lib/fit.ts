const GIB = 1_073_741_824;

/** A catalog model starts when its tier is at or under the plan the engine will use. */
export function planFits(modelTier: number, planTier: number | null): boolean {
  return planTier === null || modelTier <= planTier;
}

/**
 * Ollama and local files have no tier, so they still start. A file past three
 * quarters of RAM is only marked.
 */
export function fileFits(bytes: number, ramGb: number | null): boolean {
  if (ramGb === null || ramGb <= 0) return true;
  return bytes / GIB <= ramGb * 0.75;
}
