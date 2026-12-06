// A console button held by one pointer, released exactly once however the
// press ends: lifted on the button or outside it, cancelled by the browser,
// pointer capture lost, or the button gone (another page, another screen).
// A flash left without its release stays on stage.

export class HeldPress {
  private pointer: number | null = null;

  constructor(private readonly release: () => void) {}

  /** A pointer goes down on the button. `false`: another one holds it already. */
  press(pointerId: number): boolean {
    if (this.pointer !== null) return false;
    this.pointer = pointerId;
    return true;
  }

  /** The press of `pointerId` ends (any pointer when not given). */
  end(pointerId?: number) {
    if (this.pointer === null) return;
    if (pointerId !== undefined && pointerId !== this.pointer) return;
    this.pointer = null;
    this.release();
  }
}
