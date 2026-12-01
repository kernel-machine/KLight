// Words for the tempo state the engine publishes (which state it is comes from
// the core, `syncState`).

import type { LinkInfo, SyncSource, SyncState, TempoStatus } from './protocol';

export const SYNC_SOURCES: ReadonlyArray<{ value: SyncSource; label: string }> = [
  { value: 'Tap', label: 'Tap' },
  { value: 'MidiClock', label: 'MIDI clock' },
  { value: 'Link', label: 'Ableton Link' },
  { value: 'Os2l', label: 'VirtualDJ (OS2L)' },
];

const SHORT: Record<SyncSource, string> = { Tap: 'Tap', MidiClock: 'MIDI clock', Link: 'Link', Os2l: 'OS2L' };

/** What follows the BPM in the status bar, and whether it deserves attention. */
export function tempoLabel(tempo: TempoStatus, state: SyncState, link: LinkInfo | null | undefined): { text: string; warn: boolean } {
  const name = SHORT[tempo.sync ?? 'Tap'];
  const peers = tempo.sync === 'Link' && link?.enabled ? link.peers : null;
  const count = peers === null ? '' : ` · ${peers} ${peers === 1 ? 'peer' : 'peers'}`;
  switch (state) {
    case 'Off':
      return { text: tempo.source, warn: false };
    case 'Waiting':
      return { text: peers === 0 ? 'Link · no peers yet' : `waiting for ${name}`, warn: false };
    case 'Following':
      return { text: `${name}${count}`, warn: false };
    case 'Lost':
      return { text: `${name}${count} (source lost, freewheel)`, warn: true };
    case 'Suspended':
      return { text: `${tempo.source} (${name} suspended)`, warn: true };
  }
}
