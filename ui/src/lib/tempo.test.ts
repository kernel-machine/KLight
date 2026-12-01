import { describe, expect, it } from 'vitest';
import { syncState } from './core';
import { tempoLabel } from './tempo';
import type { LinkInfo, TempoStatus } from './protocol';

const tempo = (t: Partial<TempoStatus>): TempoStatus => ({ bpm: 120, source: 'Internal', freewheel: false, beats_per_bar: 4, sync: 'Tap', held: false, ...t });
const label = (t: Partial<TempoStatus>, link: LinkInfo | null = null) => tempoLabel(tempo(t), syncState(tempo(t)), link);

describe('tempo label', () => {
  it('names the source of a tapped tempo', () => {
    expect(label({ source: 'Tap' })).toEqual({ text: 'Tap', warn: false });
    expect(label({})).toEqual({ text: 'Internal', warn: false });
  });

  it('counts the Link peers', () => {
    const link = { enabled: true, peers: 2 };
    expect(label({ sync: 'Link', source: 'Link' }, link)).toEqual({ text: 'Link · 2 peers', warn: false });
    expect(label({ sync: 'Link', source: 'Link' }, { enabled: true, peers: 1 }).text).toBe('Link · 1 peer');
    expect(label({ sync: 'Link' }, { enabled: true, peers: 0 }).text).toBe('Link · no peers yet');
    expect(label({ sync: 'Link', source: 'Link', freewheel: true }, { enabled: true, peers: 0 })).toEqual({ text: 'Link · 0 peers (source lost, freewheel)', warn: true });
  });

  it('shows a MIDI clock that has not arrived, and one that is lost', () => {
    expect(label({ sync: 'MidiClock' })).toEqual({ text: 'waiting for MIDI clock', warn: false });
    expect(label({ sync: 'MidiClock', source: 'MidiClock', freewheel: true }).text).toBe('MIDI clock (source lost, freewheel)');
  });

  it('names the beats of DJ software', () => {
    expect(label({ sync: 'Os2l' })).toEqual({ text: 'waiting for OS2L', warn: false });
    expect(label({ sync: 'Os2l', source: 'Os2l' })).toEqual({ text: 'OS2L', warn: false });
    expect(label({ sync: 'Os2l', source: 'Os2l', freewheel: true })).toEqual({ text: 'OS2L (source lost, freewheel)', warn: true });
  });

  it('warns while the operator holds the tempo', () => {
    expect(label({ sync: 'Link', source: 'Tap', held: true }, { enabled: true, peers: 3 })).toEqual({ text: 'Tap (Link suspended)', warn: true });
  });
});
