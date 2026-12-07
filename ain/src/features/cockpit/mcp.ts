import { button, h } from "../../sdk/dom";
import type { SettingsHost } from "../../sdk/plugin";
import type { CockpitPort } from "./service";

/** One MCP server, as the backend reads it (`mcp.rs`'s `Spec`). */
export interface Server {
  name: string;
  /** A command line, or an `http(s)://` URL. */
  target: string;
  /** `NAME=value`: environment for a command, headers for a URL. */
  vars: string[];
  /** Names of the variables kept in the credential store. */
  secrets: string[];
  on: boolean;
}

type Saved = { mcp: string; always: readonly string[] };
type Host = Pick<SettingsHost<Saved>, "options" | "setOptions">;
type Port = Pick<CockpitPort, "mcpSecrets" | "setMcpSecret">;

const NAME = /^[a-z0-9-]{1,24}$/;
const VAR = /^[A-Za-z0-9_-]{1,32}$/;

/** Where a server's secret is kept, as the backend looks it up. */
export const secretKey = (server: string, name: string) => `mcp-${server}-${name}`;

const strings = (x: unknown): string[] => (Array.isArray(x) ? x.filter((s): s is string => typeof s === "string") : []);

/** The saved list; none when it's empty or unreadable. */
export function readServers(raw: unknown): Server[] {
  let list: unknown;
  try {
    list = JSON.parse(typeof raw === "string" && raw.trim() ? raw : "[]");
  } catch {
    return [];
  }
  return (Array.isArray(list) ? list : [])
    .filter((x): x is Record<string, unknown> => !!x && typeof x === "object")
    .map((x) => ({ name: String(x.name ?? ""), target: String(x.target ?? ""), vars: strings(x.vars), secrets: strings(x.secrets), on: x.on !== false }));
}

/** What's wrong with `servers`, or null when the backend can start them. */
export function serversProblem(servers: readonly Server[]): string | null {
  const seen = new Set<string>();
  for (const s of servers) {
    const who = `“${s.name || "unnamed"}”`;
    if (!NAME.test(s.name)) return `${who}: a name is up to 24 lowercase letters, digits and -.`;
    if (seen.has(s.name)) return `${who} is there twice.`;
    seen.add(s.name);
    if (!s.target.trim()) return `${who} needs a command or a URL.`;
    if (s.target.split('"').length % 2 === 0) return `${who}: a quote isn't closed.`;
    for (const line of s.vars) {
      const at = line.indexOf("=");
      if (at < 0 || !VAR.test(line.slice(0, at).trim())) return `${who}: “${line}” isn't NAME=value.`;
    }
    const bad = s.secrets.find((n) => !VAR.test(n));
    if (bad !== undefined) return `${who}: “${bad}” isn't a variable name.`;
  }
  return null;
}

const lines = (text: string) =>
  text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
const names = (text: string) => [...new Set(text.split(/[\s,]+/).filter(Boolean))];

/** Settings: the MCP servers every harness gets, their tokens in the credential store. */
export function mcpEditor(port: Port, host: Host): HTMLElement {
  const servers = readServers(host.options().mcp);
  const list = h("ul", { class: "cp-mcp-list" });
  const problem = h("p", { class: "field-hint cp-problem", role: "alert" });
  const save = () => {
    const wrong = serversProblem(servers);
    problem.textContent = wrong ?? "";
    if (!wrong) host.setOptions({ mcp: servers.length ? JSON.stringify(servers) : "" });
  };
  const draw = () => list.replaceChildren(...servers.map((s) => row(s)));

  function row(server: Server): HTMLElement {
    const field = (tag: "input" | "textarea", attrs: Record<string, string>, value: string, set: (v: string) => void, redraw = false) => {
      const el = tag === "textarea" ? h("textarea", { class: "path-input text-area", rows: "2", ...attrs }) : h("input", { class: "path-input", type: "text", ...attrs });
      el.value = value;
      el.addEventListener("change", () => {
        set(el.value);
        save();
        if (redraw) draw();
      });
      return el;
    };
    const on = h("input", { type: "checkbox", "aria-label": `Use ${server.name || "this server"}` });
    on.checked = server.on;
    on.addEventListener("change", () => {
      server.on = on.checked;
      save();
    });
    const secrets = server.secrets.map((name) => {
      const input = h("input", { class: "path-input", type: "password", autocomplete: "off", "aria-label": `${server.name} ${name}`, placeholder: "…" });
      input.addEventListener("change", () => {
        const value = input.value;
        input.value = "";
        void port.setMcpSecret(secretKey(server.name, name), value).then(status, () => (problem.textContent = `Couldn't save ${name}.`));
      });
      return { name, input };
    });
    const status = () => {
      const keys = secrets.map((s) => secretKey(server.name, s.name));
      if (!keys.length || !NAME.test(server.name)) return;
      void port.mcpSecrets(keys).then(
        (saved) => secrets.forEach((s, i) => (s.input.placeholder = saved[i] ? "Saved: type to replace" : "Not set")),
        () => {},
      );
    };
    status();
    const remove = button(
      "Remove",
      () => {
        for (const name of server.secrets) void port.setMcpSecret(secretKey(server.name, name), "").catch(() => {});
        servers.splice(servers.indexOf(server), 1);
        save();
        draw();
      },
      { class: "chip" },
    );
    return h(
      "li",
      { class: "cp-mcp" },
      h(
        "div",
        { class: "cp-mcp-head" },
        on,
        field("input", { "aria-label": "Name", placeholder: "calendar" }, server.name, (v) => (server.name = v.trim()), true),
        field("input", { "aria-label": "Command or URL", placeholder: "npx -y some-mcp-server, or https://…" }, server.target, (v) => (server.target = v.trim())),
        remove,
      ),
      field("textarea", { "aria-label": "Variables", placeholder: "NAME=value, one a line" }, server.vars.join("\n"), (v) => (server.vars = lines(v))),
      field("input", { "aria-label": "Secret names", placeholder: "Secret names, e.g. API_KEY" }, server.secrets.join(", "), (v) => (server.secrets = names(v)), true),
      ...secrets.map((s) => h("label", { class: "cp-secret" }, s.name, " ", s.input)),
    );
  }

  draw();
  const add = button(
    "Add a server",
    () => {
      servers.push({ name: "", target: "", vars: [], secrets: [], on: true });
      draw();
    },
    { class: "chip" },
  );
  return h(
    "section",
    { class: "cp-mcp-editor" },
    h("div", { class: "field-label" }, "MCP servers"),
    h("p", { class: "field-hint" }, "Every harness gets these, on top of its own: a command runs here, a URL is reached over HTTP. Secrets stay in the system's credential store."),
    list,
    problem,
    add,
  );
}

/** Settings: the tools a card's Always allowed for good; removing one makes it ask again. */
export function alwaysList(host: Host): HTMLElement {
  let allowed = [...(host.options().always ?? [])];
  const list = h("ul", { class: "cp-always" });
  const draw = () =>
    list.replaceChildren(
      ...(allowed.length
        ? allowed.map((entry) => {
            const [harness, ...tool] = entry.split(":");
            const forget = () => {
              allowed = allowed.filter((e) => e !== entry);
              host.setOptions({ always: allowed });
              draw();
            };
            return h("li", {}, h("strong", {}, tool.join(":") || entry), ` in ${harness} `, button("Ask again", forget, { class: "chip" }));
          })
        : [h("li", { class: "field-hint" }, "None: a card's Always adds its tool here.")]),
    );
  draw();
  return h("section", { class: "cp-always-editor" }, h("div", { class: "field-label" }, "Always allowed"), list);
}
