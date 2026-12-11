/**
 * The picture on this device, for this session: off, the stream goes on for the Play Room's friends
 * and a broadcast, and this device decodes, draws and plays nothing. `can`: a stream runs here, so
 * it can be turned off.
 */
import { create } from "zustand";
import { useRemotePlayStore } from "./remotePlay";

interface PictureHereState {
  can: boolean;
  on: boolean;
  set: (on: boolean) => void;
}

const read = () => {
  const s = useRemotePlayStore.getState();
  return { can: !!s.stream, on: s.pictureHere };
};

export const usePictureHere = create<PictureHereState>(() => ({
  ...read(),
  set: (on) => useRemotePlayStore.getState().setPictureHere(on),
}));
useRemotePlayStore.subscribe(() => {
  const now = read();
  const was = usePictureHere.getState();
  if (now.can !== was.can || now.on !== was.on) usePictureHere.setState(now);
});
