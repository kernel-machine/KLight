// A console button held by one pointer, released exactly once however the
// press ends: lifted on the button or outside it, cancelled by the browser,
// pointer capture lost, or the button gone (another page, another screen).
// A flash left without its release stays on stage.
//
// Only a press the engine took is released: one it refused (a read-only
// client) has nothing to let go, and its release would only be refused too.

export class HeldPress {
  private pointer: number | null = null;
  private accepted: Promise<boolean> = Promise.resolve(false);

  /** `gone`: the release comes because the button went away. */
  constructor(private readonly release: (gone: boolean) => void) {}

  /**
   * A pointer goes down on the button, and its press is sent: `accepted`
   * tells whether the engine took it. `false`: another pointer holds it already.
   */
  press(pointerId: number, accepted: Promise<boolean>): boolean {
    if (this.pointer !== null) return false;
    this.pointer = pointerId;
    this.accepted = accepted;
    return true;
  }

  /** The press of `pointerId` ends (any pointer, the button gone, when not given). */
  end(pointerId?: number) {
    if (this.pointer === null) return;
    if (pointerId !== undefined && pointerId !== this.pointer) return;
    this.pointer = null;
    const gone = pointerId === undefined;
    // After the answer to the press, so the release never overtakes it.
    void this.accepted.then((ok) => {
      if (ok) this.release(gone);
    });
  }
}
