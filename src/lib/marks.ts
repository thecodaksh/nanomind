/**
 * The same limits the governor acts on (`governor.rs`), plus one earlier
 * memory mark so the reading changes color before the floor is already breached.
 * Green is inside the mark, amber is the first band, red is where the
 * governor drops a tier or stops.
 */

export type Band = "ok" | "warn" | "hot";

/** Free-memory floor, MB, for T0–T4. Unknown tiers use T4. */
const RAM_FLOOR_MB = [200, 400, 500, 600, 700] as const;
/** Decode floor, tok/s, for T0–T4. */
const TOK_FLOOR = [3, 4, 5, 6, 7] as const;
/** Amber starts here, before the tier floor. */
const RAM_TIGHT_MB = 2048;

function tierIndex(tier: number | null): number {
  if (tier === null || tier < 0) return 1;
  return Math.min(4, tier);
}

export function ramFloorMb(tier: number | null): number {
  return RAM_FLOOR_MB[tierIndex(tier)] ?? RAM_FLOOR_MB[1];
}

export function tokFloor(tier: number | null): number {
  return TOK_FLOOR[tierIndex(tier)] ?? TOK_FLOOR[1];
}

export function memoryBand(freeMb: number | null, tier: number | null): Band | null {
  if (freeMb === null) return null;
  if (freeMb < ramFloorMb(tier)) return "hot";
  if (freeMb < RAM_TIGHT_MB) return "warn";
  return "ok";
}

/** Governor eases above 75 °C and drops a tier above 80 °C. */
export function tempBand(celsius: number | null): Band | null {
  if (celsius === null) return null;
  if (celsius > 80) return "hot";
  if (celsius > 75) return "warn";
  return "ok";
}

/**
 * The governor pauses under 20 % and off the charger. Amber is on battery
 * under 40 %, or under 20 % while still charging.
 */
export function batteryBand(percent: number | null, onAc: boolean): Band | null {
  if (percent === null) return null;
  if (!onAc && percent < 20) return "hot";
  if (percent < 20 || (!onAc && percent < 40)) return "warn";
  return "ok";
}

/** Red under the tier floor. Amber under twice that floor. */
export function decodeBand(tokPerS: number | null, tier: number | null): Band | null {
  if (tokPerS === null) return null;
  const floor = tokFloor(tier);
  if (tokPerS < floor) return "hot";
  if (tokPerS < floor * 2) return "warn";
  return "ok";
}

/**
 * There is no GPU-load sensor. The mark is whether a Vulkan or CUDA plan is
 * actually serving. A CPU plan has no mark.
 */
export function gpuBand(
  running: boolean,
  backend: string | null | undefined,
  planned: string | null | undefined,
): Band | null {
  if (!running || !backend) return null;
  const wanted = planned === "vulkan" || planned === "cuda";
  const serving = backend === "vulkan" || backend === "cuda";
  if (serving) return "ok";
  if (wanted) return "warn";
  return null;
}

export function bandBg(band: Band | null): string {
  if (band === "ok") return "bg-accent-soft";
  if (band === "warn") return "bg-warn-soft";
  if (band === "hot") return "bg-danger-soft";
  return "";
}

export function tempTitle(band: Band | null): string | undefined {
  if (band === "hot")
    return "Above 80 °C. The governor drops a tier, and stops above 85 °C.";
  if (band === "warn") return "Above 75 °C. The next start uses half the cores.";
  if (band === "ok") return "Under 75 °C.";
  return undefined;
}

export function memoryTitle(band: Band | null, tier: number | null): string | undefined {
  if (band === "hot") return `Under ${ramFloorMb(tier)} MB free, this tier's floor.`;
  if (band === "warn") return "Under 2 GB free.";
  if (band === "ok") return "At least 2 GB free.";
  return undefined;
}

export function batteryTitle(band: Band | null, onAc: boolean): string | undefined {
  if (band === "hot") return "Under 20 % and off the charger. The governor pauses.";
  if (band === "warn")
    return onAc ? "Under 20 %, still charging." : "Under 40 % and off the charger.";
  if (band === "ok") return onAc ? "Charging, or above 40 %." : "Above 40 %.";
  return undefined;
}

export function decodeTitle(band: Band | null, tier: number | null): string | undefined {
  const floor = tokFloor(tier);
  if (band === "hot") return `Under ${floor} tok/s, this tier's floor.`;
  if (band === "warn") return `Under ${floor * 2} tok/s.`;
  if (band === "ok") return `At least ${floor * 2} tok/s.`;
  return undefined;
}

export function gpuTitle(band: Band | null): string | undefined {
  if (band === "warn") return "The plan asked for a GPU. The server is on the CPU.";
  if (band === "ok") return "Vulkan or CUDA is serving.";
  return undefined;
}

export function bandText(band: Band | null): string {
  if (band === "ok") return "text-accent";
  if (band === "warn") return "text-warn";
  if (band === "hot") return "text-danger";
  return "";
}
