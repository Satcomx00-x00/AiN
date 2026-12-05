import { button, h } from "../../sdk/dom";
import type { Glance } from "../../sdk/plugin";
import type { Ask, CockpitPort, Entry, Harness, Phase, View } from "./service";

const MARKS = { pending: "○", running: "◐", done: "✓", failed: "✕" } as const;

/** How long until `ask` is refused, in whole seconds, never below 0. */
export const secondsLeft = (ask: Ask, now: number): number => Math.max(0, Math.ceil(((ask.deadline ?? now) - now) / 1000));

/** The pill: what the harness is doing, while it does something. */
export function cockpitGlance(phase: Phase): Glance | null {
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

/** The line above the conversation. */
export function statusText(phase: Phase, shortcut: string): string {
  switch (phase.phase) {
    case "idle":
      return `Press ${shortcut} and tell your agent what to do.`;
    case "starting":
      return "Starting the harness…";
    case "thinking":
      return "Working on it…";
    case "asking":
      return phase.ask.confirm === "click" ? "This one sends, deletes or is unknown: click to allow it." : "Allow this change?";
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

/** The card asking for a yes: what the tool does, Allow, Refuse, and the time left. */
export function askCard(ask: Ask, port: Pick<CockpitPort, "answer">, now: number): HTMLElement {
  const answer = (allow: boolean) => void port.answer(ask.id, allow).catch(() => {});
  return h(
    "div",
    { class: "cp-ask", role: "alertdialog", "aria-label": `Allow ${ask.title}?`, "data-confirm": ask.confirm },
    h("strong", {}, ask.title || "A tool"),
    h("span", { class: "cp-kind" }, `${ask.kind} · ${secondsLeft(ask, now)} s`),
    button("Allow", () => answer(true), { class: "chip primary" }),
    button("Refuse", () => answer(false), { class: "chip" }),
  );
}

/** The conversation, its card and its status, drawn again from each view. */
export function conversation(port: CockpitPort, shortcut: string) {
  const status = h("p", { class: "dict-status cp-status" });
  const list = h("ol", { class: "ts-lines cp-lines", "aria-live": "polite" });
  const card = h("div", { class: "cp-card" });
  const el = h("div", { class: "cockpit" }, status, list, card);
  let last: View = { phase: { phase: "idle" }, entries: [], harness: null };
  const draw = (view: View = last, now = Date.now()) => {
    last = view;
    status.textContent = statusText(view.phase, shortcut);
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
