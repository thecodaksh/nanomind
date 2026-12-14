import Lamp, { type Tone } from "./Lamp";

type State = "ready" | "idle" | "cooling" | "starting" | "stopped" | "error";

const TONE: Record<State, Tone> = {
  ready: "accent",
  idle: "quiet",
  cooling: "warn",
  starting: "warn",
  stopped: "quiet",
  error: "danger",
};

export type { State as EngineLamp };

export default function StatusDot({
  state,
  writing = false,
}: {
  state: State;
  writing?: boolean;
}) {
  return <Lamp tone={TONE[state]} writing={writing} />;
}
