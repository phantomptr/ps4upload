import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { startMotion } from "./motion";
import { currentMotion, setPhoneMotion } from "./rpMotion";

const page = new EventTarget();
const send = (rotationRate: unknown, accelerationIncludingGravity: unknown) =>
  page.dispatchEvent(Object.assign(new Event("devicemotion"), { rotationRate, accelerationIncludingGravity }));
const nothing = () => {
  send(null, null);
  send({ alpha: null, beta: null, gamma: null }, { x: null, y: null, z: null });
};

// A PlayStation Portal has no such sensors and sends empty events all the same.
beforeEach(() => {
  vi.stubGlobal("window", page);
  vi.stubGlobal("navigator", { userAgent: "Mozilla/5.0 (Linux; Android 13)", maxTouchPoints: 5 });
});
afterEach(() => vi.unstubAllGlobals());

it("an event with nothing measured is no reading on the controller page", () => {
  const got = vi.fn();
  const stop = startMotion(got);
  nothing();
  expect(got).not.toHaveBeenCalled();
  send({ alpha: 0, beta: 0, gamma: 0 }, { x: 0, y: 0, z: 9.8 });
  expect(got).toHaveBeenCalledTimes(1);
  stop();
});

it("nor in Play, where it would take the place of the controller's own gyro", () => {
  setPhoneMotion(true);
  nothing();
  expect(currentMotion()).toBeNull();
  send({ alpha: 0, beta: 0, gamma: 0 }, { x: 0, y: 0, z: 9.8 });
  expect(currentMotion()).not.toBeNull();
  setPhoneMotion(false);
});
