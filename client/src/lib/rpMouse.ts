/**
 * Remote Play's "mouse aims" mode (as the sibling app's keyboard-and-mouse mode): with the
 * pointer locked to the picture, mouse movement drives the right stick and the buttons are the
 * triggers. Movement comes in as pixels; the stick holds a deflection that falls away when the
 * mouse stops, so a flick turns and a still mouse stops turning.
 */

/** How much stick a pixel of movement gives at sensitivity 1 (full is 32767). */
const PER_PIXEL = 2600;
/** How much of the deflection is left after each input tick (8 ms) with no movement. */
const FALLOFF = 0.72;

export class MouseAim {
  private x = 0;
  private y = 0;

  constructor(private sensitivity = 1) {}

  setSensitivity(s: number): void {
    this.sensitivity = Math.min(3, Math.max(0.2, s));
  }

  /** Mouse movement since the last tick, in pixels (PointerEvent.movementX/Y). */
  move(dx: number, dy: number): void {
    this.x += dx * PER_PIXEL * this.sensitivity;
    this.y += dy * PER_PIXEL * this.sensitivity;
  }

  /** The right stick now, -32768..32767 each; the deflection then falls away. */
  stick(): [number, number] {
    const clamp = (v: number) => Math.max(-32768, Math.min(32767, Math.round(v)));
    const out: [number, number] = [clamp(this.x), clamp(this.y)];
    this.x = Math.abs(this.x * FALLOFF) < 200 ? 0 : clamp(this.x) * FALLOFF;
    this.y = Math.abs(this.y * FALLOFF) < 200 ? 0 : clamp(this.y) * FALLOFF;
    return out;
  }

  reset(): void {
    this.x = 0;
    this.y = 0;
  }
}
