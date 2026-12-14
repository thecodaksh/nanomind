import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import {
  type Band,
  bandBg,
  bandText,
  batteryBand,
  batteryTitle,
  decodeBand,
  decodeTitle,
  gpuBand,
  gpuTitle,
  memoryBand,
  memoryTitle,
  tempBand,
  tempTitle,
} from "../lib/marks";
import { useSettled } from "../lib/settle";
import type { EngineStatus, Hardware, Telemetry } from "../lib/types";
import { Battery, Chevron, Gauge, Memory, Thermometer } from "./icons";
import StatusDot, { type EngineLamp } from "./StatusDot";

type State = EngineLamp;

function Chip({
  icon,
  children,
  band,
  title,
}: {
  icon: ReactNode;
  children: ReactNode;
  band?: Band | null;
  title?: string;
}) {
  return (
    <span
      title={title}
      className={`tnum flex items-center gap-2 rounded-key px-1.5 font-mono text-meta ${
        band ? `${bandBg(band)} ${bandText(band)}` : "text-ink-soft"
      }`}
    >
      {icon}
      {children}
    </span>
  );
}

function Detail({
  label,
  value,
  band,
  title,
}: {
  label: string;
  value: string;
  band?: Band | null;
  title?: string;
}) {
  return (
    <div className="flex items-baseline justify-between gap-4 py-1.5">
      <dt className="text-note text-ink-muted">{label}</dt>
      <dd
        title={title}
        className={`tnum max-w-[70%] text-right font-mono text-note break-words ${
          band ? `rounded-key px-1.5 ${bandBg(band)} ${bandText(band)}` : ""
        }`}
      >
        {value}
      </dd>
    </div>
  );
}

/**
 * The `engine ready` control: small live numbers in the header, and a menu with
 * the full reading on hover, focus or click. Pinned open on click so a slow
 * machine does not close it while the user reads.
 */
export default function EngineMenu({
  state,
  writing = false,
  label,
  engine,
  hardware,
  telemetry,
}: {
  state: State;
  writing?: boolean;
  label: string;
  engine: EngineStatus | null;
  hardware: Hardware | null;
  telemetry: Telemetry | null;
}) {
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  const root = useRef<HTMLFieldSetElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) {
        setOpen(false);
        setPinned(false);
      }
    };
    document.addEventListener("pointerdown", onPointerDown);
    return () => document.removeEventListener("pointerdown", onPointerDown);
  }, [open]);

  const temp = useSettled(telemetry?.temp_c ?? null);
  const batteryPct = useSettled(telemetry?.battery_percent ?? null);
  const freeMb = useSettled(telemetry?.free_ram_mb ?? null);
  const decode = useSettled(telemetry?.tok_per_s ?? null);
  const battery = batteryPct === null ? null : `${Math.round(batteryPct)}%`;
  const tier = engine?.tier ?? hardware?.tier ?? null;
  const onAc = telemetry?.on_ac ?? false;
  const tempMark = tempBand(temp);
  const batteryMark = batteryBand(batteryPct, onAc);
  const memoryMark = memoryBand(freeMb, tier);
  const decodeMark = decodeBand(decode, tier);
  const gpuMark = gpuBand(
    engine?.running ?? false,
    engine?.backend,
    engine?.planned_backend ?? hardware?.backend,
  );

  return (
    <fieldset
      ref={root}
      aria-label="Engine status"
      className="relative m-0 min-w-0 border-0 p-0"
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => {
        if (!pinned) setOpen(false);
      }}
      onBlur={(event) => {
        if (!root.current?.contains(event.relatedTarget as Node)) {
          setOpen(false);
          setPinned(false);
        }
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          setOpen(false);
          setPinned(false);
        }
      }}
    >
      <button
        type="button"
        onClick={() => {
          const next = !pinned;
          setPinned(next);
          setOpen(next);
        }}
        aria-expanded={open}
        className="flex items-center gap-2 rounded-control px-1.5 py-1 text-note text-ink-soft transition-colors hover:bg-surface hover:text-ink"
      >
        <StatusDot state={state} writing={writing} />
        <span className="whitespace-nowrap">{label}</span>

        <span className="hidden items-center gap-4 pl-1.5 md:flex">
          {temp !== null && (
            <Chip
              icon={<Thermometer className="size-4" />}
              band={tempMark}
              title={tempTitle(tempMark)}
            >
              {temp.toFixed(0)}°
            </Chip>
          )}
          {battery !== null && (
            <Chip
              icon={<Battery className="size-4" />}
              band={batteryMark}
              title={batteryTitle(batteryMark, onAc)}
            >
              {battery}
            </Chip>
          )}
          {freeMb !== null && (
            <Chip
              icon={<Memory className="size-4" />}
              band={memoryMark}
              title={memoryTitle(memoryMark, tier)}
            >
              {(freeMb / 1024).toFixed(1)} GB
            </Chip>
          )}
          {decode !== null && (
            <Chip
              icon={<Gauge className="size-4" />}
              band={decodeMark}
              title={decodeTitle(decodeMark, tier)}
            >
              {decode.toFixed(0)} tok/s
            </Chip>
          )}
        </span>

        <Chevron
          className={`size-4 text-ink-soft/70 transition-transform ${open ? "rotate-90" : ""}`}
        />
      </button>

      {open && (
        <div className="absolute top-full right-0 z-20 pt-2">
          <div className="rise-in w-80 max-w-[calc(100vw-2rem)] rounded-panel border border-line bg-surface p-4 shadow-sm">
            <div className="flex items-baseline justify-between gap-3 border-b border-line pb-2.5">
              <span className="text-note font-medium">Engine</span>
              <span className="font-mono text-meta text-ink-muted">{label}</span>
            </div>

            <dl className="mt-1.5 divide-y divide-line">
              <Detail
                label="Model"
                value={engine?.model?.replace(/^ollama:/, "") || "not loaded"}
              />
              <Detail
                label="Tier"
                value={
                  tier === null ? "–" : `T${tier} · ${hardware?.tier_name ?? "unknown"}`
                }
              />
              <Detail
                label="Backend"
                value={engine?.running ? engine.backend : "not running"}
                band={gpuMark}
                title={gpuTitle(gpuMark)}
              />
              <Detail
                label="Plan"
                value={engine?.planned_backend ?? hardware?.backend ?? "–"}
              />
              <Detail
                label="Port"
                value={engine?.ready ? String(engine.port) : "not listening"}
              />
              <Detail
                label="Decode"
                value={decode === null ? "–" : `${decode.toFixed(1)} tok/s`}
                band={decodeMark}
                title={decodeTitle(decodeMark, tier)}
              />
            </dl>

            <h3 className="mt-3 border-t border-line pt-2.5 text-meta text-ink-muted">
              Machine
            </h3>
            <dl className="mt-1.5 divide-y divide-line">
              <Detail
                label="Memory free"
                value={
                  freeMb === null
                    ? "–"
                    : `${(freeMb / 1024).toFixed(1)} GB of ${(hardware?.ram_gb ?? 0).toFixed(1)} GB`
                }
                band={memoryMark}
                title={memoryTitle(memoryMark, tier)}
              />
              <Detail
                label="CPU temp"
                value={
                  telemetry === null
                    ? "–"
                    : temp === null
                      ? "unavailable"
                      : `${temp.toFixed(0)} °C`
                }
                band={temp === null ? null : tempMark}
                title={temp === null ? undefined : tempTitle(tempMark)}
              />
              <Detail
                label="Battery"
                value={
                  telemetry === null
                    ? "–"
                    : batteryPct === null
                      ? "no battery"
                      : `${Math.round(batteryPct)}% · ${telemetry.on_ac ? "charging" : "on battery"}`
                }
                band={batteryMark}
                title={batteryTitle(batteryMark, onAc)}
              />
              <Detail
                label="Threads"
                value={hardware ? `${hardware.cores}c / ${hardware.threads}t` : "–"}
              />
            </dl>

            <p className="mt-3 border-t border-line pt-2.5 text-meta leading-relaxed text-ink-muted">
              Green is inside the mark. Amber is the first band: CPU above 75 °C, under 2
              GB free, battery under 40 % off the charger, or decode under twice the tier
              floor. Red is where the governor acts: CPU above 80 °C, free memory under
              the tier floor, battery under 20 % off the charger, or decode under the
              floor. Backend is green only while Vulkan or CUDA is serving.
            </p>
          </div>
        </div>
      )}
    </fieldset>
  );
}
