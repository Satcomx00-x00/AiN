import { follow } from "../../sdk/follow";
import { type Ask, type Entry, type Harness, type Phase, type View, commands, events } from "./bindings";

export type { Ask, Entry, Harness, Phase, View };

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
  /** Forgets the conversation and stops the harness. */
  reset(): Promise<void>;
}

export const tauriCockpit: CockpitPort = {
  watch: (onChange) => follow(events.viewChanged, commands.state, onChange),
  harnesses: () => commands.harnesses(),
  ask: async (text) => void (await commands.ask(text)),
  cancel: async () => void (await commands.cancel()),
  answer: async (id, allow) => void (await commands.answer(id, allow)),
  reset: async () => void (await commands.reset()),
};

/** No harness: an empty conversation that never changes, for previews and tests. */
export const idleCockpit: CockpitPort = {
  watch: async (onChange) => (onChange({ phase: { phase: "idle" }, entries: [], harness: null }), () => {}),
  harnesses: async () => [],
  ask: async () => {},
  cancel: async () => {},
  answer: async () => {},
  reset: async () => {},
};
