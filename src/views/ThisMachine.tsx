import Lamp from "../components/Lamp";
import {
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

const TEMP_MIN = 30;
const TEMP_MAX = 95;

function Row({
  label,
  value,
  band,
  title,
}: {
  label: string;
  value: string;
  band?: ReturnType<typeof tempBand>;
  title?: string;
}) {
  return (
    <div className="flex items-baseline justify-between gap-6 py-2">
      <dt className="shrink-0 text-note text-ink-muted">{label}</dt>
      <dd
        title={title}
        className={`tnum text-right font-mono text-note break-words ${
          band ? `rounded-key px-1.5 ${bandBg(band)} ${bandText(band)}` : ""
        }`}
      >
        {value}
      </dd>
    </div>
  );
}

function Figure({
  label,
  value,
  note,
  band,
  title,
}: {
  label: string;
  value: string;
  note: string;
  band?: ReturnType<typeof tempBand>;
  title?: string;
}) {
  return (
    <div title={title} className={`p-4 ${band ? bandBg(band) : "bg-surface"}`}>
      <p className="text-meta text-ink-muted">{label}</p>
      <p
        className={`tnum mt-1.5 font-mono text-title leading-none ${bandText(band ?? null)}`}
      >
        {value}
      </p>
      <p className="mt-2 text-meta leading-snug text-ink-muted">{note}</p>
    </div>
  );
}

/** A hairline scale, 30 to 95 °C, with one mark for the current reading. */
function TempScale({ value }: { value: number | null }) {
  const pct =
    value === null
      ? null
      : Math.min(100, Math.max(0, ((value - TEMP_MIN) / (TEMP_MAX - TEMP_MIN)) * 100));

  return (
    <div className="mt-4">
      <div className="relative h-px w-full bg-line">
        {[0, 25, 50, 75, 100].map((tick) => (
          <span
            key={tick}
            aria-hidden="true"
            className="absolute -top-0.5 h-1 w-px bg-line"
            style={{ left: `${tick}%` }}
          />
        ))}
        {pct !== null && (
          <span
            aria-hidden="true"
            className="absolute -top-1 h-2 w-0.5 -translate-x-1/2 bg-accent"
            style={{ left: `${pct}%` }}
          />
        )}
      </div>
      <div className="mt-2 flex justify-between font-mono text-meta text-ink-muted">
        <span>{TEMP_MIN} °C</span>
        <span>{TEMP_MAX} °C</span>
      </div>
    </div>
  );
}

/** The machine page: what the probe found and what the sensors say right now. */
export default function ThisMachine({
  hardware,
  engine,
  telemetry,
  demo,
}: {
  hardware: Hardware | null;
  engine: EngineStatus | null;
  telemetry: Telemetry | null;
  demo: boolean;
}) {
  const tier = engine?.tier ?? hardware?.tier ?? null;

  const temp = useSettled(telemetry?.temp_c ?? null);
  const free = useSettled(telemetry?.free_ram_mb ?? null);
  const battery = useSettled(telemetry?.battery_percent ?? null);
  const measured = useSettled(telemetry?.tok_per_s ?? null);
  const onAc = telemetry?.on_ac ?? false;
  const tempMark = tempBand(temp);
  const batteryMark = batteryBand(battery, onAc);
  const memoryMark = memoryBand(free, tier);
  const decodeMark = decodeBand(measured, tier);
  const gpuMark = gpuBand(
    engine?.running ?? false,
    engine?.backend,
    engine?.planned_backend ?? hardware?.backend,
  );

  return (
    <section className="mx-auto w-full max-w-3xl px-8 py-10">
      <div className="flex flex-wrap items-baseline justify-between gap-3">
        <div>
          <h1 className="text-title font-medium tracking-[-0.01em]">This machine</h1>
          <p className="mt-1 text-note text-ink-soft">
            {hardware?.summary ?? "Reading hardware…"}
          </p>
        </div>
        {hardware && (
          <span className="flex items-center gap-2 font-mono text-meta text-ink-soft">
            <Lamp />T{tier} · {hardware.tier_name}
          </span>
        )}
      </div>

      <div className="mt-8 grid grid-cols-2 gap-px overflow-hidden rounded-panel border border-line bg-line sm:grid-cols-5">
        <div
          title={temp === null ? undefined : tempTitle(tempMark)}
          className={`col-span-2 p-5 ${temp === null ? "bg-surface" : bandBg(tempMark)}`}
        >
          <p className="text-meta text-ink-muted">CPU temp</p>
          <p
            className={`tnum mt-2 font-mono text-[28px] leading-none ${temp === null ? "" : bandText(tempMark)}`}
          >
            {temp === null ? "—" : `${temp.toFixed(0)} °C`}
          </p>
          <p className="mt-2 text-meta leading-snug text-ink-muted">
            {telemetry === null
              ? "reading"
              : temp === null
                ? "temperature unavailable"
                : "ACPI thermal zone"}
          </p>
          <TempScale value={temp} />
        </div>
        <Figure
          label="Battery"
          value={battery === null ? "—" : `${Math.round(battery)} %`}
          note={
            telemetry === null
              ? "reading"
              : battery === null
                ? "no battery"
                : telemetry.on_ac
                  ? "charging"
                  : "on battery"
          }
          band={batteryMark}
          title={batteryTitle(batteryMark, onAc)}
        />
        <Figure
          label="Memory free"
          value={free === null ? "—" : `${(free / 1024).toFixed(1)} GB`}
          note={free === null ? "reading" : `of ${(hardware?.ram_gb ?? 0).toFixed(1)} GB`}
          band={memoryMark}
          title={memoryTitle(memoryMark, tier)}
        />
        <Figure
          label="Decode"
          value={measured === null ? "—" : measured.toFixed(1)}
          note={measured === null ? "no reply measured" : "tok/s, last reply"}
          band={decodeMark}
          title={decodeTitle(decodeMark, tier)}
        />
      </div>

      <h2 className="mt-10 text-note font-medium">Hardware</h2>
      {hardware ? (
        <dl className="mt-3 divide-y divide-line border-y border-line">
          <Row label="Processor" value={hardware.cpu.replace(/\(R\)|\(TM\)/g, "")} />
          <Row
            label="Cores"
            value={`${hardware.cores} cores / ${hardware.threads} threads`}
          />
          <Row label="Memory" value={`${hardware.ram_gb.toFixed(1)} GB`} />
          <Row label="Graphics" value={hardware.gpu ?? "none detected"} />
          <Row label="NPU" value={hardware.npu ? "present" : "absent"} />
          <Row label="AVX2" value={hardware.avx2 ? "yes" : "no"} />
          <Row label="Backend plan" value={hardware.backend} />
        </dl>
      ) : (
        <p className="mt-3 text-note text-ink-soft">Reading hardware…</p>
      )}

      <h2 className="mt-10 text-note font-medium">Engine</h2>
      <dl className="mt-3 divide-y divide-line border-y border-line">
        <Row
          label="State"
          value={
            engine?.hold === "cooling"
              ? "cooling"
              : engine?.hold === "idle"
                ? "idle"
                : engine?.ready
                  ? "loaded"
                  : engine?.running
                    ? "starting"
                    : engine?.error
                      ? "error"
                      : "stopped"
          }
        />
        <Row
          label="Model"
          value={engine?.model?.replace(/^ollama:/, "") || "not loaded"}
        />
        <Row
          label="Backend"
          value={engine?.running ? engine.backend : "—"}
          band={gpuMark}
          title={gpuTitle(gpuMark)}
        />
        <Row label="Port" value={engine?.ready ? String(engine.port) : "—"} />
        {engine?.error && <Row label="Error" value={engine.error} />}
      </dl>

      <p className="mt-6 text-meta leading-relaxed text-ink-muted">
        Readings are sampled every 30 seconds by the governor and refreshed here every 5
        seconds. The decode figure comes from the last streamed reply. Green is inside the
        mark, amber is the first band, and red is where the governor drops a tier or
        stops. Backend is green only while Vulkan or CUDA is serving.
      </p>

      {demo && (
        <p className="mt-3 text-meta leading-relaxed text-ink-muted">
          Demo data. This is the browser build; the desktop app reads the real sensors.
        </p>
      )}
    </section>
  );
}
