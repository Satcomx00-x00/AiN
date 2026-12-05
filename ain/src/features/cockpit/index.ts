import { button, h, icon } from "../../sdk/dom";
import { choice, folder, list, text, toggle } from "../../sdk/options";
import { type PopupContext, type PopupView, definePlugin } from "../../sdk/plugin";
import type { ProvidersPort } from "../../shell/providers";
import { type OwnEngine, engineOptions, enginePanel } from "../engine";
import { alwaysList, mcpEditor } from "./mcp";
import type { CockpitPort, View } from "./service";
import { type Keys, cockpitGlance, conversation, harnessList } from "./view";

export { askCard, cockpitGlance, entryNode, harnessList, secondsLeft, statusText } from "./view";

const ICON = `<circle cx="8" cy="8" r="5.75"/><path d="M8 4.25V8l2.5 1.5"/><path d="M2.25 8h1.5M12.25 8h1.5"/>`;
const SEND = `<path d="M2.75 8h10.5M9.25 4l4 4-4 4"/>`;
/** The commands' default shortcuts, as the page names them. */
const KEYS: Keys = { ask: "Ctrl+Alt+K", talk: "Ctrl+Alt+J" };
/** A voice problem shows in the pill this long, then only in the tab. */
const SHOW_PROBLEM_MS = 5000;

/** Its own engine: dictation's speech model, on this computer. */
export const DICTATION_MODEL: OwnEngine = { label: "On this computer", detail: "Dictation's speech model; nothing leaves the computer" };

/** Tool names that need a click, as the backend's default (`policy::KEYWORDS`). */
export const KEYWORDS = ["send", "delete", "remove", "trash", "pay", "purchase", "transfer", "publish", "post", "share", "drop", "destroy", "rm", "rmdir", "del", "erase", "unlink"];

type Needs = { cockpit: CockpitPort; providers: ProvidersPort };
type Options = {
  harness: string;
  folder: string;
  autoRead: boolean;
  keywords: readonly string[];
  speakReplies: boolean;
  mcp: string;
  always: readonly string[];
  engine: string;
  remoteModel: string;
};

const busy = (view: View) => view.phase.phase === "starting" || view.phase.phase === "thinking" || view.phase.phase === "asking";

/** The popup: type what to do, watch it happen, allow or refuse its changes. */
export function askView(root: HTMLElement, ctx: PopupContext<Needs, Options>): PopupView {
  const port = ctx.services.cockpit;
  const input = h("input", { class: "pk-search", type: "text", placeholder: "Tell your agent what to do…", autocomplete: "off", "aria-label": "Instruction" });
  const talk = conversation(port, KEYS);
  const send = () => {
    const text = input.value.trim();
    if (!text || busy(talk.view())) return;
    input.value = "";
    void port.ask(text).catch(() => {});
  };
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") send();
  });
  root.append(h("header", { class: "pk-head" }, icon(ICON, "icon pk-search-icon"), input, button(icon(SEND), send, { class: "ghost", "aria-label": "Send" })), talk.el);
  void port.watch((view) => {
    talk.draw(view);
    input.disabled = busy(view);
  });
  return { show: () => input.focus() };
}

/** Talks to an agent harness the user runs (Claude Code, Codex, OpenCode, Gemini CLI) over ACP. */
export const cockpit = definePlugin({
  id: "cockpit",
  label: "Cockpit",
  description: "Tell Claude Code, Codex or OpenCode what to do, typed or spoken; changes wait for your yes.",
  icon: ICON,
  slots: ["glance", "tab"],
  panelHeight: 280,
  sample: () => ({ text: "Working…", mark: "eq" }),
  options: {
    harness: choice("Harness", "", [
      ["", "The first one installed"],
      ["claude", "Claude Code"],
      ["codex", "Codex"],
      ["opencode", "OpenCode"],
      ["gemini", "Gemini CLI"],
    ]),
    folder: folder("Working folder", "~/AiN/cockpit", "Where the harness works and keeps its files."),
    autoRead: toggle("Let it read without asking", true, "Reading, searching and fetching run alone; changes always wait for your yes."),
    keywords: list("Ask for a click when a tool's name has", KEYWORDS, "send", "Other changes take a yes, spoken or clicked."),
    speakReplies: toggle("Read replies aloud when you spoke", true, "With Read aloud's voice. Talking or typing stops it."),
    // The MCP servers every harness gets, as JSON (`mcp.rs`'s `Spec`), edited in the panel.
    mcp: { ...text("MCP servers"), inPanel: true },
    // `harness:tool`, added by a card's Always, removed in the panel.
    always: { ...list("Always allowed", []), inPanel: true },
    ...engineOptions(),
  },
  commands: [
    {
      id: "ask",
      label: "Ask the cockpit",
      description: "Tell your agent harness what to do.",
      shortcut: "Ctrl+Alt+KeyK",
      popup: askView,
    },
    {
      id: "talk",
      label: "Talk to the cockpit",
      description: "Hold, say what to do, let go. Also answers a card with oui or non; pressed while it works, stops it.",
      shortcut: "Ctrl+Alt+KeyJ",
      surface: "action",
    },
  ],
  settingsPanel(root, { cockpit: port, providers }: Needs, host) {
    const box = h("div", { class: "cp-settings" }, h("p", { class: "hint" }, "Looking for harnesses…"));
    const engine = enginePanel(providers, host, "stt", () => {}, DICTATION_MODEL);
    root.append(box, mcpEditor(port, host), alwaysList(host), engine.el);
    void port.harnesses().then(
      (found) => box.replaceChildren(harnessList(found)),
      () => box.replaceChildren(h("p", { class: "hint" }, "Couldn't look for harnesses.")),
    );
    return () => engine.stop();
  },
  setup({ cockpit: port }: Needs, host) {
    const talk = conversation(port, KEYS);
    const stop = button("Stop", () => void port.cancel().catch(() => {}), { class: "chip" });
    const fresh = button("New", () => void port.reset().catch(() => {}), { class: "chip" });
    const speak = button("Talk", () => void port.talk("toggle").catch(() => {}), { class: "chip primary" });
    // When the voice state last changed: its problems leave the pill after a moment.
    let since = 0;
    const late = () => Date.now() - since >= SHOW_PROBLEM_MS;
    const draw = () => {
      const view = talk.view();
      stop.hidden = !busy(view);
      fresh.hidden = !view.entries.length;
      speak.textContent = view.voice.state === "listening" ? "Done" : "Talk";
    };
    void port.watch((view) => {
      if (view.voice.state !== talk.view().voice.state) since = Date.now();
      talk.draw(view);
      draw();
      host.refresh();
    });
    draw();
    return {
      panel: (root) => root.append(h("div", { class: "dictation" }, h("div", { class: "dict-head" }, speak, stop, fresh), talk.el)),
      glance: () => cockpitGlance(talk.view().phase, talk.view().voice, late()),
      tick: ({ visible }) => {
        const { phase, voice } = talk.view();
        // The card's countdown.
        if (visible && phase.phase === "asking") talk.draw();
        // A voice problem's time in the pill is up.
        if ((voice.state === "needsModel" || voice.state === "error") && late()) host.refresh();
      },
    };
  },
});
