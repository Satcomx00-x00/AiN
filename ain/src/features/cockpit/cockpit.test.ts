// @vitest-environment happy-dom
/** The cockpit: the popup where the user asks, the tab, the pill, the permission card and Settings. */
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(), once: vi.fn(), emit: vi.fn() }));

const { invoke } = await import("@tauri-apps/api/core");
const { listen } = await import("@tauri-apps/api/event");
const { cockpit, askView, askCard, cockpitGlance, entryNode, harnessList, secondsLeft, statusText, KEYWORDS } = await import(".");
const { tauriCockpit, idleCockpit } = await import("./service");
const { catalogue } = await import("..");
import type { Ask, CockpitPort, Phase, View } from "./service";

const tick = () => new Promise((r) => setTimeout(r));
const ASK: Ask = { id: 7, title: "create_event", kind: "edit", confirm: "voiceOrClick", deadline: 30_000 };
const view = (phase: Phase, entries: View["entries"] = []): View => ({ phase, entries, harness: "claude" });

function fakePort() {
  let push: (v: View) => void = () => {};
  const port = {
    watch: vi.fn(async (onChange: (v: View) => void) => ((push = onChange), onChange(view({ phase: "idle" })), () => {})),
    harnesses: vi.fn(async () => [
      { id: "claude", label: "Claude Code", installed: true, install: "npm i -g a" },
      { id: "codex", label: "Codex", installed: false, install: "npm i -g b" },
    ]),
    ask: vi.fn(async () => {}),
    cancel: vi.fn(async () => {}),
    answer: vi.fn(async () => {}),
    reset: vi.fn(async () => {}),
  } satisfies CockpitPort;
  return { port, push: (v: View) => push(v) };
}

const host = () => ({
  refresh: vi.fn(),
  options: () => ({ harness: "", folder: "", autoRead: true, keywords: KEYWORDS }) as never,
  setOptions: vi.fn(),
  secret: async () => "",
  openSettings: vi.fn(),
  openPage: vi.fn(),
  appearance: () => ({ style: "pill", size: "normal", theme: "island", tone: "dark", notch: false }) as const,
  notify: () => ({ id: "", update() {}, dismiss() {} }),
  on: () => () => {},
});

const named = (root: ParentNode, text: string) => [...root.querySelectorAll("button")].find((b) => b.textContent === text)!;

describe("the popup", () => {
  function open() {
    const { port, push } = fakePort();
    const root = document.createElement("div");
    const ctx = { services: { cockpit: port }, options: () => ({}) as never, close: vi.fn(), paste: vi.fn(), commands: () => [], run: vi.fn(), openSettings: vi.fn(), quit: vi.fn() };
    document.body.append(root);
    const popup = askView(root, ctx);
    const input = root.querySelector("input")!;
    return { root, port, push, popup, input };
  }

  it("sends what is typed on Enter or with the button, and clears the field", () => {
    const { root, port, input, popup } = open();
    popup.show();
    expect(document.activeElement).toBe(input);
    input.value = "  add lunch tomorrow at noon ";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(port.ask).toHaveBeenCalledWith("add lunch tomorrow at noon");
    expect(input.value).toBe("");
    input.value = "and invite Sam";
    root.querySelector<HTMLButtonElement>("[aria-label=Send]")!.click();
    expect(port.ask).toHaveBeenLastCalledWith("and invite Sam");
  });

  it("sends nothing empty, nothing on other keys, and nothing while the agent works", () => {
    const { port, push, input } = open();
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    input.value = "hello";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
    push(view({ phase: "thinking" }));
    expect(input.disabled).toBe(true);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(port.ask).not.toHaveBeenCalled();
  });

  it("shows the conversation and asks for a yes", () => {
    const { root, port, push } = open();
    push(view({ phase: "asking", ask: ASK }, [{ type: "user", text: "add lunch" }]));
    expect(root.querySelector(".cp-user")?.textContent).toBe("add lunch");
    named(root, "Allow").click();
    expect(port.answer).toHaveBeenCalledWith(7, true);
    named(root, "Refuse").click();
    expect(port.answer).toHaveBeenLastCalledWith(7, false);
  });

  it("swallows a backend that fails", async () => {
    const { port, input } = open();
    port.ask.mockRejectedValueOnce(new Error("gone"));
    input.value = "x";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await tick();
  });
});

describe("in the island", () => {
  function mount() {
    const { port, push } = fakePort();
    const h = host();
    const widget = cockpit.setup({ cockpit: port }, h);
    const root = document.createElement("section");
    widget.panel?.(root);
    return { root, port, push, widget, host: h };
  }

  it("stops a task, and starts afresh", () => {
    const { root, port, push, host } = mount();
    expect([named(root, "Stop").hidden, named(root, "New").hidden]).toEqual([true, true]);
    push(view({ phase: "thinking" }, [{ type: "user", text: "hi" }]));
    expect(host.refresh).toHaveBeenCalled();
    expect([named(root, "Stop").hidden, named(root, "New").hidden]).toEqual([false, false]);
    named(root, "Stop").click();
    named(root, "New").click();
    expect([port.cancel.mock.calls.length, port.reset.mock.calls.length]).toEqual([1, 1]);
    push(view({ phase: "starting" }));
    expect(named(root, "Stop").hidden).toBe(false);
  });

  it("shows on the pill and counts down a question", () => {
    const { root, push, widget } = mount();
    expect(widget.glance?.(0)).toBeNull();
    push(view({ phase: "asking", ask: { ...ASK, deadline: Date.now() + 20_000 } }));
    expect(widget.glance?.(0)).toMatchObject({ tone: "alert" });
    widget.tick?.({ now: 0, visible: true });
    widget.tick?.({ now: 0, visible: false });
    expect(root.querySelector(".cp-kind")?.textContent).toMatch(/^edit · (19|20) s$/);
    push(view({ phase: "idle" }));
    widget.tick?.({ now: 0, visible: true });
  });

  it("swallows a backend that fails", async () => {
    const { root, port, push } = mount();
    port.cancel.mockRejectedValueOnce(new Error("gone"));
    port.reset.mockRejectedValueOnce(new Error("gone"));
    port.answer.mockRejectedValueOnce(new Error("gone"));
    push(view({ phase: "asking", ask: ASK }, [{ type: "user", text: "hi" }]));
    named(root, "Stop").click();
    named(root, "New").click();
    named(root, "Allow").click();
    await tick();
  });
});

describe("drawing", () => {
  it("names every phase on the pill and above the conversation", () => {
    const phases: Phase[] = [
      { phase: "idle" },
      { phase: "starting" },
      { phase: "thinking" },
      { phase: "asking", ask: ASK },
      { phase: "asking", ask: { ...ASK, confirm: "click" } },
      { phase: "missing", harness: "Codex", install: "npm i -g codex-acp" },
      { phase: "failed", message: "Codex stopped" },
    ];
    expect(phases.map((p) => cockpitGlance(p)?.text ?? null)).toEqual([null, "Starting…", "Working…", "Needs your yes", "Needs your yes", "Install Codex", "Cockpit stopped"]);
    expect(phases.map((p) => statusText(p, "Ctrl+Alt+K"))).toEqual([
      "Press Ctrl+Alt+K and tell your agent what to do.",
      "Starting the harness…",
      "Working on it…",
      "Allow this change?",
      "This one sends, deletes or is unknown: click to allow it.",
      "Codex isn't installed. Run: npm i -g codex-acp",
      "Codex stopped",
    ]);
  });

  it("draws each kind of entry", () => {
    expect(entryNode({ type: "agent", text: "Done." }).className).toBe("cp-agent");
    const tool = entryNode({ type: "tool", id: "t1", title: "", status: "running" });
    expect([tool.dataset.status, tool.textContent]).toEqual(["running", "◐ Tool"]);
    expect(entryNode({ type: "tool", id: "t2", title: "Create event", status: "done" }).textContent).toBe("✓ Create event");
    const plan = entryNode({ type: "plan", steps: [{ text: "Find a slot", done: true }] });
    expect(plan.querySelector("li")?.dataset.done).toBe("true");
  });

  it("counts the seconds left, never below zero", () => {
    expect(secondsLeft({ ...ASK, deadline: 10_500 }, 0)).toBe(11);
    expect(secondsLeft({ ...ASK, deadline: 0 }, 5000)).toBe(0);
    expect(secondsLeft({ ...ASK, deadline: null }, 5000)).toBe(0);
    expect(askCard({ ...ASK, title: "" }, { answer: async () => {} }, 0).querySelector("strong")?.textContent).toBe("A tool");
  });
});

describe("in Settings", () => {
  it("lists the harnesses, installed or how to install them", async () => {
    const { port } = fakePort();
    const root = document.createElement("div");
    cockpit.settingsPanel?.(root, { cockpit: port }, { options: () => ({}) as never, setOptions: vi.fn(), openPage: vi.fn() });
    expect(root.textContent).toContain("Looking");
    await tick();
    expect([...root.querySelectorAll("li")].map((li) => li.textContent)).toEqual(["Claude Code installed", "Codex not installed: npm i -g b"]);
    expect(harnessList([]).children).toHaveLength(0);
  });

  it("says when it couldn't look", async () => {
    const { port } = fakePort();
    port.harnesses.mockRejectedValueOnce(new Error("gone"));
    const root = document.createElement("div");
    cockpit.settingsPanel?.(root, { cockpit: port }, { options: () => ({}) as never, setOptions: vi.fn(), openPage: vi.fn() });
    await tick();
    expect(root.textContent).toBe("Couldn't look for harnesses.");
  });

  it("is a built-in feature with a shortcut and the backend's keywords", () => {
    expect(catalogue).toContain(cockpit);
    expect(cockpit.commands?.[0]?.shortcut).toBe("Ctrl+Alt+KeyK");
    expect(cockpit.options?.keywords.default).toEqual(KEYWORDS);
    expect(cockpit.sample?.({} as never)).toMatchObject({ mark: "eq" });
  });
});

describe("the port", () => {
  it("calls each command by its Rust name", async () => {
    vi.mocked(invoke).mockResolvedValue(null);
    await tauriCockpit.ask("hi");
    expect(invoke).toHaveBeenLastCalledWith("plugin:cockpit|ask", { text: "hi" });
    await tauriCockpit.cancel();
    expect(invoke).toHaveBeenLastCalledWith("plugin:cockpit|cancel");
    await tauriCockpit.answer(3, false);
    expect(invoke).toHaveBeenLastCalledWith("plugin:cockpit|answer", { id: 3, allow: false });
    await tauriCockpit.reset();
    expect(invoke).toHaveBeenLastCalledWith("plugin:cockpit|reset");
    vi.mocked(invoke).mockResolvedValueOnce([]);
    expect(await tauriCockpit.harnesses()).toEqual([]);
    expect(invoke).toHaveBeenLastCalledWith("plugin:cockpit|harnesses");
  });

  it("follows the view", async () => {
    vi.mocked(listen).mockImplementation(async () => () => {});
    vi.mocked(invoke).mockResolvedValueOnce(view({ phase: "idle" }));
    const seen: View[] = [];
    await tauriCockpit.watch((v) => seen.push(v));
    expect(listen).toHaveBeenCalledWith("plugin:cockpit:view-changed", expect.any(Function));
    expect(seen).toEqual([view({ phase: "idle" })]);
  });

  it("has an idle stand-in for previews", async () => {
    const seen: View[] = [];
    (await idleCockpit.watch((v) => seen.push(v)))();
    expect(seen[0]?.phase).toEqual({ phase: "idle" });
    expect(await idleCockpit.harnesses()).toEqual([]);
    await Promise.all([idleCockpit.ask("x"), idleCockpit.cancel(), idleCockpit.answer(1, true), idleCockpit.reset()]);
  });
});
