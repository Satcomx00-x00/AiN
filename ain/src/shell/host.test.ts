// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Greeting, Stage } from "../sdk/greeting";
import type { Host } from "../sdk/plugin";
import { secret, text } from "../sdk/options";
import type { AnyStyle, Folded } from "../sdk/style";
import { hooksOf, load, mount } from "./host";
import { center } from "./notifications";
import { type Settings, defaults } from "./settings";
import { BARE } from "./styles";
import type { WindowPort } from "./window";

const EMPTY = { glance: { left: [], right: [] }, tabs: [] };
/** Notifications as toasts, in their own window: the island's window only holds the pill. */
const settings = (greeting: string): Settings => {
  const base = defaults(EMPTY as never);
  return { ...base, general: { ...base.general, greeting }, notifications: { ...base.notifications, format: "toast" } };
};
/** A window that records the auto-hide rules and input regions it is sent, and can show or hide the pill on cue. */
function fakeWindow() {
  const rules: [number | null, number][] = [];
  const regions: { width: number; height: number }[] = [];
  const canvases: { width: number; height: number }[] = [];
  const extras: (readonly unknown[])[] = [];
  let reveal: (shown: boolean) => void = () => {};
  const port: WindowPort = {
    island: async () => ({ width: 200, height: 32, hasNotch: false }),
    layout: async (canvas, region, extra = []) => void (canvases.push(canvas), regions.push(region), extras.push(extra)),
    autoHide: async (dwell, grace) => void rules.push([dwell, grace]),
    onReveal: async (onReveal) => ((reveal = onReveal), () => {}),
  };
  return { port, rules, regions, canvases, extras, reveal: (shown: boolean) => reveal(shown) };
}
let win = fakeWindow();

/** A greeting that records its plays and ends when told to. */
function controlled(id: string) {
  const plays: (() => void)[] = [];
  const greeting: Greeting = { id, label: id, play: () => new Promise<void>((r) => plays.push(r)) };
  return { greeting, plays, finish: () => plays.at(-1)?.() };
}

/** Lets every pending promise chain run. */
const settleAll = () => new Promise((r) => setTimeout(r, 0));

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
});

/** A style that records what it is asked to draw. */
function recording(id: string, extra: Partial<AnyStyle> = {}) {
  const drawn: Folded[] = [];
  const mounts: HTMLElement[] = [];
  let destroyed = 0;
  const style: AnyStyle = {
    id,
    label: id,
    mount: (root) => {
      mounts.push(root);
      root.append(document.createElement("i"));
      return { draw: (f) => void drawn.push(f), destroy: () => void destroyed++ };
    },
    ...extra,
  };
  return { style, drawn, mounts, destroyed: () => destroyed };
}

const PILL = recording("pill");
const HIDDEN = recording("hidden", { hidden: true });

async function start(chosen: string | Settings, ...gs: Greeting[]) {
  return startWith(chosen, gs, [PILL.style, HIDDEN.style]);
}

async function startWith(chosen: string | Settings, gs: Greeting[], styles: AnyStyle[]) {
  vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  win = fakeWindow();
  const handle = await mount(el, [], {}, win.port, typeof chosen === "string" ? settings(chosen) : chosen, { greetings: gs, styles });
  return { el, handle };
}

const withGeneral = (patch: Partial<Settings["general"]>, base = settings("one")): Settings => ({ ...base, general: { ...base.general, ...patch } });

describe("the island's startup animation", () => {
  it("plays the chosen one at startup, and the pill doesn't open before it's over", async () => {
    const a = controlled("one");
    const b = controlled("two");
    const { el } = await start("two", a.greeting, b.greeting);
    expect([a.plays.length, b.plays.length]).toEqual([0, 1]);
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("false");
    b.finish();
    await settleAll();
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
  });

  it("plays again, as a preview, when another one is picked", async () => {
    const a = controlled("one");
    const b = controlled("two");
    const { handle } = await start("one", a.greeting, b.greeting);
    a.finish();
    await settleAll();
    handle.configure(settings("one"));
    await settleAll();
    expect(a.plays).toHaveLength(1);
    handle.configure(settings("two"));
    await settleAll();
    expect(b.plays).toHaveLength(1);
  });

  it("doesn't open while a preview plays", async () => {
    const a = controlled("one");
    const b = controlled("two");
    const { el, handle } = await start("one", a.greeting, b.greeting);
    a.finish();
    await settleAll();
    handle.configure(settings("two"));
    await settleAll();
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("false");
    b.finish();
    await settleAll();
    el.dispatchEvent(new MouseEvent("pointerleave"));
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
  });

  it("doesn't preview before the startup one is over", async () => {
    const a = controlled("one");
    const b = controlled("two");
    const { handle } = await start("one", a.greeting, b.greeting);
    handle.configure(settings("two"));
    await settleAll();
    expect(b.plays).toHaveLength(0);
  });

  it("plays only the last of several quick picks, after the one playing", async () => {
    const a = controlled("one");
    const b = controlled("two");
    const c = controlled("three");
    const { handle } = await start("one", a.greeting, b.greeting, c.greeting);
    a.finish();
    await settleAll();
    handle.configure(settings("two"));
    await settleAll();
    handle.configure(settings("three"));
    handle.configure(settings("one"));
    handle.configure(settings("three"));
    await settleAll();
    expect([a.plays.length, b.plays.length, c.plays.length]).toEqual([1, 1, 0]);
    b.finish();
    await settleAll();
    expect([a.plays.length, b.plays.length, c.plays.length]).toEqual([1, 1, 1]);
  });

  it("plays the animation asked for by id (the Play button), without changing the setting", async () => {
    const a = controlled("one");
    const b = controlled("two");
    const { handle } = await start("one", a.greeting, b.greeting);
    a.finish();
    await settleAll();
    handle.play("two");
    await settleAll();
    expect([a.plays.length, b.plays.length]).toEqual([1, 1]);
    b.finish();
    await settleAll();
    handle.play();
    await settleAll();
    expect([a.plays.length, b.plays.length]).toEqual([2, 1]);
  });

  it("plays the same animation again each time it's asked", async () => {
    const a = controlled("one");
    const { handle } = await start("one", a.greeting);
    for (let n = 0; n < 2; n++) {
      a.finish();
      await settleAll();
      handle.play("one");
      await settleAll();
    }
    expect(a.plays).toHaveLength(3);
  });

  it("ignores Play while the startup one is still on, or for “none”", async () => {
    const a = controlled("one");
    const { handle } = await start("one", a.greeting);
    handle.play("one");
    await settleAll();
    expect(a.plays).toHaveLength(1);
    a.finish();
    await settleAll();
    handle.play("none");
    await settleAll();
    expect(a.plays).toHaveLength(1);
  });

  it("doesn't play over the open panel", async () => {
    const a = controlled("one");
    const { el, handle } = await start("one", a.greeting);
    a.finish();
    await settleAll();
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
    handle.play("one");
    await settleAll();
    expect(a.plays).toHaveLength(1);
  });

  it("previews from the animations given with the settings, e.g. once a plugin's is loaded", async () => {
    const a = controlled("one");
    const late = controlled("late");
    const { handle } = await start("one", a.greeting);
    a.finish();
    await settleAll();
    handle.configure(settings("late"), undefined, [a.greeting, late.greeting]);
    await settleAll();
    expect(late.plays).toHaveLength(1);
  });
});

describe("the hidden pill", () => {
  const hiding = (on: boolean, revealDelay = 500): Settings => withGeneral({ style: on ? "hidden" : "pill", revealDelay });

  it("starts hiding only once the startup animation is over", async () => {
    const a = controlled("one");
    await start(hiding(true), a.greeting);
    expect(win.rules).toEqual([]);
    a.finish();
    await settleAll();
    expect(win.rules).toEqual([[500, 260 + 500]]);
  });

  it("sends the rule again only when it changes, and none when turned off", async () => {
    const a = controlled("one");
    const { handle } = await start(hiding(true), a.greeting);
    a.finish();
    await settleAll();
    handle.configure(hiding(true));
    handle.configure(hiding(true, 1000));
    handle.configure(hiding(false));
    expect(win.rules).toEqual([
      [500, 760],
      [1000, 760],
      [null, 760],
    ]);
  });

  it("fades out when hidden, closing the island, and comes back when shown", async () => {
    const a = controlled("one");
    const { el } = await start(hiding(true), a.greeting);
    a.finish();
    await settleAll();
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
    win.reveal(false);
    await settleAll();
    expect([el.dataset.hidden, el.dataset.open]).toEqual(["true", "false"]);
    win.reveal(true);
    expect(el.dataset.hidden).toBe("false");
  });
});

describe("pill styles", () => {
  it("draws the folded island with the chosen style, in the pill's glance row", async () => {
    const a = recording("a");
    const b = recording("b");
    const { el } = await startWith(withGeneral({ style: "b" }), [], [a.style, b.style]);
    await settleAll();
    expect(a.mounts).toHaveLength(0);
    expect(b.mounts).toEqual([el.querySelector(".surface > .glance")]);
    expect(el.dataset.style).toBe("b");
    expect(b.drawn.at(-1)).toMatchObject({ left: null, right: null, ambient: null, alert: false, wide: false });
  });

  it("falls back to the first style when the chosen one is gone", async () => {
    const a = recording("a");
    const { el } = await startWith(withGeneral({ style: "removed-plugin" }), [], [a.style]);
    expect(el.dataset.style).toBe("a");
  });

  it("swaps styles live, clearing the old one's look", async () => {
    const a = recording("a");
    const b = recording("b");
    const { el, handle } = await startWith(withGeneral({ style: "a" }), [], [a.style, b.style]);
    handle.configure(withGeneral({ style: "b" }));
    expect([a.destroyed(), b.mounts.length, el.dataset.style]).toEqual([1, 1, "b"]);
    expect(el.querySelector(".glance")?.children).toHaveLength(1);
    // The same style again isn't mounted again.
    handle.configure(withGeneral({ style: "b", pillCurve: 50 }));
    expect(b.mounts).toHaveLength(1);
  });

  it("takes the styles given with the settings, e.g. once a plugin's is loaded", async () => {
    const a = recording("a");
    const late = recording("late");
    const { el, handle } = await startWith(withGeneral({ style: "late" }), [], [a.style]);
    expect(el.dataset.style).toBe("a");
    handle.configure(withGeneral({ style: "late" }), undefined, undefined, [a.style, late.style]);
    expect(el.dataset.style).toBe("late");
  });

  it("sizes the pill from the style, within limits", async () => {
    const thin = recording("thin", { size: (p) => ({ width: p.width * 0.7, height: 6 }) });
    const { el } = await startWith(withGeneral({ style: "thin" }), [], [thin.style]);
    expect([el.style.getPropertyValue("--w"), el.style.getPropertyValue("--h")]).toEqual(["280px", "6px"]);
    const huge = recording("huge", { size: () => ({ width: 5000, height: 5000 }) });
    const { el: big } = await startWith(withGeneral({ style: "huge" }), [], [huge.style]);
    expect([big.style.getPropertyValue("--w"), big.style.getPropertyValue("--h")]).toEqual(["960px", "120px"]);
  });

  it("sets a style aside when it fails, and carries on with the default", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const a = recording("a");
    const mountFails = recording("m", {
      mount: () => {
        throw new Error("boom");
      },
    });
    const { el } = await startWith(withGeneral({ style: "m" }), [], [a.style, mountFails.style]);
    expect(el.dataset.style).toBe("a");
    const drawFails = recording("d", {
      mount: () => ({
        draw: () => {
          throw new Error("bang");
        },
      }),
    });
    const { el: other } = await startWith(withGeneral({ style: "d" }), [], [a.style, drawFails.style]);
    await settleAll();
    expect(other.dataset.style).toBe("a");
    expect(console.error).toHaveBeenCalledWith(expect.stringContaining(`"d": draw failed`));
  });

  it("keeps running with no style at all", async () => {
    const { el } = await startWith(settings("one"), [], []);
    expect(el.dataset.style).toBe("bare");
  });
});

describe("pill sizes", () => {
  it("scales the pill, its content and its ears", async () => {
    const sizes = [
      ["low", "320px", "20px", "0.625"],
      ["normal", "400px", "32px", "1"],
      ["large", "520px", "44px", "1.375"],
    ] as const;
    for (const [size, w, h, scale] of sizes) {
      const { el } = await start(withGeneral({ pillSize: size }));
      expect([el.style.getPropertyValue("--w"), el.style.getPropertyValue("--h"), el.style.getPropertyValue("--scale")]).toEqual([w, h, scale]);
      expect(el.style.getPropertyValue("--glance-h")).toBe(h);
    }
  });

  it("resizes live: the input region grows before the pill, and shrinks after it", async () => {
    const { el, handle } = await start(withGeneral({ pillSize: "normal" }));
    win.regions.length = 0;
    handle.configure(withGeneral({ pillSize: "large" }));
    // Growing: the pill keeps its size until the region has grown.
    expect(el.style.getPropertyValue("--h")).toBe("32px");
    await settleAll();
    expect(el.style.getPropertyValue("--h")).toBe("44px");
    expect(win.regions.at(-1)).toMatchObject({ height: 44 });
    handle.configure(withGeneral({ pillSize: "low" }));
    expect(el.style.getPropertyValue("--h")).toBe("20px");
    expect(win.regions.at(-1)).toMatchObject({ height: 20 });
  });

  it("plays the startup animation at the chosen size", async () => {
    const stages: Stage[] = [];
    const greeting: Greeting = { id: "one", label: "one", play: (s) => void stages.push(s) };
    await start(withGeneral({ pillSize: "large", greeting: "one" }), greeting);
    expect(stages[0]).toMatchObject({ size: { width: 520, height: 44 }, scale: 1.375 });
  });

  it("opens below the folded pill, whatever its size", async () => {
    const { el } = await start(withGeneral({ pillSize: "low", greeting: "none" }));
    await settleAll();
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
    expect(el.style.getPropertyValue("--h")).toBe("176px");
  });
});

describe("short and textless styles", () => {
  const strip = () => recording("strip", { widens: false, size: (p) => ({ width: p.width, height: 6 }) });

  it("aren't widened by a live activity when they say so", async () => {
    const s = strip();
    const media = {
      id: "media",
      label: "Media",
      description: "",
      icon: "",
      slots: ["glance"] as const,
      setup: () => ({ glance: () => ({ text: "Song", wide: true }) }),
    };
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const base = withGeneral({ style: "strip" });
    await mount(el, [media as never], {}, win.port, { ...base, layout: { glance: { left: [], right: ["media"] }, tabs: [] } }, { styles: [s.style] });
    await settleAll();
    expect(el.dataset.wide).toBe("true");
    expect(el.style.getPropertyValue("--w")).toBe("400px");
  });

  it("open to the same panel as the pill, below a row as tall as the pill", async () => {
    const s = strip();
    const { el } = await startWith(withGeneral({ style: "strip", greeting: "none" }), [], [s.style]);
    expect(el.style.getPropertyValue("--h")).toBe("6px");
    expect(el.style.getPropertyValue("--glance-open-h")).toBe("32px");
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.style.getPropertyValue("--h")).toBe(`${32 + 156}px`);
  });
});

describe("a tab that asks for a taller panel", () => {
  const tab = (id: string, panelHeight?: number) => ({
    id,
    label: id,
    description: "",
    icon: "",
    slots: ["tab"] as const,
    ...(panelHeight ? { panelHeight } : {}),
    setup: () => ({ panel: () => {} }),
  });

  it("opens the island to it while it's shown, in a window that always fits it", async () => {
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const placed = { ...withGeneral({ greeting: "none" }), layout: { glance: { left: [], right: [] }, tabs: ["plain", "month"] } };
    await mount(el, [tab("plain"), tab("month", 300)] as never, {}, win.port, placed, { styles: [PILL.style] });
    await settleAll();
    // The window is sized for the tallest tab from the start: 32 + 300, plus the open slack.
    expect(win.canvases.at(-1)?.height).toBe(32 + 300 + 16);
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect([el.style.getPropertyValue("--h"), el.style.getPropertyValue("--panel-h")]).toEqual([`${32 + 156}px`, "156px"]);

    el.querySelector<HTMLButtonElement>("#tab-month")?.click();
    await settleAll();
    expect([el.style.getPropertyValue("--h"), el.style.getPropertyValue("--panel-h")]).toEqual([`${32 + 300}px`, "300px"]);
    expect(win.regions.at(-1)?.height).toBe(32 + 300 + 16);

    el.querySelector<HTMLButtonElement>("#tab-plain")?.click();
    await settleAll();
    expect(el.style.getPropertyValue("--h")).toBe(`${32 + 156}px`);
  });
});

describe("a tab whose content is taller than its panel", () => {
  /** Lays `node` out as a browser would: jsdom lays nothing out. */
  const laid = (node: HTMLElement, box: Partial<Record<"offsetTop" | "offsetHeight" | "clientHeight" | "scrollHeight", number>>) => {
    Object.defineProperty(node, "offsetParent", { configurable: true, get: () => node.parentElement });
    for (const [k, v] of Object.entries(box)) Object.defineProperty(node, k, { configurable: true, get: () => v });
  };
  let block: HTMLElement;
  let host: { refresh(): void } | undefined;
  const wordy = {
    id: "wordy",
    label: "wordy",
    description: "",
    icon: "",
    slots: ["tab"] as const,
    setup: (_: unknown, h: { refresh(): void }) => ({
      panel: (section: HTMLElement) => {
        host = h;
        block = document.createElement("div");
        section.append(block);
        // Under the tabs, 108 px are left for the content in a 156 px panel.
        laid(section, { clientHeight: 108 });
        // Shrunk to the room, its content spilling 42 px out.
        laid(block, { offsetTop: 40, offsetHeight: 108, scrollHeight: 150 });
      },
    }),
  };

  it("grows the panel and the window to fit it, and shrinks back when it's shorter", async () => {
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const placed = { ...withGeneral({ greeting: "none" }), layout: { glance: { left: [], right: [] }, tabs: ["wordy"] } };
    await mount(el, [wordy] as never, {}, win.port, placed, { styles: [PILL.style] });
    await settleAll();
    laid(el.querySelector<HTMLElement>(".panel")!, { offsetHeight: 156 });
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    // 156 − 108 around the content, plus its 150.
    expect([el.style.getPropertyValue("--h"), el.style.getPropertyValue("--panel-h")]).toEqual([`${32 + 198}px`, "198px"]);
    expect(win.canvases.at(-1)?.height).toBe(32 + 198 + 16);

    laid(block, { offsetTop: 40, offsetHeight: 60, scrollHeight: 60 });
    el.querySelector<HTMLButtonElement>("#tab-wordy")?.click();
    await settleAll();
    expect(el.style.getPropertyValue("--panel-h")).toBe("156px");
  });

  it("follows content that changes while open, and leaves a block's own scrolling to it", async () => {
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const placed = { ...withGeneral({ greeting: "none" }), layout: { glance: { left: [], right: [] }, tabs: ["wordy"] } };
    await mount(el, [wordy] as never, {}, win.port, placed, { styles: [PILL.style] });
    await settleAll();
    laid(el.querySelector<HTMLElement>(".panel")!, { offsetHeight: 156 });
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.style.getPropertyValue("--panel-h")).toBe("198px");

    // Now it scrolls its overflow itself: only its box counts.
    block.style.overflowY = "auto";
    const layouts = win.canvases.length;
    host!.refresh();
    await settleAll();
    expect(el.style.getPropertyValue("--panel-h")).toBe("156px");
    expect(win.canvases.length).toBeGreaterThan(layouts);
    expect(win.canvases.at(-1)?.height).toBe(32 + 156 + 16);
  });
});

describe("pill styles, live", () => {
  it("reads the style's options for its size and while drawing, as they change", async () => {
    const seen: unknown[] = [];
    const s = recording("opt", {
      options: { thick: { kind: "number", label: "Thickness", default: 4, min: 2, max: 12, step: 1 } },
      size: (p, o) => ({ width: p.width, height: (o as { thick: number }).thick }),
      mount: (_, ctx) => ({ draw: () => void seen.push(ctx.options()) }),
    });
    const base = withGeneral({ style: "opt" });
    const { el, handle } = await startWith(base, [], [s.style]);
    await settleAll();
    expect(el.style.getPropertyValue("--h")).toBe("4px");
    expect(seen.at(-1)).toEqual({ thick: 4 });
    handle.configure({ ...base, options: { opt: { thick: 9 } } });
    await settleAll();
    expect(el.style.getPropertyValue("--h")).toBe("9px");
    expect(seen.at(-1)).toEqual({ thick: 9 });
  });

  it("starts or stops hiding when a hidden style is picked or left", async () => {
    const a = controlled("one");
    const { handle } = await start(withGeneral({ style: "pill", greeting: "one" }), a.greeting);
    a.finish();
    await settleAll();
    handle.configure(withGeneral({ style: "hidden", greeting: "one" }));
    handle.configure(withGeneral({ style: "pill", greeting: "one" }));
    expect(win.rules).toEqual([
      [null, 760],
      [500, 760],
      [null, 760],
    ]);
  });

  it("pops the new style in once the island has started, not at startup", async () => {
    const a = recording("a");
    const b = recording("b");
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const animate = vi.spyOn(Element.prototype, "animate").mockImplementation(() => ({ finished: Promise.resolve(), cancel() {} }) as unknown as Animation);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const handle = await mount(el, [], {}, win.port, withGeneral({ style: "a", greeting: "none" }), { styles: [a.style, b.style] });
    await settleAll();
    const glance = el.querySelector(".glance");
    expect(animate.mock.contexts.filter((c) => c === glance)).toHaveLength(0);
    handle.configure(withGeneral({ style: "b", greeting: "none" }));
    expect(animate.mock.contexts.filter((c) => c === glance)).toHaveLength(1);
  });

  it("gives each style a clean row: no class, style or element left by the last one", async () => {
    const messy = recording("messy", {
      mount: (root) => {
        root.classList.add("messy");
        root.style.padding = "0";
        root.append(document.createElement("b"));
        return { draw() {} };
      },
    });
    const b = recording("b");
    const { el, handle } = await startWith(withGeneral({ style: "messy" }), [], [messy.style, b.style]);
    handle.configure(withGeneral({ style: "b" }));
    const glance = el.querySelector<HTMLElement>(".glance")!;
    expect([glance.className, glance.getAttribute("style"), glance.querySelector("b")]).toEqual(["glance", null, null]);
  });

  it("carries on when a style's destroy throws", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const bad = recording("bad", {
      mount: () => ({
        draw() {},
        destroy() {
          throw new Error("x");
        },
      }),
    });
    const b = recording("b");
    const { el, handle } = await startWith(withGeneral({ style: "bad" }), [], [bad.style, b.style]);
    handle.configure(withGeneral({ style: "b" }));
    expect(el.dataset.style).toBe("b");
    expect(console.error).toHaveBeenCalledWith(expect.stringContaining(`"bad": destroy failed`));
  });

  it("doesn't come back to a style set aside this session, even when picked again", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const a = recording("a");
    let mounts = 0;
    const flaky = recording("flaky", {
      mount: () => {
        mounts++;
        throw new Error("boom");
      },
    });
    const { el, handle } = await startWith(withGeneral({ style: "flaky" }), [], [a.style, flaky.style]);
    handle.configure(withGeneral({ style: "a" }));
    handle.configure(withGeneral({ style: "flaky" }));
    expect([el.dataset.style, mounts]).toEqual(["a", 1]);
  });
});

describe("pill sizes and a hardware notch", () => {
  it("keeps the notch's height whatever the size, with room for glances beside it", async () => {
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const port = { ...win.port, island: async () => ({ width: 185, height: 32, hasNotch: true }) };
    await mount(el, [], {}, port, withGeneral({ pillSize: "low" }), { styles: [PILL.style] });
    expect([el.style.getPropertyValue("--w"), el.style.getPropertyValue("--h"), el.style.getPropertyValue("--scale")]).toEqual(["313px", "32px", "1"]);
  });

  it("follows the width setting at the chosen size", async () => {
    const { el } = await start(withGeneral({ pillSize: "large", pillWidth: 300 }));
    expect(el.style.getPropertyValue("--w")).toBe("390px");
  });
});

describe("what plugins see of the island", () => {
  it("tells a plugin the style drawing the pill, its size, the theme and the tone, as they change", async () => {
    let host: Host<never> | undefined;
    const spy = { id: "spy", label: "Spy", description: "", icon: "", slots: ["glance"] as const, setup: (_: unknown, h: Host<never>) => ((host = h), {}) };
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const [a, b] = [recording("a"), recording("b")];
    const base = withGeneral({ style: "b", pillSize: "large", theme: "dracula", pillColor: "#282a36" });
    const placed = { ...base, layout: { glance: { left: [], right: ["spy"] }, tabs: [] } };
    const handle = await mount(el, [spy as never], {}, win.port, placed, { styles: [a.style, b.style] });
    expect(host?.appearance()).toEqual({ style: "b", size: "large", theme: "dracula", tone: "dark", notch: false });

    // A style that's gone gives the first one: the plugin is told what is actually drawn.
    handle.configure({ ...placed, general: { ...placed.general, style: "gone", pillSize: "low", theme: "one-light", pillColor: "#fafafa" } });
    expect(host?.appearance()).toEqual({ style: "a", size: "low", theme: "one-light", tone: "light", notch: false });
  });

  it("opens a plugin's own page in Settings, with what it asks", async () => {
    let host: Host<never> | undefined;
    const spy = { id: "spy", label: "Spy", description: "", icon: "", slots: ["glance"] as const, setup: (_: unknown, h: Host<never>) => ((host = h), {}) };
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const opened: (string | undefined)[] = [];
    const placed = { ...withGeneral({}), layout: { glance: { left: [], right: ["spy"] }, tabs: [] } };
    await mount(el, [spy as never], {}, win.port, placed, { styles: [PILL.style], openSettings: (t) => void opened.push(t) });
    host?.openPage({ calendar: "me@example.com", event: "e1" });
    host?.openPage();
    expect(opened).toEqual(["page:spy?calendar=me%40example.com&event=e1", "page:spy"]);
  });

  it("hands a plugin its own secrets, and no one else's", async () => {
    let host: Host<never> | undefined;
    const spy = {
      id: "spy",
      label: "Spy",
      description: "",
      icon: "",
      slots: ["glance"] as const,
      options: { token: secret("Token"), city: text("City") },
      setup: (_: unknown, h: Host<never>) => ((host = h), {}),
    };
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const placed = { ...withGeneral({}), layout: { glance: { left: [], right: ["spy"] }, tabs: [] } };
    const asked: string[] = [];
    const readSecret = async (id: string, key: string) => (asked.push(`${id}/${key}`), "s3cret");
    await mount(el, [spy as never], {}, win.port, placed, { readSecret });
    const h = host as unknown as Host<Record<string, string>>;
    expect(await h.secret("token")).toBe("s3cret");
    await expect(h.secret("city")).rejects.toThrow(`"city" isn't one of spy's secret options`);
    await expect(h.secret("weather/apiKey")).rejects.toThrow();
    expect(asked).toEqual(["spy/token"]);
  });
});

/** A plugin that hands over the host it is given, with a glance that can widen the pill. */
function spyPlugin(extra: Record<string, unknown> = {}) {
  const got: { host?: Host<never>; wide: boolean; ticks: number } = { wide: false, ticks: 0 };
  const plugin = {
    id: "spy",
    label: "Spy",
    description: "",
    icon: "",
    slots: ["glance"] as const,
    setup: (_: unknown, h: Host<never>) => {
      got.host = h;
      return { glance: () => ({ text: "Spy", wide: got.wide }), tick: () => void got.ticks++ };
    },
    ...extra,
  };
  return { plugin, got };
}

/** Mounts the island with one spying glance, its startup animation already over. */
async function startSpy(extras: Parameters<typeof mount>[5] = {}, general: Partial<Settings["general"]> = {}, extra: Record<string, unknown> = {}) {
  const spy = spyPlugin(extra);
  vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  win = fakeWindow();
  const placed = { ...withGeneral({ greeting: "none", ...general }), layout: { glance: { left: [], right: ["spy"] }, tabs: [] } };
  const handle = await mount(el, [spy.plugin as never], {}, win.port, placed, { styles: [PILL.style], ...extras });
  await settleAll();
  return { el, handle, placed, ...spy };
}

describe("plugins set up outside the island", () => {
  it("get a host that does nothing, and reads as the default pill", async () => {
    const { plugin, got } = spyPlugin();
    const { mounted } = load([plugin as never], { glance: { left: ["spy"], right: [] }, tabs: [] }, {});
    expect(mounted.has("spy")).toBe(true);
    const host = got.host!;
    expect([host.refresh(), host.setOptions({ a: 1 } as never), host.openSettings(), host.openPage()]).toEqual([undefined, undefined, undefined, undefined]);
    expect(host.options()).toEqual({});
    expect(await host.secret("token" as never)).toBe("");
    expect(host.appearance()).toEqual({ style: "pill", size: "normal", theme: "island", tone: "dark", notch: false });
    expect(host.notify({ title: "Hi" }).id).toBe("");
    const handle = host.notify({ title: "Hi" });
    expect([handle.update({ body: "x" }), handle.dismiss(), host.on("open", () => {})()]).toEqual([undefined, undefined, undefined]);
  });
});

describe("what plugins can ask of the island", () => {
  it("runs the beat again when a plugin has news", async () => {
    const { got } = await startSpy();
    const before = got.ticks;
    got.host!.refresh();
    await settleAll();
    expect(got.ticks).toBe(before + 1);
  });

  it("gives a plugin without options none, and saves what it changes under its id", async () => {
    const saved: unknown[] = [];
    const { got } = await startSpy({ saveOptions: (id, patch) => void saved.push([id, patch]) });
    expect(got.host!.options()).toEqual({});
    got.host!.setOptions({ shown: true } as never);
    expect(saved).toEqual([["spy", { shown: true }]]);
  });

  it("opens Settings at the plugin's card, or anywhere from the gear", async () => {
    const opened: (string | undefined)[] = [];
    const { el, got } = await startSpy({ openSettings: (t) => void opened.push(t) });
    got.host!.openSettings();
    el.querySelector<HTMLButtonElement>("button.gear[aria-label=Settings]")!.click();
    expect(opened).toEqual(["widgets:spy", undefined]);
  });

  it("gives an empty secret when there is no store to read it from", async () => {
    const { got } = await startSpy({}, {}, { options: { token: secret("Token") } });
    expect(await (got.host as unknown as Host<Record<string, string>>).secret("token")).toBe("");
  });

  it("tells a plugin without options that it has none, when they change", async () => {
    const { handle, placed, got } = await startSpy();
    const heard = vi.fn();
    got.host!.on("options", heard);
    handle.configure({ ...placed, options: { spy: { stray: 1 } } });
    expect(heard).toHaveBeenCalledWith({});
  });

  it("drops option changes when nothing saves them", async () => {
    const { got } = await startSpy();
    expect(got.host!.setOptions({ x: 1 } as never)).toBeUndefined();
    expect(got.host!.options()).toEqual({});
  });
});

describe("opening and closing", () => {
  const open = async (el: HTMLElement) => {
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
  };

  it("stays folded when the island loses focus before it had room to open", async () => {
    const { el } = await startSpy();
    el.dispatchEvent(new MouseEvent("click"));
    window.dispatchEvent(new Event("blur"));
    await settleAll();
    expect(el.dataset.open).toBe("false");
    expect(el.style.getPropertyValue("--h")).toBe("32px");
  });

  it("closes when the window loses focus", async () => {
    const { el } = await startSpy();
    await open(el);
    expect(el.dataset.open).toBe("true");
    window.dispatchEvent(new Event("blur"));
    await settleAll();
    expect(el.dataset.open).toBe("false");
  });

  it("shrinks the input region only once the pill has folded, at the size it has then", async () => {
    vi.spyOn(window, "getComputedStyle").mockReturnValue({ transitionDuration: "0.5s" } as CSSStyleDeclaration);
    const { el, handle, placed } = await startSpy();
    await open(el);
    window.dispatchEvent(new Event("blur"));
    await settleAll();
    const regions = win.regions.length;
    // Other transitions, and those of what's inside, don't count.
    el.firstElementChild!.dispatchEvent(Object.assign(new Event("transitionend", { bubbles: true }), { propertyName: "height" }));
    el.dispatchEvent(Object.assign(new Event("transitionend"), { propertyName: "width" }));
    expect(win.regions.length).toBe(regions);
    // The pill size changed while it folded: the region follows the new one.
    handle.configure({ ...placed, general: { ...placed.general, pillSize: "large" } });
    await settleAll();
    const afterResize = win.regions.length;
    el.dispatchEvent(Object.assign(new Event("transitionend"), { propertyName: "height" }));
    el.dispatchEvent(Object.assign(new Event("transitionend"), { propertyName: "height" }));
    expect(win.regions.length).toBe(afterResize + 1);
    expect(win.regions.at(-1)).toMatchObject({ height: 44 });
  });

  it("keeps the region open when the island opens again before it has folded", async () => {
    vi.spyOn(window, "getComputedStyle").mockReturnValue({ transitionDuration: "0.5s" } as CSSStyleDeclaration);
    const { el } = await startSpy();
    await open(el);
    window.dispatchEvent(new Event("blur"));
    await open(el);
    const regions = [...win.regions];
    el.dispatchEvent(Object.assign(new Event("transitionend"), { propertyName: "height" }));
    expect(win.regions).toEqual(regions);
    expect(el.dataset.open).toBe("true");
  });

  it("keeps the island open when the pointer moves inside during the close delay", async () => {
    const { el } = await startSpy();
    await open(el);
    vi.useFakeTimers();
    el.dispatchEvent(new MouseEvent("pointerleave"));
    el.dispatchEvent(new MouseEvent("pointermove"));
    await vi.advanceTimersByTimeAsync(400);
    expect(el.dataset.open).toBe("true");
  });

  it("re-opens when the pointer moves inside while the island folds", async () => {
    vi.spyOn(window, "getComputedStyle").mockReturnValue({ transitionDuration: "0.5s" } as CSSStyleDeclaration);
    const { el } = await startSpy();
    // A move while folded and not folding does nothing (the enter delay still applies).
    el.dispatchEvent(new MouseEvent("pointermove"));
    await open(el);
    el.dispatchEvent(new MouseEvent("pointermove"));
    window.dispatchEvent(new Event("blur"));
    await settleAll();
    expect(el.dataset.open).toBe("false");
    el.dispatchEvent(new MouseEvent("pointermove"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
  });

  it("shrinks the input region after a fold even when no transitionend arrives", async () => {
    vi.spyOn(window, "getComputedStyle").mockReturnValue({ transitionDuration: "0.5s" } as CSSStyleDeclaration);
    const { el } = await startSpy();
    await open(el);
    vi.useFakeTimers();
    window.dispatchEvent(new Event("blur"));
    await vi.advanceTimersByTimeAsync(0);
    const before = win.regions.length;
    await vi.advanceTimersByTimeAsync(700);
    expect(win.regions.length).toBeGreaterThan(before);
    expect(win.regions.at(-1)).toMatchObject({ height: 32 });
    expect(el.dataset.animating).toBeUndefined();
  });

  it("keeps the compositor hint only while the size animates", async () => {
    const { el } = await startSpy();
    vi.useFakeTimers();
    el.dispatchEvent(new MouseEvent("click"));
    await vi.advanceTimersByTimeAsync(0);
    expect(el.dataset.animating).toBe("true");
    await vi.advanceTimersByTimeAsync(700);
    expect(el.dataset.animating).toBeUndefined();
  });

  it("keeps the compositor hint for a fold that starts while the island still opens", async () => {
    vi.spyOn(window, "getComputedStyle").mockReturnValue({ transitionDuration: "0.5s" } as CSSStyleDeclaration);
    const { el } = await startSpy();
    vi.useFakeTimers();
    el.dispatchEvent(new MouseEvent("click"));
    await vi.advanceTimersByTimeAsync(300);
    window.dispatchEvent(new Event("blur"));
    // The opening's timer fires mid-fold: the fold still animates.
    await vi.advanceTimersByTimeAsync(450);
    expect(el.dataset.open).toBe("false");
    expect(el.dataset.animating).toBe("true");
    await vi.advanceTimersByTimeAsync(700);
    expect(el.dataset.animating).toBeUndefined();
  });

  it("resizes the open island when the settings change", async () => {
    const { el, handle, placed } = await startSpy();
    await open(el);
    const before = win.regions.length;
    handle.configure({ ...placed, general: { ...placed.general, pillSize: "large" } });
    await settleAll();
    expect(win.regions.length).toBeGreaterThan(before);
    expect(el.dataset.open).toBe("true");
  });

  it("widens for a live activity only once folded: the open island keeps its size", async () => {
    const { el, got } = await startSpy();
    await open(el);
    const h = el.style.getPropertyValue("--h");
    const regions = win.regions.length;
    got.wide = true;
    got.host!.refresh();
    await settleAll();
    expect([el.dataset.wide, el.style.getPropertyValue("--h"), win.regions.length]).toEqual(["true", h, regions]);
  });
});

describe("when the window can't do what the island asks", () => {
  it("logs that auto-hide couldn't be set, and carries on", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const failing = new Error("no compositor");
    win.port.autoHide = () => Promise.reject(failing);
    await mount(el, [], {}, win.port, withGeneral({ greeting: "none" }), { styles: [PILL.style] });
    await settleAll();
    expect(error).toHaveBeenCalledWith("[island] could not set auto-hide", failing);
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
  });

  it("keeps running, drawing nothing, when even the bare pill can't be drawn", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.spyOn(BARE, "mount").mockImplementation(() => {
      throw new Error("no canvas");
    });
    const { el } = await startWith(withGeneral({ greeting: "none" }), [], []);
    await settleAll();
    expect(el.dataset.style).toBe("bare");
    expect(el.querySelector(".glance")?.childElementCount).toBe(0);
    expect(error).toHaveBeenCalledWith(expect.stringContaining(`"bare": mount failed, so it was set aside`));
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    expect(el.dataset.open).toBe("true");
  });
});

describe("notifications and events", () => {
  /** A plugin that posts, listens, hooks and hears its commands. */
  function poster(widget: Record<string, unknown> = {}) {
    const got: { host?: Host<never> } = {};
    const plugin = {
      id: "poster",
      label: "Poster",
      description: "",
      icon: "<path/>",
      slots: ["glance"] as const,
      options: { city: text("City") },
      setup: (_: unknown, h: Host<never>) => ((got.host = h), widget),
    };
    return { plugin, got };
  }

  async function start(widget: Record<string, unknown> = {}, notifications: Partial<Settings["notifications"]> = {}) {
    const { plugin, got } = poster(widget);
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => (f(0), 0));
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const notices = center();
    const base = withGeneral({ greeting: "none" });
    const placed = { ...base, notifications: { ...base.notifications, animation: "none" as const, ...notifications }, layout: { glance: { left: [], right: ["poster"] }, tabs: [] } };
    const handle = await mount(el, [plugin as never], {}, win.port, placed, { styles: [PILL.style], notices });
    await settleAll();
    return { el, handle, placed, notices, host: got.host!, plugin };
  }

  afterEach(() => vi.unstubAllGlobals());

  it("posts in AiN's format or a standard one, from the plugin, and changes or takes it back", async () => {
    const { host, notices } = await start();
    const n = host.notify({ title: "Hi" });
    host.notify({ summary: "From D-Bus", hints: { urgency: 2 } });
    expect(notices.list().map((x) => [x.source.id, x.title, x.urgency])).toEqual([
      ["poster", "From D-Bus", "urgent"],
      ["poster", "Hi", "normal"],
    ]);
    n.update({ body: "there" });
    expect(notices.list()[1]?.body).toBe("there");
    n.dismiss();
    expect(notices.list()).toHaveLength(1);
  });

  it("tells a plugin's listeners when the island opens, looks different, its options or the unseen count change", async () => {
    const { el, handle, placed, host, notices } = await start();
    const heard: unknown[] = [];
    const stop = host.on("open", (o) => heard.push(["open", o]));
    host.on("appearance", (a) => heard.push(["appearance", a.size]));
    host.on("options", (o) => heard.push(["options", o]));
    host.on("unseen", (u) => heard.push(["unseen", u]));
    host.on("open", () => {
      throw new Error("bad listener");
    });
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    stop();
    handle.configure({ ...placed, general: { ...placed.general, pillSize: "large" }, options: { poster: { city: "Lyon" }, other: { x: 1 } } });
    notices.post({ id: "mail", label: "Mail", icon: "" }, { title: "Mail" });
    expect(heard).toEqual([["open", true], ["appearance", "large"], ["options", { city: "Lyon" }], ["unseen", 1]]);
    expect(error).toHaveBeenCalledWith(expect.stringContaining(`"open" listener failed`));
  });

  it("lets a plugin's hook see others' notifications, and hands it its actions", async () => {
    const onNotificationAction = vi.fn();
    const { host, notices } = await start({ onNotification: (n: { title: string }) => ({ ...n, title: `${n.title}!` }), onNotificationAction });
    notices.setHooks(hooksOf(new Map([["poster", { plugin: { id: "poster" }, widget: { onNotification: (n: never) => n } } as never], ["quiet", { plugin: { id: "quiet" }, widget: {} } as never]])));
    const id = host.notify({ title: "Mine", actions: [{ id: "open", label: "Open" }] }).id;
    notices.act(id, "open");
    expect(onNotificationAction).toHaveBeenCalledWith(id, "open");
    onNotificationAction.mockImplementation(() => {
      throw new Error("x");
    });
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const again = host.notify({ title: "Again", actions: [{ id: "open", label: "Open" }] }).id;
    notices.act(again, "open");
    notices.act(notices.post({ id: "gone", label: "Gone", icon: "" }, { title: "X", actions: [{ id: "a", label: "A" }] }), "a");
    expect(error).toHaveBeenCalledWith(expect.stringContaining("onNotificationAction failed"));
  });

  it("passes a plugin's shortcut on to it, and logs when it fails", async () => {
    const onCommand = vi.fn();
    const { handle } = await start({ onCommand });
    handle.command("poster.start", "press");
    handle.command("nobody.start", "press");
    expect(onCommand).toHaveBeenCalledWith("start", "press");
    onCommand.mockImplementation(() => {
      throw new Error("x");
    });
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    handle.command("poster.start", "release");
    expect(error).toHaveBeenCalledWith(`[island] command "poster.start" failed: Error: x`);
  });

  it("makes room for bubbles, and lets them take input", async () => {
    const { el, handle, placed, notices } = await start({}, { format: "toast" });
    const canvas = win.canvases.at(-1)!;
    handle.configure({ ...placed, notifications: { ...placed.notifications, format: "bubble", side: "left" } });
    expect(win.canvases.at(-1)!.width).toBeGreaterThan(canvas.width);
    vi.spyOn(el.querySelector(".bubbles")!, "getBoundingClientRect").mockReturnValue({ left: 1, top: 2, width: 300, height: 60 } as DOMRect);
    notices.post({ id: "mail", label: "Mail", icon: "" }, { title: "Mail" });
    expect(win.extras.at(-1)).toEqual([{ x: 1, y: 2, width: 300, height: 60 }]);
  });

  it("tells only the listeners of each event, and each plugin of its own options", async () => {
    const { el, handle, placed, host } = await start();
    const unseen = vi.fn();
    const options = vi.fn();
    host.on("unseen", unseen);
    host.on("options", options);
    el.dispatchEvent(new MouseEvent("click"));
    await settleAll();
    handle.configure({ ...placed, options: { other: { x: 1 } } });
    expect([unseen.mock.calls.length, options.mock.calls.length]).toEqual([0, 0]);
  });

  it("gives bubbles shown before the island's first layout their input with it", async () => {
    const { plugin } = poster();
    vi.spyOn(window, "matchMedia").mockReturnValue({ matches: false } as MediaQueryList);
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => (f(0), 0));
    const el = document.createElement("div");
    document.body.replaceChildren(el);
    win = fakeWindow();
    const notices = center();
    const port = { ...win.port, onReveal: async () => (notices.post({ id: "mail", label: "Mail", icon: "" }, { title: "Early" }), () => {}) };
    const base = withGeneral({ greeting: "none" });
    await mount(el, [plugin as never], {}, port, { ...base, notifications: { ...base.notifications, format: "bubble" } }, { styles: [PILL.style], notices });
    expect(win.canvases).toHaveLength(1);
  });

  it("widens the pill for a notification shown in it", async () => {
    const { el, notices } = await start({}, { format: "pill" });
    notices.post({ id: "mail", label: "Mail", icon: "" }, { title: "Mail" });
    await settleAll();
    expect(el.dataset.notice).toBe("true");
  });
});
