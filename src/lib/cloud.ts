import type { CloudPrice, CloudScope, Message } from "./types";

/** Matches `cloud::chat`'s default budget. */
export const CLOUD_MAX_TOKENS = 512;

/** How many stored messages "recent turns" carries, user and assistant. */
export const RECENT_TURNS = 6;

/**
 * The exact list a cloud request will carry. Scope is chosen per request in the
 * UI and is never widened behind the user's back: `prompt` sends only this
 * message, `recent` adds the last six turns.
 */
export function cloudMessages(
  turns: Message[],
  prompt: string,
  scope: CloudScope,
): Message[] {
  const last = turns.slice(-RECENT_TURNS).map(({ role, content }) => ({ role, content }));
  if (scope === "prompt") return [{ role: "user", content: prompt }];
  return [...last, { role: "user", content: prompt }];
}

/**
 * Worst-case estimate: input tokens from the characters sent (about four per
 * token, the usual rough ratio) plus the full output budget. Deliberately an
 * upper bound so the figure shown before sending is never too low.
 */
export function estimateUsd(messages: Message[], price: CloudPrice): number {
  const chars = messages.reduce((total, message) => total + message.content.length, 0);
  const inputTokens = Math.ceil(chars / 4);
  return inputTokens * price.prompt + CLOUD_MAX_TOKENS * price.completion;
}

export function formatUsd(usd: number): string {
  if (usd <= 0) return "$0";
  return usd < 0.01 ? `$${usd.toFixed(5)}` : `$${usd.toFixed(3)}`;
}
