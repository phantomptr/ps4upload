/**
 * The picture on this device, for this session: off, the stream goes on for the Play Room's friends
 * and a broadcast, and this device decodes, draws and plays nothing. The stream's screen says it
 * can (`can`) and follows `on`; until it does, no switch for it shows.
 */
import { create } from "zustand";

interface PictureHereState {
  can: boolean;
  on: boolean;
  set: (on: boolean) => void;
}

export const usePictureHere = create<PictureHereState>((set) => ({ can: false, on: true, set: (on) => set({ on }) }));
