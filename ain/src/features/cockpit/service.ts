import { follow } from "../../sdk/follow";
import { type Ask, type Command, type Entry, type Harness, type Phase, type View, type Voice, commands, events } from "./bindings";

export type { Ask, Entry, Harness, Phase, View, Voice };
/** Starts, stops or toggles listening, as holding the talk shortcut does. */
export type TalkCommand = Command;

export interface CockpitPort {
  /** Calls `onChange` with the conversation and the phase now and on every change. */
  watch(onChange: (view: View) => void): Promise<() => void>;
  /** Every harness the cockpit can drive, and whether it is installed. */
  harnesses(): Promise<Harness[]>;
  /** Asks the harness to do something; starts it, and its session, when none runs. */
  ask(text: string): Promise<void>;
  /** Stops the running prompt. */
  cancel(): Promise<void>;
  /** Allows or refuses the tool call waiting under `id`. */
  answer(id: number, allow: boolean): Promise<void>;
  /** Allows the tool call waiting under `id`, and that tool from now on (Settings lists it). */
  always(id: number): Promise<void>;
  /** Which of the MCP servers' secrets (`mcp-<server>-<NAME>`) are saved. */
  mcpSecrets(keys: readonly string[]): Promise<boolean[]>;
  /** Saves one in the credential store; an empty value removes it. */
  setMcpSecret(key: string, value: string): Promise<void>;
  /** Listens for an instruction, or for a yes or no to the card; while it works, stops the turn. */
  talk(command: TalkCommand): Promise<void>;
  /** Forgets the conversation and stops the harness. */
  reset(): Promise<void>;
}

export const tauriCockpit: CockpitPort = {
  watch: (onChange) => follow(events.viewChanged, commands.state, onChange),
  harnesses: () => commands.harnesses(),
  ask: async (text) => void (await commands.ask(text)),
  cancel: async () => void (await commands.cancel()),
  answer: async (id, allow) => void (await commands.answer(id, allow)),
  always: async (id) => void (await commands.always(id)),
  mcpSecrets: (keys) => commands.mcpSecrets([...keys]),
  setMcpSecret: async (key, value) => void (await commands.setMcpSecret(key, value)),
  talk: async (command) => void (await commands.talk(command)),
  reset: async () => void (await commands.reset()),
};

/** No harness: an empty conversation that never changes, for previews and tests. */
export const idleCockpit: CockpitPort = {
  watch: async (onChange) => (onChange({ phase: { phase: "idle" }, entries: [], harness: null, voice: { state: "off" } }), () => {}),
  harnesses: async () => [],
  ask: async () => {},
  cancel: async () => {},
  answer: async () => {},
  always: async () => {},
  mcpSecrets: async (keys) => keys.map(() => false),
  setMcpSecret: async () => {},
  talk: async () => {},
  reset: async () => {},
};
