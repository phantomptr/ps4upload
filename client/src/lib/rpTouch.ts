// The PS4's touch pad from the mouse or a trackpad on the picture: while a button is held on the
// picture, one finger touches the pad at the same place (the picture's area maps onto the pad's
// 1920 × 942 points); a right click, or a middle click, presses the pad. Pure, so it is tested
// without a stream.

/** The DualShock 4 touch pad's points: x 0-1919, y 0-941. */
export const TOUCH_W = 1920;
export const TOUCH_H = 942;

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Where the picture is inside its box when it is fitted whole (object-fit: contain). */
export function pictureArea(box: Box, pictureW: number, pictureH: number): Box {
  if (pictureW <= 0 || pictureH <= 0 || box.width <= 0 || box.height <= 0) return box;
  const scale = Math.min(box.width / pictureW, box.height / pictureH);
  const width = pictureW * scale;
  const height = pictureH * scale;
  return {
    left: box.left + (box.width - width) / 2,
    top: box.top + (box.height - height) / 2,
    width,
    height,
  };
}

/** The touch pad point for a pointer at (x, y) on the page, or null when it is off the picture. */
export function touchAt(x: number, y: number, box: Box, pictureW: number, pictureH: number): [number, number] | null {
  const a = pictureArea(box, pictureW, pictureH);
  if (a.width <= 0 || a.height <= 0) return null;
  const fx = (x - a.left) / a.width;
  const fy = (y - a.top) / a.height;
  if (!Number.isFinite(fx) || !Number.isFinite(fy) || fx < 0 || fx > 1 || fy < 0 || fy > 1) return null;
  return [Math.min(TOUCH_W - 1, Math.round(fx * (TOUCH_W - 1))), Math.min(TOUCH_H - 1, Math.round(fy * (TOUCH_H - 1)))];
}

/** Which mouse buttons (MouseEvent.buttons bits) press the pad rather than touch it. */
export function pressesPad(buttons: number): boolean {
  return (buttons & 2) !== 0 || (buttons & 4) !== 0;
}
