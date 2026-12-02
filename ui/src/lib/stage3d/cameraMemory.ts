// Where the 3D camera was when the view was left, so that coming back to it
// finds the same point of view. Kept for the life of the page (a client
// setting like the quality, never show data); a new page starts at FOH.

export interface CameraSpot {
  position: [number, number, number];
  target: [number, number, number];
}

let spot: CameraSpot | null = null;

const finite = (v: readonly number[]) => v.length === 3 && v.every(Number.isFinite);

export function rememberCamera(position: readonly number[], target: readonly number[]): void {
  if (!finite(position) || !finite(target)) return;
  spot = {
    position: [position[0] ?? 0, position[1] ?? 0, position[2] ?? 0],
    target: [target[0] ?? 0, target[1] ?? 0, target[2] ?? 0],
  };
}

export function rememberedCamera(): CameraSpot | null {
  return spot;
}

export function forgetCamera(): void {
  spot = null;
}
