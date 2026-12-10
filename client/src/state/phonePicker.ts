/** The Android app's own file window (components/PhoneFiles.tsx), asked for by lib/desktop's pick
 *  functions. One at a time. */
import { create } from "zustand";

export interface PhonePick {
  mode: "file" | "folder";
  title: string;
  /** Only files of these kinds (lower case, no dot); every file when left out. */
  extensions?: readonly string[];
  multiple?: boolean;
}

/** The paths picked ([] when it was closed), or null: use the phone's own file window. */
type Answer = string[] | null;

interface PhonePickerState {
  pending: (PhonePick & { resolve: (answer: Answer) => void }) | null;
  settle: (answer: Answer) => void;
}

export const usePhonePicker = create<PhonePickerState>((set, get) => ({
  pending: null,
  settle: (answer) => {
    const p = get().pending;
    if (!p) return;
    set({ pending: null });
    p.resolve(answer);
  },
}));

export function pickOnPhone(pick: PhonePick): Promise<Answer> {
  usePhonePicker.getState().settle([]);
  return new Promise((resolve) => usePhonePicker.setState({ pending: { ...pick, resolve } }));
}
