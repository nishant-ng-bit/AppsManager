import type { SafetyTier } from "../lib/types";

/**
 * How every safety verdict is rendered.
 *
 * The words are chosen to be plain: "Protected" says the app will not let you do it,
 * "risky" says it will but you should read first, "safe" is a claim we only make when we can
 * back it up. Nothing here says "critical" or "danger", which describe a feeling rather than
 * a consequence.
 */
const LABELS: Record<SafetyTier, string> = {
  protected: "Protected",
  risky: "Review first",
  safe: "Lower risk",
};

export function TierChip({ tier }: { tier: SafetyTier }) {
  return <span className={`tier tier-${tier}`}>{LABELS[tier]}</span>;
}
