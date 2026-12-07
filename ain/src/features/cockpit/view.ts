import { button, h } from "../../sdk/dom";
import type { Glance } from "../../sdk/plugin";
import type { Ask, CockpitPort, Entry, Harness, Phase, View, Voice } from "./service";

const MARKS = { pending: "○", running: "◐", done: "✓", failed: "✕" } as const;
const OFF: Voice = { state: "off" };

/** The shortcuts the page names: the popup's, to type, and the one held to talk. */
export interface Keys {
  readonly ask: string;
  readonly talk: string;
}

/** How long until `ask` is refused, in whole seconds, never below 0. */
export const secondsLeft = (ask: Ask, now: number): number => Math.max(0, Math.ceil(((ask.deadline ?? now) - now) / 1000));

/** The pill: listening while the talk shortcut is held, else what the harness is doing. A voice
 * problem shows until `late`, a few seconds on. */
export function cockpitGlance(phase: Phase, voice: Voice = OFF, late = false): Glance | null {
  switch (voice.state) {
    case "listening":
      return { text: "Listening…", mark: "rec", level: voice.level ?? 0, wide: true };
    case "transcribing":
      return { text: "Hearing you…", mark: "eq" };
    case "needsModel":
      if (!late) return { text: "Get the model first", tone: "alert", wide: true };
      break;
    case "error":
      if (!late) return { text: "Didn't hear you", tone: "alert" };
      break;
    case "off":
    case "unanswered":
      break;
  }
  switch (phase.phase) {
    case "starting":
      return { text: "Starting…", mark: "eq" };
    case "thinking":
      return { text: "Working…", mark: "eq" };
    case "asking":
      return { text: "Needs your yes", tone: "alert", wide: true };
    case "missing":
      return { text: `Install ${phase.harness}`, tone: "alert" };
    case "failed":
      return { text: "Cockpit stopped", tone: "alert" };
    case "idle":
      return null;
  }
}

/** What was heard and left the card waiting, and why. */
function unanswered(heard: string, phase: Phase): string {
  const why = phase.phase !== "asking" ? "it was still working." : phase.ask.confirm === "click" ? "this one takes a click." : "say oui or non, or click.";
  return `Heard “${heard}”: ${why}`;
}

/** The line above the conversation. */
export function statusText(phase: Phase, keys: Keys, voice: Voice = OFF): string {
  switch (voice.state) {
    case "listening":
      return "Listening… let go when you're done.";
    case "transcribing":
      return "Writing down what you said…";
    case "needsModel":
      return "Download a speech model in Dictation's settings, or pick an AI provider in the cockpit's settings.";
    case "error":
      return voice.message;
    case "unanswered":
      return unanswered(voice.heard, phase);
    case "off":
      break;
  }
  switch (phase.phase) {
    case "idle":
      return `Press ${keys.ask} to type, or hold ${keys.talk} and say what to do.`;
    case "starting":
      return "Starting the harness…";
    case "thinking":
      return "Working on it…";
    case "asking":
      return phase.ask.confirm === "click" ? "This one sends, deletes or is unknown: click to allow it." : "Allow this change? Say oui or non, or click.";
    case "missing":
      return `${phase.harness} isn't installed. Run: ${phase.install}`;
    case "failed":
      return phase.message;
  }
}

export function entryNode(entry: Entry): HTMLElement {
  switch (entry.type) {
    case "user":
      return h("li", { class: "cp-user" }, entry.text);
    case "agent":
      return h("li", { class: "cp-agent" }, entry.text);
    case "tool":
      return h("li", { class: "cp-tool", "data-status": entry.status }, h("span", { "aria-hidden": "true" }, MARKS[entry.status]), " ", entry.title || "Tool");
    case "plan":
      return h("li", { class: "cp-plan" }, h("ol", {}, ...entry.steps.map((s) => h("li", { "data-done": String(s.done) }, s.text))));
  }
}

/** The card asking for a yes: what the tool does, Allow, Refuse, and the time left; Always when
 * the tool may be allowed for good (never a send or a delete). */
export function askCard(ask: Ask, port: Pick<CockpitPort, "answer" | "always">, now: number): HTMLElement {
  const answer = (allow: boolean) => void port.answer(ask.id, allow).catch(() => {});
  const always = ask.name ? [button("Always", () => void port.always(ask.id).catch(() => {}), { class: "chip", title: `Always allow ${ask.name}` })] : [];
  return h(
    "div",
    { class: "cp-ask", role: "alertdialog", "aria-label": `Allow ${ask.title}?`, "data-confirm": ask.confirm },
    h("strong", {}, ask.title || "A tool"),
    h("span", { class: "cp-kind" }, `${ask.kind} · ${secondsLeft(ask, now)} s`),
    button("Allow", () => answer(true), { class: "chip primary" }),
    button("Refuse", () => answer(false), { class: "chip" }),
    ...always,
  );
}

/** The conversation, its card and its status, drawn again from each view. */
export function conversation(port: CockpitPort, keys: Keys) {
  const status = h("p", { class: "dict-status cp-status" });
  const list = h("ol", { class: "ts-lines cp-lines", "aria-live": "polite" });
  const card = h("div", { class: "cp-card" });
  const el = h("div", { class: "cockpit" }, status, list, card);
  let last: View = { phase: { phase: "idle" }, entries: [], harness: null, voice: OFF };
  const draw = (view: View = last, now = Date.now()) => {
    last = view;
    status.textContent = statusText(view.phase, keys, view.voice);
    list.replaceChildren(...view.entries.map(entryNode));
    list.scrollTop = list.scrollHeight;
    card.replaceChildren(...(view.phase.phase === "asking" ? [askCard(view.phase.ask, port, now)] : []));
  };
  draw();
  return { el, draw, view: () => last };
}

/** Settings: each harness, installed or how to install it. */
export function harnessList(harnesses: readonly Harness[]): HTMLElement {
  return h(
    "ul",
    { class: "cp-harnesses" },
    ...harnesses.map((x) => h("li", { "data-installed": String(x.installed) }, h("strong", {}, x.label), " ", x.installed ? "installed" : `not installed: ${x.install}`)),
  );
}
