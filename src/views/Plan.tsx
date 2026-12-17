import Lamp from "../components/Lamp";
import type { EngineStatus, Hardware, ModelEntry } from "../lib/types";

type TierPlan = {
  tier: number;
  name: string;
  ctx: number;
  layers: number;
  slots: number;
  models: number;
  installed: number;
};

function tiersFrom(models: ModelEntry[]): TierPlan[] {
  const plans = new Map<number, TierPlan>();
  for (const model of models) {
    const plan = plans.get(model.tier) ?? {
      tier: model.tier,
      name: model.tier_name,
      ctx: model.ctx,
      layers: model.gpu_layers,
      slots: model.slots,
      models: 0,
      installed: 0,
    };
    plan.models += 1;
    if (model.installed) plan.installed += 1;
    plans.set(model.tier, plan);
  }
  return [...plans.values()].sort((a, b) => a.tier - b.tier);
}

/** The plan page: the tier the engine runs at and what each tier may use. */
export default function PlanView({
  hardware,
  engine,
  models,
}: {
  hardware: Hardware | null;
  engine: EngineStatus | null;
  models: ModelEntry[];
}) {
  const tiers = tiersFrom(models);
  const current = engine?.tier ?? hardware?.tier ?? null;
  const currentTier = tiers.find((tier) => tier.tier === current);
  const dropped = engine !== null && hardware !== null && engine.tier !== hardware.tier;

  return (
    <section className="mx-auto w-full max-w-3xl px-8 py-10">
      <h1 className="text-title font-medium tracking-[-0.01em]">Plan</h1>
      <p className="mt-1 max-w-xl text-note leading-relaxed text-ink-soft">
        NanoMind sizes the model, context window and parallel slots to this machine. The
        tier is picked once from the hardware probe; the governor can drop one tier at a
        time while you use it.
      </p>

      <div className="mt-6 rounded-panel border border-line bg-surface p-6">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <span className="flex items-center gap-2 font-mono text-note">
            <Lamp />T{current ?? "—"}
          </span>
          <h2 className="text-body font-medium">
            {currentTier?.name ?? hardware?.tier_name ?? "probing"}
          </h2>
          {dropped && (
            <span className="text-meta text-warn">
              dropped this session from T{hardware?.tier}
            </span>
          )}
        </div>
        <p className="mt-1.5 text-note leading-relaxed text-ink-soft">
          {hardware?.summary ?? "Waiting for the hardware probe."}
        </p>

        <dl className="mt-5 grid grid-cols-2 gap-x-6 gap-y-4 sm:grid-cols-4">
          <Spec
            label="Context"
            value={currentTier ? `${currentTier.ctx.toLocaleString()} tok` : "—"}
          />
          <Spec
            label="GPU layers"
            value={
              currentTier
                ? currentTier.layers > 0
                  ? String(currentTier.layers)
                  : "CPU only"
                : "—"
            }
          />
          <Spec label="Slots" value={currentTier ? String(currentTier.slots) : "—"} />
          <Spec label="Backend plan" value={hardware?.backend ?? "—"} />
        </dl>

        {/* The plan is not a claim about serving: with the CPU-only sidecar the
            offload flags are skipped and the tier's model and context stay. */}
        {engine?.backend === "cpu" && currentTier && currentTier.layers > 0 && (
          <p className="mt-4 text-meta leading-relaxed text-ink-muted">
            Serving on the CPU: the active engine build reports no GPU device, so the
            tier's offload is skipped. The model, context and slots are unchanged.
            Download a GPU pack (Vulkan, or CUDA for NVIDIA cards) in Settings → Engine to
            try the GPU.
          </p>
        )}
      </div>

      <h2 className="mt-10 text-note font-medium">All tiers</h2>
      <div className="mt-3 overflow-x-auto">
        <table className="w-full border-collapse text-note">
          <thead>
            <tr className="border-y border-line font-mono text-meta text-ink-muted">
              <th className="py-2.5 pr-3 text-left font-normal">Tier</th>
              <th className="py-2.5 pr-3 text-left font-normal">Name</th>
              <th className="py-2.5 pr-3 text-right font-normal">Context</th>
              <th className="py-2.5 pr-3 text-right font-normal">GPU layers</th>
              <th className="py-2.5 pr-3 text-right font-normal">Slots</th>
              <th className="py-2.5 text-right font-normal">Installed</th>
            </tr>
          </thead>
          <tbody>
            {tiers.map((tier) => {
              const mine = tier.tier === current;
              return (
                <tr
                  key={tier.tier}
                  className={`border-b border-line ${mine ? "text-ink" : "text-ink-soft"}`}
                >
                  <td className="py-2.5 pr-3">
                    <span className="flex items-center gap-2 font-mono">
                      {mine ? <Lamp /> : <span className="size-1.5 shrink-0" />}T
                      {tier.tier}
                    </span>
                  </td>
                  <td className="py-2.5 pr-3">
                    {tier.name}
                    {mine && (
                      <span className="ml-2 font-mono text-meta text-ink-muted">
                        this machine
                      </span>
                    )}
                  </td>
                  <td className="tnum py-2.5 pr-3 text-right font-mono">
                    {tier.ctx.toLocaleString()}
                  </td>
                  <td className="tnum py-2.5 pr-3 text-right font-mono">
                    {tier.layers > 0 ? tier.layers : "off"}
                  </td>
                  <td className="tnum py-2.5 pr-3 text-right font-mono">{tier.slots}</td>
                  <td className="tnum py-2.5 text-right font-mono">
                    {tier.installed}/{tier.models}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      <h2 className="mt-10 text-note font-medium">When the governor steps in</h2>
      <dl className="mt-3 divide-y divide-line border-y border-line">
        <Row label="Ease" value="above 75 °C, threads cut in half" />
        <Row
          label="Drop a tier"
          value="above 80 °C, or below the tier speed or memory floor"
        />
        <Row label="Pause" value="above 85 °C, or below 20 % on battery" />
        <Row label="No sensor" value="decode fell to half the previous reading" />
        <Row label="Sample" value="every 30 seconds" />
      </dl>
      <p className="mt-4 text-meta leading-relaxed text-ink-muted">
        One condition acts once, so restarting the engine by hand is respected. A drop
        needs a downloaded model on the smaller tier; without one the engine stops and
        says so.
      </p>
    </section>
  );
}

function Spec({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-meta text-ink-muted">{label}</dt>
      <dd className="tnum mt-1 font-mono text-body">{value}</dd>
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-6 py-2">
      <dt className="shrink-0 text-note text-ink-muted">{label}</dt>
      <dd className="tnum text-right font-mono text-note">{value}</dd>
    </div>
  );
}
