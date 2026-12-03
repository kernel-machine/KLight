// Whether this UI runs on the engine's own computer. The engine allows some
// actions (show files, controller profiles) only to a full-permission client
// on the loopback address; a remote one would be refused, so it is not offered them.

type Where = Pick<Location, 'hostname' | 'protocol'>;

export function isLocalClient(where: Where | undefined = typeof location === 'undefined' ? undefined : location): boolean {
  if (!where) return false;
  return (
    ['localhost', '127.0.0.1', '::1', '[::1]'].includes(where.hostname) ||
    where.hostname.endsWith('.localhost') ||
    where.protocol === 'tauri:' ||
    where.protocol === 'file:'
  );
}
