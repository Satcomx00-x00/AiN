/**
 * Browser preview with a fake backend: http://localhost:5173/preview.html
 *   ?open=<tab>  opens the island on that tab
 *   &run         starts the timer
 *   &notch       simulates a MacBook notch
 *   &still       disables motion (for headless screenshots)
 *   &frame=<ms>  freezes the unfold at that time; add &fold to freeze the fold instead
 *   &mic         pretends Discord is using the microphone
 *   &osd         changes the volume shortly after start, to show the pop-up
 *   &pins        pins several volume sources
 *   &pick        opens the volume tab's source list
 *   &dictate     pretends to be dictating; &dictate=missing|downloading shows the model download instead
 *   &width=<px>  pill width; &curve=<0-100> corner curve; &bg=<hex> / &accent=<hex> colors (without #)
 *   &theme=<id>  a built-in theme (shell/themes.ts)
 *   &size=<low|normal|large>  pill size; &style=<id> pill style (features/styles)
 */
import { start } from "../shell/windows/island/app";
import { idlePopup } from "../shell/commands";
import { noExtensions } from "../shell/extensions";
import { memorySecrets } from "../shell/secrets";
import { type General, PILL_SIZE_IDS, type PillLook, defaults, memorySettings, parseSettings } from "../shell/settings";
import { themeById } from "../shell/themes";
import { layout } from "../features/layout";
import type { Services } from "../features/services";
import type { WindowPort } from "../shell/window";
import { memoryClipboard } from "../features/clipboard/service";
import type { Track } from "../features/media/service";
import { idlePalette } from "../features/palette/service";
import { idleCockpit } from "../features/cockpit/service";
import { idleZones } from "../features/zones/service";
import { noOAuth } from "../shell/oauth";
import { noAi } from "../shell/ai";
import { memoryProviders } from "../shell/providers";
import { center } from "../shell/notifications";
import { centerPort } from "../features/notifications/service";

const params = new URLSearchParams(location.search);
const t0 = Date.now();
const GB = 1024 ** 3;

/** A white-to-blue gradient, standing in for a copied screenshot. */
const SAMPLE_IMAGE =
  "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><defs><linearGradient id="g" x2="1" y2="1"><stop offset="0" stop-color="#5ac8fa"/><stop offset="1" stop-color="#0a84ff"/></linearGradient></defs><rect width="160" height="90" fill="url(#g)"/><rect x="18" y="16" width="70" height="10" rx="5" fill="#fff" opacity=".85"/><rect x="18" y="34" width="110" height="8" rx="4" fill="#fff" opacity=".55"/></svg>');

const clipboardDemo = memoryClipboard([
  { id: 1, text: "https://v2.tauri.app/start/", image: null, copiedAt: t0 - 4_000 },
  { id: 2, text: "", image: { width: 1920, height: 1080, thumb: SAMPLE_IMAGE }, copiedAt: t0 - 40_000 },
  { id: 3, text: "#0A84FF", image: null, copiedAt: t0 - 95_000 },
  { id: 4, text: "const island = await mount(root, modules);\nexport default island;", image: null, copiedAt: t0 - 12 * 60_000 },
  { id: 5, text: "hello@example.com", image: null, copiedAt: t0 - 3 * 3_600_000 },
  { id: 6, text: "Ship the island widget before Friday, then polish the timer ring.", image: null, copiedAt: t0 - 26 * 3_600_000 },
]);

const fakeWindow: WindowPort = {
  island: async () => ({ width: params.has("notch") ? 185 : 200, height: 32, hasNotch: params.has("notch") }),
  layout: async () => {},
  autoHide: async () => {},
  onReveal: async () => () => {},
};

const cover = `data:image/svg+xml,${encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80"><defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="#1db954"/><stop offset="1" stop-color="#0a84ff"/></linearGradient></defs><rect width="80" height="80" fill="url(#g)"/><circle cx="40" cy="40" r="18" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="4"/></svg>`,
)}`;
const track: Track = {
  title: "Midnight City",
  artist: "M83",
  album: "Hurry Up, We're Dreaming",
  app: "Spotify",
  playing: true,
  positionMs: 83_000,
  durationMs: 243_000,
  measuredAt: t0,
  artworkKey: "m83",
};

/** The preview's notifications: `window.notify(title, body)` posts one, for the end-to-end tests and trying formats. */
const notices = center();
const fake: Services = {
  notifications: centerPort(notices),
  oauth: noOAuth,
  ai: noAi,
  providers: memoryProviders(),
  palette: idlePalette,
  cockpit: idleCockpit,
  zones: idleZones,
  stats: {
    stats: async () => {
      const now = Date.now();
      const t = (now - t0) / 1000;
      return {
        cpu: 38 + 22 * Math.sin(t / 1.7) + 8 * Math.random(),
        memUsed: 10.3 * GB,
        memTotal: 16 * GB,
        rxPerSec: 2.4 * 1024 ** 2 * (0.5 + Math.random()),
        txPerSec: 180 * 1024 * Math.random(),
        sampledAt: Math.floor(now / 1000) * 1000,
      };
    },
  },
  clipboard: clipboardDemo,
  media: {
    watch: async (onChange) => (onChange(track), () => {}),
    artwork: async () => cover,
    control: async () => {},
  },
  volume: {
    watch: async (onChange) => {
      const output = { level: 0.62, muted: false, device: "Speakers (Realtek Audio)" };
      onChange(output);
      if (params.has("osd")) setTimeout(() => onChange({ ...output, level: 0.74 }), 600);
      return () => {};
    },
    watchSources: async (onChange) => {
      const src = (id: string, kind: "device" | "app", name: string, level: number, extra: { default?: boolean; active?: boolean; muted?: boolean } = {}) => ({
        id,
        kind,
        name,
        level,
        muted: extra.muted ?? false,
        default: extra.default ?? false,
        active: extra.active ?? kind === "device",
      });
      onChange([
        src("device:1", "device", "Speakers (Realtek Audio)", 0.62, { default: true }),
        src("device:2", "device", "SteelSeries Sonar - Chat (SteelSeries Sonar Virtual Audio Device)", 0.8),
        src("device:3", "device", "Headphones (Arctis Nova Pro Wireless)", 0.45),
        src("app:spotify", "app", "Spotify", 0.7, { active: true }),
        src("app:discord", "app", "Discord", 0.9, { active: true }),
        src("app:msedge", "app", "Msedge", 1, { muted: true }),
      ]);
      return () => {};
    },
    peak: async () => 0.35 + 0.4 * Math.random(),
    setLevel: async () => {},
    setMuted: async () => {},
  },
  capture: { latest: async () => null, problem: async () => null, save: async () => "" },
  dictation: {
    watch: async (onChange) => {
      const mode = params.get("dictate");
      if (mode === "") {
        const listen = () => onChange({ phase: "listening", level: 0.3 + 0.5 * Math.random(), seconds: Math.floor((Date.now() - t0) / 1000) });
        listen();
        setInterval(listen, 120);
      } else onChange({ phase: "done", text: "Ship the island widget before Friday, then polish the timer ring.", delivery: "typed" });
      return () => {};
    },
    watchModel: async (onChange) => {
      const mode = params.get("dictate");
      const total = 670_478_772;
      const at = { model: "parakeet-v3", dir: "C:\\Users\\you\\AppData\\Roaming\\dev.satcom.ain\\models\\parakeet-tdt-0.6b-v3-int8", installed: ["parakeet-v3"] };
      onChange(
        mode === "missing"
          ? { ...at, model: "whisper-small", installed: [], state: "missing", size: 375_485_327 }
          : mode === "downloading"
            ? { ...at, state: "downloading", received: total * 0.42, total }
            : { ...at, state: "ready" },
      );
      return () => {};
    },
    control: async () => {},
    openFolder: async () => {},
    microphones: async () => [{ id: "wasapi:{1}", name: "Microphone (USB Headset)" }],
    download: async () => {},
    remove: async () => {},
  },
  transcript: {
    watch: async (onChange) => (onChange(params.has("hear") ? { phase: "listening", level: 0.5, seconds: 74 } : { phase: "idle" }), () => {}),
    watchLines: async (onChange) => (
      onChange([
        { at: t0 - 9_000, text: "Welcome back to the show, today we look at desktop widgets." },
        { at: t0 - 2_000, text: "The island writes down whatever the computer plays." },
      ]),
      () => {}
    ),
    control: async () => {},
  },
  tts: {
    watch: async (onChange) => (onChange(params.has("read") ? { phase: "speaking", text: "The island reads any text you select, on this computer." } : { phase: "idle" }), () => {}),
    watchModel: async (onChange) => {
      const at = { model: "kokoro-en", dir: "C:\\Users\\you\\AppData\\Roaming\\dev.satcom.ain\\models\\kokoro-en-v0_19", installed: ["kokoro-en"] };
      onChange({ ...at, state: "ready" });
      return () => {};
    },
    control: async () => {},
    speak: async () => {},
    openFolder: async () => {},
    download: async () => {},
    remove: async () => {},
  },
  spelling: {
    watch: async (onChange) =>
      (onChange(params.has("spell") ? { phase: "done", original: "Je vais a l'ecole demain.", corrected: "Je vais à l'école demain.", fixes: 2, by: "model", delivery: "typed" } : { phase: "idle" }), () => {}),
    watchModel: async (onChange) => {
      onChange({ model: "qwen2.5-1.5b", dir: "C:\\Users\\you\\AppData\\Roaming\\dev.satcom.ain\\models\\qwen2.5-1.5b-instruct-q4_k_m", installed: ["qwen2.5-1.5b"], state: "ready" });
      return () => {};
    },
    fix: async () => {},
    check: async (text) => ({ text, fixes: 0, by: "model" }),
    openFolder: async () => {},
    download: async () => {},
    remove: async () => {},
  },
  persona: {
    watch: async (onChange) =>
      (onChange(params.has("talk") ? { phase: "live", level: 0.4, speaking: true, said: "Sure! What would you like to talk about today?" } : { phase: "idle" }), () => {}),
    control: async () => {},
    watchLocal: async (onChange) => (onChange({ dir: "C:\\Users\\you\\AppData\\Roaming\\dev.satcom.ain\\models\\personaplex", running: false, model: { state: "missing" }, state: "missing" }), () => {}),
    download: async () => {},
    cancelDownload: async () => {},
    test: async () => 8998,
    stopTest: async () => {},
    install: async () => {},
    remove: async () => {},
    openFolder: async () => {},
  },
  privacy: {
    watch: async (onChange) => (onChange({ mic: params.has("mic") ? ["Discord"] : [], camera: [] }), () => {}),
  },
};

if (params.has("still")) {
  const style = document.createElement("style");
  style.textContent = "*, *::before, *::after { transition: none !important; animation: none !important; }";
  document.head.append(style);
  const animate = Element.prototype.animate;
  Element.prototype.animate = function (keyframes, options) {
    const base = typeof options === "object" ? options : {};
    return animate.call(this, keyframes, { ...base, duration: 0, delay: 0 });
  };
}
document.body.style.background = "radial-gradient(120% 140% at 20% 0%, #3a5a8c, #1b2335 55%, #0d1018)";

const root = document.querySelector<HTMLElement>("#island");
const store = memorySettings();
// `&pins`: pin a few sources, to see the mixer with several rows.
if (params.has("pins")) await store.save({ ...defaults(layout), options: { volume: { pinned: ["Speakers", "SteelSeries Sonar - Chat", "Spotify", "Discord"] } } });
// `&width` / `&curve`: the pill's shape settings.
if (["width", "curve", "bg", "accent", "theme", "size", "style"].some((p) => params.has(p))) {
  const base = defaults(layout);
  const hex = (p: string, fallback: string) => (params.has(p) ? `#${params.get(p)}` : fallback);
  const general = {
    ...base.general,
    pillWidth: Number(params.get("width") ?? base.general.pillWidth),
    pillCurve: Number(params.get("curve") ?? base.general.pillCurve),
    pillColor: hex("bg", base.general.pillColor),
    accentColor: hex("accent", base.general.accentColor),
    pillSize: PILL_SIZE_IDS.find((s) => s === params.get("size")) ?? base.general.pillSize,
    style: params.get("style") ?? base.general.style,
  };
  // `&theme=<id>`: a built-in theme, with its own pill and accent colors unless &bg / &accent say otherwise.
  const theme = params.get("theme");
  if (theme) {
    const th = themeById(theme);
    Object.assign(general, { theme: th.id, pillColor: hex("bg", th.bg), accentColor: hex("accent", th.accent) });
  }
  await store.save({ ...base, general });
}
if (root) await start(root, fake, fakeWindow, store, idlePopup, noExtensions, undefined, memorySecrets(), notices);
Object.assign(window, {
  notify: (title: string, body = "", urgency: "low" | "normal" | "urgent" = "normal") =>
    notices.post({ id: "preview", label: "Preview", icon: `<circle cx="8" cy="8" r="5"/>` }, { title, body, urgency, actions: [{ id: "open", label: "Open" }] }),
});

/** For the end-to-end tests: change the general settings live, as the settings window would. */
let stored: unknown = null;
await store.watch((raw) => (stored = raw));
Object.assign(window, {
  preview: {
    update: async (patch: Partial<General>) => {
      const current = parseSettings(stored, defaults(layout));
      await store.save({ ...current, general: { ...current.general, ...patch } });
    },
    /** How the pill dresses its glances, as Settings → Pill would. */
    dress: async (patch: Partial<PillLook>) => {
      const current = parseSettings(stored, defaults(layout));
      await store.save({ ...current, pill: { ...current.pill, ...patch } });
    },
  },
});

const tab = params.get("open");
if (tab) {
  const at = (ms: number, fn: () => void) => setTimeout(fn, ms);
  const q = (sel: string) => document.querySelector<HTMLElement>(sel);
  at(200, () => q("#island")?.dispatchEvent(new PointerEvent("pointerenter")));
  at(450, () => q(`#tab-${tab}`)?.click());
  if (params.has("run")) at(500, () => q("#panel-timer .primary")?.click());
  if (params.has("pick")) at(600, () => q("#panel-volume .mx-switch")?.click());

  // Freeze the unfold (or, with `fold`, the fold) at `frame` ms to inspect a single animation frame.
  const frameAt = params.get("frame");
  if (frameAt !== null) {
    const instant = document.createElement("style");
    instant.textContent = "*, *::before, *::after { transition: none !important; }";
    const seek = () => {
      for (const a of document.getAnimations()) {
        a.pause();
        a.currentTime = Number(frameAt);
      }
    };
    if (params.has("fold")) {
      document.head.append(instant);
      at(900, () => {
        instant.remove();
        q("#island")?.dispatchEvent(new PointerEvent("pointerleave"));
      });
      at(1500, seek);
    } else at(900, seek);
  }
}
