import { useEffect, useRef, useState } from "react";
import * as api from "../lib/api";
import type {
  Action,
  Item,
  OutputLine,
  PreparedPlan,
  RemovalOptions,
} from "../lib/types";
import { formatBytes, formatCount } from "../lib/format";
import "./RemoveDialog.css";

/**
 * The uninstall flow, end to end.
 *
 * Three steps, because each answers a question the user genuinely has and conflating them
 * produced the old "here is a command, good luck" experience:
 *
 * 1. **What happens to my data?** Asked in the ecosystem's own terms — apt keeps `/etc`
 *    configuration, snapd keeps a restorable snapshot, Docker keeps volumes. A generic
 *    "also delete data?" checkbox would have to lie about at least one of them.
 * 2. **What exactly will be removed?** The package manager's own simulation, or a blocked
 *    verdict when the gate refuses.
 * 3. **What happened?** Live output, then a plain result.
 *
 * The command is always visible, but it is never something the user has to type.
 */
type Step = "choose" | "review" | "running" | "done";

interface Props {
  item: Item;
  onClose: () => void;
  /** Called after a successful run so the caller can drop its stale selection. */
  onCompleted: () => void;
}

export function RemoveDialog({ item, onClose, onCompleted }: Props) {
  const [step, setStep] = useState<Step>("choose");
  const [options, setOptions] = useState<RemovalOptions | null>(null);
  const [prepared, setPrepared] = useState<PreparedPlan | null>(null);
  const [lines, setLines] = useState<OutputLine[]>([]);
  const [succeeded, setSucceeded] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const logRef = useRef<HTMLPreElement | null>(null);

  // Load the choices first. An item with no data distinction goes straight to the simulation,
  // because asking a question with one answer is just an extra click.
  useEffect(() => {
    let live = true;
    api
      .removalOptions(item.id)
      .then((opts) => {
        if (!live) return;
        setOptions(opts);
        if (!opts.purge) void simulate(opts.keep.action);
      })
      .catch((e) => live && (setError(String(e)), setStep("review")));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [item.id]);

  // Cancelling must invalidate the token, or a plan could be run after the user backed out.
  useEffect(
    () => () => {
      if (prepared?.id) void api.cancelPlan(prepared.id);
    },
    [prepared?.id],
  );

  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight });
  }, [lines]);

  // Subscribed for the dialog's whole lifetime rather than only while a command runs.
  // Tauri delivers events to the webview asynchronously, so unsubscribing the moment
  // `execute` resolves would race the last few lines — including the one reporting the exit
  // status, which is the line the user most wants to see.
  useEffect(
    () => api.onActionOutput((line) => setLines((prev) => [...prev, line])),
    [],
  );

  async function simulate(action: Action) {
    setError(null);
    setStep("review");
    setPrepared(null);
    try {
      setPrepared(await api.planAction(item.id, action));
      setStep("review");
    } catch (e) {
      setError(String(e));
      setStep("review");
    }
  }

  async function run() {
    const id = prepared?.id;
    if (!id) return;

    setStep("running");
    setLines([]);
    try {
      const outcome = await api.execute(id);
      setSucceeded(outcome.succeeded);
      if (outcome.succeeded) onCompleted();
    } catch (e) {
      setError(String(e));
      setSucceeded(false);
    } finally {
      // The token is spent whether or not the command worked.
      setPrepared((p) => (p ? { ...p, id: null } : p));
      setStep("done");
    }
  }

  const name = item.display_name ?? item.name;

  return (
    <div
      className="sheet-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={`Remove ${name}`}
      // While something is running there is no safe way to abandon it, so the backdrop stops
      // dismissing the dialog.
      onClick={step === "running" ? undefined : onClose}
    >
      <div className="sheet" onClick={(e) => e.stopPropagation()}>
        {step === "choose" && options && (
          <ChooseStep
            name={name}
            options={options}
            onPick={(action) => void simulate(action)}
            onCancel={onClose}
          />
        )}

        {step === "choose" && !options && !error && (
          <div className="sheet-body sheet-loading secondary">
            Checking this item…
          </div>
        )}

        {step === "review" && (
          <ReviewStep
            name={name}
            prepared={prepared}
            error={error}
            canGoBack={Boolean(options?.purge)}
            onBack={() => setStep("choose")}
            onConfirm={() => void run()}
            onCancel={onClose}
          />
        )}

        {(step === "running" || step === "done") && (
          <RunStep
            name={name}
            lines={lines}
            logRef={logRef}
            running={step === "running"}
            succeeded={succeeded}
            error={error}
            onClose={onClose}
          />
        )}
      </div>
    </div>
  );
}

/**
 * Step 1: what happens to the data.
 *
 * Presented as two labelled choices rather than a checkbox, so both outcomes are spelled out
 * before either is selected — a "delete data too" tickbox makes the user infer what the
 * unticked state means.
 */
function ChooseStep({
  name,
  options,
  onPick,
  onCancel,
}: {
  name: string;
  options: RemovalOptions;
  onPick: (action: Action) => void;
  onCancel: () => void;
}) {
  const choices = [options.keep, options.purge].filter(
    (c): c is NonNullable<typeof c> => c !== null,
  );

  return (
    <>
      <header className="sheet-header">
        <h2 className="sheet-title">Remove {name}?</h2>
        <p className="sheet-lead secondary">Choose what happens to its data.</p>
      </header>

      <div className="sheet-body">
        <div className="choices">
          {choices.map((choice, index) => (
            <button
              key={choice.action}
              type="button"
              className="choice"
              onClick={() => onPick(choice.action)}
            >
              <span className="choice-label">
                {choice.label}
                {/* The conservative option is first and marked, so the safe path is the one
                    that needs no thought. */}
                {index === 0 && choices.length > 1 && (
                  <span className="choice-hint">recommended</span>
                )}
              </span>
              <span className="choice-detail secondary">{choice.detail}</span>
            </button>
          ))}
        </div>

        {options.untouched && (
          <p className="sheet-note tertiary">{options.untouched}</p>
        )}
      </div>

      <footer className="sheet-footer">
        <button type="button" className="btn" onClick={onCancel}>
          Cancel
        </button>
      </footer>
    </>
  );
}

/** Step 2: exactly what the package manager says it would do. */
function ReviewStep({
  name,
  prepared,
  error,
  canGoBack,
  onBack,
  onConfirm,
  onCancel,
}: {
  name: string;
  prepared: PreparedPlan | null;
  error: string | null;
  canGoBack: boolean;
  onBack: () => void;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  if (error) {
    return (
      <>
        <header className="sheet-header">
          <h2 className="sheet-title">Could not check this</h2>
        </header>
        <div className="sheet-body">
          <p className="sheet-blocked">{error}</p>
        </div>
        <footer className="sheet-footer">
          <button type="button" className="btn" onClick={onCancel}>
            Close
          </button>
        </footer>
      </>
    );
  }

  if (!prepared) {
    return (
      <div className="sheet-body sheet-loading secondary">
        Checking what this would do…
      </div>
    );
  }

  const { plan } = prepared;
  const blocked = plan.blocked_reason !== null;
  const collateral = plan.will_remove.filter((n) => n !== plan.target);

  return (
    <>
      <header className="sheet-header">
        <h2 className="sheet-title">
          {blocked ? "Change blocked" : `Remove ${name}?`}
        </h2>
      </header>

      <div className="sheet-body">
        {blocked ? (
          <>
            <p className="sheet-blocked">{plan.blocked_reason}</p>
            <section className="sheet-section">
              <h3 className="label">
                Protected packages it would have removed
              </h3>
              <ul className="sheet-list">
                {plan.protected_casualties.map((n) => (
                  <li key={n} className="mono">
                    {n}
                  </li>
                ))}
              </ul>
            </section>
          </>
        ) : (
          <>
            <p className="sheet-lead">
              {collateral.length === 0
                ? "This removes the selected item. Check the data options before continuing."
                : `${formatCount(plan.will_remove.length)} packages would be removed, including ${formatCount(collateral.length)} that ${collateral.length === 1 ? "depends" : "depend"} on it.`}
            </p>
            {plan.disk_delta_bytes !== null && (
              <p className="secondary">
                Frees about {formatBytes(Math.abs(plan.disk_delta_bytes))}.
              </p>
            )}
            {collateral.length > 0 && (
              <section className="sheet-section">
                <h3 className="label">Also removed</h3>
                <ul className="sheet-list">
                  {collateral.map((n) => (
                    <li key={n} className="mono">
                      {n}
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {plan.requires_root && (
              <p className="sheet-note tertiary">
                You will be asked for your password before anything changes.
              </p>
            )}
          </>
        )}

        <details className="sheet-raw">
          <summary>Technical details</summary>
          <p className="sheet-command mono selectable">
            {plan.command.join(" ")}
          </p>
          <pre className="mono selectable">{plan.raw_output}</pre>
        </details>
      </div>

      <footer className="sheet-footer">
        {canGoBack && !blocked && (
          <button
            type="button"
            className="btn btn-quiet sheet-back"
            onClick={onBack}
          >
            Back
          </button>
        )}
        <button type="button" className="btn" onClick={onCancel}>
          {blocked ? "Close" : "Cancel"}
        </button>
        {/* No confirm button at all when blocked — not a disabled one, and not a differently
            worded one. Offering a way past the gate would hand the user back the job of being
            the last line of defence against our own misclassification. */}
        {!blocked && prepared.id && (
          <button type="button" className="btn btn-danger" onClick={onConfirm}>
            Remove
          </button>
        )}
      </footer>
    </>
  );
}

/** Step 3: live output while it runs, then the result. */
function RunStep({
  name,
  lines,
  logRef,
  running,
  succeeded,
  error,
  onClose,
}: {
  name: string;
  lines: OutputLine[];
  logRef: React.RefObject<HTMLPreElement | null>;
  running: boolean;
  succeeded: boolean | null;
  error: string | null;
  onClose: () => void;
}) {
  const title = running
    ? `Removing ${name}…`
    : succeeded
      ? `Removed ${name}`
      : "Could not remove it";

  return (
    <>
      <header className="sheet-header">
        <h2 className="sheet-title">{title}</h2>
        {running && (
          <p className="sheet-lead secondary">
            Waiting for the package manager. This can take a minute.
          </p>
        )}
      </header>

      <div className="sheet-body">
        {!running && !succeeded && error && (
          <p className="sheet-blocked">{error}</p>
        )}

        {/* The log is always shown rather than hidden behind a disclosure: while something is
            running it is the only evidence the app has not hung, and when something fails the
            package manager's own words are more useful than any summary of them. */}
        <pre className="run-log mono selectable" ref={logRef}>
          {lines.length === 0
            ? "Starting…"
            : lines.map((l, i) => (
                <span key={i} className={`run-line run-${l.stream}`}>
                  {l.text}
                  {"\n"}
                </span>
              ))}
        </pre>

        {!running && succeeded && (
          <p className="secondary">The list has been refreshed to match.</p>
        )}
      </div>

      <footer className="sheet-footer">
        <button
          type="button"
          className="btn"
          onClick={onClose}
          disabled={running}
        >
          {running ? "Working…" : "Close"}
        </button>
      </footer>
    </>
  );
}
