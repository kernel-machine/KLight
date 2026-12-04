// Questions to the operator, asked inside the app. The browser's own
// prompt/confirm boxes are not used: they carry the engine's address in their
// title ("127.0.0.1:9400 says"), which the operator has no reason to see.
// `DialogHost` (mounted once in App) shows whatever is asked here.

export type TextQuestion = { kind: 'text'; title: string; label?: string; value: string; secret: boolean; resolve: (v: string | null) => void };
export type ConfirmQuestion = { kind: 'confirm'; title: string; message: string; okLabel: string; resolve: (v: boolean) => void };

export const questions = $state<{ current: TextQuestion | ConfirmQuestion | null }>({ current: null });
// Questions asked while another is open wait their turn.
const waiting: Array<() => void> = [];

function ask<T>(make: (resolve: (v: T) => void) => TextQuestion | ConfirmQuestion): Promise<T> {
  return new Promise<T>((resolve) => {
    const show = () => {
      questions.current = make((v) => {
        questions.current = null;
        waiting.shift()?.();
        resolve(v);
      });
    };
    if (questions.current) waiting.push(show);
    else show();
  });
}

/** Asks for a line of text. Resolves `null` if cancelled. `secret` hides what is typed (PINs). */
export function askText(title: string, opts: { label?: string; value?: string; secret?: boolean } = {}): Promise<string | null> {
  return ask<string | null>((resolve) => ({ kind: 'text', title, label: opts.label, value: opts.value ?? '', secret: opts.secret ?? false, resolve }));
}

/** Asks a yes/no question. Resolves `false` if cancelled. */
export function askConfirm(message: string, opts: { title?: string; okLabel?: string } = {}): Promise<boolean> {
  return ask<boolean>((resolve) => ({ kind: 'confirm', title: opts.title ?? 'Please confirm', message, okLabel: opts.okLabel ?? 'OK', resolve }));
}
